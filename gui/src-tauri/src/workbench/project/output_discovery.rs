//! Finds tables and figures in a project's folder that are not saved as documents
//! yet, and adds those the researcher picks.
use super::{
    decode, err, files, home_record, id, ignored, lock_waiting, research, root, save_home,
    ProjectHomeSettings, Store, WorkbenchError, WorkbenchResult,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputIndex {
    root: PathBuf,
    // Includes historical and archived captures, so rediscovery cannot resurrect them.
    paths: BTreeSet<String>,
    linkable: BTreeMap<String, ExistingOutput>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ExistingOutput {
    id: String,
    revision: String,
    title: String,
    document_type: String,
}

pub fn index(store: &Store, workspace_id: &str) -> WorkbenchResult<OutputIndex> {
    let folder = root(store, workspace_id)?;
    let settings: ProjectHomeSettings = decode(&home_record(store, workspace_id)?)?;
    let conn = store.connection()?;
    let mut query = conn.prepare("SELECT r.entrypoint, json_extract(r.dependency_manifest_json, '$.outputSource'),p.id,r.id,p.title,p.document_type,(p.current_revision_id=r.id AND p.archived=0) FROM paper_revisions r JOIN papers p ON p.id=r.paper_id WHERE p.workspace_id=?1").map_err(err)?;
    let mut paths = BTreeSet::new();
    let mut linkable = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    let rows = query
        .query_map([workspace_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Option<String>>(1)?,
                ExistingOutput {
                    id: row.get(2)?,
                    revision: row.get(3)?,
                    title: row.get(4)?,
                    document_type: row.get(5)?,
                },
                row.get::<_, bool>(6)?,
            ))
        })
        .map_err(err)?;
    for row in rows {
        let (entry, source, existing, active) = row.map_err(err)?;
        if active && source.is_none() && !settings.output_sources.contains_key(&existing.id) {
            if let Ok(rel) = Path::new(&entry).strip_prefix(&folder) {
                let path = rel
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                if linkable.insert(path.clone(), existing).is_some() {
                    ambiguous.insert(path);
                }
            }
        }
        for path in [Some(entry), source].into_iter().flatten() {
            if let Ok(relative) = Path::new(&path).strip_prefix(&folder) {
                paths.insert(
                    relative
                        .to_string_lossy()
                        .replace(std::path::MAIN_SEPARATOR, "/"),
                );
            }
        }
    }
    linkable.retain(|path, _| !ambiguous.contains(path));
    paths.extend(settings.output_sources.into_values());
    Ok(OutputIndex {
        root: folder,
        paths,
        linkable,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReviewedOutput {
    workspace_id: String,
    root: PathBuf,
    path: String,
    pdf: Option<String>,
    existing_revision: Option<String>,
    title: String,
    document_type: String,
}

pub fn add(store: &Store, request: ReviewedOutput) -> WorkbenchResult<()> {
    let ws = &request.workspace_id;
    let _guard = lock_waiting(store, ws)?;
    let current = index(store, ws)?;
    if current.root != request.root {
        return Err(WorkbenchError::conflict(
            "The project folder changed. Discover outputs again.",
        ));
    }
    let home = home_record(store, ws)?;
    let mut settings: ProjectHomeSettings = decode(&home)?;
    let safe = files::SafeRoot::open(&current.root)?;
    let checked = |path: &str| -> WorkbenchResult<PathBuf> {
        files::relative(path)?;
        if ignored(path, &settings.ignored_paths)
            || !safe
                .stat(path)?
                .is_some_and(|s| s.kind == files::EntryKind::File)
        {
            return Err(WorkbenchError::invalid(
                "An output file moved or is no longer available.",
            ));
        }
        let full = fs::canonicalize(current.root.join(path)).map_err(err)?;
        if !full.starts_with(&current.root) {
            return Err(WorkbenchError::invalid(
                "Output is outside the project folder.",
            ));
        }
        Ok(full)
    };
    let source = checked(&request.path)?;
    let extension = source
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !["tex", "qmd", "rmd", "typ", "docx", "pptx", "pdf"].contains(&extension.as_str()) {
        return Err(WorkbenchError::invalid("Unsupported output format."));
    }
    let pdf = request.pdf.as_deref().map(checked).transpose()?;
    if pdf.as_ref().is_some_and(|p| {
        !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) || extension == "pdf"
    }) {
        return Err(WorkbenchError::invalid(
            "Choose a PDF for the compiled output.",
        ));
    }
    let source_known = current.paths.contains(&request.path);
    let pdf_known = request
        .pdf
        .as_ref()
        .is_some_and(|p| current.paths.contains(p));
    let mut paper_id = None;
    let mut title = request.title;
    let mut document_type = request.document_type;
    if source_known || pdf_known {
        if pdf.is_none() || (source_known && pdf_known) {
            return Ok(());
        }
        let known_path = if source_known {
            &request.path
        } else {
            request.pdf.as_ref().unwrap()
        };
        let existing = current
            .linkable
            .get(known_path)
            .filter(|r| Some(&r.revision) == request.existing_revision.as_ref())
            .ok_or_else(|| {
                WorkbenchError::conflict(
                    "Documents changed. Reopen Discover outputs to review the match.",
                )
            })?;
        if pdf_known {
            settings
                .output_sources
                .insert(existing.id.clone(), request.path);
            save_home(store, ws, home.revision, settings)?;
            return Ok(());
        }
        paper_id = Some(existing.id.clone());
        title = existing.title.clone();
        document_type = existing.document_type.clone();
    } else if request.existing_revision.is_some() {
        return Err(WorkbenchError::conflict(
            "The matching document changed. Discover outputs again.",
        ));
    }
    let role = match document_type.as_str() {
        "paper" => "manuscript",
        "appendix" => "appendix",
        _ => "other",
    };
    research::import_paper_with_source(
        store,
        research::ImportPaperRequest {
            workspace_id: ws.clone(),
            paper_id,
            title,
            role: role.into(),
            document_type: Some(document_type),
            path: pdf
                .as_ref()
                .unwrap_or(&source)
                .to_string_lossy()
                .into_owned(),
            operation_id: id("discover")?,
        },
        None,
        pdf.as_ref().map(|_| source.as_path()),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::test_support::fixture;
    use super::*;
    #[test]
    fn output_discovery_links_a_previously_added_pdf_without_recapturing_it() {
        let f = fixture();
        fs::write(f.root.join("main.tex"), "source").unwrap();
        fs::write(f.root.join("main.pdf"), b"%PDF-1.4\n%%EOF").unwrap();
        let request = || ReviewedOutput {
            workspace_id: f.ws.clone(),
            root: f.root.canonicalize().unwrap(),
            path: "main.pdf".into(),
            pdf: None,
            title: "Existing paper".into(),
            document_type: "paper".into(),
            existing_revision: None,
        };
        add(&f.store, request()).unwrap();
        let before = index(&f.store, &f.ws).unwrap();
        let original = &before.linkable["main.pdf"];
        add(
            &f.store,
            ReviewedOutput {
                path: "main.tex".into(),
                pdf: Some("main.pdf".into()),
                existing_revision: Some(original.revision.clone()),
                ..request()
            },
        )
        .unwrap();
        let settings: ProjectHomeSettings = decode(&home_record(&f.store, &f.ws).unwrap()).unwrap();
        assert_eq!(settings.output_sources[&original.id], "main.tex");
        let after = index(&f.store, &f.ws).unwrap();
        assert_eq!(after.paths.len(), 2);
        assert!(after.linkable.is_empty());
    }
    #[test]
    fn output_discovery_keeps_identical_talks_separate_and_replays_safely() {
        let f = fixture();
        for dir in ["aea", "nber"] {
            fs::create_dir(f.root.join(dir)).unwrap();
            fs::write(f.root.join(dir).join("main.tex"), "same talk").unwrap();
            fs::write(f.root.join(dir).join("main.pdf"), b"%PDF-1.4\n%%EOF").unwrap();
            for _ in 0..2 {
                add(
                    &f.store,
                    ReviewedOutput {
                        workspace_id: f.ws.clone(),
                        root: f.root.canonicalize().unwrap(),
                        path: format!("{dir}/main.tex"),
                        pdf: Some(format!("{dir}/main.pdf")),
                        title: dir.into(),
                        document_type: "slides".into(),
                        existing_revision: None,
                    },
                )
                .unwrap();
            }
        }
        let index = index(&f.store, &f.ws).unwrap();
        assert_eq!(index.paths.len(), 4);
        assert!(index.linkable.is_empty());
        let count: i64 = f
            .store
            .connection()
            .unwrap()
            .query_row(
                "SELECT count(*) FROM papers WHERE workspace_id=?1",
                [&f.ws],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
    }
}
