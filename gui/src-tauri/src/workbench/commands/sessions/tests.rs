use super::*;
use crate::workbench::runtime::{conversation_available, finish_local_turn};
use crate::workbench::store::{DeleteSessionRequest, MoveSessionRequest};
use serde_json::json;

#[test]
fn new_conversations_copy_a_chosen_default_only() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".into(),
        default_model: "opus".into(),
        default_effort: "high".into(),
        ..Default::default()
    };
    assert_eq!(default_session_overrides(&settings).unwrap(), None);

    let chosen = crate::settings::Settings {
        default_model_chosen: true,
        ..settings
    };
    assert_eq!(
        default_session_overrides(&chosen).unwrap(),
        Some(json!({"runtime":"claude","model":"opus","effort":"high"}))
    );

    let api = crate::settings::Settings {
        claude_access_mode: "api".into(),
        ..chosen.clone()
    };
    assert_eq!(
        default_session_overrides(&api).unwrap().unwrap()["runtime"],
        "anthropic-api"
    );

    // The conversation picker sets a thinking level only for a chosen model.
    let automatic = crate::settings::Settings {
        default_model: String::new(),
        ..chosen
    };
    assert_eq!(
        default_session_overrides(&automatic).unwrap(),
        Some(json!({"runtime":"claude"}))
    );
}

#[tokio::test]
async fn a_running_response_refuses_delete_and_move_in_conversation_terms() {
    let _turn = crate::test_support::exclusive_turn_state().await;
    crate::workbench::runtime::turns::run_test_turn(
        "busy-conversation",
        31,
        "busy-thread",
        "busy-turn",
    );
    let delete = workbench_delete_session(DeleteSessionRequest {
        session_id: "busy-conversation".into(),
        operation_id: "delete-refused".into(),
    })
    .await
    .unwrap_err();
    let moved = workbench_move_session(MoveSessionRequest {
        session_id: "busy-conversation".into(),
        expected_revision: 1,
        workspace_id: None,
        operation_id: "move-refused".into(),
    })
    .await
    .unwrap_err();
    for error in [delete, moved] {
        assert_eq!(error.code, "storage_conflict");
        assert!(error.message.contains("response is still running"));
        assert!(!error.message.contains("private storage"));
    }
    // Another conversation is not held up: it gets past the turn check and is
    // refused only because it does not exist.
    let elsewhere = workbench_delete_session(DeleteSessionRequest {
        session_id: "idle-conversation".into(),
        operation_id: "delete-elsewhere".into(),
    })
    .await
    .err()
    .map(|error| error.message);
    assert!(!elsewhere
        .unwrap_or_default()
        .contains("response is still running"));
    finish_local_turn(31, "busy-thread", "busy-turn");
    assert!(conversation_available("busy-conversation"));
}
