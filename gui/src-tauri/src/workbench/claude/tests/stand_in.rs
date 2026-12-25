//! Turns run against a stand-in program: time and size limits.
use super::*;

#[cfg(unix)]
async fn drive_fake_cli(label: &str, script: &str, model_limit: u64) -> Result<(), String> {
    use std::time::Duration;
    let mut process = fake_cli(script);
    let (_cancel, receiver) = watch::channel(false);
    let result = transport::drive(
        &mut process,
        transport::Drive {
            app: &super::super::super::turn_loop::RecordedEvents::default(),
            turn: &recorded_turn(label),
            prompt: "Run the regressions",
            specs: Vec::new(),
            clock: super::super::super::turn_loop::ModelClock::new(
                Duration::from_millis(model_limit),
                Duration::from_secs(30),
            ),
            cancel: receiver,
        },
    )
    .await;
    process.stop().await;
    result
}

/// A `user` frame of about `megabytes` MiB, as Claude Code echoes a tool result.
#[cfg(unix)]
fn large_echo(megabytes: usize) -> String {
    format!(
        r#"printf '{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"page","content":"'
head -c {} /dev/zero | tr '\0' a
printf '"}}]}}}}\n'
"#,
        megabytes * 1024 * 1024
    )
}

#[cfg(unix)]
#[tokio::test]
async fn an_echoed_page_image_does_not_end_the_turn() {
    // A page at the tool limit, base64 encoded and carried twice.
    let script = format!("{}{FINISH}", large_echo(15));
    assert_eq!(drive_fake_cli("large-echo", &script, 20_000).await, Ok(()));
}

#[cfg(unix)]
#[tokio::test]
async fn a_frame_over_the_limit_still_ends_the_turn() {
    let script = format!("{}{FINISH}", large_echo(17));
    let error = drive_fake_cli("oversized-frame", &script, 20_000)
        .await
        .unwrap_err();
    assert!(error.contains("frame limit"), "{error}");
}

/// Claude calls a Pipeline tool, reads the reply, and repeats it in a `user`
/// frame of `echo` bytes. `call` is the tool name the model used.
#[cfg(unix)]
fn tool_turn(call: &str, echo: usize) -> String {
    format!(
        r#"printf '%s\n' '{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"page","name":"{call}","input":{{}}}}]}}}}'
printf '%s\n' '{{"type":"control_request","request_id":"r1","request":{{"subtype":"mcp_message","server_name":"pipeline","message":{{"id":1,"method":"tools/call","params":{{"name":"absent","arguments":{{}}}}}}}}}}'
read reply
printf '{{"type":"user","message":{{"content":[{{"type":"tool_result","tool_use_id":"page","content":"'
head -c {echo} /dev/zero | tr '\0' a
printf '"}}]}}}}\n'
{FINISH}"#
    )
}

#[cfg(unix)]
async fn drive_with_budget(label: &str, script: &str, limit: usize) -> Result<(), String> {
    use std::time::Duration;
    let mut process = fake_cli(script);
    let (_cancel, receiver) = watch::channel(false);
    let result = transport::drive_within(
        &mut process,
        transport::Drive {
            app: &super::super::super::turn_loop::RecordedEvents::default(),
            turn: &recorded_turn(label),
            prompt: "Read the page",
            specs: Vec::new(),
            clock: super::super::super::turn_loop::ModelClock::new(
                Duration::from_secs(20),
                Duration::from_secs(20),
            ),
            cancel: receiver,
        },
        budget::OutputBudget::new(limit),
    )
    .await;
    process.stop().await;
    result
}

#[cfg(unix)]
#[tokio::test]
async fn a_repeated_tool_reply_does_not_spend_the_turn_s_budget() {
    let script = tool_turn("mcp__pipeline__absent", 3000);
    assert_eq!(drive_with_budget("echo", &script, 1024).await, Ok(()));
}

#[cfg(unix)]
#[tokio::test]
async fn a_result_pipeline_did_not_supply_still_spends_it() {
    let script = tool_turn("Bash", 3000);
    let error = drive_with_budget("native-result", &script, 1024)
        .await
        .unwrap_err();
    assert!(error.contains("output budget"), "{error}");
}

#[cfg(unix)]
const NATIVE_COMMAND: &str = r#"
printf '%s\n' '{"type":"assistant","message":{"content":[{"type":"tool_use","id":"bash-1","name":"Bash","input":{"command":"stata -b do models.do"}}]}}'
sleep 2
printf '%s\n' '{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"bash-1","content":"done"}]}}'
"#;

#[cfg(unix)]
const FINISH: &str = r#"
printf '%s\n' '{"type":"result","is_error":false,"subtype":"success","result":"The models ran."}'
"#;

#[cfg(unix)]
#[tokio::test]
async fn a_native_command_outlasting_the_model_limit_does_not_end_the_turn() {
    // Starting the program is model time too, and takes a while on a busy machine.
    let command = NATIVE_COMMAND.replace("sleep 2", "sleep 6");
    let script = format!("{command}{FINISH}");
    assert_eq!(drive_fake_cli("native-long", &script, 5000).await, Ok(()));
}

#[cfg(unix)]
#[tokio::test]
async fn silence_with_no_command_running_is_still_model_time() {
    let script = format!("sleep 5\n{FINISH}");
    let error = drive_fake_cli("model-silent", &script, 200)
        .await
        .unwrap_err();
    assert!(error.contains("60 minutes of model time"), "{error}");
    assert!(error.contains("commands"), "{error}");
}

#[cfg(unix)]
#[tokio::test]
async fn model_time_resumes_after_a_native_command_returns() {
    let script = format!("{NATIVE_COMMAND}sleep 5\n{FINISH}");
    let error = drive_fake_cli("model-after-command", &script, 1000)
        .await
        .unwrap_err();
    assert!(error.contains("model time"), "{error}");
}
