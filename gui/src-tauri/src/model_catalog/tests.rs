//! Which models are offered, which one a saved choice means, and when a list is
//! asked for again.
use super::cache::{
    cache_matches_context, catalog_credential_fingerprint, now_epoch, read_file_limited,
    CacheEnvelope, CACHE_SCHEMA_VERSION,
};
use super::discovery::{
    cli_catalog, populate_claude_models, provider_discovery_error, read_discovery_output,
};
use super::listing::{api_catalog, api_catalog_within, is_openai_model, local_models_base};
use super::policy::{
    apply_policy, base_catalog, bundled_policy, bundled_policy_fingerprint, entry, infer_roles,
};
use super::resolution::{discovery_key, single_flight_discovery, DiscoveryKey};
use super::*;
use crate::settings::{ModelSelection, Settings};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

#[test]
fn bundled_policy_is_valid_and_versioned() {
    let policy = bundled_policy();
    assert_eq!(policy.schema_version, 1);
    assert!(!policy.updated_at.is_empty());
}

fn live_api_catalog(provider: &str, ids: &[&str]) -> ModelCatalog {
    let mut catalog = base_catalog(provider, "api", "provider_api");
    catalog.models = ids.iter().map(|id| entry(*id)).collect();
    catalog.roles = infer_roles(provider, &catalog.models);
    apply_policy(&mut catalog, &bundled_policy());
    catalog
}

fn role<'a>(catalog: &'a ModelCatalog, id: &str) -> Option<&'a str> {
    let role = catalog.roles.iter().find(|role| role.id == id)?;
    Some(role.model.as_str())
}

#[test]
fn claude_defaults_follow_the_newest_models_the_key_lists() {
    let released_later = live_api_catalog(
        "claude",
        &[
            "claude-opus-4-6",
            "claude-opus-6-1",
            "claude-sonnet-6",
            "claude-sonnet-4-6",
            "claude-haiku-5-5",
            "claude-haiku-4-5-20251001",
        ],
    );
    assert_eq!(role(&released_later, "quality"), Some("claude-opus-6-1"));
    assert_eq!(role(&released_later, "balanced"), Some("claude-sonnet-6"));
    assert_eq!(role(&released_later, "fast"), Some("claude-haiku-5-5"));
    assert_eq!(
        released_later.recommended_model.as_deref(),
        Some("claude-sonnet-6")
    );
    assert!(released_later
        .models
        .iter()
        .all(|model| model.input_price_per_million.is_some()));

    // A key that lists only older models gets the newest of those.
    let older = live_api_catalog("claude", &["claude-opus-4-6", "claude-sonnet-4-6"]);
    assert_eq!(role(&older, "quality"), Some("claude-opus-4-6"));
    assert_eq!(role(&older, "fast"), None);
}

#[test]
fn openai_defaults_follow_the_newest_model_of_each_family() {
    let catalog = live_api_catalog(
        "codex",
        &[
            "gpt-6.3-astra",
            "gpt-6.2-sol",
            "gpt-6.1-terra",
            "gpt-6-luna",
            "gpt-5.6-sol",
            "gpt-5.6-terra",
            "gpt-5.6-luna",
        ],
    );
    assert_eq!(role(&catalog, "quality"), Some("gpt-6.3-astra"));
    assert_eq!(role(&catalog, "balanced"), Some("gpt-6.2-sol"));
    assert_eq!(role(&catalog, "fast"), Some("gpt-6-luna"));
    assert_eq!(catalog.recommended_model.as_deref(), Some("gpt-6.2-sol"));

    // A key without the flagship gets the best general model it lists.
    let limited = live_api_catalog("codex", &["gpt-6-luna", "gpt-6.4-sol", "gpt-6.2-sol"]);
    assert_eq!(role(&limited, "quality"), Some("gpt-6.4-sol"));
    assert_eq!(role(&limited, "balanced"), Some("gpt-6.4-sol"));
    assert_eq!(role(&limited, "fast"), Some("gpt-6-luna"));
}

#[test]
fn bundled_models_fill_every_role_without_a_live_list() {
    for provider in ["claude", "codex", "antigravity"] {
        for role in ["quality", "balanced", "fast"] {
            assert!(
                !bundled_model(provider, role).is_empty(),
                "{provider} {role}"
            );
        }
    }
    assert_eq!(bundled_model("claude", "quality"), "claude-opus-5-6");
    assert_eq!(bundled_model("codex", "balanced"), "gpt-6.2-sol");
    assert_eq!(bundled_model("antigravity", "balanced"), "gemini-3.8-flash");
}

#[test]
fn openai_filter_excludes_specialty_and_background_models() {
    for model in [
        "gpt-6.3-astra",
        "gpt-6-luna",
        "gpt-5.6-terra",
        "gpt-4.1",
        "o3",
        "o4-mini",
    ] {
        assert!(is_openai_model(model), "{model}");
    }
    for model in [
        "text-embedding-3-large",
        "gpt-image-2",
        "gpt-realtime-2",
        "gpt-5.3-codex",
        "gpt-4o-search-preview",
        "omni-moderation-latest",
        "ft:gpt-4.1:org:custom",
        "o1-pro",
        "o3-pro",
        "gpt-5-pro",
        "gpt-5.2-pro-2025-12-11",
        "gpt-3.5-turbo-instruct",
    ] {
        assert!(!is_openai_model(model), "{model}");
    }
}

#[test]
fn local_discovery_trims_the_base_url_like_the_chat_endpoint() {
    assert_eq!(
        local_models_base(" http://localhost:11434/v1/ "),
        "http://localhost:11434/v1"
    );
}

#[test]
fn cache_reader_is_bounded() {
    let temp = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(temp.path(), b"123456789").unwrap();
    assert_eq!(read_file_limited(temp.path(), 9).unwrap(), b"123456789");
    assert!(read_file_limited(temp.path(), 8).is_none());
}

#[test]
fn legacy_or_different_policy_caches_are_rejected() {
    let settings = Settings {
        openai_api_key: "account-one-secret".to_string(),
        ..Default::default()
    };
    let legacy = CacheEnvelope {
        saved_at: now_epoch(),
        ..Default::default()
    };
    assert!(!cache_matches_context(&legacy, "codex", "api", &settings));

    let current = CacheEnvelope {
        schema_version: CACHE_SCHEMA_VERSION,
        policy_fingerprint: bundled_policy_fingerprint(),
        credential_fingerprint: catalog_credential_fingerprint("codex", "api", &settings),
        saved_at: now_epoch(),
        ..Default::default()
    };
    assert!(cache_matches_context(&current, "codex", "api", &settings));

    let other_account = Settings {
        openai_api_key: "account-two-secret".to_string(),
        ..Default::default()
    };
    assert!(!cache_matches_context(
        &current,
        "codex",
        "api",
        &other_account
    ));
    assert!(!serde_json::to_string(&current)
        .unwrap()
        .contains("account-one-secret"));
}

#[test]
fn discovery_output_is_bounded_but_fully_drained() {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(async {
            let (mut writer, reader) = tokio::io::duplex(8);
            let writing = tokio::spawn(async move {
                writer.write_all(b"123456789").await.unwrap();
            });
            let (bytes, overflowed) = read_discovery_output(reader, 4).await.unwrap();
            writing.await.unwrap();
            assert_eq!(bytes, b"1234");
            assert!(overflowed);
        });
}

fn test_catalog(source: &str) -> ModelCatalog {
    ModelCatalog {
        provider: "test".into(),
        source: source.into(),
        ..Default::default()
    }
}

fn test_discovery_key(provider: &str) -> DiscoveryKey {
    DiscoveryKey {
        provider: provider.into(),
        transport: "api".into(),
        endpoint_fingerprint: "endpoint-fingerprint".into(),
        credential_fingerprint: "credential-fingerprint".into(),
        catalog_revision: "catalog-revision".into(),
    }
}

#[test]
fn identical_discovery_keys_share_one_operation() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let calls = Arc::new(AtomicUsize::new(0));
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let release = Arc::new(tokio::sync::Notify::new());
        let first_calls = Arc::clone(&calls);
        let first_release = Arc::clone(&release);
        let first = tokio::spawn(single_flight_discovery(
            test_discovery_key("same-key"),
            move || async move {
                first_calls.fetch_add(1, Ordering::SeqCst);
                let _ = started_tx.send(());
                first_release.notified().await;
                Ok(test_catalog("shared"))
            },
        ));
        started_rx.await.unwrap();
        let second_calls = Arc::clone(&calls);
        let second = tokio::spawn(single_flight_discovery(
            test_discovery_key("same-key"),
            move || async move {
                second_calls.fetch_add(1, Ordering::SeqCst);
                Ok(test_catalog("duplicate"))
            },
        ));
        tokio::time::sleep(Duration::from_millis(10)).await;
        release.notify_one();
        let first = first.await.unwrap().unwrap();
        let second = second.await.unwrap().unwrap();
        assert_eq!(first.source, "shared");
        assert_eq!(second.source, "shared");
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    });
}

#[test]
fn completed_cli_catalogs_are_reused_until_an_explicit_refresh() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let calls = Arc::new(AtomicUsize::new(0));
        let probe = |key: DiscoveryKey, stale: bool| {
            let calls = Arc::clone(&calls);
            single_flight_discovery(key, move || async move {
                calls.fetch_add(1, Ordering::SeqCst);
                let mut catalog = test_catalog("probe");
                catalog.stale = stale;
                Ok(catalog)
            })
        };
        let mut cli = test_discovery_key("cli-reuse");
        cli.transport = "cli".into();
        probe(cli.clone(), false).await.unwrap();
        probe(cli.clone(), false).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        resolution::forget_completed_flight(&cli);
        probe(cli.clone(), false).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        resolution::forget_completed_flight(&cli);

        // Stale fallbacks and API catalogs are not kept in memory.
        calls.store(0, Ordering::SeqCst);
        let mut stale = test_discovery_key("cli-stale");
        stale.transport = "cli".into();
        probe(stale.clone(), true).await.unwrap();
        probe(stale, true).await.unwrap();
        let api = test_discovery_key("api-no-reuse");
        probe(api.clone(), false).await.unwrap();
        probe(api, false).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 4);
    });
}

#[test]
fn different_discovery_keys_run_in_parallel() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let gate = Arc::new(tokio::sync::Barrier::new(2));
        let first_gate = Arc::clone(&gate);
        let first = tokio::spawn(single_flight_discovery(
            test_discovery_key("provider-a"),
            move || async move {
                first_gate.wait().await;
                Ok(test_catalog("a"))
            },
        ));
        let second_gate = Arc::clone(&gate);
        let second = tokio::spawn(single_flight_discovery(
            test_discovery_key("provider-b"),
            move || async move {
                second_gate.wait().await;
                Ok(test_catalog("b"))
            },
        ));
        let first = first.await.unwrap().unwrap();
        let second = second.await.unwrap().unwrap();
        assert_eq!(first.source, "a");
        assert_eq!(second.source, "b");
    });
}

#[test]
fn discovery_key_is_context_bound_without_retaining_secrets() {
    let first = Settings {
        local_base_url: "HTTP://LOCALHOST:11434/v1/".into(),
        local_api_key: "one-very-secret-key".into(),
        ..Default::default()
    };
    let equivalent = Settings {
        local_base_url: "http://localhost:11434/v1".into(),
        local_api_key: first.local_api_key.clone(),
        ..Default::default()
    };
    let other_endpoint = Settings {
        local_base_url: "http://localhost:22445/v1".into(),
        local_api_key: first.local_api_key.clone(),
        ..Default::default()
    };
    let other_credential = Settings {
        local_base_url: first.local_base_url.clone(),
        local_api_key: "another-very-secret-key".into(),
        ..Default::default()
    };
    let first_key = discovery_key("local", "api", &first);
    assert_eq!(first_key, discovery_key("local", "api", &equivalent));
    assert_ne!(first_key, discovery_key("local", "api", &other_endpoint));
    assert_ne!(first_key, discovery_key("local", "api", &other_credential));
    let mut newer_catalog = first_key.clone();
    newer_catalog.catalog_revision.push_str(":next");
    assert_ne!(first_key, newer_catalog);
    let debug = format!("{first_key:?}");
    assert!(!debug.contains(&first.local_api_key));
    assert!(!debug.contains(&first.local_base_url));
}

#[test]
fn google_cli_discovery_is_rejected_before_any_subprocess() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert!(runtime
        .block_on(cli_catalog(
            "antigravity",
            crate::agent_runtime::claude::AuthMode::Subscription
        ))
        .unwrap_err()
        .contains("Unknown CLI provider"));
}

#[test]
fn retired_gemini_provider_id_is_rejected_by_both_transports() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let settings = Settings::default();
    let api = runtime.block_on(api_catalog("gemini", &settings));
    assert!(api.unwrap_err().contains("Unknown model provider"));
    let cli = runtime.block_on(cli_catalog(
        "gemini",
        crate::agent_runtime::claude::AuthMode::Subscription,
    ));
    assert!(cli.unwrap_err().contains("Unknown CLI provider"));
}

#[test]
fn antigravity_api_credentials_bind_to_the_google_key() {
    let account_one = Settings {
        google_api_key: "key-one".into(),
        ..Default::default()
    };
    let account_two = Settings {
        google_api_key: "key-two".into(),
        ..Default::default()
    };
    assert_ne!(
        catalog_credential_fingerprint("antigravity", "api", &account_one),
        catalog_credential_fingerprint("antigravity", "api", &account_two)
    );
    // CLI accounts have no stable fingerprint input, so the key is not bound.
    assert_eq!(
        catalog_credential_fingerprint("claude", "cli", &account_one),
        catalog_credential_fingerprint("claude", "cli", &account_two)
    );
}

#[test]
fn discovery_errors_name_the_program() {
    let error = serde_json::json!({ "code": -32000, "message": "Connection timed out" });
    assert_eq!(
        provider_discovery_error("codex", &error),
        format!("codex discovery returned {error}")
    );
}

#[test]
fn claude_sdk_models_are_account_aware_and_skip_default_sentinel() {
    let initialization = serde_json::json!({
        "models": [
            {
                "value": "default",
                "resolvedModel": "claude-opus-4-8[1m]",
                "displayName": "Default (recommended)",
                "description": "Account default"
            },
            {
                "value": "opus[1m]",
                "resolvedModel": "claude-opus-4-8[1m]",
                "displayName": "Opus",
                "description": "Everyday complex tasks",
                "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
            },
            {
                "value": "claude-fable-5[1m]",
                "resolvedModel": "claude-fable-5",
                "displayName": "Fable",
                "description": "Hardest and longest-running tasks",
                "supportedEffortLevels": ["low", "medium", "high", "xhigh", "max"]
            }
        ]
    });
    let mut catalog = base_catalog("claude", "cli", "installed_cli");
    populate_claude_models(&mut catalog, &initialization).unwrap();

    assert_eq!(
        catalog.default_model.as_deref(),
        Some("claude-opus-4-8[1m]")
    );
    assert_eq!(catalog.models.len(), 2);
    assert_eq!(catalog.models[0].id, "opus[1m]");
    assert!(catalog.models[0].is_default);
    assert_eq!(catalog.models[1].id, "claude-fable-5[1m]");
    assert_eq!(catalog.models[1].display_name, "Fable");
    assert_eq!(
        catalog.models[1].supported_efforts,
        ["low", "medium", "high", "xhigh", "max"]
    );
}

#[tokio::test]
async fn a_reply_that_trickles_in_cannot_outlast_the_discovery_limit() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut request = [0; 1024];
        let _ = stream.read(&mut request).await;
        let head =
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: 100000\r\n\r\n";
        let _ = stream.write_all(head.as_bytes()).await;
        // Never silent for long, and never finished.
        while stream.write_all(b" ").await.is_ok() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    let settings = Settings {
        local_base_url: format!("http://127.0.0.1:{port}/v1"),
        ..Settings::default()
    };
    let started = std::time::Instant::now();
    let outcome = api_catalog_within(Duration::from_millis(300), "local", &settings).await;
    assert_eq!(outcome.unwrap_err(), "Model discovery timed out.");
    assert!(started.elapsed() < Duration::from_secs(5));
}

/// `ollama pull qwen3.6` installs what Ollama then lists as `qwen3.6:latest`.
#[tokio::test]
async fn a_local_model_is_found_without_its_latest_tag() {
    let (url, _) = crate::local_models::server::tests::serve(|path, _| match path {
        "/v1/models" => (
            200,
            "application/json",
            r#"{"data":[{"id":"qwen3.6:latest"},{"id":"gemma:2b"}]}"#.into(),
        ),
        _ => (404, "text/plain", String::new()),
    });
    let settings = Settings {
        local_base_url: url,
        ..Settings::default()
    };
    let pinned = |model: &str| ModelSelection::Pinned {
        model: model.into(),
    };
    let found = resolve("local", &settings, Some(&pinned("qwen3.6")))
        .await
        .unwrap();
    assert_eq!(found.command_model.as_deref(), Some("qwen3.6:latest"));
    // Only a missing tag is filled in, never another model.
    let missing = resolve("local", &settings, Some(&pinned("gemma")))
        .await
        .unwrap_err();
    assert!(missing.contains("not available"), "{missing}");
}
