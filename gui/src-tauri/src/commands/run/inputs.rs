//! Fresh named-input capture, extraction, and model-readable temporary files.

use super::super::{extra_input_artifact_path, write_run_input_file};
use crate::pipeline::{attachments, extract};
use std::collections::HashMap;

pub(super) struct NamedInputs {
    pub(super) resolved_inputs: HashMap<String, String>,
    pub(super) persisted_inputs: HashMap<String, String>,
    pub(super) extra_tmps: Vec<tempfile::NamedTempFile>,
    pub(super) runtime_extra_sources: HashMap<String, String>,
    pub(super) extra_sources: HashMap<String, String>,
    pub(super) planning_inputs: Vec<crate::pipeline::orient::SupportingInput>,
}

/// Say which input could not be read. A stopped review keeps Pipeline's own
/// wording, which the callers recognize.
fn name_failure(label: &str, error: String) -> String {
    if crate::cancellation::is_pipeline_cancellation_error(&error) {
        return error;
    }
    format!("{label}: {error}")
}

pub(super) async fn capture_named_inputs(
    app: &crate::emit::EventBus,
    config: &crate::pipeline_config::PipelineConfig,
    provided_inputs: &std::collections::HashMap<String, String>,
    folder_files: usize,
    run_input_dir: &tempfile::TempDir,
    writer: &mut crate::runs::RunWriter,
) -> Result<NamedInputs, String> {
    // Extra named inputs: extract each declared slot's file through the
    // same cascade, write the text to a temp file, and expose its path to
    // prompts as {input:key}. Temp files are held alive until the run finishes.
    let mut planning_inputs = Vec::new();
    let mut resolved_inputs: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut persisted_inputs: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut extra_tmps: Vec<tempfile::NamedTempFile> = Vec::new();
    let mut runtime_extra_sources: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut extra_sources: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    for (input_index, slot) in attachments::slots(config, provided_inputs).enumerate() {
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        let attachment = attachments::kind(&slot.key).is_some();
        let path = match attachments::chosen_path(provided_inputs, &slot.key) {
            Some(p) => p,
            None => {
                if slot.required {
                    let name = if slot.label.is_empty() {
                        &slot.key
                    } else {
                        &slot.label
                    };
                    return Err(format!("Missing required input '{name}'"));
                }
                continue;
            }
        };
        // Primary extraction or an earlier file can take a while. Check the
        // selection again before staging, including links and kind changes.
        if attachment {
            let metadata = crate::commands::attachments::inspect(std::path::Path::new(path))?;
            if metadata.is_dir() != (slot.mode == "folder") {
                return Err(format!("{} changed. Select it again.", slot.label));
            }
        }
        extra_sources.insert(slot.key.clone(), path.to_string());
        writer
            .record_extra_input_source(&slot.key, path)
            .map_err(|error| format!("Could not record named input '{}': {error}", slot.key))?;
        let private = run_input_dir
            .path()
            .join("named")
            .join(crate::runs::step_slug(&slot.key));
        let staged =
            extract::stage_selected_source(std::path::Path::new(path), &slot.mode, &private)?;
        let captured = crate::commands::reuse_artifacts::capture_source(
            staged,
            &slot.mode,
            &private,
            folder_files,
        )
        .await?;
        let captured_path = captured
            .source_path
            .as_ref()
            .ok_or("Named input has no captured source")?
            .to_string_lossy()
            .into_owned();
        crate::commands::reuse_artifacts::retain_named_source(&slot.key, &captured, writer)?;
        runtime_extra_sources.insert(slot.key.clone(), captured_path.clone());
        let label = if slot.label.is_empty() {
            &slot.key
        } else {
            &slot.label
        };
        let extracted = match slot.mode.as_str() {
            "folder" if attachment => extract::ingest_attached_folder(&captured_path).await,
            "folder" => extract::ingest_folder_async(&captured_path).await,
            _ if attachment && attachments::research_text(path) => {
                let file = std::path::PathBuf::from(&captured_path);
                crate::run_scope::spawn_blocking(move || extract::read_text_document(&file))
                    .await
                    .map_err(|e| format!("Could not read {label}: {e}"))?
            }
            _ => extract::extract(app, &captured_path, &config.extraction).await,
        };
        let mut ex = extracted.map_err(|error| name_failure(label, error))?;
        if attachment {
            let name = crate::commands::basename(path);
            ex.text.insert_str(0, &attachments::heading(&name));
        }
        let rel_path = extra_input_artifact_path(input_index, &slot.key);
        for note in &ex.quality_notes {
            crate::pipeline::logging::emit(app, format!("WARNING: {label}: {note}"));
        }
        writer
            .add_text(&rel_path, label, "context", &ex.text)
            .map_err(|error| format!("Could not save named input '{}': {error}", slot.key))?;
        writer
            .record_extra_input(&slot.key, &rel_path)
            .map_err(|error| format!("Could not index named input '{}': {error}", slot.key))?;
        persisted_inputs.insert(slot.key.clone(), rel_path);
        let (tf, p) = write_run_input_file(
            run_input_dir.path(),
            "pipeline_input_",
            ".txt",
            &ex.text,
            &format!("input '{}'", slot.key),
        )?;
        resolved_inputs.insert(slot.key.clone(), p);
        extra_tmps.push(tf);
        crate::pipeline::logging::emit(
            app,
            format!(
                "Extra input '{}' extracted via {} ({} chars)",
                if attachment { label } else { &slot.key },
                ex.method,
                ex.text.len()
            ),
        );
        // Attachments are reference material for selected model steps.
        // Only workflow-declared inputs contribute to planning.
        if !attachment {
            planning_inputs.push(crate::pipeline::orient::SupportingInput {
                key: slot.key,
                text: ex.text,
            });
        }
    }
    Ok(NamedInputs {
        resolved_inputs,
        persisted_inputs,
        extra_tmps,
        runtime_extra_sources,
        extra_sources,
        planning_inputs,
    })
}

#[cfg(test)]
mod tests;
