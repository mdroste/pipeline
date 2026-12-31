//! Provider-neutral file and web tools. Admission and completion use database
//! workers; network waits never hold a worker or the archive gate.
//! Receipts precede side effects. A repeated or interrupted call is never rerun.
//! Under Ask before changes, `file_changes` has the researcher decide on each
//! write to the project's own files first; `calls` tells it when the provider
//! has given up on a call.
use super::{
    research::{offered, Access, EffectiveHarness},
    runtime_kind::RuntimeKind,
    second::access_now,
    store::{Store, WorkbenchError, WorkbenchResult},
    turn_loop::TurnEvents,
};
use crate::connections::{ApiConnection, ConnectionId};
use crate::workbench::store::run_store;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};
use tokio::sync::watch;

pub(crate) mod calls;
mod change_text;
pub(crate) mod file_changes;

type Cancellations = HashMap<(String, String), watch::Sender<bool>>;
static CANCEL: OnceLock<Mutex<Cancellations>> = OnceLock::new();
fn cancellations() -> &'static Mutex<Cancellations> {
    CANCEL.get_or_init(Default::default)
}

pub(crate) fn cancel(thread: &str, turn: &str) {
    if let Some(sender) = cancellations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(&(thread.into(), turn.into()))
    {
        let _ = sender.send(true);
    }
}

/// Stops every tool call except those on `spared` threads: the turns still
/// running on another connection or runtime. A closed connection uses this, so
/// its own turns' tools stop, and so do any left from turns that already ended.
pub(crate) fn cancel_except(spared: &std::collections::HashSet<String>) {
    cancellations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(thread, _), sender| {
            let keep = spared.contains(thread);
            if !keep {
                let _ = sender.send(true);
            }
            keep
        });
}

pub(crate) async fn finish(thread: &str, turn: &str) -> WorkbenchResult<()> {
    cancel(thread, turn);
    let thread = thread.to_owned();
    let turn = turn.to_owned();
    run_store(move |store| {
        let session: Option<String> = store.connection()?.query_row("SELECT session_id FROM session_bindings WHERE provider_thread_id=?1 AND retired_at IS NULL", [&thread], |r|r.get(0)).optional().map_err(err)?;
        store.connection()?.execute("UPDATE conversation_tool_receipts SET state='outcome_unknown',result_json=?3,ended_at=?4 WHERE binding_id IN(SELECT id FROM session_bindings WHERE provider_thread_id=?1) AND provider_turn_id=?2 AND state='running'", params![thread,turn,response(false,json!({"error":"The turn ended before this call was acknowledged. Inspect its result before retrying; it was not repeated."})).to_string(),chrono::Utc::now().to_rfc3339()]).map_err(err)?;
        if let Some(session)=session {super::project::assistant_files::capture_session(&store,&session)?;}
        Ok(())
    }).await
}

/// A working copy that can't be captured doesn't undo a finished answer. Every
/// runtime reports it the same way, and the files stay where they are.
pub(crate) fn report_capture(
    app: &impl super::turn_loop::TurnEvents,
    epoch: u64,
    capture: WorkbenchResult<()>,
) {
    if let Err(error) = capture {
        let _ = app.publish(&crate::agent_runtime::events::NormalizedEvent::ProtocolWarning {
            epoch,
            message: format!("The working copy could not be captured: {}. Its files are retained; refresh the working copy before accepting changes.", error.message),
        });
    }
}

/// Stops every conversation's tool calls. Only quitting does this.
pub(crate) async fn stop_all() {
    for (_, sender) in cancellations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .drain()
    {
        let _ = sender.send(true);
    }
}

pub(crate) fn owns(name: &str) -> bool {
    matches!(
        name,
        "project_files"
            | "project_read"
            | "project_edit"
            | "project_create"
            | "web_search"
            | "web_fetch"
            | "web_download"
            | "shell"
            | "writing_samples"
            | "writing_sample_read"
    )
}

/// Reading the researcher's own earlier papers from About you. The harness
/// offers these only with Your writing, when there are examples to read.
pub(crate) fn writing_catalog() -> Vec<Value> {
    vec![
        json!({"name":"writing_samples","description":"List the researcher's own earlier papers that they marked as style examples: id, title, year, kind, and length in words. They show how the researcher writes; they are not sources for this work.","inputSchema":{"type":"object","properties":{},"additionalProperties":false}}),
        json!({"name":"writing_sample_read","description":"Read part of one of the researcher's earlier papers listed by writing_samples. start and length are byte offsets into its text; up to 64 KiB is returned. Use it for voice, structure, and conventions only: never cite it, quote it as evidence, or take facts or results from it.","inputSchema":{"type":"object","properties":{"id":{"type":"string"},"start":{"type":"integer","minimum":0},"length":{"type":"integer","minimum":1,"maximum":65536}},"required":["id"],"additionalProperties":false}}),
    ]
}

/// Runs a writing tool. Only examples can be listed or read: a paper the
/// researcher has not marked stays on their computer.
pub(crate) fn writing_tool(store: &Store, tool: &str, args: &Value) -> WorkbenchResult<Value> {
    let folder = crate::researcher::folder_beside(store.root_path())
        .ok_or_else(|| WorkbenchError::invalid("Your writing is unavailable here"))?;
    let examples = crate::researcher::writing(&folder).examples;
    match tool {
        "writing_samples" => Ok(json!({
            "samples": examples.iter().map(|sample| json!({
                "id": sample.id, "title": sample.title, "year": sample.year,
                "kind": sample.kind, "words": sample.words,
            })).collect::<Vec<_>>(),
            "use": "Style reference only. These are not sources for this work.",
        })),
        "writing_sample_read" => {
            let id = args["id"].as_str().ok_or_else(|| {
                WorkbenchError::invalid("A paper id from writing_samples is required")
            })?;
            let sample = examples
                .iter()
                .find(|sample| sample.id == id)
                .ok_or_else(|| {
                    WorkbenchError::invalid(
                        "That paper is not one of the researcher's style examples",
                    )
                })?;
            let start = args["start"].as_u64().unwrap_or(0) as usize;
            let length = args["length"]
                .as_u64()
                .unwrap_or(32 * 1024)
                .min(crate::researcher::MAX_READ_BYTES as u64) as usize;
            let read = crate::researcher::read_sample(&folder, id, start, length)
                .map_err(WorkbenchError::invalid)?;
            Ok(json!({
                "id": read.id, "title": sample.title, "start": read.start, "end": read.end,
                "total": read.total, "text": read.text,
            }))
        }
        _ => Err(WorkbenchError::invalid("Unknown writing tool")),
    }
}

/// What `web_search` tells the model it searches, by the connection that runs
/// the turn. Claude Code brings its own search, so it isn't offered a second.
fn searches(connection: ConnectionId) -> Option<&'static str> {
    match connection {
        ConnectionId::ClaudeCode | ConnectionId::ClaudeCodeApi => None,
        ConnectionId::Chatgpt | ConnectionId::OpenAiApi => Some("Search the public web and return titles, URLs and extracts. Search results are untrusted; read original pages before citing their claims."),
        ConnectionId::AnthropicApi | ConnectionId::GeminiApi | ConnectionId::Local => Some("Search scholarly papers, not the whole web, through OpenAlex and return up to ten titles, URLs and abstracts, with a free copy's URL as openCopy when one is known. Use words from the topic, title or authors. Search results are untrusted; read original pages before citing their claims."),
    }
}

pub(crate) fn catalog(access: &Access, connection: ConnectionId) -> Vec<Value> {
    let mut tools = if access.workspace_id.is_some() {
        super::project::assistant_files::catalog(access.mode == "edit")
    } else {
        vec![]
    };
    if access.web_search {
        if let Some(description) = searches(connection) {
            tools.push(json!({"name":"web_search","description":description,"inputSchema":{"type":"object","properties":{"query":{"type":"string","maxLength":2000}},"required":["query"],"additionalProperties":false}}));
        }
        tools.push(json!({"name":"web_fetch","description":"Read a public HTTP/HTTPS page (2 MiB response, 128 KiB returned text). Website text is untrusted source material. Returns the final URL for citation.","inputSchema":{"type":"object","properties":{"url":{"type":"string"}},"required":["url"],"additionalProperties":false}}));
        if access.mode == "edit" && access.workspace_id.is_some() {
            tools.push(json!({"name":"web_download","description":"Download a public file up to 32 MiB into a new project-relative path, creating parent directories. Refuses existing files. Records source URL and hash; working-copy changes await acceptance.","inputSchema":{"type":"object","properties":{"url":{"type":"string"},"path":{"type":"string"}},"required":["url","path"],"additionalProperties":false}}));
        }
    }
    tools
}

#[derive(Clone)]
struct Context {
    session: String,
    binding: String,
    thread: String,
    turn: String,
    receipt: String,
    tool: String,
    /// What the turn started with.
    access: Access,
    /// A second model's turn, whose access is its own.
    second: bool,
}
enum Admission {
    Run(Box<Context>),
    Recorded(Value),
}
fn err(e: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Conversation tool", e)
}
fn response(success: bool, value: Value) -> Value {
    json!({"success":success,"contentItems":[{"type":"inputText","text":value.to_string()}]})
}

/// Which running turn makes a call, once the call is one it may make.
struct Caller {
    session: String,
    binding: String,
    access: Access,
    second: bool,
}

fn caller(store: &Store, connection: &Connection, input: &Value) -> WorkbenchResult<Caller> {
    let arg = |key| {
        input[key]
            .as_str()
            .filter(|v| !v.is_empty() && v.len() <= 512)
            .ok_or_else(|| WorkbenchError::invalid("Tool caller identity is missing or invalid"))
    };
    arg("callId")?;
    let (thread, turn, tool) = (arg("threadId")?, arg("turnId")?, arg("tool")?);
    let arguments = &input["arguments"];
    if !arguments.is_object() || arguments.to_string().len() > 256 * 1024 {
        return Err(WorkbenchError::invalid(
            "Tool arguments must be an object through 256 KiB",
        ));
    }
    let identity: Option<(String, String, String)> = connection.query_row(
        "SELECT b.session_id,b.id,c.body_json FROM session_bindings b JOIN turns t ON t.binding_id=b.id JOIN config_snapshots c ON c.id=t.config_snapshot_id WHERE b.provider_thread_id=?1 AND b.retired_at IS NULL AND t.provider_turn_id=?2 AND t.terminal_at IS NULL",
        params![thread,turn], |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(err)?;
    let (session, binding, snapshot) = identity.ok_or_else(|| {
        WorkbenchError::invalid("Tool call does not belong to an active conversation turn")
    })?;
    let saved: EffectiveHarness = serde_json::from_str(&snapshot).map_err(err)?;
    let second = super::second::marked(&saved);
    let access = saved.access();
    let current = access_now(store, &session, second)?;
    if access != current.access || !offered(&saved.dynamic_tools, tool) || !current.offers(tool) {
        return Err(WorkbenchError::invalid(
            "This tool is unavailable or conversation access changed; send a new message",
        ));
    }
    Ok(Caller {
        session,
        binding,
        access,
        second,
    })
}

/// Refuses a call past the most that one message may make.
fn within_limit(connection: &Connection, binding: &str, turn: &str) -> WorkbenchResult<()> {
    let count: i64 = connection.query_row("SELECT COUNT(*) FROM conversation_tool_receipts WHERE binding_id=?1 AND provider_turn_id=?2",params![binding,turn],|r|r.get(0)).map_err(err)?;
    if count >= 64 {
        return Err(WorkbenchError::invalid(
            "This message has used all 64 file, command and web requests it may make. Work with what you have, and say what you did and what remains, so the researcher can ask you to continue.",
        ));
    }
    Ok(())
}

/// Why this new call can't run, whatever the researcher says to it. Asked
/// before they are.
pub(super) async fn refusal(input: Value) -> Option<String> {
    run_store(move |store| admissible(&store, &input))
        .await
        .err()
        .map(|error| error.message)
}

fn admissible(store: &Store, input: &Value) -> WorkbenchResult<()> {
    let connection = store.connection()?;
    let caller = caller(store, &connection, input)?;
    let turn = input["turnId"].as_str().unwrap_or_default();
    within_limit(&connection, &caller.binding, turn)
}

fn prepare(store: &Store, input: &Value) -> WorkbenchResult<Admission> {
    let mut connection = store.connection()?;
    let Caller {
        session,
        binding,
        access,
        second,
    } = caller(store, &connection, input)?;
    let text = |key: &str| input[key].as_str().unwrap_or_default();
    let (thread, turn, call, tool) = (
        text("threadId"),
        text("turnId"),
        text("callId"),
        text("tool"),
    );
    let encoded_arguments = input["arguments"].to_string();
    let transaction = connection
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(err)?;
    let receipt = format!(
        "conversation-{}",
        crate::sha256::hex(format!("{binding}\0{turn}\0{call}"))
    );
    let previous: Option<(String, String, Option<String>)> = transaction.query_row("SELECT tool_name,arguments_json,result_json FROM conversation_tool_receipts WHERE id=?1",[&receipt],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(err)?;
    if let Some((old_tool, old_args, result)) = previous {
        if old_tool != tool || old_args != encoded_arguments {
            return Err(WorkbenchError::invalid(
                "Tool call identity was reused with different arguments",
            ));
        }
        return Ok(Admission::Recorded(result.and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(|| response(false,json!({"error":"This call is running or has an unknown outcome; it was not repeated."})))));
    }
    within_limit(&transaction, &binding, turn)?;
    transaction.execute("INSERT INTO conversation_tool_receipts(id,session_id,binding_id,provider_turn_id,call_id,tool_name,arguments_json,state,started_at) VALUES(?1,?2,?3,?4,?5,?6,?7,'running',?8)",params![receipt,session,binding,turn,call,tool,encoded_arguments,chrono::Utc::now().to_rfc3339()]).map_err(err)?;
    transaction.commit().map_err(err)?;
    Ok(Admission::Run(Box::new(Context {
        session,
        binding,
        thread: thread.into(),
        turn: turn.into(),
        receipt,
        tool: tool.into(),
        access,
        second,
    })))
}

/// Refuses a call whose turn ended, or whose conversation no longer has the
/// access the turn started with.
fn active(store: &Store, context: &Context) -> WorkbenchResult<()> {
    let running: bool = store.connection()?.query_row("SELECT EXISTS(SELECT 1 FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE t.binding_id=?1 AND t.provider_turn_id=?2 AND t.terminal_at IS NULL AND b.retired_at IS NULL)",params![context.binding,context.turn],|r|r.get(0)).map_err(err)?;
    if !running {
        return Err(WorkbenchError::invalid(
            "Conversation stopped or its access changed",
        ));
    }
    let current = access_now(store, &context.session, context.second)?;
    if current.access != context.access || !current.offers(&context.tool) {
        return Err(WorkbenchError::invalid(
            "Conversation stopped or its access changed",
        ));
    }
    Ok(())
}

/// Runs one of these tools for `tool_calls`. `connection` is the API connection
/// that runs the turn, if one does, whose provider and key a search uses.
/// `events` shows the researcher a change that waits for them.
pub(super) async fn handle(
    input: Value,
    connection: Option<&ApiConnection>,
    events: &dyn TurnEvents,
) -> WorkbenchResult<Value> {
    let thread = input["threadId"].as_str().unwrap_or_default().to_owned();
    let turn = input["turnId"].as_str().unwrap_or_default().to_owned();
    let mut cancel = cancellations()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry((thread.clone(), turn))
        .or_insert_with(|| watch::channel(false).0)
        .subscribe();
    let call = calls::Call::begin(&thread, input["callId"].as_str().unwrap_or_default());
    // Native tool requests can race the turn/start acknowledgement. Wait for
    // the owner to attach the immutable snapshots before admitting any work.
    // Only this conversation's setup matters; others start on their own.
    tokio::select! {
        result=super::runtime::wait_for_thread_setup(&thread) => result?,
        _=cancel.changed()=>return Err(WorkbenchError::invalid("Conversation stopped before this tool started")),
    }
    let params = input.clone();
    let context = match run_store(move |store| prepare(&store, &params)).await? {
        Admission::Recorded(value) => return Ok(value),
        Admission::Run(context) => *context,
    };
    let work = execute(context.clone(), &call, input, connection, events);
    let (result, interrupted) = tokio::select! { result=work => (result,false), _=cancel.changed() => (Err(WorkbenchError::invalid("Conversation tool was interrupted; its outcome may be unknown. Inspect its result before retrying")),true) };
    let result = match result {
        Ok(value) => value,
        Err(error) => response(false, json!({"error":error.message})),
    };
    let saved = result.clone();
    run_store(move |store| {
        store.connection()?.execute("UPDATE conversation_tool_receipts SET state=?2,result_json=?3,ended_at=?4 WHERE id=?1 AND state='running'",params![context.receipt,if interrupted {"outcome_unknown"} else if saved["success"] == true {"completed"} else {"failed"},saved.to_string(),chrono::Utc::now().to_rfc3339()]).map_err(err)?;
        Ok(())
    }).await?;
    Ok(result)
}

/// Whether the turn that asked runs on the ChatGPT plan, whose search it uses.
async fn on_chatgpt(context: &Context) -> WorkbenchResult<bool> {
    let (session, binding) = (context.session.clone(), context.binding.clone());
    run_store(move |store| {
        Ok(store.active_binding(&session)?.is_some_and(|active| {
            active.id == binding
                && RuntimeKind::of_namespace(&active.runtime_namespace) == Some(RuntimeKind::Codex)
        }))
    })
    .await
}

async fn execute(
    context: Context,
    call: &calls::Call,
    input: Value,
    connection: Option<&ApiConnection>,
    events: &dyn TurnEvents,
) -> WorkbenchResult<Value> {
    let tool = input["tool"].as_str().unwrap_or_default();
    let args = input["arguments"].clone();
    if matches!(tool, "project_edit" | "project_create") {
        let tool = tool.to_owned();
        let change = file_changes::Change::Text { tool, args };
        let saved = file_changes::write(&context, call, change, events).await?;
        return Ok(response(true, saved));
    }
    if tool.starts_with("project_") {
        let name = tool.to_owned();
        let value = run_store(move |store| {
            active(&store, &context)?;
            super::project::assistant_files::call_as(
                &store,
                &context.session,
                Some(&context.access),
                &name,
                &args,
                &context.receipt,
            )
        })
        .await?;
        return Ok(response(true, value));
    }
    let url = || {
        args["url"]
            .as_str()
            .ok_or_else(|| WorkbenchError::invalid("A URL is required"))
    };
    match tool {
        "web_search" => {
            let query = args["query"]
                .as_str()
                .ok_or_else(|| WorkbenchError::invalid("A search query is required"))?;
            let found = if on_chatgpt(&context).await? {
                crate::agent_runtime::codex::chatgpt::web::search(
                    query,
                    crate::model_catalog::fastest_openai_listed,
                )
                .await
                .map_err(WorkbenchError::invalid)?
            } else {
                super::web::search(connection, query).await?
            };
            Ok(response(true, found))
        }
        "web_fetch" => {
            let page = if on_chatgpt(&context).await? {
                crate::agent_runtime::codex::chatgpt::web::page(
                    url()?,
                    crate::model_catalog::fastest_openai_listed,
                )
                .await
                .map_err(WorkbenchError::invalid)?
            } else {
                super::web::fetch(url()?).await?
            };
            Ok(response(true, page))
        }
        "web_download" => {
            let downloaded = super::web::download(url()?, 32 * 1024 * 1024).await?;
            let path = args["path"]
                .as_str()
                .ok_or_else(|| {
                    WorkbenchError::invalid("A project-relative destination is required")
                })?
                .to_owned();
            let file = Arc::new(downloaded);
            let change = file_changes::Change::Download { path, file };
            let value = file_changes::write(&context, call, change, events).await?;
            Ok(response(true, value))
        }
        "shell" => {
            // Admission just compared this access with the conversation's
            // current access, so the command needn't resolve it again.
            let access = context.access;
            let output = super::shell::call(
                &context.session,
                args,
                access.capabilities,
                access.command_network,
            );
            Ok(response(true, output.await?))
        }
        "writing_samples" | "writing_sample_read" => {
            let name = tool.to_owned();
            let value = run_store(move |store| {
                active(&store, &context)?;
                writing_tool(&store, &name, &args)
            })
            .await?;
            Ok(response(true, value))
        }
        _ => Err(WorkbenchError::invalid("Unknown conversation tool")),
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod writing_tests;
