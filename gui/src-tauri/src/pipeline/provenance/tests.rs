use super::*;
use crate::settings::ModelSelection;

#[tokio::test]
async fn native_api_connection_survives_resolution_and_saved_call_records() {
    let settings = crate::settings::Settings {
        claude_access_mode: "code_api".into(),
        ..Default::default()
    };
    let resolution =
        crate::model_catalog::resolve("claude", &settings, Some(&ModelSelection::Automatic))
            .await
            .unwrap();
    let record = call_record(
        CallFacts {
            role: "step",
            provider: "claude",
            agent: "claude",
            resolution: &resolution,
            reported_model: Some("sonnet"),
            effort: "",
        },
        1,
        CallUsage::default(),
    );
    assert_eq!(record.model_transport, "cli");
    let saved = serde_json::to_string(&record).unwrap();
    let loaded: StepCallRecord = serde_json::from_str(&saved).unwrap();
    assert_eq!(
        loaded.connection,
        Some(crate::connections::ConnectionId::ClaudeCodeApi)
    );
}

#[test]
fn role_and_attempt_saturation_survive_shared_record_construction() {
    let resolution = ResolvedModel {
        connection: None,
        selection: ModelSelection::Automatic,
        command_model: None,
        resolved_model: "catalog-model".into(),
        transport: "cli".into(),
        source: "account".into(),
        catalog_updated_at: "fixture-version".into(),
        supported_efforts: vec![],
    };
    for role in [
        "step",
        "merge",
        "usage_limit_primary",
        "usage_limit_primary_merge",
        "usage_limit_fallback",
        "usage_limit_fallback_merge",
    ] {
        let record = call_record(
            CallFacts {
                role,
                provider: "codex",
                agent: "agent",
                resolution: &resolution,
                reported_model: Some("catalog-model"),
                effort: "high",
            },
            9,
            CallUsage {
                provider_attempts: u64::MAX,
                ..Default::default()
            },
        );
        assert_eq!(record.role, role);
        assert_eq!(record.attempt_count, u32::MAX);
        assert_eq!(record.effort, "high");
        assert_eq!(record.model, "catalog-model");
        assert_eq!(record.model_basis, "reported");
        assert_eq!(record.model_transport, "cli");
        assert_eq!(record.model_catalog_updated_at, "fixture-version");
    }
}

#[test]
fn recorded_model_prefers_the_report_and_says_how_it_knows() {
    let cli_automatic = ResolvedModel {
        connection: None,
        selection: ModelSelection::Automatic,
        command_model: None,
        resolved_model: "Provider default".into(),
        transport: "cli".into(),
        source: "provider_default".into(),
        catalog_updated_at: String::new(),
        supported_efforts: vec![],
    };
    // A provider name no other test remembers a default for.
    let provider = "provenance-test";
    assert_eq!(
        recorded_model(provider, &cli_automatic, Some("claude-opus-5-5")),
        ("claude-opus-5-5".to_string(), "reported")
    );
    assert_eq!(
        recorded_model(provider, &cli_automatic, None),
        ("Provider default".to_string(), "unknown")
    );
    crate::model_catalog::remember_cli_default(provider, "listed-default");
    assert_eq!(
        recorded_model(provider, &cli_automatic, Some(" ")),
        ("listed-default".to_string(), "expected")
    );
    let pinned = ResolvedModel {
        connection: None,
        command_model: Some("opus".into()),
        resolved_model: "opus".into(),
        ..cli_automatic.clone()
    };
    assert_eq!(
        recorded_model(provider, &pinned, None),
        ("opus".to_string(), "requested")
    );
    assert_eq!(
        recorded_model(provider, &pinned, Some("claude-opus-4-7")),
        ("claude-opus-4-7".to_string(), "reported")
    );
}

#[test]
fn an_unset_effort_is_recorded_empty_rather_than_as_default() {
    let resolution = ResolvedModel {
        connection: None,
        selection: ModelSelection::Automatic,
        command_model: Some("gpt-5.6-terra".into()),
        resolved_model: "gpt-5.6-terra".into(),
        transport: "api".into(),
        source: "provider_api".into(),
        catalog_updated_at: String::new(),
        supported_efforts: vec![],
    };
    let record = call_record(
        CallFacts {
            role: "step",
            provider: "codex",
            agent: "codex",
            resolution: &resolution,
            reported_model: None,
            effort: "  ",
        },
        1,
        CallUsage::default(),
    );
    assert_eq!(record.effort, "");
    assert_eq!(record.model_basis, "requested");
}

#[test]
fn legacy_products_get_one_record_and_existing_records_remain_authoritative() {
    let mut output = StepOutput {
        phase: "sequential".into(),
        provider: "claude".into(),
        agent: "reviewer".into(),
        model: "legacy-model".into(),
        attempt_count: 3,
        input_tokens: 123,
        duration_secs: 12,
        ..Default::default()
    };
    let record = call_records_for_output(&output).remove(0);
    assert_eq!(record.role, "sequential");
    assert_eq!(record.model, "legacy-model");
    assert_eq!(record.input_tokens, 123);
    assert_eq!(record.attempt_count, 3);
    assert!(record.effort.is_empty()); // Legacy records did not retain effort.
    output.calls = vec![StepCallRecord {
        role: "failed_merge".into(),
        ..record
    }];
    let preserved = call_records_for_output(&output);
    assert_eq!(preserved.len(), 1);
    assert_eq!(preserved[0].role, "failed_merge");
}

#[test]
fn stage_calls_keep_model_thinking_level_and_a_usage_limit_fallback() {
    let resolved = |model: &str, transport: &str| ResolvedModel {
        connection: None,
        selection: ModelSelection::Automatic,
        command_model: Some(model.into()),
        resolved_model: model.into(),
        transport: transport.into(),
        source: "account".into(),
        catalog_updated_at: String::new(),
        supported_efforts: vec![],
    };
    let usage = |input: u64| CallUsage {
        input_tokens: input,
        cached_input_tokens: input / 2,
        peak_input_tokens: Some(input),
        model_round_trips: 2,
        ..Default::default()
    };
    let planning = resolved("gpt-6.3-astra", "cli");
    let plain = crate::pipeline::call::Result {
        output: Ok("{}".into()),
        usage: usage(100),
        duration_secs: 7,
        reported_model: None,
        usage_limit_fallback: None,
    };
    let records = stage_call_records("orientation", "codex", &planning, "xhigh", &plain);
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!(record.role, "orientation");
    assert_eq!(record.provider, "codex");
    assert_eq!(record.model, "gpt-6.3-astra");
    assert_eq!(record.effort, "xhigh");
    assert_eq!(record.duration_secs, 7);
    assert_eq!(record.input_tokens, 100);
    assert_eq!(record.cached_input_tokens, 50);
    assert_eq!(record.peak_input_tokens, Some(100));
    assert_eq!(record.model_round_trips, 2);

    let moved = crate::pipeline::call::Result {
        output: Ok("{}".into()),
        usage: usage(130),
        duration_secs: 9,
        reported_model: None,
        usage_limit_fallback: Some(crate::pipeline::call::UsageLimitFallback {
            provider: "claude".into(),
            resolution: resolved("claude-model", "api"),
            effort: "high".into(),
            reported_model: None,
            primary_usage: usage(100),
            primary_duration_secs: 4,
            fallback_usage: usage(30),
            fallback_duration_secs: 5,
        }),
    };
    let records = stage_call_records("orientation", "codex", &planning, "xhigh", &moved);
    let summary: Vec<_> = records
        .iter()
        .map(|record| {
            (
                record.role.as_str(),
                record.provider.as_str(),
                record.model.as_str(),
                record.input_tokens,
                record.duration_secs,
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            ("usage_limit_primary", "codex", "gpt-6.3-astra", 100, 4),
            ("usage_limit_fallback", "claude", "claude-model", 30, 5),
        ]
    );
}
