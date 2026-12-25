use super::super::CLAUDE_NAMESPACE;
use super::*;
use crate::workbench::runtime::tool_calls::tests::{assert_told, unreadable_run};
use crate::workbench::turn_loop::RecordedEvents;

#[tokio::test]
async fn claude_is_told_that_a_finished_run_cannot_be_read() {
    let (thread, id) = ("claude-thread-lost-run", "claude-turn-lost-run");
    let call = format!("claude-{}", crate::sha256::hex(format!("{id}:7")));
    let run = unreadable_run("claude", CLAUDE_NAMESPACE, thread, id, &call);
    let turn = super::super::tests::turn(thread, id, &run.binding);
    let request = json!({"server_name":"pipeline","message":{"id":7,"method":"tools/call",
        "params":{"name":"workbench_research_run","arguments":{"command":"Analysis"}}}});
    let events = RecordedEvents::default();
    // An error here would end the turn.
    let reply = message(&request, &run.specs, Some((&turn, &events)))
        .await
        .unwrap();
    let result = &reply["mcp_response"]["result"];
    assert_eq!(result["isError"], true);
    assert_told(result["content"][0]["text"].as_str().unwrap(), &run);
}
