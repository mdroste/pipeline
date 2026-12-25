//! Capture exact evidence and manuscript bytes through the owning adapters.
use super::{
    adapters, engine, research, run_store, store, validate, workspace, Coordinator, Investigation,
    Manuscript, Paper, PaperVersion, Phase, Portfolio, Result, TaskRun,
};
use crate::orchestration::adapters::SnapshotFailure;
use serde_json::{json, Value};
use std::collections::BTreeMap;

/// Why a reply could not be taken up. Only a reply at fault may use a repair turn.
pub(super) enum Rejection {
    /// The reply broke its contract or named something that can't be captured.
    Response(String),
    /// Pipeline itself could not read or save what the reply named.
    Host(String),
}
impl From<String> for Rejection {
    fn from(error: String) -> Self {
        Rejection::Response(error)
    }
}
impl From<&str> for Rejection {
    fn from(error: &str) -> Self {
        Rejection::Response(error.into())
    }
}
impl From<SnapshotFailure> for Rejection {
    fn from(failure: SnapshotFailure) -> Self {
        match failure {
            SnapshotFailure::Input(error) => Rejection::Response(error),
            SnapshotFailure::Host(error) => Rejection::Host(error),
        }
    }
}
type Consumed<T> = std::result::Result<T, Rejection>;

/// Text the reply carried is Pipeline's to save, so failing here is never the reply's fault.
fn capture_text(
    s: &store::Store,
    scope: &store::Scope,
    text: String,
    name: &str,
) -> Consumed<Value> {
    adapters::snapshot(s, scope, json!(text), name).map_err(Rejection::Host)
}

fn capture_dossier(
    s: &store::Store,
    scope: &store::Scope,
    round: usize,
    memo: String,
    files: Vec<String>,
) -> Consumed<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    out.insert(
        format!("r{round}-dossier"),
        capture_text(s, scope, memo, "dossier.json")?,
    );
    for (i, path) in files.into_iter().enumerate() {
        let filename = std::path::Path::new(&path)
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or("Artifact filename missing")?;
        out.insert(
            format!("r{round}-file{i}"),
            adapters::capture(s, scope, json!({"path":path}), filename)?,
        );
    }
    check_artifacts(&out)?;
    Ok(out)
}

pub(super) fn capture_manuscript(
    s: &store::Store,
    scope: &store::Scope,
    v: Manuscript,
) -> Consumed<BTreeMap<String, Value>> {
    let mut out = BTreeMap::new();
    for (name, text) in [
        ("paper.md", v.markdown),
        ("paper.tex", v.latex),
        ("references.bib", v.bibliography),
    ] {
        out.insert(name.into(), capture_text(s, scope, text, name)?);
    }
    let sources = compiled_sources(&v.files)?;
    for (i, path) in v.files.into_iter().enumerate() {
        let name = std::path::Path::new(&path)
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or("Artifact name missing")?;
        let artifact = adapters::capture(s, scope, json!({"path":path}), name)?;
        if let Some(canonical) = sources.get(&path).and_then(|name| out.get(*name)) {
            if canonical["hash"] != artifact["hash"] {
                return Err(Rejection::Response(format!(
                    "Listed {path} differs from the returned manuscript source"
                )));
            }
        }
        out.insert(format!("attachment-{i}-{name}"), artifact);
    }
    check_artifacts(&out)?;
    Ok(out)
}

/// The listed files that must equal a returned source, by the source they
/// must equal: the top-level canonical names, and the paper.tex and
/// references.bib beside each compiled PDF, which may sit in a version folder.
/// A PDF without paper.tex in its own folder is refused.
pub(super) fn compiled_sources(files: &[String]) -> Result<BTreeMap<String, &'static str>> {
    let mut sources: BTreeMap<String, &'static str> = ["paper.md", "paper.tex", "references.bib"]
        .into_iter()
        .map(|name| (name.to_string(), name))
        .collect();
    for pdf in files
        .iter()
        .filter(|path| path.to_ascii_lowercase().ends_with(".pdf"))
    {
        let beside = |name: &str| match pdf.rsplit_once('/') {
            Some((folder, _)) => format!("{folder}/{name}"),
            None => name.to_string(),
        };
        let tex = beside("paper.tex");
        if !files.contains(&tex) {
            return Err(format!(
                "A PDF attachment needs paper.tex in the same folder ({tex}), identical to the returned latex"
            ));
        }
        sources.insert(tex, "paper.tex");
        sources.insert(beside("references.bib"), "references.bib");
    }
    Ok(sources)
}

pub(super) async fn consume(
    c: &Coordinator,
    p: &mut Portfolio,
    child: &TaskRun,
    output: &Value,
) -> Consumed<()> {
    let mut evidence = BTreeMap::new();
    let mut artifacts = BTreeMap::new();
    if let Phase::Research { paper } = p.run.phase {
        let v: Investigation = validate::response(output)?;
        validate::investigation(&v)?;
        let ws = p.run.workspace_id.clone();
        let refs = v.sources.clone();
        let ids = v.execution_ids.clone();
        let (sources, checks) = run_store(move |s| {
            let checks = research::execution_evidence(&s, &ws, ids)?;
            Ok((research::sources(&s, &ws, &refs)?, checks))
        })
        .await
        .map_err(|e| {
            // A source the reply named wrongly is refused as invalid input.
            if e.code == "invalid_input" {
                Rejection::Response(e.message)
            } else {
                Rejection::Host(e.message)
            }
        })?;
        let round = p.papers[paper].rounds.len() + 1;
        for (i, check) in checks.into_iter().enumerate() {
            evidence.insert(format!("r{round}-execution{i}"), check);
        }
        for (i, source) in sources.into_iter().enumerate() {
            evidence.insert(format!("r{round}-source{i}"), source);
        }
        let scope = child.scope.clone();
        let memo = serde_json::to_string_pretty(&v).map_err(|e| Rejection::Host(store::err(e)))?;
        let files = v.files;
        let captured = c
            .db(move |s| Ok(capture_dossier(&s, &scope, round, memo, files)))
            .await
            .map_err(Rejection::Host)??;
        evidence.extend(captured);
    }
    if let Phase::Draft { paper } = p.run.phase {
        let v: Manuscript = validate::response(output)?;
        validate::manuscript(&v, &p.papers[paper])?;
        let scope = child.scope.clone();
        artifacts = c
            .db(move |s| Ok(capture_manuscript(&s, &scope, v)))
            .await
            .map_err(Rejection::Host)??;
    }
    engine::consume(p, output, evidence, artifacts)?;
    Ok(())
}
/// A paper's versions with any manuscript text moved out of its record read
/// back from the artifacts of that version. A version whose files can't be
/// read shows as stored rather than hiding the rest of the paper.
pub(super) fn full_versions(s: &store::Store, paper: &Paper) -> Vec<PaperVersion> {
    let read = |version: &PaperVersion, name: &str| -> Result<String> {
        use std::io::Read;
        let path = adapters::artifact_path(s, &version.artifacts[name])?;
        let mut text = String::new();
        crate::safety::open_regular_file(std::path::Path::new(&path))?
            .take(64 * 1024 * 1024)
            .read_to_string(&mut text)
            .map_err(store::err)?;
        Ok(text)
    };
    let mut versions = paper.versions.clone();
    for version in versions
        .iter_mut()
        .filter(|v| v.manuscript.markdown.is_empty())
    {
        let saved = ["paper.md", "paper.tex", "references.bib"]
            .iter()
            .all(|name| version.artifacts.contains_key(*name));
        if !saved {
            continue;
        }
        if let (Ok(markdown), Ok(latex), Ok(bibliography)) = (
            read(version, "paper.md"),
            read(version, "paper.tex"),
            read(version, "references.bib"),
        ) {
            version.manuscript.markdown = markdown;
            version.manuscript.latex = latex;
            version.manuscript.bibliography = bibliography;
        }
    }
    versions
}
pub(super) fn check_artifacts(a: &BTreeMap<String, Value>) -> Result<()> {
    if a.values().any(|v| v["kind"] != "artifact") {
        return Err("List individual research files rather than directories".into());
    }
    if a.values()
        .map(|v| v["bytes"].as_u64().unwrap_or(u64::MAX))
        .try_fold(0u64, |a, b| a.checked_add(b))
        .is_none_or(|n| n > 64 * 1024 * 1024)
    {
        return Err("Research artifacts exceed 64 MiB per action".into());
    }
    Ok(())
}

pub(super) async fn materialize(
    c: &Coordinator,
    scope: &store::Scope,
    artifacts: &BTreeMap<String, Value>,
) -> Result<()> {
    let artifacts = artifacts.clone();
    let entries = c
        .db(move |s| {
            check_artifacts(&artifacts)?;
            let mut entries = Vec::new();
            for (name, a) in artifacts {
                if a["kind"] != "artifact" {
                    continue;
                }
                let path = adapters::artifact_path(&s, &a)?;
                use std::io::Read;
                let mut bytes = Vec::new();
                crate::safety::open_regular_file(std::path::Path::new(&path))?
                    .take(64 * 1024 * 1024 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(store::err)?;
                entries.push((name, bytes));
            }
            Ok(entries)
        })
        .await?;
    let session = scope
        .session_id
        .clone()
        .ok_or("Research role has no session")?;
    run_store(move |s| {
        let root = workspace::runtime_root(&s, &session)?.ok_or_else(|| {
            crate::workbench::store::WorkbenchError::invalid(
                "Research input destination is not an isolated role",
            )
        })?;
        crate::workbench::project::materialize_research_files(&root, entries)
    })
    .await
    .map_err(|e| e.message)
}
