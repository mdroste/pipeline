//! Atomic run checkpoints and the bounded output budget.
use super::paths::step_slug;
use crate::models::{StepFailure, StepOutput};
use std::io::{BufWriter, Write};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(Default)]
pub(super) struct OutputBudget(AtomicUsize);

impl OutputBudget {
    #[cfg(test)]
    pub(super) fn fresh() -> Self {
        Self(AtomicUsize::new(0))
    }

    pub(super) fn reserve(&self, output: &StepOutput) -> Result<(), String> {
        let bytes = output
            .raw_text
            .len()
            .saturating_add(output.rendered_markdown.as_ref().map_or(0, String::len));
        let result = self
            .0
            .fetch_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                current
                    .checked_add(bytes)
                    .filter(|total| *total <= crate::safety::MAX_RUN_OUTPUT_BYTES)
            });
        result.map(|_| ()).map_err(|_| {
            format!(
                "Run outputs exceed the {} MB safety limit",
                crate::safety::MAX_RUN_OUTPUT_BYTES / 1024 / 1024
            )
        })
    }
}

/// Persist each completed output immediately. Finalization still writes the
/// human-facing numbered markdown artifacts, but these structured checkpoints
/// make an interrupted run recoverable before the final report exists.
pub(super) async fn checkpoint_output(
    write_dir: Option<&str>,
    ordinal: usize,
    output: StepOutput,
) -> Result<StepOutput, String> {
    let Some(write_dir) = write_dir else {
        return Ok(output);
    };
    let directory = std::path::PathBuf::from(write_dir).join("checkpoints");
    let destination = directory.join(format!("{ordinal:04}_{}.json", step_slug(&output.step_id)));
    let label = output.step_label.clone();
    crate::run_scope::spawn_blocking(move || {
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("Failed to create checkpoint directory: {error}"))?;
        let temp = tempfile::NamedTempFile::new_in(&directory)
            .map_err(|error| format!("Failed to create checkpoint temp file: {error}"))?;
        {
            let mut writer = BufWriter::new(temp.as_file());
            serde_json::to_writer_pretty(&mut writer, &output)
                .map_err(|error| format!("Failed to write step checkpoint: {error}"))?;
            writer
                .flush()
                .map_err(|error| format!("Failed to flush step checkpoint: {error}"))?;
        }
        crate::safety::sync_file(temp.as_file())
            .map_err(|error| format!("Failed to sync step checkpoint: {error}"))?;
        crate::safety::persist_file(temp, &destination)
            .map_err(|error| format!("Failed to publish step checkpoint: {}", error.error))?;
        #[cfg(unix)]
        std::fs::File::open(&directory)
            .and_then(|directory| crate::safety::sync_file(&directory))
            .map_err(|error| format!("Failed to sync checkpoint directory: {error}"))?;
        Ok(output)
    })
    .await
    .map_err(|error| format!("Step checkpoint task failed: {error}"))?
    .map_err(|e: String| format!("Could not durably checkpoint completed step '{label}': {e}"))
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct Wave<'a> {
    checkpoint_version: u32,
    #[serde(serialize_with = "serialize_wave_outputs")]
    outputs: &'a [StepOutput],
    steps: &'a [String],
}

// Older wave files serialize JSON object keys in sorted order. Materialize
// one step at a time to keep that representation without duplicating the wave.
fn serialize_wave_outputs<S: serde::Serializer>(
    outputs: &[StepOutput],
    serializer: S,
) -> Result<S::Ok, S::Error> {
    use serde::ser::{Error, SerializeSeq};
    let mut seq = serializer.serialize_seq(Some(outputs.len()))?;
    for output in outputs {
        let sorted = serde_json::to_value(output).map_err(S::Error::custom)?;
        seq.serialize_element(&sorted)?;
    }
    seq.end()
}

/// Publish a whole logical wave in one durable operation. Provisional unit
/// files remain available if publication fails; recovery overlays only a
/// successfully published wave. `steps` is a completion receipt, not inferred
/// from the number of outputs (merges and fan-out change that number).
pub(super) async fn checkpoint_wave<T: AsRef<[StepOutput]> + Send + 'static>(
    write_dir: Option<&str>,
    start: usize,
    steps: Vec<String>,
    outputs: T,
) -> Result<T, String> {
    let Some(root) = write_dir else {
        return Ok(outputs);
    };
    let root = std::path::PathBuf::from(root);
    let directory = root.join("checkpoints");
    crate::run_scope::spawn_blocking(move || {
        std::fs::create_dir_all(&directory).map_err(|e| e.to_string())?;
        crate::runs::receipts::record(&root, &steps, outputs.as_ref())?;
        let destination = directory.join(format!(
            "wave_{start:04}_{}.json",
            step_slug(&steps.join("_"))
        ));
        let temp = tempfile::NamedTempFile::new_in(&directory).map_err(|e| e.to_string())?;
        {
            let mut writer = BufWriter::new(temp.as_file());
            serde_json::to_writer(
                &mut writer,
                &Wave {
                    checkpoint_version: 1,
                    outputs: outputs.as_ref(),
                    steps: &steps,
                },
            )
            .map_err(|e| e.to_string())?;
            writer.flush().map_err(|e| e.to_string())?;
        }
        crate::safety::sync_file(temp.as_file()).map_err(|e| e.to_string())?;
        crate::safety::persist_file(temp, destination).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        std::fs::File::open(&directory)
            .and_then(|directory| crate::safety::sync_file(&directory))
            .map_err(|e| e.to_string())?;
        Ok(outputs)
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) async fn checkpoint_failure(
    write_dir: Option<&str>,
    failure: &StepFailure,
) -> Result<(), String> {
    let Some(write_dir) = write_dir else {
        return Ok(());
    };
    let directory = std::path::PathBuf::from(write_dir).join("checkpoints");
    let destination = directory.join(format!("failure_{}.json", step_slug(&failure.step_id)));
    let failure = failure.clone();
    crate::run_scope::spawn_blocking(move || {
        std::fs::create_dir_all(&directory)
            .map_err(|error| format!("Failed to create checkpoint directory: {error}"))?;
        let temp = tempfile::NamedTempFile::new_in(&directory)
            .map_err(|error| format!("Failed to create checkpoint temp file: {error}"))?;
        {
            let mut writer = BufWriter::new(temp.as_file());
            serde_json::to_writer_pretty(&mut writer, &serde_json::json!({ "failure": failure }))
                .map_err(|error| format!("Failed to write failure checkpoint: {error}"))?;
            writer
                .flush()
                .map_err(|error| format!("Failed to flush failure checkpoint: {error}"))?;
        }
        crate::safety::sync_file(temp.as_file())
            .map_err(|error| format!("Failed to sync failure checkpoint: {error}"))?;
        crate::safety::persist_file(temp, &destination)
            .map_err(|error| format!("Failed to publish failure checkpoint: {}", error.error))?;
        #[cfg(unix)]
        std::fs::File::open(&directory)
            .and_then(|directory| crate::safety::sync_file(&directory))
            .map_err(|error| format!("Failed to sync checkpoint directory: {error}"))?;
        Ok(())
    })
    .await
    .map_err(|error| format!("Failure checkpoint task failed: {error}"))?
}

pub(super) async fn checkpoint_failures(
    _app: &crate::emit::EventBus,
    write_dir: Option<&str>,
    failures: &[StepFailure],
) -> Result<(), String> {
    for failure in failures {
        checkpoint_failure(write_dir, failure)
            .await
            .map_err(|error| {
                format!(
                    "Could not durably checkpoint failed step '{}': {error}",
                    failure.step_label
                )
            })?;
    }
    Ok(())
}

#[cfg(test)]
mod serialization_tests {
    use super::*;
    #[test]
    fn streamed_wave_preserves_the_published_bytes() {
        let steps = vec!["first".into(), "second".into()];
        let outputs = vec![
            StepOutput {
                raw_text: "A\nδ".into(),
                ..Default::default()
            },
            StepOutput::default(),
        ];
        let previous = serde_json::json!({"checkpointVersion":1,"steps":steps,"outputs":outputs});
        let wave = Wave {
            checkpoint_version: 1,
            steps: &steps,
            outputs: &outputs,
        };
        assert_eq!(
            serde_json::to_vec(&wave).unwrap(),
            serde_json::to_vec(&previous).unwrap()
        );
    }
}
