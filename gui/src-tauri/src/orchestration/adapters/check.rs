//! A step that runs one of the project's approved commands, or a saved analysis
//! plan, and waits for it to end.
use super::atomic_json;
use super::execute::ActionCx;
use crate::orchestration::{definition::Action, store::Result};
use crate::workbench::research::{self, execution_plan, jobs, RunExecutionRequest};
use crate::workbench::store::{run_store, WorkbenchError};
use serde_json::{json, Value};
use tokio::sync::watch;

const PLAN_CHANGED: &str =
    "This saved analysis plan changed or lost its approval, and it can't be approved again. Use a check that runs one of the project's commands instead.";
const CHECK_GONE: &str =
    "This check no longer exists in the project. Choose another one for this step.";

/// Queues one of the project's approved commands and waits for it to end.
pub(super) async fn check(cx: &ActionCx<'_>, stop: &mut watch::Receiver<bool>) -> Result<Value> {
    let ActionCx {
        run,
        ready,
        operation,
        journal,
        ..
    } = *cx;

    let workspace = run
        .scope
        .workspace_id
        .clone()
        .ok_or("Checks require a Workspace project")?;
    let (profile, plan, expected) = match &ready.step.action {
        Action::Check { profile_id } => (
            profile_id.clone(),
            None,
            run.scope
                .checks
                .get(profile_id)
                .cloned()
                .ok_or("Check was not prepared")?,
        ),
        Action::CapturedCheck { plan_id } => (
            String::new(),
            Some(plan_id.clone()),
            run.scope
                .captured_checks
                .get(plan_id)
                .cloned()
                .ok_or("Captured check was not prepared")?,
        ),
        _ => unreachable!(),
    };
    let session = run.scope.session_id.clone();
    let op = operation.to_string();
    cx.mark()?;
    let receipt = run_store(move |s| {
        if let Some(plan_id) = plan {
            let status = execution_plan::status(&s, &workspace, &plan_id)?;
            if !status.authorized || status.record.content_hash != expected {
                return Err(WorkbenchError::conflict(PLAN_CHANGED));
            }
            let captured: execution_plan::ExecutionPlan =
                serde_json::from_value(status.record.body)
                    .map_err(|e| WorkbenchError::invalid(e.to_string()))?;
            return jobs::queue(
                &s,
                RunExecutionRequest {
                    plan_id: Some(plan_id),
                    profile_id: captured.profile.id,
                    session_id: session,
                    test_only: true,
                    operation_id: op,
                },
                "detached",
                None,
            );
        }
        if !research::list_execution_profiles(&s, &workspace)?
            .iter()
            .any(|p| p.id == profile)
        {
            return Err(WorkbenchError::invalid(CHECK_GONE));
        }
        let preview = research::preview_host_execution(&s, &profile)?;
        if preview.fingerprint != expected || !preview.authorized {
            return Err(WorkbenchError::conflict(format!(
                "This check's inputs or approval changed. {}. Then retry.",
                crate::orchestration::APPROVE_CHECK
            )));
        }
        jobs::queue(
            &s,
            RunExecutionRequest {
                plan_id: None,
                profile_id: profile,
                session_id: session,
                test_only: false,
                operation_id: op,
            },
            "detached",
            None,
        )
    })
    .await
    .map_err(|e| e.message)?;
    jobs::launch_pending();
    let execution = receipt.id.clone();
    atomic_json(
        &journal.child(),
        &json!({"kind":"check","executionId":execution}),
    )?;
    loop {
        if *stop.borrow() {
            let ex = execution.clone();
            let _ = run_store(move |s| {
                research::cancel_execution(
                    &s,
                    research::CancelExecutionRequest { execution_id: ex },
                )
            })
            .await;
            return Err("Task check stopped".into());
        }
        let ex = execution.clone();
        let value = run_store(move |s| research::get_execution(&s, &ex))
            .await
            .map_err(|e| e.message)?;
        if !["queued", "running"].contains(&value.outcome.as_str()) {
            return Ok(json!({"passed":value.outcome=="completed","receipt":value}));
        }
        tokio::select! {_=tokio::time::sleep(std::time::Duration::from_millis(500))=>{},_=stop.changed()=>{}}
    }
}
