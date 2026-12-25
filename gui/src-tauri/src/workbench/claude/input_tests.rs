//! Messages added while a Claude turn runs. Each script is a stand-in CLI that
//! writes the frames the real one does in that situation.
use super::tests::{fake_cli, recorded_turn};
use super::*;
use crate::workbench::turn_loop::{ModelClock, RecordedEvents};
use serde_json::Value;
use std::time::Duration;
use tokio::sync::watch;

/// Shell helpers: `say TEXT`, `result TEXT`, `state STATE`, and `added`, which
/// waits for the added message and keeps its ID.
const HELPERS: &str = r#"
say() { printf '{"type":"assistant","message":{"content":[{"type":"text","text":"%s"}]}}\n' "$1"; }
result() { printf '{"type":"result","is_error":false,"subtype":"success","result":"%s","queued_turn_count":0}\n' "$1"; }
state() { printf '{"type":"command_lifecycle","command_uuid":"%s","state":"%s"}\n' "$id" "$1"; }
added() { read -r line; id=$(printf '%s' "$line" | sed 's/.*"uuid":"\([^"]*\)".*/\1/'); state queued; }
"#;

struct Outcome {
    result: Result<(), String>,
    /// Each saved message: its kind, text, and phase.
    messages: Vec<(String, String, String)>,
    /// What a message added after the turn is told.
    late: Result<String, String>,
}

async fn drive(label: &str, script: &str, supported: bool) -> (Outcome, Result<(), String>) {
    let mut process = fake_cli(&format!("{HELPERS}\n{script}"));
    if supported {
        process
            .input
            .initialized(&json!({"capabilities":["msg_lifecycle_v1"]}))
            .await;
    }
    let turn = recorded_turn(label);
    let events = RecordedEvents::default();
    let prompt = "Run the regressions";
    let (_cancel, receiver) = watch::channel(false);
    let input = process.input.clone();
    let add = async {
        while events.events.lock().unwrap().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let id = input.add("Also check table 2.").await?;
        Added {
            turn: turn.clone(),
            suffix: format!("user-{id}"),
            text: "Also check table 2.".into(),
        }
        .record(&events)
        .await
    };
    let clock = ModelClock::new(Duration::from_secs(10), Duration::from_secs(10));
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
    let (result, sent) = tokio::join!(run, add);
    let late = input.add("Too late").await;
    process.stop().await;
    let binding = turn.binding.clone();
    let messages = run_store(move |store| {
        let connection = store.connection()?;
        let mut statement = connection
            .prepare("SELECT item_kind,payload_json FROM transcript_items WHERE binding_id=?1 ORDER BY created_at,rowid")
            .unwrap();
        let rows = statement
            .query_map([binding], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .unwrap()
            .map(|row| {
                let (kind, payload) = row.unwrap();
                let payload: Value = serde_json::from_str(&payload).unwrap();
                let field = |name: &str| payload[name].as_str().unwrap_or_default().to_owned();
                (kind, field("text"), field("phase"))
            })
            .collect();
        Ok(rows)
    })
    .await
    .unwrap();
    (
        Outcome {
            result,
            messages,
            late,
        },
        sent,
    )
}

fn message(kind: &str, text: &str, phase: &str) -> (String, String, String) {
    (kind.into(), text.into(), phase.into())
}

#[tokio::test]
async fn a_message_read_during_the_turn_is_answered_by_its_one_result() {
    let (outcome, sent) = drive(
        "added-in-time",
        "added; state started; say Both; state completed; result Both",
        true,
    )
    .await;
    assert_eq!((outcome.result, sent), (Ok(()), Ok(())));
    let mut messages = outcome.messages;
    messages.sort();
    assert_eq!(
        messages,
        [
            message("agentMessage", "Both", "final_answer"),
            message("userMessage", "Also check table 2.", ""),
        ]
    );
}

#[tokio::test]
async fn a_message_too_late_for_the_answer_keeps_the_turn_open_for_its_own() {
    // `queued_turn_count` is 0 here, as it is in the real CLI's result.
    let (outcome, sent) = drive(
        "added-late",
        "added; say First; result First; state started; say Second; result Second; state completed",
        true,
    )
    .await;
    assert_eq!((outcome.result, sent), (Ok(()), Ok(())));
    let answers: Vec<_> = outcome
        .messages
        .into_iter()
        .filter(|(kind, ..)| kind == "agentMessage")
        .collect();
    assert_eq!(
        answers,
        [
            message("agentMessage", "First", "commentary"),
            message("agentMessage", "Second", "final_answer"),
        ]
    );
    // The turn is over, so a later message stays in the queue.
    assert!(outcome.late.unwrap_err().contains("already finished"));
}

#[tokio::test]
async fn a_message_claude_drops_does_not_hold_the_turn_open() {
    let (outcome, _) = drive(
        "added-dropped",
        "added; say First; result First; state cancelled; sleep 30",
        true,
    )
    .await;
    assert_eq!(outcome.result, Ok(()));
}

#[tokio::test]
async fn an_older_claude_code_is_not_sent_a_message_it_cannot_report_on() {
    let (outcome, sent) = drive(
        "added-unsupported",
        "sleep 0.2; say Done; result Done",
        false,
    )
    .await;
    assert_eq!(outcome.result, Ok(()));
    assert!(sent.unwrap_err().contains("Update Claude Code"));
    assert_eq!(
        outcome.messages,
        [message("agentMessage", "Done", "final_answer")]
    );
}

/// The real CLI's result when Automatic review could not check a command.
#[tokio::test]
async fn an_answer_with_unchecked_actions_is_still_an_answer() {
    let result = |denied: &str| {
        format!(
            r#"sleep 0.2; printf '%s\n' '{{"type":"result","is_error":true,"subtype":"success","terminal_reason":"completed","result":"The build is blocked.","errors":["Auto mode could not check some actions"],"permission_denials":[{denied}]}}'"#
        )
    };
    let unchecked = result(r#"{"tool_name":"Bash","auto_mode_unchecked":"no_verdict"}"#);
    let (outcome, _) = drive("unchecked-answer", &unchecked, false).await;
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(
        outcome.messages,
        [message(
            "agentMessage",
            "The build is blocked.",
            "final_answer"
        )]
    );
    // An API error arrives the same way, without an unchecked action.
    let (outcome, _) = drive("api-error", &result(""), false).await;
    assert_eq!(outcome.result, Err("The build is blocked.".into()));
}

/// Past the limit a tool is refused, and the answer Claude then gives is not
/// marked as a finished one, which is how an automation tells them apart.
#[tokio::test]
async fn an_answer_after_a_refused_tool_is_saved_as_incomplete() {
    // The replies are drained rather than read one by one.
    let ask = r#"ask() { printf '{"type":"control_request","request_id":"%s","request":{"subtype":"mcp_message","server_name":"pipeline","message":{"jsonrpc":"2.0","id":1,"method":"%s"}}}\n' "$1" "$2"; }"#;
    let (outcome, _) = drive(
        "cut-off",
        &format!(
            "{ask}\nexec 3<&0; cat <&3 >/dev/null & n=0; while [ $n -lt 400 ]; do n=$((n+1)); ask $n tools/list; done; ask 401 tools/call; say Partly; result Partly; sleep 30"
        ),
        false,
    )
    .await;
    assert_eq!(outcome.result, Ok(()));
    assert_eq!(
        outcome.messages,
        [message("agentMessage", "Partly", "incomplete")]
    );
}
