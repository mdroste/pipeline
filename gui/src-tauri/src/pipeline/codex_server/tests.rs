use super::{
    connection::{Connection, PROFILE},
    invocation::run_connected,
};
use crate::agent_runtime::codex::AppServerClient;
use crate::pipeline::providers::LlmOverrides;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

async fn receive(reader: &mut BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>) -> Value {
    let mut line = String::new();
    assert!(reader.read_line(&mut line).await.unwrap() > 0);
    serde_json::from_str(&line).unwrap()
}
async fn send(writer: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>, value: Value) {
    writer
        .write_all(format!("{value}\n").as_bytes())
        .await
        .unwrap();
}
/// The next reply from the call, answering any thread/read reconciliation
/// a lagged call issues meanwhile with a still-running turn.
async fn receive_reply(
    reader: &mut BufReader<tokio::io::ReadHalf<tokio::io::DuplexStream>>,
    writer: &mut tokio::io::WriteHalf<tokio::io::DuplexStream>,
) -> Value {
    loop {
        let frame = receive(reader).await;
        if frame["method"] != "thread/read" {
            return frame;
        }
        send(writer, json!({"id":frame["id"],"result":{"thread":{"id":"thread-1","turns":[{"id":"turn-1","status":"inProgress","items":[]}]}}})).await;
    }
}

// Runs the production submission/event/host-tool code against a scripted
// transport. No account, installed CLI, network or billable turn is used.
async fn scenario(mode: &'static str) {
    const GUARDIAN_ERROR: &str =
        "Guardian policy changed during startup; retry starting the thread";
    const OTHER_ERROR: &str = "Guardian policy changed during startup";
    let root = tempfile::tempdir().unwrap();
    let output = tempfile::tempdir().unwrap();
    let (client_io, server_io) = tokio::io::duplex(256 * 1024);
    let (read, write) = tokio::io::split(client_io);
    let c = Connection::simulated(root.path(), AppServerClient::from_io(7, read, write));
    let cwd = c.cwd.clone();
    let (ready, active_turn) = tokio::sync::oneshot::channel();
    let server = tokio::spawn(async move {
        let mut ready = Some(ready);
        let (read, mut write) = tokio::io::split(server_io);
        let mut read = BufReader::new(read);
        let mut starts = 0;
        let mut thread_starts = 0;
        let mut first_params = None;
        let mut completed = false;
        let mut reads = 0;
        loop {
            let request = receive(&mut read).await;
            let result = match request["method"].as_str().unwrap() {
                "thread/read" => {
                    reads += 1;
                    assert!(
                        matches!(mode, "lagged" | "lagged_failed"),
                        "only a lagged call reconciles"
                    );
                    let turn = if mode == "lagged_failed" {
                        json!({"id":"turn-1","status":"failed","error":{"codexErrorInfo":"usageLimitExceeded","message":"Usage limit reached"},"items":[]})
                    } else if completed {
                        json!({"id":"turn-1","status":"completed","items":[{"id":"comment","type":"agentMessage","phase":"commentary","text":"Working"},{"id":"final","type":"agentMessage","phase":"final_answer","text":"Report"}]})
                    } else {
                        json!({"id":"turn-1","status":"inProgress","items":[]})
                    };
                    json!({"thread":{"id":"thread-1","turns":[turn]}})
                }
                "account/read" => {
                    json!({"account":{"type":"chatgpt","email":"fixture@example.invalid","planType":"plus"},"requiresOpenaiAuth":true})
                }
                "model/list" => {
                    json!({"data":[{"id":"fixture","model":"fixture","displayName":"Fixture","description":"Test","isDefault":true,"defaultReasoningEffort":"high","supportedReasoningEfforts":[{"reasoningEffort":"high","description":"High"}]}],"nextCursor":null})
                }
                "thread/start" => {
                    thread_starts += 1;
                    if mode == "start_disconnect" {
                        // The connection drops before thread/start is answered.
                        return;
                    }
                    assert_eq!(
                        first_params.get_or_insert_with(|| request["params"].clone()),
                        &request["params"]
                    );
                    let rejection = match mode {
                        "guardian_retry" if thread_starts == 1 => Some(GUARDIAN_ERROR),
                        "guardian_exhausted" => Some(GUARDIAN_ERROR),
                        "other_start_error" => Some(OTHER_ERROR),
                        _ => None,
                    };
                    if let Some(message) = rejection {
                        send(
                            &mut write,
                            json!({"id":request["id"],"error":{"code":-32603,"message":message}}),
                        )
                        .await;
                        if mode == "other_start_error" || thread_starts == 3 {
                            return;
                        }
                        continue;
                    }
                    if mode == "cancel_before_start" {
                        // Hold the reply: the call has a prepared receipt but
                        // cannot possibly submit a turn yet.
                        ready.take().unwrap().send(()).unwrap();
                        continue;
                    }
                    assert_eq!(
                        request["params"]["developerInstructions"],
                        "Review evidence carefully."
                    );
                    assert_eq!(request["params"]["runtimeWorkspaceRoots"], json!([]));
                    assert_eq!(request["params"]["config"]["web_search"], "disabled");
                    assert_eq!(
                        request["params"]["dynamicTools"].as_array().unwrap().len(),
                        1
                    );
                    // A server that ignores the read-only contract.
                    let sandbox = if mode == "invalid_thread" {
                        "workspaceWrite"
                    } else {
                        "readOnly"
                    };
                    json!({"thread":{"id":"thread-1"},"model":"fixture","modelProvider":crate::agent_runtime::codex::chatgpt::provider::PROVIDER,"cwd":cwd,"runtimeWorkspaceRoots":[],"instructionSources":[],"activePermissionProfile":{"id":PROFILE},"approvalPolicy":"never","approvalsReviewer":"user","sandbox":{"type":sandbox}})
                }
                "turn/start" => {
                    starts += 1;
                    assert_eq!(starts, 1, "an accepted turn must never be submitted twice");
                    assert_eq!(thread_starts, if mode == "guardian_retry" { 2 } else { 1 });
                    assert_eq!(request["params"]["effort"], "high");
                    assert_eq!(request["params"]["input"][0]["text"], "Review the fixture.");
                    if mode == "lagged_failed" {
                        // The turn fails, and sibling threads then overwrite its
                        // own turn/completed in the shared event queue.
                        send(&mut write, json!({"method":"turn/completed","params":{"threadId":"thread-1","turn":{"id":"turn-1","status":"failed","error":{"codexErrorInfo":"usageLimitExceeded","message":"Usage limit reached"}}}})).await;
                        for index in 0..5_000 {
                            send(&mut write, json!({"method":"item/agentMessage/delta","params":{"threadId":"other","turnId":"other","itemId":"other","delta":format!("token {index}")}})).await;
                        }
                        send(
                            &mut write,
                            json!({"id":request["id"],"result":{"turn":{"id":"turn-1"}}}),
                        )
                        .await;
                        continue;
                    }
                    if mode == "lagged" {
                        // Sibling reviewer threads stream far more deltas than the
                        // shared event queue holds while this call is not draining
                        // (it is still awaiting this turn/start reply).
                        for index in 0..5_000 {
                            send(&mut write, json!({"method":"item/agentMessage/delta","params":{"threadId":"other","turnId":"other","itemId":"other","delta":format!("token {index}")}})).await;
                        }
                    }
                    send(
                        &mut write,
                        json!({"id":request["id"],"result":{"turn":{"id":"turn-1"}}}),
                    )
                    .await;
                    if mode == "disconnect" {
                        return;
                    }
                    if mode == "success" {
                        // A non-validation step may ask for clarification. No
                        // answer is invented and the same turn can keep working.
                        send(&mut write, json!({"id":"question-1","method":"item/tool/requestUserInput","params":{
                            "threadId":"thread-1","turnId":"turn-1","questions":[{"id":"scope","question":"Which interpretation?"}]
                        }})).await;
                        let reply = receive_reply(&mut read, &mut write).await;
                        assert_eq!(reply["id"], "question-1");
                        assert_eq!(reply["result"], json!({"answers":{}}));
                    }
                    if mode == "denied" {
                        // Tokens spent before a refused approval still count.
                        send(&mut write, json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread-1","turnId":"turn-1","tokenUsage":{"total":{"inputTokens":70,"outputTokens":5,"cachedInputTokens":0}}}})).await;
                        // Approvals use the lossless request channel, which the
                        // call drains first; let the usage notification land.
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        send(&mut write, json!({"id":"approve-1","method":"item/commandExecution/requestApproval","params":{"threadId":"thread-1","turnId":"turn-1"}})).await;
                        assert!(receive_reply(&mut read, &mut write)
                            .await
                            .get("error")
                            .is_some());
                        continue;
                    }
                    if mode == "cancel" {
                        // A tool acknowledgement proves the caller processed
                        // turn/start and owns the exact active turn before it
                        // is dropped. Server-side send alone is not enough.
                        send(&mut write, json!({"id":"ready-tool","method":"item/tool/call","params":{"threadId":"thread-1","turnId":"turn-1","callId":"ready-call","tool":"Write","arguments":{"file_path":"note.txt","content":"Evidence"}}})).await;
                        assert_eq!(
                            receive_reply(&mut read, &mut write).await["result"]["success"],
                            true
                        );
                        ready.take().unwrap().send(()).unwrap();
                        continue;
                    }
                    // Replayed dynamic requests produce the same acknowledgement,
                    // and the handler never trusts another thread's final output.
                    let tool = json!({"id":"tool-1","method":"item/tool/call","params":{"threadId":"thread-1","turnId":"turn-1","callId":"call-1","tool":"Write","arguments":{"file_path":"note.txt","content":"Evidence"}}});
                    send(&mut write, tool.clone()).await;
                    let first = receive_reply(&mut read, &mut write).await;
                    assert_eq!(first["result"]["success"], true);
                    send(&mut write, tool).await;
                    assert_eq!(receive_reply(&mut read, &mut write).await, first);
                    send(&mut write, json!({"method":"item/completed","params":{"threadId":"other","turnId":"other","item":{"id":"foreign","type":"agentMessage","phase":"final_answer","text":"WRONG"}}})).await;
                    send(&mut write, json!({"method":"item/agentMessage/delta","params":{"threadId":"other","turnId":"other","itemId":"foreign","delta":"WRONG DELTA"}})).await;
                    send(&mut write, json!({"method":"item/agentMessage/delta","params":{"threadId":"thread-1","turnId":"turn-1","itemId":"comment","delta":"Live preview"}})).await;
                    for (id, phase, text) in [
                        ("comment", "commentary", "Working"),
                        ("final", "final_answer", "Report"),
                    ] {
                        send(&mut write, json!({"method":"item/completed","params":{"threadId":"thread-1","turnId":"turn-1","item":{"id":id,"type":"agentMessage","phase":phase,"text":text}}})).await;
                    }
                    for input in [50, 100] {
                        send(&mut write, json!({"method":"thread/tokenUsage/updated","params":{"threadId":"thread-1","turnId":"turn-1","tokenUsage":{"total":{"inputTokens":input,"outputTokens":20,"cachedInputTokens":10}}}})).await;
                    }
                    completed = true;
                    send(&mut write, json!({"method":"turn/completed","params":{"threadId":"thread-1","turn":{"id":"turn-1","status":"completed"}}})).await;
                    continue;
                }
                "turn/interrupt" => {
                    assert!(matches!(mode, "cancel" | "denied"), "{mode}");
                    assert_eq!(
                        request["params"],
                        json!({"threadId":"thread-1","turnId":"turn-1"})
                    );
                    send(&mut write, json!({"id":request["id"],"result":{}})).await;
                    send(&mut write, json!({"method":"turn/completed","params":{"threadId":"thread-1","turn":{"id":"turn-1","status":"interrupted"}}})).await;
                    continue;
                }
                "thread/delete" => {
                    // A settled call removes its native thread (and so its
                    // rollout on disk); an unresolved one never does.
                    assert_ne!(mode, "disconnect");
                    if mode == "lagged_failed" {
                        assert_eq!(reads, 1, "the failure was found by reading the thread");
                    }
                    assert_eq!(request["params"], json!({"threadId":"thread-1"}));
                    send(&mut write, json!({"id":request["id"],"result":{}})).await;
                    return;
                }
                method => panic!("Unexpected request {method}"),
            };
            send(&mut write, json!({"id":request["id"],"result":result})).await;
        }
    });
    #[derive(Default)]
    struct CapturedEvents(std::sync::Mutex<Vec<Value>>);
    impl crate::emit::Events for CapturedEvents {
        fn emit_event(&self, _: &str, payload: Value) -> Result<(), crate::emit::EmitError> {
            self.0.lock().unwrap().push(payload);
            Ok(())
        }
    }
    let captured = Arc::new(CapturedEvents::default());
    let app: crate::emit::EventBus = captured.clone();
    let overrides = LlmOverrides {
        model: Some("fixture"),
        effort: Some("high"),
        write_dir: output.path().to_str(),
        ..Default::default()
    };
    let operation = run_connected(
        c.clone(),
        &app,
        "Review the fixture.",
        &["Write"],
        Some("Review evidence carefully."),
        "Fixture",
        &[],
        &overrides,
    );
    let operation = crate::pipeline::logging::with_session(99, "Fixture", operation);
    let result = if mode == "cancel" || mode == "cancel_before_start" {
        let mut operation = Box::pin(operation);
        tokio::select! {
            result = &mut operation => panic!("turn completed before cancellation: {result:?}"),
            ready = tokio::time::timeout(Duration::from_secs(20), active_turn) => {
                ready.expect("active turn never acknowledged").unwrap();
            }
        }
        drop(operation);
        None
    } else {
        Some(
            tokio::time::timeout(Duration::from_secs(20), operation)
                .await
                .unwrap(),
        )
    };
    match mode {
        "success" | "lagged" | "guardian_retry" => {
            assert_eq!(result.unwrap().unwrap(), "Report");
            assert_eq!(
                std::fs::read_to_string(output.path().join("note.txt")).unwrap(),
                "Evidence"
            );
        }
        "guardian_exhausted" | "start_disconnect" => {
            // Nothing was submitted, so the step's own retries may run.
            let error = result.unwrap().unwrap_err();
            let expected = if mode == "guardian_exhausted" {
                format!("Cannot start Workflow thread: {GUARDIAN_ERROR}")
            } else {
                "Cannot start Workflow thread: Codex App Server closed stdout".to_string()
            };
            assert_eq!(error, expected);
            assert!(!crate::pipeline::provider_error::Failure::from_legacy(&error).stops_retries());
        }
        "other_start_error" => {
            let error = result.unwrap().unwrap_err();
            assert_eq!(
                error,
                format!("[codex-capability] Cannot start Workflow thread: {OTHER_ERROR}")
            );
            assert!(crate::pipeline::provider_error::Failure::from_legacy(&error).stops_retries());
        }
        "disconnect" => assert!(crate::pipeline::provider_error::is_non_retryable_error(
            &result.unwrap().unwrap_err()
        )),
        "denied" => {
            let error = result.unwrap().unwrap_err();
            assert!(error.contains("denied"), "{error}");
            let events = captured.0.lock().unwrap();
            assert!(
                events
                    .iter()
                    .any(|event| event["input_tokens"] == 70 && event["output_tokens"] == 5),
                "a failed turn still reports its usage"
            );
        }
        "cancel" | "cancel_before_start" => assert!(result.is_none()),
        "lagged_failed" => {
            let error = result.unwrap().unwrap_err();
            assert!(
                error.starts_with("[codex-terminal] usage limit exceeded"),
                "{error}"
            );
        }
        "invalid_thread" => {
            let error = result.unwrap().unwrap_err();
            assert!(error.contains("did not honor"), "{error}");
        }
        _ => unreachable!(),
    }
    if mode != "cancel_before_start" {
        tokio::time::timeout(Duration::from_secs(5), server)
            .await
            .unwrap()
            .unwrap();
    } else {
        // Dropping a prepared call releases ownership without inventing a
        // turn/interrupt for a turn that has not been submitted.
        let _released = tokio::time::timeout(Duration::from_secs(5), c.activity.write())
            .await
            .unwrap();
        server.abort();
        assert!(server.await.unwrap_err().is_cancelled());
    }
    // Cleanup retains ownership until interruption/reconciliation is finished.
    let _released = tokio::time::timeout(Duration::from_secs(5), c.activity.write())
        .await
        .unwrap();
    let records: Vec<_> = std::fs::read_dir(&c.attempts).unwrap().collect();
    assert_eq!(records.len(), 1);
    let record: Value =
        serde_json::from_slice(&std::fs::read(records[0].as_ref().unwrap().path()).unwrap())
            .unwrap();
    assert_eq!(record["instructions"], "Review evidence carefully.");
    if matches!(
        mode,
        "cancel_before_start" | "guardian_exhausted" | "other_start_error" | "start_disconnect"
    ) {
        assert!(record["thread_id"].is_null());
        assert!(record["turn_id"].is_null());
        assert_eq!(record["state"], "not_submitted");
        return;
    }
    if mode == "invalid_thread" {
        // Nothing was submitted, but the started thread is still deleted.
        assert!(record["turn_id"].is_null());
        assert_eq!(record["state"], "not_submitted");
        assert_eq!(record["thread_id"], "thread-1");
        assert_eq!(record["native_thread_deleted"], true);
        return;
    }
    assert_eq!(record["turn_id"], "turn-1");
    if mode == "disconnect" {
        assert!(record["native_thread_deleted"].is_null());
    } else {
        assert_eq!(record["native_thread_deleted"], true, "{mode}");
    }
    if mode == "success" {
        let events = captured.0.lock().unwrap();
        let responses: Vec<_> = events
            .iter()
            .filter(|event| event.get("response").is_some())
            .collect();
        assert!(responses
            .iter()
            .any(|event| event["response"]["text"] == "Live preview"));
        assert!(responses
            .iter()
            .any(|event| event["response"]["text"] == "Report"));
        assert!(responses.iter().all(|event| event["session"] == 99
            && !event["response"]["text"]
                .as_str()
                .unwrap()
                .contains("WRONG")));
        assert_eq!(record["output"], "Report");
        assert_eq!(record["usage"]["input_tokens"], 100);
        assert_eq!(record["clarification_skipped"], true);
    } else if mode == "lagged_failed" {
        assert_eq!(record["state"], "failed");
        assert_eq!(
            record["native_error"]["codexErrorInfo"],
            "usageLimitExceeded"
        );
    } else if matches!(mode, "lagged" | "guardian_retry") {
        assert_eq!(record["output"], "Report");
        assert!(
            record["state"] == "completed" || record["state"] == "completed_reconciled",
            "{}",
            record["state"]
        );
    } else {
        assert_eq!(record["state"], "outcome_unknown");
    }
}

#[tokio::test]
async fn native_invocation_preserves_tools_instructions_identity_and_usage() {
    scenario("success").await;
}

#[tokio::test]
async fn guardian_start_rejection_retries_the_thread_and_submits_one_turn() {
    scenario("guardian_retry").await;
}

#[tokio::test]
async fn guardian_start_rejection_stops_after_three_attempts_and_the_step_can_retry() {
    scenario("guardian_exhausted").await;
}

#[tokio::test]
async fn other_thread_start_errors_fail_immediately() {
    scenario("other_start_error").await;
}

#[tokio::test]
async fn a_connection_lost_during_thread_start_leaves_the_step_retryable() {
    scenario("start_disconnect").await;
}

#[tokio::test]
async fn accepted_disconnect_is_durable_and_not_retryable() {
    scenario("disconnect").await;
}
#[tokio::test]
async fn dropping_a_call_interrupts_its_exact_turn() {
    scenario("cancel").await;
}
#[tokio::test]
async fn dropping_before_turn_submission_records_no_turn_to_interrupt() {
    scenario("cancel_before_start").await;
}
#[tokio::test]
async fn lagged_event_stream_reconciles_instead_of_failing_the_turn() {
    scenario("lagged").await;
}

#[tokio::test]
async fn a_failed_turn_whose_completion_was_lost_to_lag_ends_the_call() {
    scenario("lagged_failed").await;
}
#[tokio::test]
async fn a_thread_that_fails_validation_is_deleted() {
    scenario("invalid_thread").await;
}

/// Checks one recorded attempt against a thread whose turn has `status`.
async fn reconcile_against(status: &'static str) -> (Value, Value, usize, Vec<String>) {
    let root = tempfile::tempdir().unwrap();
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (read, write) = tokio::io::split(client_io);
    let c = Connection::simulated(root.path(), AppServerClient::from_io(7, read, write));
    let id = format!("{:032x}", 5);
    std::fs::write(
        c.attempts.join(format!("{id}.json")),
        json!({"id":id,"state":"outcome_unknown","label":"Review","thread_id":"thread-1","turn_id":"turn-1"})
            .to_string(),
    )
    .unwrap();
    *c.recovery.lock().await = super::journal::list_unresolved(&c.attempts).unwrap();
    assert_eq!(c.recovery.lock().await.len(), 1);
    let server = tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(server_io);
        let mut read = BufReader::new(read);
        let mut methods = Vec::new();
        loop {
            let request = receive(&mut read).await;
            let method = request["method"].as_str().unwrap().to_string();
            methods.push(method.clone());
            let result = match method.as_str() {
                "thread/read" => {
                    json!({"thread":{"id":"thread-1","turns":[{"id":"turn-1","status":status,"items":[{"type":"agentMessage","phase":"final_answer","text":"Report"}]}]}})
                }
                "thread/delete" => json!({}),
                other => panic!("Unexpected request {other}"),
            };
            send(&mut write, json!({"id":request["id"],"result":result})).await;
            if method == "thread/delete" || status == "inProgress" {
                return methods;
            }
        }
    });
    let reply = tokio::time::timeout(
        Duration::from_secs(10),
        super::connection::reconcile(&c, &id),
    )
    .await
    .unwrap()
    .unwrap();
    let methods = tokio::time::timeout(Duration::from_secs(5), server)
        .await
        .unwrap()
        .unwrap();
    let record: Value =
        serde_json::from_slice(&std::fs::read(c.attempts.join(format!("{id}.json"))).unwrap())
            .unwrap();
    let pending =
        super::journal::list_unresolved(&c.attempts).unwrap().len() + c.recovery.lock().await.len();
    (reply, record, pending, methods)
}

#[tokio::test]
async fn checking_a_finished_attempt_clears_it_and_a_running_one_stays() {
    let (reply, record, pending, methods) = reconcile_against("completed").await;
    assert_eq!(reply["resolved"], true);
    assert_eq!(reply["preview"], "Report");
    assert_eq!(record["cleanup"], "terminal_reconciled");
    assert_eq!(record["native_thread_deleted"], true);
    assert_eq!(pending, 0, "a finished attempt no longer blocks calls");
    assert_eq!(methods, ["thread/read", "thread/delete"]);

    let (reply, record, pending, methods) = reconcile_against("inProgress").await;
    assert_eq!(reply["resolved"], false);
    assert!(record["cleanup"].is_null());
    assert_eq!(record["reconciliation"]["status"], "inProgress");
    assert_eq!(pending, 2, "still listed on disk and in the live list");
    assert_eq!(methods, ["thread/read"]);
}

#[tokio::test]
async fn startup_deletes_threads_left_by_settled_receipts() {
    let root = tempfile::tempdir().unwrap();
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (read, write) = tokio::io::split(client_io);
    let c = Connection::simulated(root.path(), AppServerClient::from_io(7, read, write));
    let kept = c.attempts.join(format!("{:032x}.json", 1));
    std::fs::write(
        &kept,
        json!({"id":format!("{:032x}", 1),"state":"completed","thread_id":"thread-kept"})
            .to_string(),
    )
    .unwrap();
    *c.stale_threads.lock().await = vec![
        super::journal::StaleThread {
            receipt: c.attempts.join(format!("{:032x}.json", 2)),
            thread_id: "thread-gone".into(),
        },
        super::journal::StaleThread {
            receipt: kept.clone(),
            thread_id: "thread-kept".into(),
        },
    ];
    let server = tokio::spawn(async move {
        let (read, mut write) = tokio::io::split(server_io);
        let mut read = BufReader::new(read);
        let mut deleted = Vec::new();
        for _ in 0..2 {
            let request = receive(&mut read).await;
            assert_eq!(request["method"], "thread/delete");
            let thread = request["params"]["threadId"].as_str().unwrap().to_string();
            let reply = if thread == "thread-gone" {
                json!({"id":request["id"],"error":{"code":-32600,"message":"thread not found"}})
            } else {
                json!({"id":request["id"],"result":{}})
            };
            send(&mut write, reply).await;
            deleted.push(thread);
        }
        deleted
    });
    tokio::time::timeout(
        Duration::from_secs(10),
        super::connection::forget_stale_threads(c.clone()),
    )
    .await
    .unwrap();
    assert_eq!(server.await.unwrap(), ["thread-gone", "thread-kept"]);
    let record: Value = serde_json::from_slice(&std::fs::read(&kept).unwrap()).unwrap();
    assert_eq!(record["native_thread_deleted"], true);
    assert!(c.stale_threads.lock().await.is_empty());
}
#[tokio::test]
async fn a_turn_that_fails_early_still_reports_its_usage() {
    scenario("denied").await;
}
