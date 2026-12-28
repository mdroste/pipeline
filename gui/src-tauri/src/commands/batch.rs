//! A batch of reviews: finding the documents in a folder, and one checked setup that
//! every review of the batch uses.
use super::{
    bind_author_note, bind_foreground_launch, bind_model_overrides, bind_runtime_snapshot,
    bind_style_examples, check_snapshot_dependencies, load_run_snapshot,
    require_snapshot_dependencies, validate_named_input_paths, validate_primary_input_selection,
    validate_runtime_bindings, RunModelOverrides, RunSnapshot,
};

// --- Batch queue ---

/// A validated batch: the input paths and the snapshot every job shares.
pub(super) struct BatchLaunch {
    pub(super) paths: Vec<String>,
    pub(super) variables: std::collections::HashMap<String, String>,
    pub(super) extra_inputs: std::collections::HashMap<String, String>,
    pub(super) snapshot: RunSnapshot,
}

/// Capture and validate the complete run definition once for every document.
/// Later profile, provider, or prompt edits apply only to a subsequent batch.
#[allow(clippy::too_many_arguments)]
pub(super) async fn prepare_batch_launch(
    paths: Vec<String>,
    variables: Option<std::collections::HashMap<String, String>>,
    inputs: std::collections::HashMap<String, String>,
    expected_profile_config_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    match_writing: bool,
    expected_profile_snapshot_id: Option<String>,
) -> Result<BatchLaunch, String> {
    let paths: Vec<String> = paths.into_iter().filter(|p| !p.trim().is_empty()).collect();
    if paths.is_empty() {
        return Err("No inputs to run".into());
    }
    let snapshot = load_run_snapshot()?;
    let expected_profile_config_snapshot_id = expected_profile_config_snapshot_id
        .as_deref()
        .filter(|expected| !expected.is_empty())
        .ok_or("Batch setup has not been prepared. Reload the active workflow before starting.")?;
    if expected_profile_config_snapshot_id != snapshot.config_fingerprint {
        return Err(
            "The active profile or settings changed while batch inputs were being collected. Reload the batch setup and try again."
                .to_string(),
        );
    }
    let snapshot = bind_model_overrides(snapshot, run_parallel_overrides.as_ref())?;
    if snapshot.config.extraction.input_mode.trim() == "none" {
        return Err("Batch processing requires a workflow that accepts input".to_string());
    }
    for path in &paths {
        validate_primary_input_selection(&snapshot.config, Some(path), Some("document"))?;
    }
    let vars = variables.unwrap_or_default();
    crate::safety::validate_runtime_context(&vars, "Batch variables")?;
    crate::safety::validate_runtime_context(&inputs, "Batch named input paths")?;
    validate_runtime_bindings(&snapshot.config, &vars, &inputs, true)?;
    validate_named_input_paths(&snapshot.config, &inputs, true)?;
    let dependencies =
        check_snapshot_dependencies(&snapshot, false, dependency_input(&paths), &inputs).await?;
    require_snapshot_dependencies(&dependencies)?;
    let snapshot = bind_runtime_snapshot(snapshot, &vars, &inputs)?;
    let snapshot = bind_author_note(snapshot, author_note.as_deref())?;
    let snapshot = bind_style_examples(snapshot, match_writing)?;
    if let Some(expected) = expected_profile_snapshot_id {
        let planned = bind_foreground_launch(snapshot.clone(), &paths[0], Some("document"), false)?;
        if expected != planned.fingerprint {
            return Err("The batch options changed after the preview was prepared. Review the updated plan and try again.".into());
        }
    }
    Ok(BatchLaunch {
        paths,
        variables: vars,
        extra_inputs: inputs,
        snapshot,
    })
}

/// The batch input whose dependency check covers the others: the first that
/// may go through PDF extraction, which needs the most tools. Text, LaTeX
/// and Office files never do.
fn dependency_input(paths: &[String]) -> Option<&str> {
    paths
        .iter()
        .find(|path| {
            !std::path::Path::new(path)
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    ["tex", "docx", "pptx", "md", "markdown", "txt"]
                        .iter()
                        .any(|kind| extension.eq_ignore_ascii_case(kind))
                })
        })
        .or_else(|| paths.first())
        .map(String::as_str)
}

/// Input files (PDF/LaTeX/Word/PowerPoint) directly under `dir`, non-recursive and sorted;
/// hidden files skipped. An explicitly attached appendix in the same folder
/// is context for the batch, never a separate review of itself.
pub fn scan_input_files(dir: &str, attachments: &[String]) -> Result<Vec<String>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("Cannot read folder: {e}"))?;
    let mut excluded = std::collections::HashSet::new();
    if !attachments.is_empty() {
        let limit = crate::pipeline::attachments::MAX_ATTACHMENTS;
        if attachments.len() > limit {
            return Err(format!("Choose up to {limit} optional files and folders."));
        }
        let root = std::fs::canonicalize(dir).map_err(|e| format!("Cannot locate folder: {e}"))?;
        for path in attachments {
            let selected = std::fs::canonicalize(path).map_err(|e| {
                format!(
                    "Cannot locate optional document '{}': {e}",
                    super::basename(path)
                )
            })?;
            if selected.parent() == Some(&root) {
                if let Some(name) = selected.file_name() {
                    excluded.insert(name.to_owned());
                }
            }
        }
    }
    let mut files: Vec<String> = Vec::new();
    let mut skipped_reference = false;
    let mut walk = crate::safety::WalkBudget::new("Input folder scan");
    for entry in entries.flatten() {
        walk.entry()?;
        let path = entry.path();
        if !entry
            .file_type()
            .map(|kind| kind.is_file())
            .unwrap_or(false)
        {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if name.starts_with('.') {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(ext.as_str(), "pdf" | "tex" | "docx" | "pptx") {
            if excluded.contains(&entry.file_name()) {
                skipped_reference = true;
                continue;
            }
            files.push(path.to_string_lossy().replace('\\', "/"));
        }
    }
    if skipped_reference && files.is_empty() {
        return Err("All reviewable documents here are attached as references. Choose a document to review or remove it from Optional documents.".into());
    }
    files.sort();
    Ok(files)
}

/// List input files (PDF/LaTeX/Word/PowerPoint) directly under `dir`, for "queue this folder".
#[tauri::command]
pub async fn list_input_files(
    dir: String,
    attachments: Option<Vec<String>>,
) -> Result<Vec<String>, String> {
    tokio::task::spawn_blocking(move || {
        scan_input_files(&dir, attachments.as_deref().unwrap_or_default())
    })
    .await
    .map_err(|e| format!("Folder scan failed: {e}"))?
}

#[cfg(test)]
mod tests {
    use super::dependency_input;

    #[test]
    fn attached_documents_are_not_batch_subjects_even_when_beside_the_papers() {
        let dir = tempfile::tempdir().unwrap();
        let path = |file: &str| dir.path().join(file).to_string_lossy().into_owned();
        let folder = dir.path().to_str().unwrap();
        std::fs::write(path("paper.pdf"), "paper").unwrap();
        std::fs::write(path("appendix.pdf"), "appendix").unwrap();
        std::fs::create_dir(path("code")).unwrap();
        std::fs::write(path("code/paper.pdf"), "another paper").unwrap();
        let mut references = vec![
            path("code/../appendix.pdf"),
            path("code/paper.pdf"),
            path("code"),
        ];
        let selected = super::scan_input_files(folder, &references).unwrap();
        assert_eq!(selected, [path("paper.pdf").replace('\\', "/")]);
        references.push(path("paper.pdf"));
        assert!(super::scan_input_files(folder, &references)
            .unwrap_err()
            .contains("references"));
        assert_eq!(super::scan_input_files(folder, &[]).unwrap().len(), 2);
    }

    #[test]
    fn the_dependency_check_samples_a_pdf_over_text_inputs() {
        let paths = |names: &[&str]| {
            names
                .iter()
                .map(|name| name.to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(
            dependency_input(&paths(&[
                "intro-notes.md",
                "a.TXT",
                "paper1.pdf",
                "paper2.pdf"
            ])),
            Some("paper1.pdf")
        );
        assert_eq!(
            dependency_input(&paths(&["talk.pptx", "notes.markdown"])),
            Some("talk.pptx")
        );
        assert_eq!(dependency_input(&[]), None);
    }
}
