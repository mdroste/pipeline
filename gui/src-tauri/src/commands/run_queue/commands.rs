//! The commands the interface calls to queue reviews and to read the queue.

use super::{
    basename, concurrency_limit, enqueue, enqueue_all, is_finished, lock_queue, new_entry,
    next_run_key, prepare_batch_launch, prepare_foreground_launch, publish, snapshot, Entry,
    Launch, QueuedRun, QueuedRunStatus, ReviewLaunch, ReviewSetup, RunModelOverrides,
    RunQueueSnapshot,
};
use tauri::AppHandle;

/// Only the queued review owning this parse may change its private marker.
#[tauri::command]
pub async fn set_paddle_paused(run_key: String, paused: bool) -> Result<(), String> {
    let scope = lock_queue()
        .entries
        .iter()
        .find(|entry| entry.info.key == run_key && entry.info.status == QueuedRunStatus::Running)
        .and_then(|entry| entry.run.as_ref())
        .map(|run| run.scope().clone())
        .ok_or("That review is no longer running.")?;
    tokio::task::spawn_blocking(move || scope.set_paddle_paused(paused))
        .await
        .map_err(|error| error.to_string())??;
    publish();
    Ok(())
}

pub(super) fn label_for(path: &str, profile_name: &str) -> String {
    if path.trim().is_empty() {
        profile_name.to_string()
    } else {
        basename(path.trim_end_matches(['/', '\\']))
    }
}

/// Queue one review with the same preflight as an immediate launch. Returns
/// as soon as the run is queued; progress arrives as tagged `pipeline:*`
/// events and `runs:queue` updates.
// Tauri exposes these launch fields as separate command arguments to keep the
// frontend IPC contract explicit.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn enqueue_run(
    app: AppHandle,
    paper_path: String,
    input_interpretation: Option<String>,
    diff: bool,
    variables: Option<std::collections::HashMap<String, String>>,
    extra_inputs: Option<std::collections::HashMap<String, String>>,
    attachments: Option<Vec<String>>,
    expected_profile_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    review_handoff_id: Option<String>,
    match_writing: Option<bool>,
) -> Result<QueuedRun, String> {
    let variables = variables.unwrap_or_default();
    let mut extra_inputs = extra_inputs.unwrap_or_default();
    crate::commands::attachments::add(&mut extra_inputs, attachments.unwrap_or_default())?;
    let mut snapshot = prepare_foreground_launch(
        &paper_path,
        input_interpretation.as_deref(),
        diff,
        &variables,
        &extra_inputs,
        expected_profile_snapshot_id.as_deref(),
        run_parallel_overrides.as_ref(),
        author_note.as_deref(),
        match_writing.unwrap_or(false),
    )
    .await?;
    snapshot.review_handoff_id =
        bind_review_handoff(review_handoff_id, vec![paper_path.clone()]).await?;
    let profile_name = snapshot.profile_name.clone();
    let plan = snapshot.planned_stages();
    enqueue(
        crate::emit::from_app(app),
        "review",
        label_for(&paper_path, &profile_name),
        paper_path.clone(),
        profile_name,
        plan,
        Launch::Review(Box::new(ReviewLaunch {
            paper_path,
            input_interpretation,
            diff,
            setup: std::sync::Arc::new(ReviewSetup {
                variables,
                extra_inputs,
                snapshot,
            }),
        })),
    )
}

async fn bind_review_handoff(
    id: Option<String>,
    paths: Vec<String>,
) -> Result<Option<String>, String> {
    let Some(id) = id else {
        return Ok(None);
    };
    crate::workbench::store::run_store(move |store| {
        crate::workbench::release::validate_handoff_inputs(&store, &id, &paths)?;
        Ok(Some(id))
    })
    .await
    .map_err(|error| error.message)
}

/// Queue one review per document, all bound to one captured snapshot (the
/// queued form of `start_batch`).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_batch(
    app: AppHandle,
    paths: Vec<String>,
    variables: Option<std::collections::HashMap<String, String>>,
    extra_inputs: Option<std::collections::HashMap<String, String>>,
    attachments: Option<Vec<String>>,
    expected_profile_config_snapshot_id: Option<String>,
    run_parallel_overrides: Option<RunModelOverrides>,
    author_note: Option<String>,
    review_handoff_id: Option<String>,
    expected_profile_snapshot_id: Option<String>,
    match_writing: Option<bool>,
) -> Result<Vec<QueuedRun>, String> {
    let mut extra_inputs = extra_inputs.unwrap_or_default();
    crate::commands::attachments::add(&mut extra_inputs, attachments.unwrap_or_default())?;
    let mut launch = prepare_batch_launch(
        paths,
        variables,
        extra_inputs,
        expected_profile_config_snapshot_id,
        run_parallel_overrides,
        author_note,
        match_writing.unwrap_or(false),
        expected_profile_snapshot_id,
    )
    .await?;
    launch.snapshot.review_handoff_id =
        bind_review_handoff(review_handoff_id, launch.paths.clone()).await?;
    let bus = crate::emit::from_app(app);
    let setup = std::sync::Arc::new(ReviewSetup {
        variables: launch.variables,
        extra_inputs: launch.extra_inputs,
        snapshot: launch.snapshot,
    });
    let entries = batch_entries(&launch.paths, setup);
    let queued = entries.iter().map(|entry| entry.info.clone()).collect();
    enqueue_all(bus, entries)?;
    Ok(queued)
}

pub(super) fn batch_entries(paths: &[String], setup: std::sync::Arc<ReviewSetup>) -> Vec<Entry> {
    let plan = setup.snapshot.planned_stages();
    let batch = next_run_key();
    paths
        .iter()
        .map(|path| {
            let mut entry = new_entry(
                "review",
                label_for(path, &setup.snapshot.profile_name),
                path.clone(),
                setup.snapshot.profile_name.clone(),
                plan.clone(),
                Launch::Review(Box::new(ReviewLaunch {
                    paper_path: path.clone(),
                    input_interpretation: Some("document".into()),
                    diff: false,
                    setup: setup.clone(),
                })),
            );
            entry.info.batch_id = Some(batch.clone());
            entry
        })
        .collect()
}

/// Queue a re-run of a past run.
#[tauri::command]
pub async fn enqueue_rerun(
    app: AppHandle,
    run_id: String,
    from_step: Option<String>,
    only_failed: bool,
    variables: Option<std::collections::HashMap<String, String>>,
    expected_fingerprint: Option<String>,
) -> Result<QueuedRun, String> {
    let parent_hold = crate::runs::hold_from_retention(&run_id);
    // The plan must match the one `rerun_requirements` showed, so the parent
    // is read as it is; the re-run recovers it when it starts. Reading the
    // manifest, Settings and saved workflow is file work, kept off the runtime.
    let parent_id = run_id.clone();
    let (parent, plan) = tokio::task::spawn_blocking(move || {
        let parent = crate::runs::load_manifest(&parent_id)?;
        let plan = super::super::rerun::RerunPlan::prepare(&parent, only_failed)?;
        plan.verify(expected_fingerprint.as_deref())?;
        Ok::<_, String>((parent, plan))
    })
    .await
    .map_err(|e| format!("The re-run could not be prepared: {e}"))??;
    let stages = plan.stages();
    let launch = Launch::rerun(
        run_id.clone(),
        parent_hold,
        from_step,
        only_failed,
        variables.unwrap_or_default(),
        plan,
    );
    let profile_name = parent.profile_name.clone();
    let title = if parent.title.trim().is_empty() {
        label_for(&parent.input_path, &profile_name)
    } else {
        parent.title.trim().to_string()
    };
    enqueue(
        crate::emit::from_app(app),
        "rerun",
        format!("Re-run · {title}"),
        parent.input_path.clone(),
        profile_name,
        stages,
        launch,
    )
}

/// Stop only the batch shown when the researcher confirmed the action.
#[tauri::command]
pub async fn cancel_review_batch(batch_id: String) -> Result<(), String> {
    tokio::task::spawn_blocking(move || super::cancel_group(Some(&batch_id)))
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn list_run_queue() -> Result<RunQueueSnapshot, String> {
    let limit = concurrency_limit();
    Ok(snapshot(&lock_queue(), limit))
}

/// The full result (report, markdown, extracted text, run id) of a recently
/// finished review, while the queue still retains it.
#[tauri::command]
pub async fn get_queued_run_result(key: String) -> Result<tauri::ipc::Response, String> {
    let retained = lock_queue()
        .entries
        .iter()
        .find(|entry| entry.info.key == key)
        .and_then(|entry| entry.result.clone());
    // A JSON response avoids materializing another Value tree just to send it.
    let json = match retained {
        Some(value) => tokio::task::spawn_blocking(move || value.json())
            .await
            .map_err(|e| e.to_string())??,
        None => "null".to_string(),
    };
    Ok(tauri::ipc::Response::new(json))
}

/// Remove finished reviews from the list: one by key, or all of them.
#[tauri::command]
pub async fn dismiss_queued_runs(key: Option<String>) -> Result<(), String> {
    {
        let mut queue = lock_queue();
        queue.entries.retain(|entry| {
            !is_finished(&entry.info.status)
                || key.as_deref().is_some_and(|key| key != entry.info.key)
        });
    }
    publish();
    Ok(())
}
