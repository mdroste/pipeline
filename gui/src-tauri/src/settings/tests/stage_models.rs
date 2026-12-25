//! Which model, effort and connection a stage resolves to.
use super::*;

#[test]
fn access_mode_controls_transport_and_provider_defaults_are_automatic() {
    let mut settings = Settings {
        codex_cli_model_selection: ModelSelection::Role {
            role: "balanced".into(),
        },
        codex_api_model_selection: ModelSelection::Pinned {
            model: "gpt-api-only".into(),
        },
        ..Default::default()
    };
    assert_eq!(settings.model_transport("codex"), "cli");
    assert_eq!(settings.model_selection("codex").label(), "Automatic");
    settings.openai_api_key = "secret".into();
    assert_eq!(settings.model_transport("codex"), "cli");
    settings.codex_access_mode = "api".into();
    assert_eq!(settings.model_transport("codex"), "api");
    assert_eq!(settings.model_selection("codex").label(), "Automatic");
}

#[test]
fn antigravity_is_api_only() {
    // Google subscription dispatch (the agy CLI) is disabled: Google's
    // Antigravity terms do not permit third-party software to use an
    // Antigravity sign-in.
    let settings = Settings::default();
    assert_eq!(settings.antigravity_access_mode, "api");
    assert_eq!(settings.model_transport("antigravity"), "api");

    // A stored subscription choice from an older build still loads, is
    // dispatched over the API, and normalizes to an explicit "api".
    let legacy: Settings =
        serde_json::from_str(r#"{"antigravity_access_mode":"subscription","antigravity_cli_model_selection":{"mode":"pinned","model":"legacy-model"},"antigravity_effort":"high"}"#).unwrap();
    assert_eq!(legacy.model_transport("antigravity"), "api");
    assert!(legacy.validate().is_err());
    let normalized = legacy.normalized();
    assert_eq!(normalized.antigravity_access_mode, "api");
    let roundtrip = serde_json::to_value(&normalized).unwrap();
    assert_eq!(
        roundtrip["antigravity_cli_model_selection"]["model"],
        "legacy-model"
    );
    assert_eq!(roundtrip["antigravity_effort"], "high");
    assert!(normalized.validate().is_ok());
}

#[test]
fn role_defaults_preserve_legacy_fallbacks_and_transport_specific_policies() {
    let legacy: Settings = serde_json::from_str(
        r#"{
            "preferred_provider":"antigravity",
            "default_sequential_model_overrides": {
                "antigravity:api": {"mode":"pinned","model":"legacy-merge-model"}
            },
            "default_sequential_effort_overrides": {"antigravity:api":"high"}
        }"#,
    )
    .unwrap();
    assert_eq!(legacy.parallel_agents(), vec!["antigravity"]);
    assert_eq!(legacy.sequential_agent(), "antigravity");
    assert_eq!(legacy.merge_agent(), "antigravity");
    assert_eq!(
        legacy.merge_model_selection("antigravity"),
        Some(ModelSelection::Pinned {
            model: "legacy-merge-model".into()
        })
    );
    assert_eq!(legacy.merge_effort("antigravity"), "high");
    assert_eq!(legacy.orientation_agent(), "antigravity");

    let mut settings = Settings {
        default_parallel_agents: vec!["claude".into(), "codex".into()],
        default_merge_agent: "codex".into(),
        default_sequential_agent: "antigravity".into(),
        default_orientation_agent: "claude".into(),
        ..Default::default()
    };
    settings.default_parallel_model_overrides.insert(
        "codex:cli".into(),
        ModelSelection::Pinned {
            model: "gpt-test".into(),
        },
    );
    settings.default_merge_model_overrides.insert(
        "codex:cli".into(),
        ModelSelection::Pinned {
            model: "gpt-merge".into(),
        },
    );
    settings
        .default_merge_effort_overrides
        .insert("codex:cli".into(), "medium".into());
    settings
        .default_orientation_effort_overrides
        .insert("claude:cli".into(), "high".into());
    assert!(settings.validate().is_ok());
    assert_eq!(
        settings.parallel_model_selection("codex"),
        Some(ModelSelection::Pinned {
            model: "gpt-test".into()
        })
    );
    assert_eq!(settings.merge_agent(), "codex");
    assert_eq!(
        settings.merge_model_selection("codex"),
        Some(ModelSelection::Pinned {
            model: "gpt-merge".into()
        })
    );
    assert_eq!(settings.merge_effort("codex"), "medium");
    assert_eq!(settings.orientation_effort("claude"), "high");

    settings.default_parallel_agents.push("claude".into());
    assert!(settings.validate().unwrap_err().contains("duplicates"));
}

#[test]
fn paper_orientation_caps_inherited_chatgpt_effort_and_respects_stage_overrides() {
    let mut settings = Settings {
        preferred_provider: "codex".into(),
        default_effort: "xhigh".into(),
        ..Default::default()
    };
    assert_eq!(settings.orientation_effort("codex"), "xhigh");
    assert_eq!(settings.paper_orientation_effort("codex"), "medium");
    assert_eq!(
        settings.paper_orientation_effort("claude"),
        settings.orientation_effort("claude")
    );
    settings
        .default_orientation_effort_overrides
        .insert("codex:cli".into(), "high".into());
    assert_eq!(settings.paper_orientation_effort("codex"), "high");
}

#[test]
fn fresh_stages_follow_the_preferred_provider() {
    let settings = Settings {
        preferred_provider: "codex".into(),
        ..Default::default()
    };
    assert_eq!(settings.parallel_agents(), ["codex"]);
    assert_eq!(settings.sequential_agent(), "codex");
    assert_eq!(settings.merge_agent(), "codex");
    assert_eq!(settings.orientation_agent(), "codex");
}

#[test]
fn saved_copies_of_the_preferred_provider_are_released_once() {
    let mut settings: Settings = serde_json::from_value(serde_json::json!({
        "preferred_provider": "claude",
        "default_parallel_agents": ["claude"],
        "default_merge_agent": "claude",
        "default_sequential_agent": "claude",
        "default_orientation_agent": "claude",
    }))
    .unwrap();
    settings.normalize_access_modes();
    assert_eq!(settings.model_defaults_version, 1);
    assert!(settings.default_parallel_agents.is_empty());
    assert!(settings.default_merge_agent.is_empty());
    assert!(settings.default_sequential_agent.is_empty());
    assert!(settings.default_orientation_agent.is_empty());

    // A later choice that happens to match stays a choice.
    settings.default_sequential_agent = "claude".into();
    settings.normalize_access_modes();
    assert_eq!(settings.default_sequential_agent, "claude");
}

#[test]
fn releasing_stages_never_changes_what_they_resolve_to() {
    let pinned = |model: &str| ModelSelection::Pinned {
        model: model.into(),
    };
    let mut settings = Settings {
        model_defaults_version: 0,
        preferred_provider: "claude".into(),
        default_parallel_agents: vec!["claude".into(), "codex".into()],
        default_merge_agent: "claude".into(),
        default_sequential_agent: "claude".into(),
        default_sequential_model_overrides: [("claude:cli".to_string(), pinned("opus"))].into(),
        default_orientation_agent: "codex".into(),
        ..Default::default()
    };
    let merge_model = settings.merge_model_selection("claude");
    settings.normalize_access_modes();

    // Two reviewers, a different provider, and a stage's own model all stay.
    assert_eq!(settings.parallel_agents(), ["claude", "codex"]);
    assert_eq!(settings.orientation_agent(), "codex");
    assert_eq!(settings.default_sequential_agent, "claude");
    // Clearing Merge here would hand it Sequential's pinned model.
    assert_eq!(settings.default_merge_agent, "claude");
    assert_eq!(settings.merge_model_selection("claude"), merge_model);
}

#[test]
fn the_default_model_applies_only_to_its_own_provider() {
    let settings = Settings {
        preferred_provider: "claude".into(),
        default_model: "opus".into(),
        default_effort: "high".into(),
        default_merge_agent: "claude".into(),
        default_orientation_effort_overrides: [("claude:cli".to_string(), "low".to_string())]
            .into(),
        ..Default::default()
    };
    assert_eq!(settings.model_selection("claude").label(), "opus");
    assert_eq!(settings.model_selection("codex").label(), "Automatic");
    assert_eq!(settings.model_effort("claude"), "high");
    assert_eq!(settings.model_effort("codex"), "");
    assert_eq!(settings.sequential_effort("claude"), "high");
    assert_eq!(settings.merge_effort("claude"), "high");
    assert_eq!(settings.merge_effort("codex"), "");
    // A stage's own thinking level still wins.
    assert_eq!(settings.orientation_effort("claude"), "low");
}

#[test]
fn inherited_merge_prefers_sequential_thinking_over_the_default() {
    let settings = Settings {
        preferred_provider: "claude".into(),
        default_effort: "high".into(),
        default_sequential_effort_overrides: [("claude:cli".to_string(), "low".to_string())].into(),
        ..Default::default()
    };
    assert_eq!(settings.merge_effort("claude"), "low");
}

#[test]
fn the_default_model_stays_out_of_legacy_provider_fields() {
    let mut settings = Settings {
        preferred_provider: "claude".into(),
        default_model: "opus".into(),
        ..Default::default()
    };
    settings.sync_legacy_model_fields();
    assert_eq!(settings.claude_model, "");
}

#[test]
fn unsafe_default_models_are_rejected() {
    for default_model in [" opus", "opus\n--flag"] {
        let settings = Settings {
            default_model: default_model.into(),
            ..Default::default()
        };
        assert!(settings.validate().is_err(), "{default_model:?}");
    }
}
