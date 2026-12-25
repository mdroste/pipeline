//! Combines the reports several models wrote for one step of a wave.
use super::checkpoints::checkpoint_failures;
use super::contracts::RunInputs;
use super::outputs::{effective_output_schema, enforce_merge_output_schemas, note_kept_apart};
use super::step_call::is_cancellation_error;
use crate::models::{StepFailure, StepOutput};
use crate::pipeline::budget::BUDGET_STOP_PREFIX;
use crate::pipeline::merge;
use crate::pipeline_config::{MergeConfig, StepConfig};

pub(super) struct MergedWave {
    pub(super) outputs: Vec<StepOutput>,
    /// Merges the Review's limit stopped, already checkpointed. Their steps
    /// keep their separate reports but did not succeed.
    pub(super) failures: Vec<StepFailure>,
}

/// Merges each group of `outputs`. A merge that fails, or whose result would
/// not fit the run output limit, keeps the separate reports and says so.
/// `enabled` and `upstream` are the workflow's steps and the outputs before
/// this wave, which a merged report's schema can refer to.
pub(super) async fn merge_wave(
    run: &RunInputs,
    config: &MergeConfig,
    enabled: &[&StepConfig],
    steps: &[&StepConfig],
    upstream: &[StepOutput],
    mut outputs: Vec<StepOutput>,
) -> Result<MergedWave, String> {
    let app = &run.app;
    let write_dir = run.write_dir.as_deref();
    let mut failures = Vec::new();
    let mut output_schemas = std::collections::BTreeMap::new();
    for step in steps {
        if let Some(schema) = effective_output_schema(step)? {
            output_schemas.insert(step.id.clone(), schema);
        }
    }
    let result = merge::merge_step_outputs(
        app,
        outputs.clone(),
        config,
        &run.workers,
        write_dir,
        &run.settings,
        &output_schemas,
        run.author_note.as_deref(),
    )
    .await;
    let merge::MergedOutputs {
        outputs: mut merged,
        responses,
    } = match result {
        Ok(merged) => merged,
        Err(error) if is_cancellation_error(&error) => return Err(error),
        Err(error) => {
            crate::pipeline::logging::emit(
                app,
                format!("WARNING: merge failed: {error}. Using unmerged outputs."),
            );
            note_kept_apart(&mut outputs);
            return Ok(MergedWave { outputs, failures });
        }
    };
    for output in &merged {
        if let Some(reason) = output
            .coverage_note
            .as_deref()
            .filter(|note| note.starts_with(BUDGET_STOP_PREFIX))
        {
            let failure = StepFailure {
                step_id: output.step_id.clone(),
                step_label: output.step_label.clone(),
                phase: "merge".into(),
                error: reason.into(),
                ..Default::default()
            };
            checkpoint_failures(app, write_dir, std::slice::from_ref(&failure)).await?;
            failures.push(failure);
        }
    }
    let rejected = enforce_merge_output_schemas(app, enabled, &outputs, upstream, &mut merged);
    // `merged` holds clones of already-reserved pass-through outputs plus
    // newly synthesized per-group merge reports; only the latter are new
    // bytes. A merge result that would exceed the run budget degrades to the
    // (already reserved) unmerged outputs instead of failing the run.
    let already_reserved: std::collections::HashSet<&str> = outputs
        .iter()
        .map(|output| output.raw_text.as_str())
        .collect();
    let over_limit = merged
        .iter()
        .filter(|output| !already_reserved.contains(output.raw_text.as_str()))
        .find_map(|output| run.output_budget.reserve(output).err());
    merge::close_merge_responses(
        app,
        responses,
        &rejected,
        over_limit.is_some().then_some(
            "Not used: the merged reports would exceed the run output limit, so the unmerged analyses were kept.",
        ),
    )
    .await;
    if let Some(error) = over_limit {
        crate::pipeline::logging::emit(
            app,
            format!("WARNING: merged outputs exceed the run output budget ({error}); keeping the unmerged analyses."),
        );
        note_kept_apart(&mut outputs);
    } else {
        outputs = merged;
    }
    Ok(MergedWave { outputs, failures })
}
