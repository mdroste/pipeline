//! Settings saved by earlier versions.
use super::*;

#[test]
fn retired_fast_paddle_selection_migrates_to_full_parser() {
    let legacy: Settings = serde_json::from_str(r#"{"pdf_extractor":"paddleocr-vl"}"#).unwrap();
    assert_eq!(legacy.pdf_extractor, "paddleocr-vl-full");
    assert!(legacy.validate().is_ok());
}

#[test]
fn legacy_models_migrate_to_roles_or_pins() {
    assert_eq!(
        ModelSelection::from_legacy("sonnet"),
        ModelSelection::Role {
            role: "sonnet".into()
        }
    );
    assert_eq!(
        ModelSelection::from_legacy("gpt-5.6-sol"),
        ModelSelection::Pinned {
            model: "gpt-5.6-sol".into()
        }
    );
    assert_eq!(ModelSelection::from_legacy(""), ModelSelection::Automatic);
    assert_eq!(
        ModelSelection::from_legacy("auto"),
        ModelSelection::Automatic
    );
}

#[test]
fn legacy_key_presence_migrates_to_explicit_api_mode() {
    let legacy: Settings = serde_json::from_str(r#"{"openai_api_key":"secret"}"#).unwrap();
    assert!(legacy.codex_access_mode.is_empty());
    assert_eq!(legacy.model_transport("codex"), "api");

    let normalized = legacy.normalized();
    assert_eq!(normalized.codex_access_mode, "api");
    assert_eq!(normalized.model_transport("codex"), "api");
}

#[test]
fn normalization_drops_retired_provider_ids_from_saved_settings() {
    // Settings written before the Gemini CLI removal can still name the
    // retired "gemini" provider in surviving fields. Loading must heal them
    // (the UI can neither display nor delete unknown providers) so the
    // run-launch validate() call keeps passing.
    let persisted = r#"{
        "preferred_provider": "gemini",
        "default_parallel_agents": ["claude", "gemini"],
        "default_merge_agent": "gemini",
        "default_sequential_agent": "gemini",
        "default_orientation_agent": "claude",
        "default_parallel_model_overrides": {
            "gemini:cli": {"mode": "pinned", "model": "gemini-2.5-pro"},
            "codex:cli": {"mode": "automatic"}
        },
        "default_merge_model_overrides": {
            "gemini:cli": {"mode": "pinned", "model": "gemini-2.5-pro"}
        },
        "default_merge_effort_overrides": {"gemini": "medium"},
        "default_sequential_effort_overrides": {"gemini": "high", "claude:cli": "low"}
    }"#;
    let settings = serde_json::from_str::<Settings>(persisted)
        .unwrap()
        .normalized();
    assert!(settings.validate().is_ok());
    assert_eq!(settings.preferred_provider, "claude");
    assert_eq!(settings.default_parallel_agents, vec!["claude"]);
    assert_eq!(settings.sequential_agent(), "claude");
    assert_eq!(settings.merge_agent(), "claude");
    assert_eq!(settings.orientation_agent(), "claude");
    assert!(!settings
        .default_parallel_model_overrides
        .contains_key("gemini:cli"));
    assert!(settings
        .default_parallel_model_overrides
        .contains_key("codex:cli"));
    assert!(settings.default_merge_model_overrides.is_empty());
    assert!(settings.default_merge_effort_overrides.is_empty());
    assert!(!settings
        .default_sequential_effort_overrides
        .contains_key("gemini"));
    assert_eq!(settings.sequential_effort("claude"), "low");
}

#[test]
fn load_paths_heal_retired_providers_and_extractors() {
    // Regression: settings persisted by pre-Antigravity builds could carry
    // preferred_provider "gemini" and pdf_extractor "marker". The load paths
    // used at run start must heal both instead of failing validate(), which
    // previously blocked every run, profile switch, and settings save until
    // the user hand-edited settings.json.
    let temp = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(
        temp.path(),
        r#"{
            "preferred_provider": "gemini",
            "default_sequential_agent": "gemini",
            "pdf_extractor": "marker"
        }"#,
    )
    .unwrap();
    let settings = load_raw_settings_required(temp.path()).unwrap();
    assert!(settings.validate().is_ok());
    assert_eq!(settings.preferred_provider, "claude");
    assert_eq!(settings.sequential_agent(), "claude");
    assert_eq!(settings.pdf_extractor, "auto");
}

#[test]
fn codex_app_server_is_default_and_rejects_unknown_backends() {
    let mut settings = Settings::default();
    assert_eq!(settings.codex_backend, "app_server");
    let mut serialized = serde_json::to_value(&settings).unwrap();
    serialized.as_object_mut().unwrap().remove("codex_backend");
    assert_eq!(
        serde_json::from_value::<Settings>(serialized)
            .unwrap()
            .codex_backend,
        "app_server"
    );
    settings.codex_backend = "legacy_cli".into();
    assert!(settings.validate().is_ok());
    settings.codex_backend = "unknown".into();
    assert!(settings.validate().is_err());
}

#[test]
fn old_codex_defaults_migrate_once_and_advanced_legacy_choice_survives_reload() {
    // A path, not an open handle: Windows cannot replace a file that is open.
    let directory = tempfile::tempdir().unwrap();
    let temp = directory.path().join("settings.json");
    for backend in [None, Some("legacy_cli"), Some("app_server")] {
        for mode in ["api", "subscription"] {
            let mut raw = serde_json::json!({
                "codex_access_mode": mode,
                "openai_api_key": "test-preserved-key",
                "default_parallel_model_overrides": {"codex:cli": {"mode": "pinned", "model": "test-model"}}
            });
            if let Some(backend) = backend {
                raw["codex_backend"] = backend.into();
            }
            std::fs::write(&temp, serde_json::to_vec(&raw).unwrap()).unwrap();
            let mut settings = load_raw_settings_required(&temp).unwrap();
            assert_eq!(settings.codex_backend, "app_server");
            assert_eq!(settings.codex_backend_preference_version, 1);
            assert_eq!(settings.codex_access_mode, mode);
            assert_eq!(settings.openai_api_key, "test-preserved-key");
            assert_eq!(
                settings.default_parallel_model_overrides["codex:cli"],
                ModelSelection::Pinned {
                    model: "test-model".into()
                }
            );

            settings.codex_backend = "legacy_cli".into();
            save_raw_unlocked(&temp, &settings).unwrap();
            let reloaded = load_raw_settings_required(&temp).unwrap().normalized();
            assert_eq!(reloaded.codex_backend, "legacy_cli");
            assert_eq!(reloaded.codex_backend_preference_version, 1);
            assert_eq!(reloaded.codex_access_mode, mode);
        }
    }
}

#[test]
fn the_former_paddle_layout_threshold_default_moves_once() {
    let directory = tempfile::tempdir().unwrap();
    let temp = directory.path().join("settings.json");
    for (saved, expected) in [
        (Some(0.5), 0.3),
        (Some(0.3), 0.3),
        (Some(0.7), 0.7),
        (None, 0.3),
    ] {
        let mut raw = serde_json::json!({});
        if let Some(saved) = saved {
            raw["paddle_full_layout_threshold"] = serde_json::json!(saved);
        }
        std::fs::write(&temp, serde_json::to_vec(&raw).unwrap()).unwrap();
        let mut settings = load_raw_settings_required(&temp).unwrap();
        assert_eq!(settings.paddle_full_layout_threshold, expected as f32);
        assert_eq!(settings.paddle_full_layout_threshold_version, 1);

        // A choice made after the move stays, even at the former default.
        settings.paddle_full_layout_threshold = 0.5;
        save_raw_unlocked(&temp, &settings).unwrap();
        let reloaded = load_raw_settings_required(&temp).unwrap().normalized();
        assert_eq!(reloaded.paddle_full_layout_threshold, 0.5);
        assert_eq!(reloaded.paddle_full_layout_threshold_version, 1);
    }
}

#[test]
fn imported_bundle_settings_are_normalized_before_validation() {
    let exported = Settings {
        antigravity_access_mode: "subscription".to_string(),
        preferred_provider: "gemini".to_string(),
        ..Default::default()
    };
    assert!(exported.validate().is_err());
    let normalized = exported.normalized_for_import();
    assert_eq!(normalized.validate(), Ok(()));
    assert_eq!(normalized.antigravity_access_mode, "api");
    assert_ne!(normalized.preferred_provider, "gemini");
}

#[test]
fn imported_settings_move_the_former_paddle_layout_threshold_default_once() {
    let earlier_build = Settings {
        paddle_full_layout_threshold: 0.5,
        paddle_full_layout_threshold_version: 0,
        ..Default::default()
    };
    assert_eq!(
        earlier_build
            .normalized_for_import()
            .paddle_full_layout_threshold,
        0.3
    );

    let chosen = Settings {
        paddle_full_layout_threshold: 0.5,
        ..Default::default()
    };
    assert_eq!(
        chosen.normalized_for_import().paddle_full_layout_threshold,
        0.5
    );
}
