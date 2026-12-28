//! Named-input restoration from immutable parent-run artifacts.

use super::super::{extra_input_artifact_path, write_run_input_file};
use super::files::read_captured_text;
use crate::pipeline::attachments;
use std::collections::HashMap;

pub(super) struct RestoredInputs {
    pub(super) runtime_extra_sources: HashMap<String, String>,
    pub(super) resolved_inputs: HashMap<String, String>,
    pub(super) persisted_inputs: HashMap<String, String>,
    pub(super) extra_tmps: Vec<tempfile::NamedTempFile>,
    pub(super) planning_inputs: Vec<crate::pipeline::orient::SupportingInput>,
}

/// Recovery can rebuild a missing manifest without its input maps. Refuse
/// to drop captured documents silently. Probe only the bounded set of keys
/// the host can issue, never the original selections.
fn check_attachment_index(
    parent_dir: &std::path::Path,
    parent: &crate::runs::RunManifest,
) -> Result<(), String> {
    let sources = parent_dir.join("named-sources");
    let exists = |path: &std::path::Path| {
        path.try_exists()
            .map_err(|e| format!("Cannot check saved optional documents: {e}"))
    };
    let has_sources = exists(&sources)?;
    for number in 1..=attachments::MAX_ATTACHMENTS {
        for folder in [false, true] {
            let key = attachments::key(number, folder);
            if !parent.extra_input_sources.contains_key(&key)
                && (parent.extra_inputs.contains_key(&key)
                    || (has_sources && exists(&sources.join(crate::runs::step_slug(&key)))?))
            {
                return Err("This review lost its list of optional documents. Start a new review and select them again.".into());
            }
        }
    }
    Ok(())
}

pub(super) fn restore_named_inputs(
    parent_dir: &std::path::Path,
    parent: &crate::runs::RunManifest,
    config: &crate::pipeline_config::PipelineConfig,
    run_input_dir: &tempfile::TempDir,
    writer: &mut crate::runs::RunWriter,
) -> Result<RestoredInputs, String> {
    check_attachment_index(parent_dir, parent)?;
    // Rehydrate named inputs from the parent run's captured copies. Required
    // inputs from older runs that predate capture fail explicitly instead of
    // silently substituting an empty string into the prompt.
    let mut runtime_extra_sources = std::collections::HashMap::new();
    let mut resolved_inputs = std::collections::HashMap::new();
    let mut persisted_inputs = std::collections::HashMap::new();
    let mut planning_inputs = Vec::new();
    let mut extra_tmps: Vec<tempfile::NamedTempFile> = Vec::new();
    for (input_index, slot) in attachments::slots(config, &parent.extra_input_sources).enumerate() {
        let attachment = attachments::kind(&slot.key).is_some();
        let Some(parent_rel) = parent.extra_inputs.get(&slot.key) else {
            if attachment {
                return Err(format!(
                    "{} was not fully captured. Start a new review and select it again.",
                    slot.label
                ));
            }
            if slot.required {
                let label = if slot.label.is_empty() {
                    &slot.key
                } else {
                    &slot.label
                };
                return Err(format!(
                    "Re-run requires named input '{label}', but the parent run did not capture it. Start a new run and select the input again."
                ));
            }
            continue;
        };
        let captured_source = crate::commands::reuse_artifacts::restore_named_source(
            parent_dir,
            &slot.key,
            run_input_dir.path(),
            crate::commands::reuse_artifacts::requires_named_source(config, &slot.key),
        )?;
        if let Some(path) = captured_source.source_path.as_ref() {
            runtime_extra_sources.insert(slot.key.clone(), path.to_string_lossy().into_owned());
        }
        crate::commands::reuse_artifacts::retain_named_source(&slot.key, &captured_source, writer)?;
        let content = read_captured_text(parent_dir, parent, parent_rel)
            .map_err(|e| format!("Cannot restore named input '{}': {e}", slot.key))?;
        let rel_path = extra_input_artifact_path(input_index, &slot.key);
        let label = if slot.label.is_empty() {
            &slot.key
        } else {
            &slot.label
        };
        writer
            .add_text(&rel_path, label, "context", &content)
            .map_err(|error| format!("Could not save named input '{}': {error}", slot.key))?;
        writer
            .record_extra_input(&slot.key, &rel_path)
            .map_err(|error| format!("Could not index named input '{}': {error}", slot.key))?;
        persisted_inputs.insert(slot.key.clone(), rel_path);
        let (temp, path) = write_run_input_file(
            run_input_dir.path(),
            "pipeline_input_",
            ".txt",
            &content,
            &format!("restored input '{}'", slot.key),
        )?;
        resolved_inputs.insert(slot.key.clone(), path);
        extra_tmps.push(temp);
        if !attachment {
            planning_inputs.push(crate::pipeline::orient::SupportingInput {
                key: slot.key,
                text: content,
            });
        }
    }

    Ok(RestoredInputs {
        runtime_extra_sources,
        resolved_inputs,
        persisted_inputs,
        extra_tmps,
        planning_inputs,
    })
}

#[cfg(test)]
mod tests;
