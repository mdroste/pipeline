//! One cancellation and publication envelope for all action bodies.
use super::{
    artifact_path, atomic_json, normalize_review, review_input, save_version, task_binding,
    terminal_failure, working_folder,
};
use crate::agent_runtime::codex::CHATGPT_UNREACHABLE;
use crate::orchestration::{
    definition::{Action, Binding},
    state::Ready,
    store::{err, Result, Store, TaskRun},
};
use crate::workbench::{runtime::run_store, tasks};
use serde_json::{json, Value};

/// Whether this step is the run's first use of its conversation. Once the run
/// has sent or delivered something there, a message from someone else is a
/// change to review, and so is one found when the researcher retries.
fn opens_conversation(store: &Store, run: &TaskRun, address: &str) -> Result<bool> {
    use crate::orchestration::definition::Kind;
    let used = run.progress.receipts.values().any(|receipt| {
        receipt.address != address
            && receipt
                .action_kind
                .is_none_or(|kind| matches!(kind, Kind::Workspace | Kind::Deliver))
    });
    // An automatic attempt follows one that did nothing.
    let retried = !run.progress.retries.contains_key(address)
        && store
            .retried_addresses(&run.id)?
            .iter()
            .any(|a| a == address);
    Ok(!used && !retried)
}

fn resolve(binding: &Binding, run: &TaskRun, ready: &Ready) -> Result<Value> {
    binding
        .resolve(&run.progress.outputs, &ready.inputs)
        .ok_or_else(|| format!("{}: required output is unavailable", ready.step.label))
}

/// Whether the run's assistant has not been asked for anything yet.
fn starting(run: &TaskRun) -> bool {
    let mut steps = Vec::new();
    crate::orchestration::definition::flatten(&run.chain.steps, &mut steps);
    !run.progress.receipts.values().any(|receipt| {
        steps.iter().any(|step| {
            step.id == receipt.step_id && matches!(step.action, Action::Workspace { .. })
        })
    })
}

/// A reply at the turn limit, held twice for its two output fields and escaped
/// as JSON, fits, so only a result that no turn can produce is refused here.
pub(super) const MAX_ACTION_OUTPUT: usize = 3 * 1024 * 1024;

/// A step's result is journaled whole and read back under the limit above.
/// One over it, whether this step produced it or completion lookup or
/// recovery found it later, fails on the record in its place. A Workspace
/// turn still moved its conversation, so its cursor is kept for Retry.
pub(super) fn bounded_output(value: Value) -> Value {
    if value.to_string().len() <= MAX_ACTION_OUTPUT {
        return value;
    }
    let mut failure = json!({
        "state": "failed",
        "outputTooLarge": true,
        "error": "This step's output exceeds 3 MiB; select a smaller result",
    });
    if let Some(cursor) = value.get("cursor").filter(|cursor| cursor.is_string()) {
        failure["cursor"] = cursor.clone();
    }
    failure
}

/// How long a turn may have no live owner before it counts as lost. A finished
/// turn gives up its owner just before its ending reaches the store.
const LOST_TURN_GRACE: std::time::Duration = std::time::Duration::from_secs(10);

/// Closes what the runtime left open for this conversation. API and Claude turns
/// settle in process; a Codex turn needs the desktop to reach App Server.
pub(in crate::orchestration) async fn settle_turn(app: Option<tauri::AppHandle>, session: String) {
    let local = crate::workbench::runtime::reconcile_local_session(session.clone()).await;
    if let (Ok(false), Some(app)) = (local, app) {
        let _ = crate::workbench::runtime::codex_reconcile_session(app, session).await;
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
        "The assistant asked for a decision during this step, and the turn was stopped: {question}. That request can no longer be answered. To run the step again, choose Retry unfinished actions. To give your answer first, reply in the conversation, then choose Use current conversation context and Retry unfinished actions."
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

/// Completed adapter results are journaled before the coordinator consumes them.
pub async fn execute(
    app: Option<tauri::AppHandle>,
    store: Store,
    run: TaskRun,
    ready: Ready,
    operation: String,
    stop: tokio::sync::watch::Receiver<bool>,
) -> Result<Value> {
    let meter = super::super::allowance::meter(&store, &run, &ready, &operation)?;
    crate::usage_allowance::CURRENT
        .scope(
            Some(meter),
            execute_inner(app, store, run, ready, operation, stop),
        )
        .await
}

async fn execute_inner(
    app: Option<tauri::AppHandle>,
    store: Store,
    run: TaskRun,
    ready: Ready,
    operation: String,
    mut stop: tokio::sync::watch::Receiver<bool>,
) -> Result<Value> {
    if *stop.borrow() {
        return Err("Task stopped before dispatch".into());
    }
    let journal = store
        .root
        .join("actions")
        .join(&operation)
        .join("result.json");
    if let Some(value) = super::contract::read(&journal, MAX_ACTION_OUTPUT)? {
        return Ok(value);
    }
    let mark = || {
        super::contract::mark(
            &store,
            &operation,
            crate::orchestration::definition::Kind::of(&ready.step.action),
        )
    };
    #[cfg(all(feature = "e2e", debug_assertions))]
    if matches!(ready.step.action, Action::Workspace { .. }) {
        if let Some(result) =
            crate::orchestration::discovery::qualification::scripted(&store, &run)?
        {
            atomic_json(&journal, &result)?;
            return Ok(result);
        }
        if let Some(result) = crate::orchestration::missions::qualification::scripted(&store, &run)?
        {
            atomic_json(&journal, &result)?;
            return Ok(result);
        }
    }
    let result = match &ready.step.action {
        Action::PaperSearch { query, days } => {
            mark()?;
            tokio::select! {
                result = super::search::paper_search(query, *days) => result?,
                _ = stop.changed() => return Err("Paper search stopped".into()),
            }
        }
        Action::Digest { days } => {
            mark()?;
            let days = *days;
            run_store(move |s| crate::workbench::digest::digest(&s, days))
                .await
                .map_err(|e| e.message)?
        }
        Action::LiteratureLookup { query } => {
            mark()?;
            tokio::select! { result=crate::workbench::discovery::acquire(
                run.scope
                    .workspace_id
                    .clone()
                    .ok_or("Literature lookup needs a project")?,
                query.clone(),
                operation.clone(),
            ) => result?, _ = stop.changed() => return Err("Literature lookup stopped".into()) }
        }
        Action::Snapshot {
            input,
            filename,
            require_change,
        } => {
            let replacement = run
                .progress
                .corrected_snapshots
                .get(&ready.address)
                .cloned();
            let value = resolve(input, &run, &ready)?;
            let local = store.clone();
            let filename = filename.clone();
            mark()?;
            let (scope, value) = working_folder(&run.scope, value, starting(&run)).await?;
            let result = tokio::task::spawn_blocking(move || {
                if let Some(corrected) = replacement {
                    artifact_path(&local, &corrected)?;
                    Ok(corrected)
                } else {
                    save_version(&local, &scope, value, &filename)
                }
            })
            .await
            .map_err(err)??;
            if *require_change
                && run.progress.outputs.as_object().is_some_and(|o| {
                    o.values()
                        .any(|v| v.get("hash").is_some() && v["hash"] == result["hash"])
                })
            {
                return Err(
                    "The revised artifact is unchanged. Inspect the revision before retrying."
                        .into(),
                );
            }
            atomic_json(&journal.with_file_name("snapshot.json"), &result)?;
            result
        }
        Action::Workspace {
            prompt,
            model,
            effort,
        } => {
            let text = crate::orchestration::definition::render_prompt(
                prompt,
                &run.progress.outputs,
                &ready.inputs,
            )?;
            let mut binding = task_binding(&run.scope)?;
            binding.follows = opens_conversation(&store, &run, &ready.address)?;
            if let Some(count) =
                crate::orchestration::discovery::storage::idea_team(&store, &run.id)?
            {
                super::contract::mark_team(&store, &operation)?;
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
                    store
                        .root
                        .join("actions")
                        .join(&operation)
                        .join("progress.json"),
                    binding,
                    text,
                    model.clone(),
                    effort.clone(),
                    count,
                    stop.clone(),
                )
                .await?;
                atomic_json(&journal.with_file_name("team-result.json"), &result)?;
                atomic_json(&journal, &result)?;
                return Ok(result);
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
                    atomic_json(&journal, &previous)?;
                    return Ok(previous);
                }
                (
                    previous["threadId"]
                        .as_str()
                        .unwrap_or_default()
                        .to_string(),
                    previous["turnId"].as_str().unwrap_or_default().to_string(),
                )
            } else {
                mark()?;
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
                    crate::workbench::submission::Control(Some(stop.clone())),
                )
                .await
                .map_err(|error| {
                    let unreachable = error.code == CHATGPT_UNREACHABLE;
                    if crate::workbench::runtime::definitely_not_sent(&error) {
                        // Without this record the outcome reads as unknown, which
                        // is safe.
                        let _ = super::contract::mark_unsent(&store, &operation, unreachable);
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
                &store
                    .root
                    .join("actions")
                    .join(&operation)
                    .join("child.json"),
                &json!({"kind":"workspace","sessionId":session,"submissionId":submission,"threadId":thread,"turnId":turn}),
            )?;
            await_turn(
                &app,
                &session,
                &submission,
                &thread,
                &turn,
                &mut stop,
                LOST_TURN_GRACE,
            )
            .await?
        }
        Action::Review {
            profile_id,
            input,
            interpretation,
            variables,
        } => {
            let mut chosen = resolve(input, &run, &ready)?;
            let mut scope = run.scope.clone();
            if chosen.get("hash").is_none() {
                (scope, chosen) = working_folder(&scope, chosen, starting(&run)).await?;
            }
            let (local, wanted) = (store.clone(), interpretation.clone());
            let (artifact, path, interpretation) = tokio::task::spawn_blocking(move || {
                // A file or folder named in the step itself is saved first, so
                // the Review reads a version that can't change under it.
                let artifact = match chosen["path"].as_str() {
                    Some(path) if chosen.get("hash").is_none() => {
                        let name = std::path::Path::new(path)
                            .file_name()
                            .map_or_else(|| "paper".into(), |name| name.to_string_lossy());
                        save_version(&local, &scope, chosen.clone(), &name)?
                    }
                    _ => chosen,
                };
                let (path, read_as) = review_input(&local, &artifact, &wanted)?;
                Ok::<_, String>((artifact, path, read_as))
            })
            .await
            .map_err(err)??;
            atomic_json(
                &store
                    .root
                    .join("actions")
                    .join(&operation)
                    .join("review-input.json"),
                &artifact,
            )?;
            let pinned = run
                .scope
                .profiles
                .get(profile_id)
                .cloned()
                .ok_or("Review profile was not prepared")?;
            mark()?;
            let future = crate::commands::orchestration::execute(
                operation.clone(),
                pinned,
                path,
                interpretation,
                variables.clone(),
                run.schedule_id.is_some() && run.scope.session_id.is_some(),
                crate::emit::background(&crate::emit::from_app(
                    app.clone()
                        .ok_or("Review execution requires the desktop runtime")?,
                )),
                stop.clone(),
            );
            tokio::pin!(future);
            let value = tokio::select! {v=&mut future=>v?,_=stop.changed()=>{crate::commands::orchestration::cancel(&operation);let _=future.await;return Err("Task review stopped".into());}};
            atomic_json(
                &store
                    .root
                    .join("actions")
                    .join(&operation)
                    .join("review-raw.json"),
                &value,
            )?;
            normalize_review(value, artifact)?
        }
        Action::Check { .. } | Action::CapturedCheck { .. } => {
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
            let op = operation.clone();
            mark()?;
            let receipt=run_store(move|s| {
                if let Some(plan_id) = plan {
                    let status = crate::workbench::research::execution_plan::status(&s,&workspace,&plan_id)?;
                    if !status.authorized || status.record.content_hash != expected { return Err(crate::workbench::store::WorkbenchError::conflict("This saved analysis plan changed or lost its approval, and it can't be approved again. Use a check that runs one of the project's commands instead.")); }
                    let captured: crate::workbench::research::execution_plan::ExecutionPlan = serde_json::from_value(status.record.body).map_err(|e|crate::workbench::store::WorkbenchError::invalid(e.to_string()))?;
                    return crate::workbench::research::jobs::queue(&s,crate::workbench::research::RunExecutionRequest{plan_id:Some(plan_id),profile_id:captured.profile.id,session_id:session,test_only:true,operation_id:op},"detached",None);
                }
                if !crate::workbench::research::list_execution_profiles(&s,&workspace)?.iter().any(|p|p.id==profile) {return Err(crate::workbench::store::WorkbenchError::invalid("This check no longer exists in the project. Choose another one for this step."));}
                let preview=crate::workbench::research::preview_host_execution(&s,&profile)?;
                if preview.fingerprint!=expected||!preview.authorized{return Err(crate::workbench::store::WorkbenchError::conflict(format!("This check's inputs or approval changed. {}. Then retry.", crate::orchestration::APPROVE_CHECK)));}
                crate::workbench::research::jobs::queue(&s,crate::workbench::research::RunExecutionRequest{plan_id:None,profile_id:profile,session_id:session,test_only:false,operation_id:op},"detached",None)
            }).await.map_err(|e|e.message)?;
            crate::workbench::research::jobs::launch_pending();
            let execution = receipt.id.clone();
            atomic_json(
                &store
                    .root
                    .join("actions")
                    .join(&operation)
                    .join("child.json"),
                &json!({"kind":"check","executionId":execution}),
            )?;
            loop {
                if *stop.borrow() {
                    let ex = execution.clone();
                    let _ = run_store(move |s| {
                        crate::workbench::research::cancel_execution(
                            &s,
                            crate::workbench::research::CancelExecutionRequest { execution_id: ex },
                        )
                    })
                    .await;
                    return Err("Task check stopped".into());
                }
                let ex = execution.clone();
                let value = run_store(move |s| crate::workbench::research::get_execution(&s, &ex))
                    .await
                    .map_err(|e| e.message)?;
                if !["queued", "running"].contains(&value.outcome.as_str()) {
                    break json!({"passed":value.outcome=="completed","receipt":value});
                }
                tokio::select! {_=tokio::time::sleep(std::time::Duration::from_millis(500))=>{},_=stop.changed()=>{}}
            }
        }
        Action::Deliver { input } => {
            let value = resolve(input, &run, &ready)?;
            let source = store.clone();
            let mut binding = task_binding(&run.scope)?;
            binding.follows = opens_conversation(&store, &run, &ready.address)?;
            let input = input.clone();
            let (value, files) = tokio::task::spawn_blocking(move || {
                super::delivery::action_files(&source, &run, &input, &value)
                    .map(|files| (value, files))
            })
            .await
            .map_err(err)??;
            if *stop.borrow() {
                return Err("Task stopped before delivery".into());
            }
            mark()?;
            crate::workbench::commands::deliver_task(binding, operation.clone(), value, files)
                .await?
        }
        _ => return Err("Control steps must execute in the coordinator".into()),
    };
    let result = bounded_output(result);
    atomic_json(&journal, &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{bounded_output, unanswered_request, MAX_ACTION_OUTPUT};
    use serde_json::json;

    #[test]
    fn a_result_over_the_output_limit_fails_in_plain_words() {
        let fits = json!({"state":"completed","answer":"x".repeat(MAX_ACTION_OUTPUT - 64)});
        assert_eq!(bounded_output(fits.clone()), fits);
        let refused = bounded_output(json!({
            "state": "completed",
            "cursor": "turn:completed",
            "answer": "x".repeat(MAX_ACTION_OUTPUT),
        }));
        assert!(super::terminal_failure(&refused));
        assert_eq!(refused["cursor"], "turn:completed");
        assert_eq!(
            super::super::failure_message(&refused),
            "This step's output exceeds 3 MiB; select a smaller result"
        );
    }

    /// The next step would otherwise read a partial answer as the whole one.
    #[test]
    fn an_answer_cut_off_by_a_limit_fails_the_step_and_says_so() {
        let cut_off =
            json!({"state":"completed","cutOff":true,"cursor":"t:completed","answer":"60 of 90"});
        assert!(super::terminal_failure(&cut_off));
        assert!(!super::super::oversized_reply(&cut_off));
        let message = super::super::failure_message(&cut_off);
        assert!(message.contains("stopped before it finished"), "{message}");
        assert!(!super::terminal_failure(
            &json!({"state":"completed","answer":"Done"})
        ));
    }

    #[test]
    fn a_stopped_request_offers_only_controls_that_exist() {
        let message = unanswered_request("Run pdftotext?");
        let controls = include_str!("../../../../src/components/tasks/Recovery.tsx");
        for label in [
            "Retry unfinished actions",
            "Use current conversation context",
        ] {
            assert!(message.contains(label), "{message}");
            assert!(controls.contains(label), "{label}");
        }
        assert!(message.contains("Run pdftotext?"));
        assert!(!message.contains("refresh task context"));
    }
}
