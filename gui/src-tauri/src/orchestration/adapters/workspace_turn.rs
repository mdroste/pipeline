//! A step that asks the run's assistant: it sends one turn, waits for it to end,
//! and settles a turn whose connection was lost.
use super::execute::{opens_conversation, ActionCx, Done};
use super::{atomic_json, bounded_output, task_binding, terminal_failure};
use crate::agent_runtime::codex::CHATGPT_UNREACHABLE;
use crate::orchestration::store::Result;
use crate::workbench::store::run_store;
use crate::workbench::tasks::{self, TaskBinding};
use serde_json::{json, Value};
use tokio::sync::watch;

/// A turn in the run's conversation, or an idea team's work in its place.
pub(super) async fn workspace_turn(
    cx: &ActionCx<'_>,
    stop: &mut watch::Receiver<bool>,
    prompt: &str,
    model: &Option<String>,
    effort: &Option<String>,
) -> Result<Done> {
    let ActionCx {
        app,
        store,
        run,
        ready,
        operation,
        journal,
    } = *cx;

    let text = crate::orchestration::definition::render_prompt(
        prompt,
        &run.progress.outputs,
        &ready.inputs,
    )?;
    let mut binding = task_binding(&run.scope)?;
    binding.follows = opens_conversation(store, run, &ready.address)?;
    if let Some(count) = crate::orchestration::discovery::storage::idea_team(store, &run.id)? {
        return idea_team_turn(cx, stop, binding, text, model, effort, count).await;
    }
    let session = binding.session_id.clone();
    let submission = format!("task-{operation}");
    let previous_session = session.clone();
    let previous_op = submission.clone();
    let previous = run_store(move |s| tasks::outcome(&s, &previous_session, &previous_op))
        .await
        .map_err(|e| e.message)?;
    let (thread, turn) = if let Some(previous) = previous {
        if previous["state"] == "completed" || terminal_failure(&previous) {
            let previous = bounded_output(previous);
            atomic_json(&journal.result(), &previous)?;
            return Ok(Done::Journaled(previous));
        }
        (
            previous["threadId"]
                .as_str()
                .unwrap_or_default()
                .to_string(),
            previous["turnId"].as_str().unwrap_or_default().to_string(),
        )
    } else {
        cx.mark()?;
        let sent = crate::workbench::runtime::submit_turn(
            app.clone(),
            crate::workbench::runtime::SendTurnRequest {
                session_id: session.clone(),
                text,
                client_submission_id: submission.clone(),
                model: model.clone(),
                effort: effort.clone(),
                expected_primary: None,
                second: None,
                queued: None,
            },
            Some(binding),
            crate::workbench::runtime::control::Control(Some(stop.clone())),
        )
        .await
        .map_err(|error| {
            let unreachable = error.code == CHATGPT_UNREACHABLE;
            if crate::workbench::runtime::definitely_not_sent(&error) {
                // Without this record the outcome reads as unknown, which
                // is safe.
                let _ = super::contract::mark_unsent(store, operation, unreachable);
            }
            if unreachable {
                "Pipeline couldn't reach ChatGPT. Check your connection.".into()
            } else {
                error.message
            }
        })?;
        (sent.thread_id, sent.turn_id)
    };
    atomic_json(
        &journal.child(),
        &json!({"kind":"workspace","sessionId":session,"submissionId":submission,"threadId":thread,"turnId":turn}),
    )?;
    let value = await_turn(
        app,
        &session,
        &submission,
        &thread,
        &turn,
        stop,
        LOST_TURN_GRACE,
    )
    .await?;
    Ok(Done::Value(value))
}

/// The idea team of a research discovery. Its holds are reserved before it starts,
/// and its own result is kept beside the step's.
async fn idea_team_turn(
    cx: &ActionCx<'_>,
    stop: &mut watch::Receiver<bool>,
    binding: TaskBinding,
    text: String,
    model: &Option<String>,
    effort: &Option<String>,
    count: u8,
) -> Result<Done> {
    let ActionCx {
        app,
        store,
        operation,
        journal,
        ..
    } = *cx;
    super::contract::mark_team(store, operation)?;
    for _ in 0..=count {
        crate::usage_allowance::Hold::reserve(
            crate::usage_allowance::current().as_ref(),
            crate::usage_allowance::Class::Subscription,
            "",
            0,
            0,
        )?;
    }
    let result = super::idea_team::run(
        app.clone(),
        journal.progress(),
        binding,
        text,
        model.clone(),
        effort.clone(),
        count,
        stop.clone(),
    )
    .await
    .map_err(|error| crate::agent_runtime::claude::readable(&error))?;
    atomic_json(&journal.team_result(), &result)?;
    atomic_json(&journal.result(), &result)?;
    Ok(Done::Journaled(result))
}

/// How long a turn may have no live owner before it counts as lost. A finished
/// turn gives up its owner just before its ending reaches the store.
const LOST_TURN_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// Closes what the runtime left open for this conversation. API and Claude turns
/// settle in process; a Codex turn needs the desktop to reach App Server.
pub(in crate::orchestration) async fn settle_turn(app: Option<tauri::AppHandle>, session: String) {
    let local = crate::workbench::runtime::reconcile_local_session(session.clone()).await;
    if let (Ok(false), Some(app)) = (local, app) {
        let _ = crate::workbench::runtime::reconcile_session(app, session).await;
    }
}

async fn read_outcome(session: &str, submission: &str) -> Result<Option<Value>> {
    let (session, submission) = (session.to_string(), submission.to_string());
    run_store(move |s| tasks::terminal_outcome(&s, &session, &submission))
        .await
        .map_err(|e| e.message)
}

/// Nobody can answer a request during a step, and interrupting the turn ends the
/// request with it. What is left is to run the step again. Research automation
/// roles decline such requests themselves, so this names the plain controls.
fn unanswered_request(question: &str) -> String {
    format!(
        "The assistant asked for a decision during this step, and the turn was stopped: {question}. That request can no longer be answered. To run the step again, choose Retry unfinished steps. To give your answer first, reply in the conversation, then choose Use the conversation as it is now and Retry unfinished steps."
    )
}

/// Waits for a submitted turn to end. A connection lost mid-turn releases the
/// turn's owner and nothing else, so the store would read as running until the
/// time limit, with this action holding the conversation slot. Once no owner
/// has come back, the turn is settled and takes the ending its runtime recorded.
pub(in crate::orchestration) async fn await_turn(
    app: &Option<tauri::AppHandle>,
    session: &str,
    submission: &str,
    thread: &str,
    turn: &str,
    stop: &mut tokio::sync::watch::Receiver<bool>,
    grace: std::time::Duration,
) -> Result<Value> {
    use crate::workbench::runtime as workspace;
    let mut unowned_since = None;
    loop {
        if *stop.borrow() {
            let _ = workspace::interrupt_runtime_turn(thread.to_string(), turn.to_string()).await;
            return Err("Task stopped; the conversation turn was interrupted".into());
        }
        if let Some(value) = read_outcome(session, submission).await? {
            return Ok(value);
        }
        if let Some(question) = workspace::codex::requests::task_pending_request(thread, turn) {
            let _ = workspace::interrupt_runtime_turn(thread.to_string(), turn.to_string()).await;
            return Err(unanswered_request(&question));
        }
        if workspace::turn_has_live_owner(thread, turn) || workspace::turn_in_setup(session) {
            unowned_since = None;
        } else if unowned_since
            .get_or_insert_with(std::time::Instant::now)
            .elapsed()
            >= grace
        {
            tokio::select! {
                _ = settle_turn(app.clone(), session.to_string()) => {}
                _ = stop.changed() => {}
            }
            return read_outcome(session, submission).await?.ok_or_else(|| {
                "The connection ended during this step, and how the turn finished is unknown. Check saved results, or retry the step.".to_string()
            });
        }
        tokio::select! {_=tokio::time::sleep(std::time::Duration::from_millis(500))=>{},_=stop.changed()=>{}}
    }
}

#[cfg(test)]
mod tests {
    use super::unanswered_request;

    #[test]
    fn a_stopped_request_offers_only_controls_that_exist() {
        let message = unanswered_request("Run pdftotext?");
        // Read when the test runs, so renaming that component breaks only this test.
        let controls = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../src/components/tasks/Recovery.tsx"
        ))
        .unwrap();
        for label in [
            "Retry unfinished steps",
            "Use the conversation as it is now",
        ] {
            assert!(message.contains(label), "{message}");
            assert!(controls.contains(label), "{label}");
        }
        assert!(message.contains("Run pdftotext?"));
        assert!(!message.contains("refresh task context"));
    }
}
