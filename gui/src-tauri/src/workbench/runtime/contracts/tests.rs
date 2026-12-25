use super::*;
use serde_json::json;

#[test]
fn automated_selection_inherits_saved_model_and_effort_for_every_provider() {
    for runtime in [
        "codex",
        "claude",
        "openai-api",
        "anthropic-api",
        "google-api",
        "local",
    ] {
        let saved = json!({"runtime":runtime,"model":"chosen-model","effort":"high"});
        let mut request = SendTurnRequest {
            session_id: "session".into(),
            text: "prompt".into(),
            client_submission_id: "submission".into(),
            model: None,
            effort: None,
            expected_primary: None,
            second: None,
            queued: None,
        };
        request.inherit_selection(&saved);
        assert_eq!(request.model.as_deref(), Some("chosen-model"));
        assert_eq!(request.effort.as_deref(), Some("high"));
        request.model = Some("automation-model".into());
        request.effort = None;
        request.inherit_selection(&saved);
        assert_eq!(request.model.as_deref(), Some("automation-model"));
        assert!(request.effort.is_none());
        request.model = None;
        request.effort = Some("low".into());
        request.inherit_selection(&saved);
        assert_eq!(request.effort.as_deref(), Some("low"));
    }
}
