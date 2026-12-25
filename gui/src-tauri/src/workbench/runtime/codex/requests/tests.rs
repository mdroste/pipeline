use super::*;
use crate::workbench::runtime::ResolveServerRequest;
use serde_json::json;
use std::collections::HashMap;

#[test]
fn interactive_server_responses_are_method_scoped() {
    assert!(validate_server_response(
        "item/commandExecution/requestApproval",
        &json!({"decision":"accept"}),
    )
    .is_ok());
    assert!(validate_server_response(
        "item/tool/requestUserInput",
        &json!({"answers":{"choice":{"answers":["A"]}}}),
    )
    .is_ok());
    assert!(
        validate_server_response("item/fileChange/requestApproval", &json!({"answers":{}}),)
            .is_err()
    );
    assert!(validate_server_response("future/request", &json!({})).is_err());

    let pending = NormalizedEvent::ServerRequest {
        epoch: 7,
        request_id: json!("approval-1"),
        method: "item/fileChange/requestApproval".to_string(),
        params: json!({"threadId":"thread-1","turnId":"turn-1"}),
    };
    assert!(validate_pending_request(&pending, 7, "item/fileChange/requestApproval").is_ok());
    assert!(
        validate_pending_request(&pending, 7, "item/commandExecution/requestApproval").is_err()
    );
    assert!(validate_pending_request(&pending, 8, "item/fileChange/requestApproval").is_err());
}

#[test]
fn approval_card_epoch_is_claimed_once_even_when_ids_are_reused() {
    let pending = crate::agent_runtime::events::NormalizedEvent::ServerRequest {
        epoch: 8,
        request_id: json!(42),
        method: "item/fileChange/requestApproval".into(),
        params: json!({"threadId":"new-thread","turnId":"new-turn"}),
    };
    // Each conversation has its own connection, so a request is filed under both.
    let key = crate::workbench::runtime::codex::requests::pending_key(8, &json!(42));
    let mut registry = HashMap::from([(key, pending)]);
    let mut response = ResolveServerRequest {
        epoch: 7,
        request_id: json!(42),
        method: "item/fileChange/requestApproval".into(),
        result: Some(json!({"decision":"accept"})),
        decline_message: None,
    };
    assert!(
        crate::workbench::runtime::codex::claim_pending_request(&mut registry, &response, 8)
            .is_err()
    );
    assert_eq!(registry.len(), 1);
    response.epoch = 8;
    assert!(
        crate::workbench::runtime::codex::claim_pending_request(&mut registry, &response, 8)
            .is_ok()
    );
    assert!(
        crate::workbench::runtime::codex::claim_pending_request(&mut registry, &response, 8)
            .is_err()
    );
}
