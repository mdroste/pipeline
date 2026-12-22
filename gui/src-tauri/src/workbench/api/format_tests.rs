//! What a request holds in each provider's format.
use super::tests::connection;
use super::*;

#[test]
fn reply_ceilings_follow_each_providers_format() {
    let mut anthropic = connection(Provider::Anthropic);
    anthropic.effort = Some("high".into());
    let body = wire::body(&anthropic, "instructions", &[], &[]);
    assert_eq!(body["max_tokens"], wire::OUTPUT_LIMITS[0]);
    let mut google = connection(Provider::Google);
    google.effort = Some("high".into());
    google.thinking = Some(json!({"thinkingLevel":"high"}));
    let body = wire::body(&google, "instructions", &[], &[]);
    assert_eq!(
        body["generationConfig"]["maxOutputTokens"],
        wire::OUTPUT_LIMITS[0]
    );
    // OpenAI and local servers apply each model's own maximum.
    for provider in [Provider::OpenAi, Provider::Local] {
        let body = wire::body(&connection(provider), "instructions", &[], &[]);
        assert!(body.get("max_tokens").is_none());
        assert!(body.get("max_completion_tokens").is_none());
        assert!(body.get("max_output_tokens").is_none());
    }
}

#[test]
fn tool_schemas_and_images_use_each_providers_wire_format() {
    let spec = json!({"name":"project_read","description":"Read","inputSchema":{"type":"object","properties":{"path":{"type":"string"}},"required":["path"],"additionalProperties":false}});
    let call = wire::Call {
        id: "call".into(),
        name: "research_paper_page".into(),
        response_id: None,
        arguments: json!({}),
    };
    let result = json!({"success":true,"contentItems":[{"type":"inputImage","imageUrl":"data:image/png;base64,aGVsbG8="}]});
    for provider in [
        Provider::OpenAi,
        Provider::Local,
        Provider::Anthropic,
        Provider::Google,
    ] {
        let body = wire::body(
            &connection(provider),
            "instructions",
            &[],
            std::slice::from_ref(&spec),
        );
        let schema = match provider {
            Provider::Anthropic => &body["tools"][0]["input_schema"],
            Provider::Google => {
                &body["tools"][0]["functionDeclarations"][0]["parametersJsonSchema"]
            }
            Provider::OpenAi => &body["tools"][0]["parameters"],
            Provider::Local => &body["tools"][0]["function"]["parameters"],
        };
        assert_eq!(schema, &spec["inputSchema"]);
        let results = wire::tool_results(provider, vec![(&call, result.clone())]);
        assert!(serde_json::to_string(&results)
            .unwrap()
            .contains("aGVsbG8="));
    }
}

#[test]
fn thinking_controls_use_each_providers_wire_format() {
    for provider in [
        Provider::OpenAi,
        Provider::Local,
        Provider::Anthropic,
        Provider::Google,
    ] {
        let mut conn = connection(provider);
        if provider == Provider::OpenAi {
            conn.model = "gpt-6.2-sol".into();
        }
        conn.effort = Some("high".into());
        conn.thinking = match provider {
            Provider::Anthropic => Some(json!({"type":"adaptive"})),
            Provider::Google => Some(json!({"thinkingLevel":"high"})),
            _ => None,
        };
        let body = wire::body(&conn, "instructions", &[], &[]);
        match provider {
            Provider::Anthropic => {
                assert_eq!(body["output_config"]["effort"], "high");
                assert_eq!(body["thinking"]["type"], "adaptive");
                assert!(body.get("reasoning_effort").is_none());
            }
            Provider::Google => {
                assert_eq!(
                    body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
                    "high"
                );
                assert!(body.get("reasoning_effort").is_none());
            }
            Provider::OpenAi => {
                assert_eq!(body["reasoning"], json!({"effort":"high"}));
                assert!(body.get("reasoning_effort").is_none());
            }
            Provider::Local => assert_eq!(body["reasoning_effort"], "high"),
        }
    }
}
