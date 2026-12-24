//! API turn loop with Workspace-owned tools and durable events. Each response
//! is processed once, and call IDs are host-assigned from the accepted turn.
use super::super::turn_loop::{ModelClock, HOST_TIME_LIMIT};
use super::*;
use crate::agent_runtime::api::context_budget::Overflow;
use crate::agent_runtime::api::repair;
use crate::agent_runtime::api::repeats::{Repeats, Seen};
use std::{collections::HashSet, time::Duration};

/// Model time allowed for one turn. Tools don't count: they have the turn's
/// host allowance, and a research run has its own profile timeout as well.
const MODEL_TIME_LIMIT: Duration = Duration::from_secs(60 * 60);
const MODEL_TIMEOUT: &str = "The API turn timed out after 60 minutes of model time; it was not retried. Time spent in project tools and local jobs is not counted.";
const HOST_TIMEOUT: &str =
    "The API turn stopped after 4 hours in project tools and local jobs; it was not retried.";

/// Model calls and tool calls one turn may make. Its model time, and an
/// automation's allowance, end a runaway turn sooner. The last model call can't
/// use tools, so a turn that reaches a limit still answers. Tests reach them
/// sooner: many share one database, and a long turn would keep it busy.
pub(super) const MODEL_CALLS: usize = if cfg!(test) { 12 } else { 100 };
pub(super) const TOOL_CALLS: usize = if cfg!(test) { 140 } else { 400 };
/// Sent with the last model call, never shown or saved.
const FINAL_ANSWER: &str = "This message has used all the steps it may take, so tools are now turned off. Do not call any more tools. Say what you did, what you found and what remains to be done, so the researcher can ask you to continue.";
/// Sent instead when the same calls kept giving the same results.
const CIRCLE_ANSWER: &str = "The same tool calls kept giving the same results, so tools are now turned off. Do not call any more tools. Answer from what you have, and say what you could not find out.";
const TOOL_LIMIT: &str =
    "This tool did not run: this message has used all the tool calls it may make.";

pub(super) fn turn_clock() -> ModelClock {
    ModelClock::new(MODEL_TIME_LIMIT, HOST_TIME_LIMIT)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn run(
    client: &reqwest::Client,
    connection: &Connection,
    app: &impl TurnEvents,
    turn: &Turn,
    instructions: &str,
    prompt: &str,
    specs: &[Value],
    mut clock: ModelClock,
    cancel: watch::Receiver<bool>,
) -> Result<(), String> {
    let work = async {
        turn.emit(
            app,
            NormalizedEvent::TurnStarted {
                epoch: turn.epoch,
                thread_id: turn.thread.clone(),
                turn_id: turn.id.clone(),
                turn: json!({"id":turn.id,"status":"inProgress"}),
            },
        )
        .await?;
        let connection = &ready(connection).await?;
        let prompt = &condense::prompt(connection, &turn.thread, prompt).await?;
        let mut messages = wire::initial(connection.provider, instructions, prompt);
        let mut repeats = Repeats::default();
        // Set when the model goes in circles, so that it has to answer.
        let mut stuck = false;
        let mut calls = 0;
        let mut seen = HashSet::new();
        let mut ceiling = 0;
        for round in 0..MODEL_CALLS {
            let waiting = turn.inbox.take();
            if !waiting.is_empty() {
                // Something new to go on.
                stuck = false;
                repeats = Repeats::default();
            }
            add_waiting(connection.provider, &mut messages, waiting);
            let spent = round + 1 == MODEL_CALLS || calls >= TOOL_CALLS;
            let last = spent || stuck;
            if last {
                let note = if spent { FINAL_ANSWER } else { CIRCLE_ANSWER };
                wire::append_note(connection.provider, &mut messages, note);
            }
            let item_id = format!("{}-assistant-{round}", turn.id);
            let mut attempts = fit::ATTEMPTS;
            let response = loop {
                wire::make_room(connection, instructions, &mut messages, specs);
                let mut body = wire::body(connection, instructions, &messages, specs);
                if last {
                    wire::turn_tools_off(connection.provider, &mut body);
                }
                let response = clock
                    .model(model_call(
                        client,
                        connection,
                        &mut body,
                        &mut ceiling,
                        Some(&mut |text| {
                            turn.unsaved.append(&item_id, text);
                            let _ = app.publish(&NormalizedEvent::AgentMessageDelta {
                                epoch: turn.epoch,
                                thread_id: turn.thread.clone(),
                                turn_id: turn.id.clone(),
                                item_id: item_id.clone(),
                                delta: text.into(),
                            });
                        }),
                    ))
                    .await
                    .ok_or(MODEL_TIMEOUT)?;
                // A local server refused this as too long and did no work.
                let overflow = response
                    .as_ref()
                    .err()
                    .and_then(|e| Overflow::from_error(e));
                attempts = attempts.saturating_sub(1);
                match overflow {
                    Some(overflow) if attempts > 0 && fit::shorten(&mut messages, overflow) => {}
                    _ => break response?,
                }
            };
            let reply = wire::parse(connection.provider, response)?;
            turn.usage
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(reply.usage.clone());
            let binding = turn.binding.clone();
            let usage_event = NormalizedEvent::ItemCompleted {
                epoch: turn.epoch,
                thread_id: turn.thread.clone(),
                turn_id: turn.id.clone(),
                item_id: format!("{}-usage-{round}", turn.id),
                item_kind: "apiUsage".into(),
                item: json!({"usage":reply.usage,"runtime":turn.runtime,"model":connection.model}),
            };
            run_store(move |store| store.project_codex_event(&binding, &usage_event))
                .await
                .map_err(|e| e.message)?;
            if !reply.text.is_empty() {
                turn.emit(app, turn.reply_event(round, &reply, last))
                    .await?;
            }
            turn.unsaved.saved(&item_id);
            if !has_tool_calls(&reply)? {
                // A message sent meanwhile gets its answer in this turn too,
                // while the turn has steps left. After that it is part of the
                // conversation that the next message carries.
                if turn.inbox.close_if_empty() || spent {
                    return Ok(());
                }
                messages.extend(reply.history);
                continue;
            }
            if last {
                turn.inbox.close();
                return if reply.text.trim().is_empty() {
                    Err("The model used all the steps one message may take and gave no answer. Send another message to continue.".into())
                } else {
                    Ok(())
                };
            }
            messages.extend(reply.history);
            let mut results = Vec::new();
            for (index, call) in reply.calls.iter().enumerate() {
                // Gemini may omit IDs. Our round-scoped IDs remain unique while
                // repeated provider IDs on other APIs fail without replay.
                if connection.provider != Provider::Google && !seen.insert(call.id.clone()) {
                    return Err(
                        "The model repeated a tool call identifier; it was not run again".into(),
                    );
                }
                calls += 1;
                if calls > TOOL_CALLS {
                    let refused = json!({"success":false,"contentItems":[{"type":"inputText","text":TOOL_LIMIT}]});
                    results.push((call, refused));
                    continue;
                }
                let id = format!("{}-tool-{round}-{index}", turn.id);
                let result = clock
                    .host(execute(app, turn, connection, &id, call, specs))
                    .await
                    .ok_or(HOST_TIMEOUT)??;
                let result = scaled(result, connection);
                let again =
                    repeats.add(&call.name, &call.arguments.to_string(), &result.to_string());
                stuck |= again == Seen::Stuck;
                let result = match again {
                    Seen::New => result,
                    Seen::Again | Seen::Stuck => said(Repeats::note()),
                };
                results.push((call, result));
            }
            messages.extend(wire::tool_results(connection.provider, results));
        }
        unreachable!("the last model call ends the turn")
    };
    cancellable(work, cancel).await
}

/// One model call. A refused reply ceiling is the only resend: the server did
/// no work and streamed nothing, so nothing can run or appear twice. `ceiling`
/// carries the accepted limit into the turn's later calls.
pub(super) async fn model_call(
    client: &reqwest::Client,
    connection: &Connection,
    body: &mut Value,
    ceiling: &mut usize,
    mut emit: Option<&mut (dyn FnMut(&str) + Send + '_)>,
) -> Result<Value, String> {
    loop {
        wire::limit_output(connection.provider, body, wire::OUTPUT_LIMITS[*ceiling]);
        let meter = crate::usage_allowance::current();
        let hold = if meter.is_some() {
            let class = if connection.provider == Provider::Local {
                crate::usage_allowance::Class::Local
            } else {
                crate::usage_allowance::Class::Api
            };
            let bytes = wire::encoded(body);
            crate::usage_allowance::Hold::reserve(
                meter.as_ref(),
                class,
                &connection.model,
                (bytes as u64).div_ceil(4),
                wire::OUTPUT_LIMITS[*ceiling] as u64,
            )?
        } else {
            None
        };
        let attempt = wire::exchange(client, connection, body, emit.as_deref_mut()).await;
        match attempt {
            Err(error)
                if error == wire::OUTPUT_LIMIT_REFUSED
                    && *ceiling + 1 < wire::OUTPUT_LIMITS.len() =>
            {
                if let Some(hold) = hold {
                    hold.settle(&connection.model, [0; 4]);
                }
                *ceiling += 1;
            }
            result => {
                let tokens = match &result {
                    Ok(value) => reported_tokens(connection.provider, value),
                    // Refused before any work, so nothing was used.
                    Err(error) => Overflow::from_error(error).map(|_| [0; 4]),
                };
                if let (Some(hold), Some(tokens)) = (hold, tokens) {
                    hold.settle(&connection.model, tokens);
                }
                return result;
            }
        }
    }
}

/// Missing or ambiguous provider usage keeps the estimate reserved.
fn reported_tokens(provider: Provider, value: &Value) -> Option<[u64; 4]> {
    let u = &value["usage"];
    Some(match provider {
        Provider::OpenAi => crate::agent_runtime::api::responses::tokens(u)?,
        Provider::Local => [
            u["prompt_tokens"].as_u64()?,
            u["completion_tokens"].as_u64()?,
            u["prompt_tokens_details"]["cached_tokens"]
                .as_u64()
                .unwrap_or(0),
            0,
        ],
        Provider::Anthropic => {
            let read = u["cache_read_input_tokens"].as_u64().unwrap_or(0);
            let write = u["cache_creation_input_tokens"].as_u64().unwrap_or(0);
            [
                u["input_tokens"]
                    .as_u64()?
                    .saturating_add(read)
                    .saturating_add(write),
                u["output_tokens"].as_u64()?,
                read,
                write,
            ]
        }
        Provider::Google => {
            let u = &value["usageMetadata"];
            [
                u["promptTokenCount"].as_u64()?,
                u["candidatesTokenCount"]
                    .as_u64()?
                    .saturating_add(u["thoughtsTokenCount"].as_u64().unwrap_or(0)),
                u["cachedContentTokenCount"].as_u64().unwrap_or(0),
                0,
            ]
        }
    })
}

/// Whether the turn continues into this reply's tool calls. A reply cut off at
/// the length limit ends the turn after its partial text is saved.
pub(super) fn has_tool_calls(reply: &wire::Reply) -> Result<bool, String> {
    if reply.truncated {
        return Err(wire::LENGTH_LIMIT.into());
    }
    Ok(!reply.calls.is_empty())
}

pub(super) async fn cancellable<T>(
    work: impl std::future::Future<Output = Result<T, String>>,
    mut cancel: watch::Receiver<bool>,
) -> Result<T, String> {
    tokio::select! {
        biased;
        _ = cancel.changed() => Err("interrupted".into()),
        result = work => result,
    }
}

/// What the model gets from a call whose result can't fit in a request. The
/// call did run, so it must not look like a failure worth repeating.
pub(super) fn bounded_result(response: Value) -> Value {
    if response.to_string().len() <= wire::MAX_TOOL_RESULT {
        return response;
    }
    json!({"success":false,"contentItems":[{"type":"inputText","text":"This tool ran, but its result is over the 4 MB limit and was left out. Do not repeat the same call. Ask for a smaller part, or use the extracted text of a page too large to view as an image."}]})
}

/// Adds the messages the researcher sent meanwhile, as one. Some local models'
/// chat formats refuse two user messages with no reply between them.
fn add_waiting(provider: Provider, messages: &mut Vec<Value>, waiting: Vec<String>) {
    if waiting.is_empty() {
        return;
    }
    if provider == Provider::Local && messages.last().is_some_and(|m| m["role"] != "assistant") {
        messages.push(json!({"role":"assistant","content":"I have a new message to read."}));
    }
    messages.extend(
        wire::initial(provider, "", &waiting.join("\n\n"))
            .into_iter()
            .filter(|message| message["role"] == "user"),
    );
}

fn said(text: &str) -> Value {
    json!({"success":false,"contentItems":[{"type":"inputText","text":text}]})
}

/// The share of a local model's window that one result may take, in bytes for
/// each token of it.
const RESULT_SHARE: f64 = 0.8;
const PART: &str = "\n[Only the first part, because the rest wouldn't fit what you can read at once. Ask for a smaller part, such as a range of lines or pages, to see more.]";

/// A result cut to what a local model can take in. One web page can be larger
/// than all a small model reads.
fn scaled(mut result: Value, connection: &Connection) -> Value {
    let window = connection.local.window;
    let Some(window) = window.filter(|_| connection.provider == Provider::Local) else {
        return result;
    };
    let mut left = ((window as f64 * RESULT_SHARE) as usize).max(2_000);
    for item in result["contentItems"].as_array_mut().into_iter().flatten() {
        let Some(text) = item["text"].as_str() else {
            continue;
        };
        if text.len() > left {
            let kept = super::super::search::prefix(text, left);
            item["text"] = json!(format!("{kept}{PART}"));
        }
        left = left
            .saturating_sub(item["text"].as_str().map_or(0, str::len))
            .max(500);
    }
    result
}

/// The call a small slip in the tool's name was meant to be, for a tool that
/// only reads.
fn meant(call: &wire::Call, specs: &[Value]) -> Option<wire::Call> {
    let names = specs.iter().filter_map(|spec| spec["name"].as_str());
    let name = repair::name(&call.name, names).filter(|name| !repair::changes(name))?;
    Some(wire::Call {
        id: call.id.clone(),
        name: name.to_owned(),
        arguments: call.arguments.clone(),
        response_id: call.response_id.clone(),
    })
}

/// Why this call can't run, in terms the model can correct. Only a broken tool
/// schema is the host's fault and ends the turn.
fn refusal(call: &wire::Call, specs: &[Value]) -> Result<Option<String>, String> {
    let Some(spec) = specs.iter().find(|s| s["name"] == call.name) else {
        return Ok(Some(
            "This tool is not enabled for this conversation. Use only the tools listed for it."
                .into(),
        ));
    };
    if call.arguments.is_string() {
        return Ok(Some(
            "The tool arguments were not a complete JSON object, so nothing ran. Send the call again with valid JSON.".into(),
        ));
    }
    let validator = jsonschema::validator_for(&spec["inputSchema"])
        .map_err(|_| "Invalid conversation tool schema")?;
    Ok(validator.validate(&call.arguments).err().map(|error| {
        let detail = error.to_string();
        format!(
            "The tool arguments do not match its schema: {}",
            super::super::search::prefix(&detail, 1024)
        )
    }))
}

async fn execute(
    app: &impl TurnEvents,
    turn: &Turn,
    connection: &Connection,
    id: &str,
    call: &wire::Call,
    specs: &[Value],
) -> Result<Value, String> {
    let meant = meant(call, specs);
    let call = meant.as_ref().unwrap_or(call);
    let refused = refusal(call, specs)?;
    let name = super::super::search::prefix(&call.name, 256);
    let item = json!({"id":id,"type":"toolCall","runtime":turn.runtime,"tool":name,"input":super::super::search::prefix(&call.arguments.to_string(),32*1024),"status":"inProgress"});
    turn.emit(
        app,
        NormalizedEvent::ItemStarted {
            epoch: turn.epoch,
            thread_id: turn.thread.clone(),
            turn_id: turn.id.clone(),
            item_id: id.into(),
            item_kind: "toolCall".into(),
            item: item.clone(),
        },
    )
    .await?;
    let params = json!({"threadId":turn.thread,"turnId":turn.id,"callId":id,"tool":call.name,"arguments":call.arguments});
    let response = if let Some(message) = refused {
        Err(WorkbenchError::invalid(message))
    } else if !approval::allowed(app, turn, call).await? {
        Err(WorkbenchError::invalid(approval::DECLINED))
    } else if super::super::conversation_tools::owns(&call.name) {
        // Boxed because this future is too large for a thread's stack unoptimized.
        Box::pin(super::super::conversation_tools::handle_on(
            params, connection, app,
        ))
        .await
    } else {
        run_store(move |store| super::super::research::handle_dynamic_tool_call(&store, &params))
            .await
    };
    let mut response = response.unwrap_or_else(
        |e| json!({"success":false,"contentItems":[{"type":"inputText","text":e.message}]}),
    );
    if call.name == "workbench_research_run" && response["success"] == true {
        if let Some(id) = response["contentItems"][0]["text"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .and_then(|v| v["id"].as_str().map(str::to_owned))
        {
            while super::super::research::jobs::execution_active(&id) {
                tokio::time::sleep(Duration::from_millis(75)).await;
            }
            response = run_store(move |store| {
                super::super::research::jobs::complete_tool_result(&store, &id)
            })
            .await
            .map_err(|e| e.message)?;
        }
    }
    let response = bounded_result(response);
    let encoded = response.to_string();
    let mut completed = item;
    completed["status"] = json!(if response["success"] == true {
        "completed"
    } else {
        "failed"
    });
    completed["output"] = json!(super::super::search::prefix(&encoded, 32 * 1024));
    turn.emit(
        app,
        NormalizedEvent::ItemCompleted {
            epoch: turn.epoch,
            thread_id: turn.thread.clone(),
            turn_id: turn.id.clone(),
            item_id: id.into(),
            item_kind: "toolCall".into(),
            item: completed,
        },
    )
    .await?;
    Ok(response)
}

pub(crate) async fn title(connection: &Connection, prompt: &str) -> Result<String, String> {
    quick_call(
        connection,
        "Return only a short, descriptive conversation title.",
        prompt,
        Duration::from_secs(60),
    )
    .await
}

/// The connection with its model loaded. LM Studio may take a minute over a
/// large one, which counts against neither the model's time nor the tools'.
async fn ready(connection: &Connection) -> Result<Connection, String> {
    let mut connection = connection.clone();
    connection.local.make_ready(&connection.key).await?;
    // Pipeline's own engine has an address once the model is loaded.
    if let Some((address, key)) = connection.local.address.clone() {
        connection.endpoint = connection.local.chat_url(&address);
        connection.key = key;
    }
    Ok(connection)
}

/// One tool-free request outside any conversation, such as a draft of the
/// researcher's style notes. Returns the reply's text.
pub(crate) async fn side_call(
    connection: &Connection,
    instructions: &str,
    prompt: &str,
    limit: Duration,
) -> Result<String, String> {
    single_call(connection, instructions, prompt, limit, false).await
}

/// What a quick request may write, thinking included.
const QUICK_TOKENS: u32 = 3_000;

/// A side call that needs a short answer and no thought, such as a title or a
/// summary. A local model that thinks can spend everything it may write on
/// that and never answer, so it is asked not to.
pub(super) async fn quick_call(
    connection: &Connection,
    instructions: &str,
    prompt: &str,
    limit: Duration,
) -> Result<String, String> {
    single_call(connection, instructions, prompt, limit, true).await
}

async fn single_call(
    connection: &Connection,
    instructions: &str,
    prompt: &str,
    limit: Duration,
    quick: bool,
) -> Result<String, String> {
    let client = wire::client_for(connection)?;
    let connection = &ready(connection).await?;
    let messages = wire::initial(connection.provider, instructions, prompt);
    let mut body = wire::body(connection, instructions, &messages, &[]);
    let response = tokio::time::timeout(limit, async {
        if quick && connection.provider == Provider::Local {
            let mut quiet = body.clone();
            quiet["reasoning_effort"] = json!("none");
            quiet["max_completion_tokens"] = json!(QUICK_TOKENS);
            let reply = model_call(&client, connection, &mut quiet, &mut 0, None).await;
            // Not every server knows these settings. One that refuses them has
            // done no work.
            if reply.is_ok() {
                return reply;
            }
        }
        model_call(&client, connection, &mut body, &mut 0, None).await
    })
    .await
    .map_err(|_| "The model did not reply in time")??;
    let reply = wire::parse(connection.provider, response)?;
    has_tool_calls(&reply)?;
    Ok(reply.text)
}

#[cfg(test)]
mod allowance_tests {
    use super::*;
    #[tokio::test]
    async fn workspace_checks_the_parent_allowance_before_http() {
        use crate::usage_allowance::{Class, Meter, CURRENT};
        struct Deny;
        impl Meter for Deny {
            fn reserve(
                &self,
                class: Class,
                model: &str,
                input: u64,
                output: u64,
            ) -> Result<i64, String> {
                assert_eq!(class, Class::Api);
                assert!(!model.is_empty() && input > 0 && output > 0);
                Err("allowance already spent".into())
            }
            fn settle(&self, _: i64, _: &str, _: [u64; 4]) -> Result<(), String> {
                panic!("Nothing was sent")
            }
        }
        let conn = super::super::tests::connection(Provider::OpenAi);
        let mut body = wire::body(&conn, "instructions", &[], &[]);
        let client = wire::client().unwrap();
        let err = CURRENT
            .scope(
                Some(std::sync::Arc::new(Deny)),
                model_call(&client, &conn, &mut body, &mut 0, None),
            )
            .await
            .unwrap_err();
        assert_eq!(err, "allowance already spent");
    }
    #[test]
    fn missing_usage_stays_reserved_and_cached_tokens_use_owner_counts() {
        assert_eq!(
            reported_tokens(Provider::Local, &json!({"usage":{"prompt_tokens":18}})),
            None
        );
        assert_eq!(
            reported_tokens(Provider::OpenAi, &json!({"usage":{"input_tokens":18}})),
            None
        );
        assert_eq!(
            reported_tokens(
                Provider::OpenAi,
                &json!({"usage":{"input_tokens":18,"output_tokens":2,"input_tokens_details":{"cached_tokens":6,"cache_write_tokens":5}}})
            ),
            Some([18, 2, 6, 5])
        );
        assert_eq!(
            reported_tokens(
                Provider::Anthropic,
                &json!({"usage":{"input_tokens":10,"output_tokens":2,"cache_read_input_tokens":4,"cache_creation_input_tokens":3}})
            ),
            Some([17, 2, 4, 3])
        );
        assert_eq!(
            reported_tokens(
                Provider::Google,
                &json!({"usageMetadata":{"promptTokenCount":10,"candidatesTokenCount":4,"thoughtsTokenCount":5}})
            ),
            Some([10, 9, 0, 0])
        );
    }
}
