//! One path for a model's tool call, whichever runtime made it.
//!
//! A call goes to the conversation tools or to the research tools. Its owner
//! checks it against the turn, answers a repeated call from its receipt, and
//! records a running receipt before anything happens. A research command only
//! joins a queue, so this waits for the run and answers with how it ended.
//!
//! Nothing here ends a turn: a refused or failed call is an error the runtime
//! puts in words for its model. Each runtime keeps what differs between them:
//! what it checks before a call gets here, how it numbers the call, and the
//! shape its model reads a result in.

use crate::connections::ApiConnection;
use crate::workbench::conversation_tools;
use crate::workbench::research::{self, jobs};
use crate::workbench::runtime::wait_for_thread_setup;
use crate::workbench::store::{run_store, WorkbenchError, WorkbenchResult};
use crate::workbench::turn_loop::TurnEvents;
use serde_json::{json, Value};
use std::time::Duration;

#[cfg(test)]
pub(in crate::workbench) mod tests;

/// The tool that starts a research command.
const RUN: &str = "workbench_research_run";
const RUN_POLL: Duration = Duration::from_millis(75);

/// Answers the call `params` describes: its thread, turn and call IDs, the
/// tool, and the arguments. `connection` is the API connection that runs the
/// turn, whose provider and key a search uses. `events` shows the researcher a
/// change that waits for them.
pub(crate) async fn answer(
    params: Value,
    connection: Option<&ApiConnection>,
    events: &dyn TurnEvents,
) -> WorkbenchResult<Value> {
    let tool = params["tool"].as_str().unwrap_or_default().to_owned();
    if conversation_tools::owns(&tool) {
        // Boxed because this future is too large for a thread's stack unoptimized.
        return Box::pin(conversation_tools::handle(params, connection, events)).await;
    }
    // The research tools run only for a recorded turn, so wait for setup first,
    // outside any store worker: setup needs one to record it.
    wait_for_thread_setup(params["threadId"].as_str().unwrap_or_default()).await?;
    let response =
        run_store(move |store| research::handle_dynamic_tool_call(&store, &params)).await?;
    match queued_run(&tool, &response) {
        Some(execution) => finished_run(execution).await,
        None => Ok(response),
    }
}

/// The execution a successful call queued.
fn queued_run(tool: &str, response: &Value) -> Option<String> {
    if tool != RUN || response["success"] != true {
        return None;
    }
    let receipt: Value =
        serde_json::from_str(response["contentItems"][0]["text"].as_str()?).ok()?;
    receipt["id"].as_str().map(str::to_owned)
}

/// Waits for a queued run and returns what it recorded. A run that ended but
/// can't be read doesn't end the turn, and the model must not take it for one
/// that never ran.
async fn finished_run(execution: String) -> WorkbenchResult<Value> {
    while jobs::execution_active(&execution) {
        tokio::time::sleep(RUN_POLL).await;
    }
    let ended = execution.clone();
    run_store(move |store| jobs::complete_tool_result(&store, &ended))
        .await
        .map_err(|error| WorkbenchError {
            message: format!(
                "The run {execution} ended, but Pipeline could not read its result ({}). Do not run the command again. Try workbench_run_lookup with that executionId, or tell the researcher.",
                error.message
            ),
            retryable: false,
            ..error
        })
}

/// A failed result that says one thing to the model.
pub(crate) fn failed(text: &str) -> Value {
    json!({"success":false,"contentItems":[{"type":"inputText","text":text}]})
}
