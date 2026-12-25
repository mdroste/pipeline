use super::extraction::resolve_pdf_extractor_for_parser;
use super::persistence::{
    load_raw_settings_required, prepare_secret_for_save, read_settings_file, save_raw_unlocked,
    MAX_SETTINGS_BYTES,
};
use super::quarantine::quarantine_corrupt_file;
use super::recovery::discard_undecryptable_secret_at;
use super::*;
use crate::device_key::{decrypt_string, encrypt_string, ENC_PREFIX, KEY_SIZE};
use std::fs;

mod migrations;
mod stage_models;

#[test]
fn document_read_limits_are_bounded_and_backward_compatible() {
    let mut settings: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(
        (
            settings.review_max_reads,
            settings.review_validation_max_reads
        ),
        (128, 256)
    );
    settings.review_max_reads = 1;
    settings.review_validation_max_reads = 512;
    assert!(settings.validate().is_ok());
    let saved: Settings = serde_json::from_value(serde_json::to_value(&settings).unwrap()).unwrap();
    assert_eq!(
        (saved.review_max_reads, saved.review_validation_max_reads),
        (1, 512)
    );
    settings.review_validation_max_reads = 513;
    assert!(settings.validate().is_err());
    settings.review_validation_max_reads = 256;
    settings.review_max_reads = 0;
    assert!(settings.validate().is_err());
}

#[test]
fn step_timeout_defaults_to_forty_five_minutes_and_preserves_saved_limits() {
    assert_eq!(Settings::default().step_timeout_secs, 2700);
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(missing.step_timeout_secs, 2700);
    for seconds in [1200, 7200] {
        let saved: Settings = serde_json::from_value(serde_json::json!({
            "step_timeout_secs": seconds,
        }))
        .unwrap();
        assert_eq!(saved.step_timeout_secs, seconds);
        assert!(saved.validate().is_ok());
    }
}

#[test]
fn pdf_timeout_defaults_to_forty_five_minutes_independently_of_step_limit() {
    assert_eq!(Settings::default().pdf_extraction_timeout_secs, 2700);
    let missing: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(missing.pdf_extraction_timeout_secs, 2700);
    for step_seconds in [600, 7200] {
        let legacy: Settings = serde_json::from_value(serde_json::json!({
            "step_timeout_secs": step_seconds,
        }))
        .unwrap();
        assert_eq!(legacy.pdf_extraction_timeout_secs, 2700);
        for pdf_seconds in [120, 1800, 2700, 7200] {
            let saved: Settings = serde_json::from_value(serde_json::json!({
                "step_timeout_secs": step_seconds,
                "pdf_extraction_timeout_secs": pdf_seconds,
            }))
            .unwrap();
            assert!(saved.validate().is_ok());
            let restored: Settings =
                serde_json::from_str(&serde_json::to_string(&saved).unwrap()).unwrap();
            assert_eq!(restored.step_timeout_secs, step_seconds);
            assert_eq!(restored.pdf_extraction_timeout_secs, pdf_seconds);
        }
    }
}

#[test]
fn validation_preserves_first_failure_order() {
    let mut settings = Settings {
        codex_backend: "unknown".into(),
        preferred_provider: "unknown".into(),
        max_workers: 0,
        ..Default::default()
    };
    assert_eq!(
        settings.validate().unwrap_err(),
        "Unsupported Workflow Codex backend"
    );
    settings.codex_backend = "app_server".into();
    assert_eq!(
        settings.validate().unwrap_err(),
        "Invalid preferred provider 'unknown'"
    );
    settings.preferred_provider = "claude".into();
    assert_eq!(
        settings.validate().unwrap_err(),
        "Maximum workers must be between 1 and 8"
    );
}

#[test]
fn revision_reconciliation_is_opt_in_for_new_and_existing_settings() {
    assert!(!Settings::default().auto_revision_reconciliation);
    let legacy: Settings = serde_json::from_str("{}").unwrap();
    assert!(!legacy.auto_revision_reconciliation);
}

#[test]
fn usage_limit_fallback_is_opt_in_and_transport_specific() {
    let defaults = Settings::default();
    assert_eq!(defaults.usage_limit_fallback_agent(), None);

    let mut configured = Settings {
        usage_limit_fallback_agent: "codex".to_string(),
        ..Default::default()
    };
    configured.usage_limit_fallback_model_overrides.insert(
        "codex:cli".to_string(),
        ModelSelection::Pinned {
            model: "fallback-model".to_string(),
        },
    );
    assert_eq!(configured.usage_limit_fallback_agent(), Some("codex"));
    assert_eq!(
        configured.usage_limit_fallback_model_selection("codex"),
        Some(ModelSelection::Pinned {
            model: "fallback-model".to_string(),
        })
    );
    assert!(configured.validate().is_ok());

    configured.usage_limit_fallback_agent = "unknown".to_string();
    assert!(configured.validate().is_err());
}

#[test]
fn worker_concurrency_defaults_to_the_limit_and_older_values_come_down_to_it() {
    let defaults = Settings::default();
    assert_eq!(defaults.max_workers, 8);
    assert!(defaults.validate().is_ok());

    let above_limit = Settings {
        max_workers: 9,
        ..Default::default()
    };
    assert_eq!(
        above_limit.validate().unwrap_err(),
        "Maximum workers must be between 1 and 8"
    );

    // Earlier versions defaulted to 16 and allowed 20. A saved file, a backup
    // and a settings export all keep loading, and a lower choice stays.
    for (saved, loaded) in [(20, 8), (16, 8), (12, 8), (8, 8), (3, 3)] {
        let settings: Settings =
            serde_json::from_value(serde_json::json!({ "max_workers": saved })).unwrap();
        assert_eq!(settings.clone().normalized().max_workers, loaded);
        assert_eq!(settings.normalized_for_import().max_workers, loaded);
    }
}

#[test]
fn a_provider_nobody_chose_is_never_saved() {
    let current = Settings::default();
    let edits = |value: serde_json::Value| value.as_object().unwrap().clone();
    let shown = edits(serde_json::json!({"preferred_provider": "codex", "max_retries": 2}));
    let saved = super::persistence::apply_edits(&current, shown, None).unwrap();
    assert_eq!(saved.preferred_provider, "claude");
    assert_eq!(saved.max_retries, 2);

    let choice =
        edits(serde_json::json!({"preferred_provider": "codex", "default_model_chosen": true}));
    let saved = super::persistence::apply_edits(&current, choice, None).unwrap();
    assert_eq!(saved.preferred_provider, "codex");
}

#[test]
fn reviews_follow_a_ready_chatgpt_plan_until_someone_chooses_a_default() {
    let provider = |mut settings: Settings, ready: bool| {
        settings.follow_chatgpt(|| ready);
        settings.preferred_provider
    };
    let unchosen = Settings::default();
    assert_eq!(provider(unchosen.clone(), true), "codex");
    assert_eq!(provider(unchosen.clone(), false), "claude");

    let chosen = Settings {
        default_model_chosen: true,
        ..unchosen.clone()
    };
    assert_eq!(provider(chosen, true), "claude", "a choice always wins");
    for named in ["antigravity", "local"] {
        let saved = Settings {
            preferred_provider: named.into(),
            ..unchosen.clone()
        };
        assert_eq!(provider(saved, true), named);
    }
    // Neither an API key, which bills, nor the older terminal sign-in is the
    // plan that was found to be ready.
    let billed = Settings {
        codex_access_mode: "api".into(),
        ..unchosen.clone()
    };
    assert_eq!(provider(billed, true), "claude");
    let terminal = Settings {
        codex_backend: "legacy_cli".into(),
        ..unchosen
    };
    assert_eq!(provider(terminal, true), "claude");
}

#[test]
fn automatic_pdf_extractor_prefers_an_installed_full_parser() {
    assert_eq!(Settings::default().pdf_extractor, "auto");
    let without_saved_preference: Settings = serde_json::from_str("{}").unwrap();
    assert_eq!(without_saved_preference.pdf_extractor, "auto");

    assert_eq!(
        resolve_pdf_extractor_for_parser("auto", true),
        "paddleocr-vl-full"
    );
    assert_eq!(resolve_pdf_extractor_for_parser("auto", false), "llm");
    assert_eq!(resolve_pdf_extractor_for_parser("llm", true), "llm");
    assert_eq!(
        resolve_pdf_extractor_for_parser("pdftotext", true),
        "pdftotext"
    );
}

#[test]
fn paddle_tuning_defaults_are_automatic_and_bounded() {
    let defaults = Settings::default();
    assert_eq!(defaults.paddle_page_concurrency, 0);
    assert_eq!(defaults.paddle_mtmd_batch_tokens, 0);
    assert_eq!(defaults.paddle_flash_attention, "auto");
    assert_eq!(defaults.paddle_cpu_threads, 4);
    assert_eq!(defaults.paddle_max_output_tokens, 4096);
    assert_eq!(defaults.paddle_page_retries, 1);
    assert!(defaults.paddle_full_layout_detection);
    assert_eq!(defaults.paddle_full_layout_threshold, 0.3);
    assert_eq!(defaults.paddle_full_layout_threshold_version, 1);
    assert!(defaults.paddle_full_layout_nms);
    assert_eq!(defaults.paddle_full_layout_merge_bboxes_mode, "large");
    assert!(defaults.paddle_full_merge_layout_blocks);
    assert!(defaults.paddle_full_ocr_image_blocks);
    assert!(defaults.paddle_full_format_block_content);
    assert!(defaults.paddle_full_merge_tables);
    assert!(defaults.paddle_full_relevel_titles);
    assert!(defaults.paddle_full_show_formula_numbers);
    assert_eq!(defaults.pdf_extraction_timeout_secs, 2700);
    assert!(defaults.reuse_pdf_extraction_cache);

    // Unknown retired fields remain harmless because settings deserialization
    // is intentionally permissive for older files.
    let legacy: Settings = serde_json::from_str(r#"{"paddle_render_dpi":160}"#).unwrap();
    assert_eq!(legacy.paddle_page_concurrency, 0);
    assert_eq!(legacy.paddle_mtmd_batch_tokens, 0);
    assert_eq!(legacy.paddle_flash_attention, "auto");
    assert_eq!(legacy.paddle_cpu_threads, 4);
    assert_eq!(legacy.paddle_max_output_tokens, 4096);
    assert_eq!(legacy.paddle_page_retries, 1);
    assert!(legacy.paddle_full_layout_detection);
    assert_eq!(legacy.paddle_full_layout_threshold, 0.3);
    assert!(legacy.paddle_full_layout_nms);
    assert_eq!(legacy.paddle_full_layout_merge_bboxes_mode, "large");
    assert!(legacy.paddle_full_merge_layout_blocks);
    assert!(legacy.paddle_full_ocr_image_blocks);
    assert!(legacy.paddle_full_format_block_content);
    assert!(legacy.paddle_full_merge_tables);
    assert!(legacy.paddle_full_relevel_titles);
    assert!(legacy.paddle_full_show_formula_numbers);
    assert_eq!(legacy.pdf_extraction_timeout_secs, 2700);
    assert!(legacy.reuse_pdf_extraction_cache);
}

#[test]
fn paddle_automatic_settings_resolve_to_supported_values() {
    let defaults = Settings::default();
    assert!(matches!(resolved_paddle_page_concurrency(&defaults), 1 | 2));
    assert!(matches!(
        resolved_paddle_mtmd_batch_tokens(&defaults),
        1024 | 2048
    ));

    let explicit = Settings {
        paddle_page_concurrency: 1,
        paddle_mtmd_batch_tokens: 512,
        ..Default::default()
    };
    assert_eq!(resolved_paddle_page_concurrency(&explicit), 1);
    assert_eq!(resolved_paddle_mtmd_batch_tokens(&explicit), 512);
}

#[test]
fn test_encrypt_decrypt_roundtrip() {
    let mut key = [0u8; KEY_SIZE];
    getrandom::fill(&mut key).unwrap();

    let original = "sk-ant-api03-test-key-12345";
    let encrypted = encrypt_string(original, &key).unwrap();

    assert!(encrypted.starts_with(ENC_PREFIX));
    assert_ne!(encrypted, original);

    let decrypted = decrypt_string(&encrypted, &key).unwrap();
    assert_eq!(decrypted, original);
}

#[test]
fn test_empty_string_passthrough() {
    let key = [0u8; KEY_SIZE];
    assert_eq!(encrypt_string("", &key).unwrap(), "");
    assert_eq!(decrypt_string("", &key).unwrap(), "");
}

#[test]
fn quarantine_moves_corrupt_file_aside() {
    // Regression: a corrupt settings.json used to be silently replaced by
    // defaults, and the next save() (e.g. via switch_profile) overwrote the
    // user's settings — including encrypted API keys — permanently.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, "{not json").unwrap();

    let backup = quarantine_corrupt_file(&path, &fs::read_to_string(&path).unwrap())
        .expect("quarantine should succeed");

    assert!(!path.exists());
    assert!(backup
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("settings.corrupt-"));
    assert_eq!(fs::read_to_string(&backup).unwrap(), "{not json");
}

#[test]
fn test_plaintext_passthrough() {
    let key = [0u8; KEY_SIZE];
    // Legacy plaintext value (no enc: prefix) should pass through decrypt unchanged
    assert_eq!(
        decrypt_string("sk-plain-key", &key).unwrap(),
        "sk-plain-key"
    );
}

#[test]
fn test_wrong_key_fails() {
    let mut key1 = [0u8; KEY_SIZE];
    let mut key2 = [0u8; KEY_SIZE];
    getrandom::fill(&mut key1).unwrap();
    getrandom::fill(&mut key2).unwrap();

    let encrypted = encrypt_string("secret", &key1).unwrap();
    assert!(decrypt_string(&encrypted, &key2).is_err());
}

#[test]
fn unreadable_ciphertext_is_preserved_during_unrelated_save() {
    let key = Ok([7u8; KEY_SIZE]);
    let raw = "enc:not-valid-base64";
    assert_eq!(prepare_secret_for_save("", raw, &key, "test").unwrap(), raw);

    let missing_key = Err("key unavailable".to_string());
    assert_eq!(
        prepare_secret_for_save("", raw, &missing_key, "test").unwrap(),
        raw
    );
    assert!(prepare_secret_for_save("new-key", raw, &missing_key, "test").is_err());
}

#[test]
fn raw_profile_mutation_does_not_reencrypt_secrets() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    let mut settings = Settings {
        active_profile: "quick-review".to_string(),
        anthropic_api_key: "enc:opaque-ciphertext".to_string(),
        ..Default::default()
    };
    save_raw_unlocked(&path, &settings).unwrap();

    settings = load_raw_settings_required(&path).unwrap();
    assert_eq!(settings.active_profile, "quick-review");
    assert_eq!(settings.anthropic_api_key, "enc:opaque-ciphertext");
}

#[test]
fn settings_validation_rejects_unsafe_or_out_of_range_values() {
    assert!(Settings::default().validate().is_ok());

    let mut invalid = Settings {
        max_workers: 0,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        codex_cli_model_selection: ModelSelection::Pinned {
            model: "--dangerous-flag".into(),
        },
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        local_base_url: "file:///tmp/model".into(),
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        claude_model: "--dangerous-flag".into(),
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        active_profile: "profile.with.dots".into(),
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_page_concurrency: 5,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_mtmd_batch_tokens: 1536,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_flash_attention: "sometimes".into(),
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_cpu_threads: 3,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_max_output_tokens: 3072,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_page_retries: 4,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_full_layout_threshold: 1.1,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        paddle_full_layout_merge_bboxes_mode: "overlap".into(),
        ..Default::default()
    };
    assert!(invalid.validate().is_err());

    invalid = Settings {
        pdf_extraction_timeout_secs: 60,
        ..Default::default()
    };
    assert!(invalid.validate().is_err());
}

#[test]
fn plaintext_local_api_urls_are_loopback_only() {
    for url in [
        "http://localhost:11434/v1",
        "http://localhost.:11434/v1",
        "http://127.0.0.1:1234/v1",
        "http://127.42.0.9:1234/v1",
        "http://[::1]:1234/v1",
        "http://[::ffff:127.0.0.1]:1234/v1",
    ] {
        assert!(validate_local_base_url(url).is_ok(), "{url}");
    }
    for url in [
        "http://models.example.com/v1",
        "http://192.168.1.10:1234/v1",
        "http://10.0.0.2:1234/v1",
        "http://[fd00::1]:1234/v1",
    ] {
        assert!(validate_local_base_url(url).is_err(), "{url}");
    }
    assert!(validate_local_base_url("https://models.example.com/v1").is_ok());
}

#[test]
fn settings_reader_rejects_oversized_files() {
    let temp = tempfile::NamedTempFile::new().unwrap();
    temp.as_file()
        .set_len(MAX_SETTINGS_BYTES as u64 + 1)
        .unwrap();
    assert!(read_settings_file(temp.path()).is_err());
}

// ── sanitize_cli_arg ──────────────────────────────────────────

#[test]
fn sanitize_normal_values() {
    assert_eq!(sanitize_cli_arg("sonnet"), "sonnet");
    assert_eq!(sanitize_cli_arg("o4-mini"), "o4-mini");
    assert_eq!(sanitize_cli_arg("gemini-2.5-pro"), "gemini-2.5-pro");
    assert_eq!(sanitize_cli_arg("high"), "high");
}

#[test]
fn sanitize_trims_whitespace() {
    assert_eq!(sanitize_cli_arg("  sonnet  "), "sonnet");
}

#[test]
fn sanitize_rejects_flag_like() {
    assert_eq!(sanitize_cli_arg("--dangerouslySkipPermissions"), "");
    assert_eq!(sanitize_cli_arg("-p"), "");
}

#[test]
fn sanitize_rejects_control_chars() {
    assert_eq!(sanitize_cli_arg("sonnet\n--bad"), "");
    assert_eq!(sanitize_cli_arg("sonnet\0"), "");
}

#[test]
fn sanitize_rejects_empty() {
    assert_eq!(sanitize_cli_arg(""), "");
    assert_eq!(sanitize_cli_arg("   "), "");
}

#[test]
fn quarantine_never_overwrites_a_backup_or_a_concurrent_repair() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.json");
    fs::write(&path, "first corrupt").unwrap();
    let first = quarantine_corrupt_file(&path, "first corrupt").unwrap();
    fs::write(&path, "second corrupt").unwrap();
    let second = quarantine_corrupt_file(&path, "second corrupt").unwrap();
    assert_ne!(first, second);
    assert_eq!(fs::read_to_string(first).unwrap(), "first corrupt");
    assert_eq!(fs::read_to_string(second).unwrap(), "second corrupt");
    fs::write(&path, "{}").unwrap();
    assert!(quarantine_corrupt_file(&path, "second corrupt").is_none());
    assert_eq!(fs::read_to_string(path).unwrap(), "{}");
}

#[test]
fn an_undecryptable_stored_key_can_be_discarded_but_a_readable_one_cannot() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("settings.json");
    let key_a = [7u8; KEY_SIZE];
    let key_b = [9u8; KEY_SIZE];
    let stored = Settings {
        google_api_key: encrypt_string("google-secret", &key_a).unwrap(),
        ..Default::default()
    };
    fs::write(&path, serde_json::to_string_pretty(&stored).unwrap()).unwrap();

    // The keyfile changed: the ciphertext is unreadable and may be discarded.
    assert!(decrypt_string(&stored.google_api_key, &key_b).is_err());
    assert_eq!(
        discard_undecryptable_secret_at(&path, &key_b, "google"),
        Ok(())
    );
    let reloaded: Settings = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert!(reloaded.google_api_key.is_empty());

    // A readable key is never discarded through this path.
    fs::write(&path, serde_json::to_string_pretty(&stored).unwrap()).unwrap();
    assert!(discard_undecryptable_secret_at(&path, &key_a, "google").is_err());
    assert!(discard_undecryptable_secret_at(&path, &key_b, "gemini").is_err());
    let untouched: Settings = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(untouched.google_api_key, stored.google_api_key);
}

#[test]
fn edits_preserve_unrelated_keys_and_bind_local_tokens_to_their_endpoint() {
    use super::persistence::{apply_edits, STORED_SECRET};
    let current = Settings {
        local_base_url: "http://localhost:9988/v1".into(),
        openai_api_key: "newly-stored".into(),
        ..Default::default()
    };
    let changes = serde_json::json!({"max_workers": 7, "google_api_key": ""});
    let merged = apply_edits(&current, changes.as_object().unwrap().clone(), None).unwrap();
    assert_eq!(merged.max_workers, 7);
    assert_eq!(merged.openai_api_key, STORED_SECRET);
    assert_eq!(merged.local_api_key, STORED_SECRET);
    assert!(merged.google_api_key.is_empty());
    let change = serde_json::json!({"local_api_key": "new-token"});
    assert!(apply_edits(
        &current,
        change.as_object().unwrap().clone(),
        Some("http://localhost:8000/v1")
    )
    .is_err());
    let change = serde_json::json!({"local_base_url": "http://localhost:8000/v1"});
    assert!(
        apply_edits(&current, change.as_object().unwrap().clone(), None)
            .unwrap()
            .local_api_key
            .is_empty()
    );
}
