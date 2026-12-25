use super::*;
use crate::workbench::runtime::codex::test_server::{
    codex_conversation, fake_app_server, methods, turn_state,
};
use crate::workbench::runtime::finish_local_turn;
use serde_json::json;

#[tokio::test]
async fn an_open_turn_nothing_owns_closes_under_any_harness_or_selected_connection() {
    let _turn = crate::test_support::exclusive_turn_state().await;
    let store = crate::test_support::disposable_workspace();

    // No harness in common and no reachable thread, as after an update.
    let (session, binding) = codex_conversation(&store, "stale", Some("turn-stale"));
    store
        .set_binding_harness(&binding.id, &"a".repeat(64), &[])
        .unwrap();
    close_abandoned_turns(None, binding).await.unwrap();
    assert_eq!(
        turn_state(&store, &session, "turn-stale"),
        ("interrupted".to_string(), true)
    );
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert!(snapshot.turns.iter().all(|turn| turn.terminal_at.is_some()));

    // Reachable history that no longer lists the turn.
    let (session, binding) = codex_conversation(&store, "absent", Some("turn-absent"));
    let (supervisor, requests) = fake_app_server("/", |_| Ok(json!({"data":[],"nextCursor":null})));
    close_abandoned_turns(Some(&supervisor), binding)
        .await
        .unwrap();
    assert_eq!(methods(&requests), ["thread/turns/list"]);
    assert_eq!(
        turn_state(&store, &session, "turn-absent"),
        ("interrupted".to_string(), true)
    );

    // Reachable history that recorded a real ending keeps that ending.
    let (session, binding) = codex_conversation(&store, "ended", Some("turn-ended"));
    let (supervisor, _) = fake_app_server("/", |_| {
        Ok(json!({"data":[{"id":"turn-ended","status":"completed","items":[]}],"nextCursor":null}))
    });
    close_abandoned_turns(Some(&supervisor), binding)
        .await
        .unwrap();
    assert_eq!(
        turn_state(&store, &session, "turn-ended"),
        ("completed".to_string(), true)
    );
}

#[tokio::test]
async fn an_open_turn_with_a_live_owner_is_left_running() {
    let _turn = crate::test_support::exclusive_turn_state().await;
    let store = crate::test_support::disposable_workspace();
    let (session, binding) = codex_conversation(&store, "owned", Some("turn-owned"));
    let thread = binding.provider_thread_id.clone();
    crate::workbench::runtime::turns::run_test_turn(&session, 11, &thread, "turn-owned");
    close_abandoned_turns(None, binding.clone()).await.unwrap();
    assert!(!turn_state(&store, &session, "turn-owned").1);
    finish_local_turn(11, &thread, "turn-owned");
    close_abandoned_turns(None, binding).await.unwrap();
    assert!(turn_state(&store, &session, "turn-owned").1);
}
