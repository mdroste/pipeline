//! The manuscript editor's files and builds: what it may open and save, and how the
//! paper is built.
use super::super::{
    bounded, err, files, hash, id, ignored, now, put, read_document, record, records_with_values,
    research, root, session_task_root, tasks, ProjectRecord, Store, WorkbenchError,
    WorkbenchResult,
};
use super::{artifact_bytes, execution, execution_with_logs, new_or_id};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BuildConfig {
    #[serde(default)]
    pub document_id: Option<String>,
    pub name: String,
    pub checkpoint_id: Option<String>,
    pub directory: String,
    pub root_document: String,
    pub expected_pdf: String,
    pub engine: String,
    pub timeout_seconds: u64,
    pub inputs: Vec<String>,
    pub advanced_argv: Option<Vec<String>>,
    #[serde(default)]
    pub automatic_dependencies: bool,
    #[serde(default)]
    pub executable: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorFile {
    pub path: String,
    pub content: String,
    pub hash: String,
    pub checkpoint_id: Option<String>,
}
fn editor_root(store: &Store, ws: &str, checkpoint: Option<&str>) -> WorkbenchResult<PathBuf> {
    match checkpoint {
        Some(id) => session_task_root(store, ws, id),
        None => root(store, ws),
    }
}
fn editable(path: &str) -> WorkbenchResult<()> {
    files::relative(path)?;
    if ignored(path, &[]) {
        return Err(WorkbenchError::invalid(
            "Files in excluded build or cache folders cannot be edited here",
        ));
    }
    if !super::super::file_workspace::editable_source(path) {
        return Err(WorkbenchError::invalid(
            "Choose a supported UTF-8 source or text file",
        ));
    }
    Ok(())
}
pub fn editor_file(
    store: &Store,
    ws: &str,
    checkpoint: Option<&str>,
    path: &str,
) -> WorkbenchResult<EditorFile> {
    editable(path)?;
    let bytes = files::SafeRoot::open(&editor_root(store, ws, checkpoint)?)?
        .optional_read(path)?
        .ok_or_else(|| {
            // The editors offer to save the draft elsewhere for this code.
            let mut error = WorkbenchError::invalid(format!("Missing file: {path}"));
            error.code = "file_missing".into();
            error
        })?;
    if bytes.len() > 2 * 1024 * 1024 {
        return Err(WorkbenchError::invalid(
            "The editor supports files through 2 MiB",
        ));
    }
    Ok(EditorFile {
        path: path.into(),
        hash: hash(&bytes),
        content: String::from_utf8(bytes).map_err(err)?,
        checkpoint_id: checkpoint.map(str::to_owned),
    })
}
/// The file a save would replace, refused when the save itself would be.
pub(in crate::workbench::project) fn text_to_replace(
    store: &Store,
    ws: &str,
    checkpoint_id: Option<&str>,
    path: &str,
    expected_hash: &str,
    size: usize,
) -> WorkbenchResult<EditorFile> {
    editable(path)?;
    if size > 2 * 1024 * 1024 {
        return Err(WorkbenchError::invalid("Text exceeds 2 MiB"));
    }
    research::jobs::ensure_paths_free(ws, &editor_root(store, ws, checkpoint_id)?, [path])?;
    let current = editor_file(store, ws, checkpoint_id, path)?;
    if current.hash != expected_hash {
        return Err(WorkbenchError::conflict(
            "This file changed outside the editor. Compare with the current file to keep your \
             draft, or reload to discard it.",
        ));
    }
    Ok(current)
}
pub(super) fn save_text(
    store: &Store,
    ws: &str,
    checkpoint_id: Option<&str>,
    path: &str,
    expected_hash: &str,
    content: &str,
    author: tasks::Author,
) -> WorkbenchResult<Value> {
    let current = text_to_replace(store, ws, checkpoint_id, path, expected_hash, content.len())?;
    if current.content == content {
        return Ok(json!({"saved":true,"hash":current.hash,"changed":false}));
    }
    let (cp, application) = tasks::save_editor_file(
        store,
        ws,
        checkpoint_id,
        path,
        Some(expected_hash),
        content.as_bytes(),
        author,
    )?;
    Ok(
        json!({"saved":true,"hash":hash(content.as_bytes()),"checkpointId":cp,"application":application,"checksValid":false}),
    )
}
/// The program for the selected TeX engine: the researcher's choice, or the
/// installed one.
fn tex_program(config: &BuildConfig) -> WorkbenchResult<Option<PathBuf>> {
    let Some(executable) = config.executable.as_deref().filter(|s| !s.is_empty()) else {
        return Ok(research::tex_program(&config.engine));
    };
    let path = Path::new(executable);
    if !path.is_absolute()
        || !path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case(&config.engine))
    {
        return Err(WorkbenchError::invalid(
            "Choose an absolute path to the selected TeX engine",
        ));
    }
    Ok(Some(path.into()))
}
/// The latexmk that can run the selected engine: the one installed with it.
fn latexmk_for(config: &BuildConfig, engine: Option<&Path>) -> Option<PathBuf> {
    let found = match config.executable.as_deref().filter(|s| !s.is_empty()) {
        Some(_) => engine
            .map(|path| {
                path.with_file_name(if cfg!(windows) {
                    "latexmk.exe"
                } else {
                    "latexmk"
                })
            })
            .filter(|path| path.is_file()),
        None => research::tex_program("latexmk"),
    }?;
    // MiKTeX installs latexmk without the Perl it needs.
    (!is_miktex(&found) || crate::env::find_on_path("perl").is_some()).then_some(found)
}
fn is_miktex(program: &Path) -> bool {
    fs::canonicalize(program)
        .unwrap_or_else(|_| program.into())
        .to_string_lossy()
        .to_ascii_lowercase()
        .contains("miktex")
}
/// The engine alone makes one pass and never runs BibTeX or Biber, which leaves
/// citations and references as "?". latexmk repeats until they are settled.
fn tex_argv(
    engine: &str,
    program: Option<&Path>,
    latexmk: Option<&Path>,
    root_document: &str,
) -> Vec<String> {
    let through_latexmk = engine == "latexmk" || latexmk.is_some();
    let program = latexmk
        .or(program)
        .map_or_else(|| engine.into(), |path| path.to_string_lossy().into_owned());
    // TeX Live's restricted mode runs only its own short list of converters,
    // which EPS figures need. MiKTeX has no option by this name.
    let shell = if is_miktex(Path::new(&program)) {
        "-no-shell-escape"
    } else {
        "-shell-restricted"
    };
    let mut argv = vec![program];
    if through_latexmk {
        argv.push("-norc".into());
        argv.push(match engine {
            "xelatex" => "-xelatex".into(),
            "lualatex" => "-lualatex".into(),
            _ => "-pdf".into(),
        });
    }
    argv.extend([shell, "-interaction=nonstopmode"].map(String::from));
    if !through_latexmk {
        argv.push("-halt-on-error".into());
    }
    argv.extend(["-file-line-error", "-synctex=1", "-recorder", root_document].map(String::from));
    argv
}
pub(super) fn save_build(
    store: &Store,
    ws: &str,
    object_id: Option<&str>,
    expected: i64,
    config: BuildConfig,
) -> WorkbenchResult<ProjectRecord> {
    bounded(&config.name, 300)?;
    if let Some(document_id) = config.document_id.as_deref() {
        if research::paper_by_id(store, ws, document_id)?.is_none() {
            return Err(WorkbenchError::invalid(
                "Build document was not found in this project",
            ));
        }
    }
    editable(&config.root_document)?;
    files::relative(&config.expected_pdf)?;
    let extension = Path::new(&config.root_document)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let adapter = match (config.engine.as_str(), extension.as_str()) {
        ("quarto", "qmd" | "rmd") => "quarto",
        ("typst", "typ") => "typst",
        ("typst" | "quarto", _) => {
            return Err(WorkbenchError::invalid(
                "Choose the source for the selected engine",
            ))
        }
        (_, "tex") => "latex",
        _ => {
            return Err(WorkbenchError::invalid(
                "Choose a TeX, Quarto, R Markdown or Typst root document",
            ))
        }
    };
    if !config.expected_pdf.ends_with(".pdf") {
        return Err(WorkbenchError::invalid(
            "Choose a PDF as the rendered document",
        ));
    }
    let base = editor_root(store, ws, config.checkpoint_id.as_deref())?;
    let cwd = if config.directory.is_empty() || config.directory == "." {
        base.clone()
    } else {
        files::relative(&config.directory)?;
        fs::canonicalize(base.join(&config.directory)).map_err(err)?
    };
    // Compare canonical forms: a working copy's recorded root is not canonical,
    // and on Windows only the canonical form carries the \\?\ prefix. The
    // build keeps the root as recorded, which is how its copy finds it.
    let canonical_base = fs::canonicalize(&base).map_err(err)?;
    if !fs::canonicalize(&cwd)
        .map_err(err)?
        .starts_with(&canonical_base)
    {
        return Err(WorkbenchError::invalid(
            "Build directory escapes the selected root",
        ));
    }
    let mut inputs = config.inputs.clone();
    if !inputs.contains(&config.root_document) {
        inputs.push(config.root_document.clone());
    }
    let stem = Path::new(&config.expected_pdf)
        .with_extension("")
        .to_string_lossy()
        .into_owned();
    let argv = if let Some(argv) = &config.advanced_argv {
        argv.clone()
    } else {
        match config.engine.as_str() {
            "typst" => vec![
                "typst".into(),
                "compile".into(),
                config.root_document.clone(),
                config.expected_pdf.clone(),
            ],
            "quarto" => vec![
                "quarto".into(),
                "render".into(),
                config.root_document.clone(),
                "--to".into(),
                "pdf".into(),
                "--output".into(),
                config.expected_pdf.clone(),
            ],
            "pdflatex" | "xelatex" | "lualatex" | "latexmk" => {
                let program = tex_program(&config)?;
                let latexmk = if config.engine == "latexmk" {
                    program.clone()
                } else {
                    latexmk_for(&config, program.as_deref())
                };
                tex_argv(
                    &config.engine,
                    program.as_deref(),
                    latexmk.as_deref(),
                    &config.root_document,
                )
            }
            _ => {
                return Err(WorkbenchError::invalid(
                    "Choose a supported engine or use the advanced argv editor",
                ))
            }
        }
    };
    if adapter != "latex" && argv.get(2) != Some(&config.root_document) {
        return Err(WorkbenchError::invalid(
            "The build command must name the selected output source",
        ));
    }
    if config.automatic_dependencies && adapter == "latex" {
        inputs = super::tex_inputs::discover_project(
            store,
            ws,
            &cwd,
            &config,
            std::slice::from_ref(&config.expected_pdf),
        )?;
    }
    // Even an advanced TeX command may not turn on full shell access.
    if argv.iter().any(|a| research::enables_shell_escape(a)) {
        return Err(WorkbenchError::invalid(
            "Build profiles cannot enable shell escape",
        ));
    }
    let id = new_or_id(object_id)?;
    if object_id.is_some() {
        let old = record(store, ws, &id, "build")?;
        if old.body["config"]["documentId"].as_str() != config.document_id.as_deref() {
            return Err(WorkbenchError::invalid(
                "A saved build configuration belongs to another document",
            ));
        }
        if old.revision != expected {
            return Err(WorkbenchError::conflict("Build settings changed; refresh"));
        }
    }
    let profile_id = format!("profile_{id}");
    let existing = research::get_execution_profile(store, &profile_id).ok();
    let mut profile = research::save_execution_profile(
        store,
        research::SaveExecutionProfileRequest {
            profile_id: Some(profile_id),
            workspace_id: ws.into(),
            name: config.name.clone(),
            adapter: adapter.into(),
            argv,
            cwd: cwd.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs,
            timeout_seconds: config.timeout_seconds,
            outputs: if adapter != "latex" {
                vec![config.expected_pdf.clone()]
            } else {
                vec![
                    config.expected_pdf.clone(),
                    format!("{stem}.log"),
                    format!("{stem}.synctex.gz"),
                ]
            },
            expected_revision: existing.map(|p| p.revision),
            operation_id: super::super::id("profile_save")?,
        },
    )?;
    profile.is_build = true;
    put(
        store,
        ws,
        &id,
        "build",
        expected,
        &json!({"recordType":"configuration","config":config,"profile":profile,"localAuthorizationRequired":true}),
    )
}
/// The saved configuration that owns a build profile. Looked up by key, not
/// from a page of "build" records, which receipts would eventually fill.
fn build_configuration(
    store: &Store,
    ws: &str,
    profile_id: Option<&str>,
) -> WorkbenchResult<Option<ProjectRecord>> {
    let Some(profile_id) = profile_id else {
        return Ok(None);
    };
    let owns = |r: &ProjectRecord| {
        r.body["recordType"] == "configuration" && r.body["profile"]["id"] == profile_id
    };
    // save_build names every profile after its configuration.
    if let Some(found) = profile_id
        .strip_prefix("profile_")
        .and_then(|id| record(store, ws, id, "build").ok())
        .filter(owns)
    {
        return Ok(Some(found));
    }
    Ok(
        records_with_values(store, ws, "build", "$.profile.id", &[profile_id])?
            .into_iter()
            .find(owns),
    )
}
fn review_source_scope(
    store: &Store,
    ws: &str,
    execution: &research::ResearchExecution,
    config: Option<&ProjectRecord>,
) -> Option<Value> {
    let checkpoint = config.and_then(|r| r.body["config"]["checkpointId"].as_str());
    let root = fs::canonicalize(editor_root(store, ws, checkpoint).ok()?).ok()?;
    let cwd = fs::canonicalize(&execution.cwd).ok()?;
    let directory = cwd
        .strip_prefix(root)
        .ok()?
        .to_str()?
        .replace(char::from(92), "/");
    Some(json!({"checkpointId": checkpoint, "directory": directory}))
}

/// Older receipts can recover the relative folder from the recorded execution cwd.
pub fn passage_build(
    store: &Store,
    ws: &str,
    revision_id: Option<&str>,
    pdf_hash: Option<&str>,
    execution_id: Option<&str>,
) -> WorkbenchResult<Option<Value>> {
    let conn = store.connection()?;
    let mut stmt = conn.prepare("SELECT body_json FROM project_records WHERE workspace_id=?1 AND kind='build' AND json_extract(body_json,'$.recordType')='receipt' AND (?4 IS NULL OR json_extract(body_json,'$.executionId')=?4) AND (json_extract(body_json,'$.pdf.revision.id')=?2 OR (?2 IS NULL AND json_extract(body_json,'$.pdf.revision.dependencyManifest.files[0].contentHash')=?3)) ORDER BY updated_at DESC LIMIT 2").map_err(err)?;
    let rows = stmt
        .query_map(params![ws, revision_id, pdf_hash, execution_id], |r| {
            r.get::<_, String>(0)
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    if rows.len() > 1 {
        return Err(WorkbenchError::invalid("More than one build produced these PDF bytes. Open the intended build in Manuscript to find its source."));
    }
    let Some(raw) = rows.first() else {
        return Ok(None);
    };
    let mut receipt: Value = serde_json::from_str(raw).map_err(err)?;
    if receipt["sourceScope"].is_null() {
        let e = execution(store, ws, receipt["executionId"].as_str().unwrap_or(""))?;
        let config = build_configuration(store, ws, e.profile_id.as_deref())?;
        receipt["sourceScope"] =
            review_source_scope(store, ws, &e, config.as_ref()).unwrap_or(Value::Null);
    }
    Ok(Some(receipt))
}
pub(super) fn inspect_build(store: &Store, ws: &str, execution_id: &str) -> WorkbenchResult<Value> {
    let e = execution_with_logs(store, ws, execution_id)?;
    let config = build_configuration(store, ws, e.profile_id.as_deref())?;
    if e.adapter != "latex"
        && !(config.is_some() && matches!(e.adapter.as_str(), "quarto" | "typst"))
    {
        return Err(WorkbenchError::invalid(
            "This execution is not a manuscript build",
        ));
    }
    let record_id = format!("build_{execution_id}");
    if let Ok(prior) = record(store, ws, &record_id, "build") {
        return Ok(prior.body);
    }
    if matches!(e.outcome.as_str(), "queued" | "running") {
        return Err(WorkbenchError::invalid("The build is still active"));
    }
    let diagnostics = super::build_messages::of_run(&e);
    let source_scope = review_source_scope(store, ws, &e, config.as_ref());
    let document_id =
        config.and_then(|r| r.body["config"]["documentId"].as_str().map(str::to_owned));
    let document = document_id
        .as_deref()
        .map(|id| research::paper_by_id(store, ws, id))
        .transpose()?
        .flatten();
    let mut pdf_revision = None;
    let mut mapping_artifact = None;
    if e.outcome == "completed" {
        for artifact in e.output_manifest["artifacts"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let path = artifact["path"].as_str().unwrap_or("");
            let aid = artifact["artifactId"].as_str().unwrap_or("");
            if path.ends_with(".pdf") {
                let (bytes, _) = artifact_bytes(store, ws, &e, aid)?;
                if !bytes.starts_with(b"%PDF-") {
                    return Err(WorkbenchError::invalid("Build output is not a PDF"));
                }
                let original: String = store
                    .connection()?
                    .query_row(
                        "SELECT storage_reference FROM artifacts WHERE id=?1 AND workspace_id=?2",
                        params![aid, ws],
                        |r| r.get(0),
                    )
                    .map_err(err)?;
                let paper = research::import_paper(
                    store,
                    research::ImportPaperRequest {
                        workspace_id: ws.into(),
                        paper_id: document.as_ref().map(|d| d.id.clone()),
                        title: document
                            .as_ref()
                            .map(|d| d.title.clone())
                            .unwrap_or_else(|| format!("Build {} · {path}", e.id)),
                        role: document
                            .as_ref()
                            .map(|d| d.role.clone())
                            .unwrap_or_else(|| "other".into()),
                        document_type: document.as_ref().map(|d| d.document_type.clone()),
                        path: original,
                        operation_id: id("build_pdf")?,
                    },
                )?;
                pdf_revision = Some(paper);
            }
            if path.ends_with(".synctex.gz") {
                mapping_artifact = Some(aid.to_string());
            }
        }
    }
    let value = json!({"recordType":"receipt","documentId":document_id,"executionId":e.id,"outcome":e.outcome,"diagnostics":diagnostics,"pdf":pdf_revision,"mappingArtifactId":mapping_artifact,"pageInspection":"not_recorded","sourceScope":source_scope,"sourceManifest":e.input_manifest,"synchronization":if mapping_artifact.is_some(){"available_for_exact_build"}else{"source_and_page_fallback"}});
    put(store, ws, &record_id, "build", 0, &value)?;
    Ok(value)
}
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncRequest {
    pub workspace_id: String,
    pub execution_id: String,
    pub source_path: Option<String>,
    pub line: Option<u32>,
    pub page: Option<u32>,
    pub x: Option<f64>,
    pub y: Option<f64>,
}
/// Read-only SyncTeX runs against an isolated pair of adopted build outputs.
pub fn synchronize(store: &Store, request: SyncRequest) -> WorkbenchResult<Value> {
    let e = execution(store, &request.workspace_id, &request.execution_id)?;
    if e.outcome != "completed" || !matches!(e.adapter.as_str(), "latex" | "quarto") {
        return Err(WorkbenchError::invalid(
            "Synchronization requires a successful exact build",
        ));
    }
    let artifacts = e.output_manifest["artifacts"]
        .as_array()
        .ok_or_else(|| WorkbenchError::invalid("Build artifacts are unavailable"))?;
    let mut pdfs = artifacts
        .iter()
        .filter(|a| a["path"].as_str().is_some_and(|p| p.ends_with(".pdf")));
    let pdf = pdfs
        .next()
        .ok_or_else(|| WorkbenchError::invalid("No adopted PDF; use page navigation"))?;
    if pdfs.next().is_some() {
        return Err(WorkbenchError::invalid(
            "This build produced multiple PDFs. Select text to find its source.",
        ));
    }
    let mapping_path = format!(
        "{}.synctex.gz",
        pdf["path"]
            .as_str()
            .unwrap_or_default()
            .trim_end_matches(".pdf")
    );
    let mapping = artifacts
        .iter()
        .find(|a| a["path"].as_str() == Some(mapping_path.as_str()))
        .ok_or_else(|| {
            WorkbenchError::invalid("No matching SyncTeX file was captured for this PDF")
        })?;
    let dir = crate::private_temp::dir("synctex-").map_err(err)?;
    let output = dir.path().join("build.pdf");
    fs::write(
        &output,
        artifact_bytes(
            store,
            &request.workspace_id,
            &e,
            pdf["artifactId"].as_str().unwrap_or(""),
        )?
        .0,
    )
    .map_err(err)?;
    fs::write(
        dir.path().join("build.synctex.gz"),
        artifact_bytes(
            store,
            &request.workspace_id,
            &e,
            mapping["artifactId"].as_str().unwrap_or(""),
        )?
        .0,
    )
    .map_err(err)?;
    let sibling = e
        .command
        .first()
        .map(Path::new)
        .filter(|p| p.is_absolute())
        .and_then(Path::parent)
        .map(|p| {
            p.join(if cfg!(windows) {
                "synctex.exe"
            } else {
                "synctex"
            })
        })
        .filter(|p| p.is_file());
    let mut cmd = std::process::Command::new(
        sibling
            .or_else(|| crate::env::find_on_path("synctex"))
            .ok_or_else(|| {
                WorkbenchError::invalid("SyncTeX is unavailable; use source/page navigation")
            })?,
    );
    if let Some(source) = request.source_path {
        files::relative(&source)?;
        if !e.input_manifest["files"]
            .as_array()
            .is_some_and(|a| a.iter().any(|f| f["path"] == source))
        {
            return Err(WorkbenchError::invalid(
                "This source was not declared in the exact build",
            ));
        }
        let line = request
            .line
            .filter(|n| *n > 0 && *n < 10_000_000)
            .ok_or_else(|| WorkbenchError::invalid("Choose a source line"))?;
        cmd.args([
            "view",
            "-i",
            &format!(
                "{line}:0:{}",
                crate::external_path::system_path(&Path::new(&e.cwd).join(source)).display()
            ),
            "-o",
        ])
        .arg(&output);
    } else {
        let page = request
            .page
            .filter(|p| *p > 0 && *p < 100_000)
            .ok_or_else(|| WorkbenchError::invalid("Choose a PDF page"))?;
        let x = request.x.unwrap_or(0.);
        let y = request.y.unwrap_or(0.);
        if !x.is_finite()
            || !y.is_finite()
            || !(0. ..=20000.).contains(&x)
            || !(0. ..=20000.).contains(&y)
        {
            return Err(WorkbenchError::invalid("Invalid page coordinates"));
        }
        cmd.args([
            "edit",
            "-o",
            &format!("{page}:{x}:{y}:{}", output.display()),
        ]);
    }
    // Environment variables can otherwise make this nominally read-only tool launch an editor/viewer.
    cmd.env_remove("SYNCTEX_VIEWER")
        .env_remove("SYNCTEX_EDITOR");
    // No console window, its own process tree, and a kill only on timeout.
    let output =
        crate::process::run_bounded_independent(&mut cmd, Duration::from_secs(3), 64 * 1024)
            .ok()
            .filter(|output| output.status.success())
            .ok_or_else(|| {
                WorkbenchError::invalid("SyncTeX failed or timed out; use source/page navigation")
            })?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut candidates = Vec::new();
    let mut candidate = serde_json::Map::new();
    for line in text.lines() {
        if line.starts_with("Output:") && !candidate.is_empty() {
            candidates.push(Value::Object(std::mem::take(&mut candidate)));
        }
        if let Some((key, value)) = line.split_once(':') {
            match key {
                "Page" | "Line" => {
                    if let Ok(n) = value.trim().parse::<u32>() {
                        candidate.insert(key.to_ascii_lowercase(), json!(n));
                    }
                }
                "x" | "y" => {
                    if let Ok(n) = value.trim().parse::<f64>() {
                        if n.is_finite() {
                            candidate.insert(key.into(), json!(n));
                        }
                    }
                }
                "Input" => {
                    if let Some(relative) =
                        super::synctex_paths::source_path(value, &e.cwd, &e.input_manifest)
                    {
                        candidate.insert("sourcePath".into(), json!(relative));
                    }
                }
                _ => {}
            }
        }
    }
    if !candidate.is_empty() {
        candidates.push(Value::Object(candidate));
    }
    Ok(
        json!({"executionId":e.id,"mappingHash":mapping["contentHash"],"result":text,"candidates":candidates,"scope":"Exact build only; source lines may have moved in the working copy"}),
    )
}

pub fn editor_external_path(
    store: &Store,
    ws: &str,
    checkpoint: Option<&str>,
    path: &str,
) -> WorkbenchResult<String> {
    editor_file(store, ws, checkpoint, path)?;
    let root = editor_root(store, ws, checkpoint)?;
    if checkpoint.is_some() {
        // A task copy stays writable by its conversation; never hand the
        // system its live file (see `snapshot_for_opening`).
        let snapshot =
            crate::workbench::project::file_workspace::snapshot_for_opening(store, &root, path)?;
        return Ok(crate::external_path::system_path(&snapshot)
            .to_string_lossy()
            .into_owned());
    }
    let program = files::SafeRoot::open(&root)?.marked_as_program(path)?;
    crate::file_viewer::check_openable(path, program).map_err(WorkbenchError::invalid)?;
    Ok(root.join(path).to_string_lossy().into_owned())
}

pub(super) fn inspect_pages(
    store: &Store,
    ws: &str,
    execution_id: &str,
    pages: Vec<u32>,
    note: &str,
) -> WorkbenchResult<Value> {
    let object_id = format!("build_{execution_id}");
    let old = record(store, ws, &object_id, "build")?;
    let revision = old.body["pdf"]["revision"]["id"]
        .as_str()
        .ok_or_else(|| WorkbenchError::invalid("This build has no successful retained PDF"))?;
    let count = read_document(store, ws, revision, 0, None)?
        .page_count
        .ok_or_else(|| WorkbenchError::invalid("Page count is unavailable"))?;
    if pages.is_empty() || pages.len() > 100 || pages.iter().any(|p| *p == 0 || *p as usize > count)
    {
        return Err(WorkbenchError::invalid("Choose existing PDF pages"));
    }
    bounded(note, 4000)?;
    let mut body = old.body;
    let mut inspected = body["inspectedPages"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for page in pages {
        if !inspected.contains(&json!(page)) {
            inspected.push(json!(page));
        }
    }
    body["inspectedPages"] = json!(inspected);
    body["pageInspection"] = json!("researcher_recorded");
    body["pageInspectionNote"] = json!(note);
    body["pageInspectedAt"] = json!(now());
    put(store, ws, &object_id, "build", old.revision, &body)?;
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_engine_runs_through_latexmk_when_it_is_installed() {
        let latexmk = Path::new("/tex/latexmk");
        let command = |engine: &str, latexmk: Option<&Path>| {
            let program = PathBuf::from(format!("/tex/{engine}"));
            tex_argv(engine, Some(&program), latexmk, "main.tex").join(" ")
        };
        assert_eq!(
            command("xelatex", Some(latexmk)),
            "/tex/latexmk -norc -xelatex -shell-restricted -interaction=nonstopmode -file-line-error -synctex=1 -recorder main.tex"
        );
        assert!(command("lualatex", Some(latexmk)).contains(" -lualatex "));
        assert!(command("pdflatex", Some(latexmk)).contains(" -pdf "));
        assert!(command("latexmk", Some(latexmk)).contains(" -pdf "));
        assert_eq!(
            command("xelatex", None),
            "/tex/xelatex -shell-restricted -interaction=nonstopmode -halt-on-error -file-line-error -synctex=1 -recorder main.tex"
        );
        let miktex = Path::new("/apps/MiKTeX/bin/latexmk");
        assert!(command("xelatex", Some(miktex)).contains(" -no-shell-escape "));
        // Without TeX the command still names the engine.
        assert_eq!(tex_argv("latexmk", None, None, "main.tex")[0], "latexmk");
    }
}
