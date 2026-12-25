//! What a finished turn keeps as its answer, and what is saved when it is stopped.
use super::*;

#[test]
fn success_marks_only_the_last_answer_final_without_duplicate_transcript_items() {
    for with_assistant in [true, false] {
        let f = fixture();
        let bound = f
            .store
            .bind_session(&f.session, CLAUDE_NAMESPACE, "claude-thread")
            .unwrap();
        f.store
            .record_turn_submission(&bound.id, "submission", "claude-turn")
            .unwrap();
        let turn = turn("claude-thread", "claude-turn", &bound.id);
        let mut answers = crate::workbench::claude::answers::Answers::default();
        let answer = r#"{"summary":"The calibrated result"}"#;
        let mut frames = Vec::new();
        if with_assistant {
            frames.push(json!({"type":"assistant","message":{"content":[{"type":"text","text":"Checking the source"},{"type":"tool_use","name":"project_read"}]}}));
            frames.push(json!({"type":"assistant","parent_tool_use_id":"child","message":{"content":[{"type":"text","text":"Child output"}]}}));
            frames.push(
                json!({"type":"assistant","message":{"content":[{"type":"text","text":answer}]}}),
            );
        }
        frames.push(json!({"type":"result","is_error":false,"subtype":"success","result":answer}));
        for frame in frames {
            for event in answers.observe(&frame, &turn, true) {
                f.store.project_event(&bound.id, &event).unwrap();
                f.store.project_event(&bound.id, &event).unwrap();
            }
        }
        assert!(answers.final_received);
        let outcome = super::super::super::tasks::outcome(&f.store, &f.session, "submission")
            .unwrap()
            .unwrap();
        assert_eq!(outcome["finalText"], answer);
        let snapshot = f.store.conversation_snapshot(&f.session).unwrap();
        assert_eq!(snapshot.items.len(), if with_assistant { 2 } else { 1 });
        assert!(snapshot.items.iter().all(|item| item.is_final));
        assert!(!outcome["text"].as_str().unwrap().contains("Child output"));
    }
}

#[test]
fn failed_claude_result_never_promotes_partial_json_to_a_final_answer() {
    let f = fixture();
    let bound = f
        .store
        .bind_session(&f.session, CLAUDE_NAMESPACE, "claude-thread")
        .unwrap();
    f.store
        .record_turn_submission(&bound.id, "submission", "claude-turn")
        .unwrap();
    let turn = turn("claude-thread", "claude-turn", &bound.id);
    let mut answers = crate::workbench::claude::answers::Answers::default();
    assert_eq!(answers.stream_index(), 0);
    for frame in [
        json!({"type":"assistant","message":{"content":[{"type":"text","text":"{partial"}]}}),
        json!({"type":"result","is_error":true,"subtype":"error_max_turns","result":"limit reached"}),
    ] {
        for event in answers.observe(&frame, &turn, true) {
            f.store.project_event(&bound.id, &event).unwrap();
        }
    }
    let outcome = super::super::super::tasks::outcome(&f.store, &f.session, "submission")
        .unwrap()
        .unwrap();
    assert!(outcome["finalText"].is_null());
    assert_eq!(outcome["text"], "{partial");
    assert!(!answers.final_received);
}

#[cfg(unix)]
async fn stopped_turn(label: &str, script: &str, frames: usize) -> Vec<Value> {
    use std::time::Duration;
    let mut process = fake_cli(script);
    let turn = recorded_turn(label);
    let (cancel, receiver) = watch::channel(false);
    let events = super::super::super::turn_loop::RecordedEvents::default();
    let prompt = "Draft it";
    let clock = super::super::super::turn_loop::ModelClock::new(
        Duration::from_secs(30),
        Duration::from_secs(30),
    );
    let run = transport::drive(
        &mut process,
        transport::Drive {
            app: &events,
            turn: &turn,
            prompt,
            specs: Vec::new(),
            clock,
            cancel: receiver,
        },
    );
    let stop = async {
        // The turn's start, then what the script streams.
        while events.events.lock().unwrap().len() < frames {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        cancel.send(true).unwrap();
    };
    let (result, ()) =
        tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(run, stop) })
            .await
            .unwrap();
    process.stop().await;
    assert_eq!(result, Err("interrupted".to_string()));
    turn.save_unfinished(&events).await;
    let items = run_store({
        let binding = turn.binding.clone();
        move |store| {
            let connection = store.connection()?;
            let mut statement = connection
                .prepare(
                    "SELECT payload_json FROM transcript_items WHERE binding_id=?1 AND is_final=1",
                )
                .unwrap();
            let rows = statement
                .query_map([binding], |row| row.get::<_, String>(0))
                .unwrap()
                .map(|row| serde_json::from_str(&row.unwrap()).unwrap())
                .collect::<Vec<Value>>();
            Ok(rows)
        }
    })
    .await
    .unwrap();
    items
}

#[cfg(unix)]
#[tokio::test]
async fn stop_between_deltas_and_the_assistant_frame_keeps_the_text() {
    let delta = |text: &str| {
        format!(
            "printf '%s\\n' '{}'",
            json!({"type":"stream_event","parent_tool_use_id":null,"event":{"delta":{"text":text}}})
        )
    };
    let script = format!("{}\n{}\nsleep 30", delta("Half of "), delta("an answer"));
    let items = stopped_turn("stopped-deltas", &script, 3).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["text"], "Half of an answer");
    assert_eq!(items[0]["phase"], "incomplete");
    assert_eq!(items[0]["runtime"], "claude");
}

#[cfg(unix)]
#[tokio::test]
async fn stop_after_an_open_assistant_item_finishes_it_once() {
    let frame = json!({"type":"assistant","parent_tool_use_id":null,"message":{"content":[{"type":"text","text":"A whole paragraph"}]}});
    let script = format!("printf '%s\\n' '{frame}'\nsleep 30");
    let items = stopped_turn("stopped-item", &script, 2).await;
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0]["text"], "A whole paragraph");
    assert_eq!(items[0]["phase"], "incomplete");
}

#[cfg(unix)]
#[tokio::test]
async fn stop_before_the_worker_writes_keeps_the_saved_message() {
    let turn = recorded_turn("stopped-first");
    let events = super::super::super::turn_loop::RecordedEvents::default();
    turn.item(&events, "user", "userMessage", "Keep this message")
        .await
        .unwrap();
    let mut process = fake_cli("sleep 30");
    let (cancel, receiver) = watch::channel(false);
    cancel.send(true).unwrap();
    let result = transport::drive(
        &mut process,
        transport::Drive {
            app: &events,
            turn: &turn,
            prompt: "Keep this message",
            specs: Vec::new(),
            clock: transport::turn_clock(),
            cancel: receiver,
        },
    )
    .await;
    process.stop().await;
    assert_eq!(result, Err("interrupted".to_string()));
    let thread = turn.thread.clone();
    let snapshot = run_store(move |store| {
        let session = store
            .session_for_thread(CLAUDE_NAMESPACE, &thread)?
            .unwrap();
        store.conversation_snapshot(&session)
    })
    .await
    .unwrap();
    let saved = snapshot
        .items
        .iter()
        .filter(|item| item.item_kind == "userMessage")
        .count();
    assert_eq!(saved, 1);
}

#[test]
fn a_tool_request_over_the_limit_asks_for_a_closing_answer() {
    let call = json!({"request_id":"7","request":{"subtype":"mcp_message","server_name":"pipeline",
        "message":{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"project_read"}}}});
    let refused = transport::over_limit(&call).unwrap();
    assert_eq!(refused["response"]["request_id"], "7");
    let result = &refused["response"]["response"]["mcp_response"]["result"];
    assert_eq!(result["isError"], true);
    assert!(result["content"][0]["text"]
        .as_str()
        .unwrap()
        .contains("what remains"));
    let approval = json!({"request_id":"8","request":{"subtype":"can_use_tool"}});
    let refused = transport::over_limit(&approval).unwrap();
    assert_eq!(refused["response"]["response"]["behavior"], "deny");
    // The handshake is not a tool.
    let list = json!({"request_id":"9","request":{"subtype":"mcp_message","message":{"method":"tools/list"}}});
    assert!(transport::over_limit(&list).is_none());
}
