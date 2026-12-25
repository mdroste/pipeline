//! One cancellation and publication envelope for all action bodies.
use super::atomic_json;
use crate::orchestration::{
    definition::{Action, Binding},
    state::Ready,
    store::{ActionJournal, Result, Store, TaskRun},
};
use crate::workbench::store::run_store;
use serde_json::{json, Value};

/// Whether this step is the run's first use of its conversation. Once the run
/// has sent or delivered something there, a message from someone else is a
/// change to review, and so is one found when the researcher retries.
pub(super) fn opens_conversation(store: &Store, run: &TaskRun, address: &str) -> Result<bool> {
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

pub(super) fn resolve(binding: &Binding, run: &TaskRun, ready: &Ready) -> Result<Value> {
    binding
        .resolve(&run.progress.outputs, &ready.inputs)
        .ok_or_else(|| format!("{}: required output is unavailable", ready.step.label))
}

/// Whether the run's assistant has not been asked for anything yet.
pub(super) fn starting(run: &TaskRun) -> bool {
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

/// What every step's function is given.
#[derive(Clone, Copy)]
pub(super) struct ActionCx<'a> {
    pub(super) app: &'a Option<tauri::AppHandle>,
    pub(super) store: &'a Store,
    pub(super) run: &'a TaskRun,
    pub(super) ready: &'a Ready,
    pub(super) operation: &'a str,
    pub(super) journal: &'a ActionJournal,
}

impl ActionCx<'_> {
    /// Records that the step is about to be sent. Each step calls this at its own
    /// last moment before anything outside the run can change.
    pub(super) fn mark(&self) -> Result<()> {
        super::contract::mark(
            self.store,
            self.operation,
            crate::orchestration::definition::Kind::of(&self.ready.step.action),
        )
    }
}

/// What a conversation step leaves behind.
pub(super) enum Done {
    /// A result to bound and save.
    Value(Value),
    /// A result that is already saved as it is.
    Journaled(Value),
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
    let journal = store.journal(&operation);
    if let Some(value) = super::contract::read(&journal.result(), MAX_ACTION_OUTPUT)? {
        return Ok(value);
    }
    let cx = ActionCx {
        app: &app,
        store: &store,
        run: &run,
        ready: &ready,
        operation: &operation,
        journal: &journal,
    };
    let result = match &ready.step.action {
        Action::PaperSearch { query, days } => {
            cx.mark()?;
            tokio::select! {
                result = super::search::paper_search(query, *days) => result?,
                _ = stop.changed() => return Err("Paper search stopped".into()),
            }
        }
        Action::Digest { days } => {
            cx.mark()?;
            let days = *days;
            run_store(move |s| crate::workbench::digest::digest(&s, days))
                .await
                .map_err(|e| e.message)?
        }
        Action::LiteratureLookup { query } => {
            cx.mark()?;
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
        } => super::snapshots::save(&cx, input, filename, *require_change).await?,
        Action::Workspace {
            prompt,
            model,
            effort,
        } => match super::workspace_turn::workspace_turn(&cx, &mut stop, prompt, model, effort)
            .await?
        {
            Done::Journaled(value) => return Ok(value),
            Done::Value(value) => value,
        },
        Action::Review {
            profile_id,
            input,
            interpretation,
            variables,
        } => {
            super::review::review(&cx, &mut stop, profile_id, input, interpretation, variables)
                .await?
        }
        Action::Check { .. } | Action::CapturedCheck { .. } => {
            super::check::check(&cx, &mut stop).await?
        }
        Action::Deliver { input } => super::delivery::deliver(&cx, &mut stop, input).await?,
        _ => return Err("Control steps must execute in the coordinator".into()),
    };
    let result = bounded_output(result);
    atomic_json(&journal.result(), &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::{bounded_output, MAX_ACTION_OUTPUT};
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
        assert!(super::super::terminal_failure(&refused));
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
        assert!(super::super::terminal_failure(&cut_off));
        assert!(!super::super::oversized_reply(&cut_off));
        let message = super::super::failure_message(&cut_off);
        assert!(message.contains("stopped before it finished"), "{message}");
        assert!(!super::super::terminal_failure(
            &json!({"state":"completed","answer":"Done"})
        ));
    }
}
