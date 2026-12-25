use super::*;

#[test]
fn finished_review_runs_reconcile_from_their_captured_document() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = crate::runs::RunWriter::create_in(temp.path(), "abc123_review").unwrap();
    writer
        .add_text(
            crate::runs::DOCUMENT_TEXT_PATH,
            "Readable document",
            "document",
            "Captured paper text",
        )
        .unwrap();
    let report = crate::models::PipelineReport {
        orientation: serde_json::json!({}),
        step_outputs: vec![],
        stage_usage: Vec::new(),
        failed_steps: vec![],
        products: Default::default(),
        quality: Default::default(),
        referee_reports: vec![],
        editor: None,
        report_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        paper_hash: "hash".into(),
    };
    writer
        .add_text(
            "report.json",
            "Report data",
            "context",
            &serde_json::to_string(&report).unwrap(),
        )
        .unwrap();
    writer
        .add_text("report.md", "Report", "report", "# Report")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let manifest: crate::runs::RunManifest =
        serde_json::from_str(&std::fs::read_to_string(run_dir.join("manifest.json")).unwrap())
            .unwrap();
    let value = recovered_value(&run_dir, "abc123_review", &manifest).unwrap();
    assert_eq!(value["extracted_text"], "Captured paper text");
    assert_eq!(value["markdown"], "# Report");
    assert_eq!(value["run_id"], "abc123_review");
}

fn device(local_base_url: &str, local_api_key: &str) -> crate::settings::Settings {
    crate::settings::Settings {
        anthropic_api_key: "anthropic-key".into(),
        openai_api_key: "openai-key".into(),
        google_api_key: "google-key".into(),
        local_base_url: local_base_url.into(),
        local_api_key: local_api_key.into(),
        ..Default::default()
    }
}

fn prepared_with(local_base_url: &str) -> crate::settings::Settings {
    crate::settings::Settings {
        local_base_url: local_base_url.into(),
        ..Default::default()
    }
}

#[test]
fn a_local_key_never_binds_to_the_server_an_automation_was_prepared_with() {
    use super::super::rerun::{bind_device_credentials, LocalServerChanged};
    // A Review that can call the local server is refused, and gets no key.
    let mut prepared = prepared_with("https://old.example/v1");
    let refused = bind_device_credentials(
        &mut prepared,
        &device("https://new.example/v1", "key-for-new"),
        true,
    );
    assert_eq!(refused, Err(LocalServerChanged));
    for key in [
        &prepared.anthropic_api_key,
        &prepared.openai_api_key,
        &prepared.google_api_key,
        &prepared.local_api_key,
    ] {
        assert!(key.is_empty());
    }
    // One that cannot still runs with its other keys, and never the local one.
    let mut prepared = prepared_with("https://old.example/v1");
    bind_device_credentials(
        &mut prepared,
        &device("https://new.example/v1", "key-for-new"),
        false,
    )
    .unwrap();
    assert!(prepared.local_api_key.is_empty());
    assert_eq!(prepared.local_base_url, "https://old.example/v1");
    assert_eq!(prepared.anthropic_api_key, "anthropic-key");
    assert_eq!(prepared.openai_api_key, "openai-key");
    assert_eq!(prepared.google_api_key, "google-key");
    // The same address, written another way, keeps every key.
    let mut prepared = prepared_with(" https://old.example/v1/ ");
    bind_device_credentials(
        &mut prepared,
        &device("https://old.example/v1", "key-for-old"),
        true,
    )
    .unwrap();
    assert_eq!(prepared.local_api_key, "key-for-old");
    assert_eq!(prepared.anthropic_api_key, "anthropic-key");
    assert_eq!(prepared.openai_api_key, "openai-key");
    assert_eq!(prepared.google_api_key, "google-key");
    // Without a local key, nothing can reach the old server's address.
    let mut prepared = prepared_with("https://old.example/v1");
    bind_device_credentials(&mut prepared, &device("https://new.example/v1", ""), true).unwrap();
    assert!(prepared.local_api_key.is_empty());
    assert_eq!(prepared.openai_api_key, "openai-key");
}

/// A changed local server address refuses only Reviews that can call that
/// server, through a step or the usage-limit backup.
#[test]
fn a_claude_review_runs_after_the_local_server_address_changes() {
    use super::super::rerun::{bind_device_credentials, uses_local_server, LocalServerChanged};
    let template = crate::pipeline_config::workflow_template().unwrap();
    let with_agents = |agent: &str| {
        let mut config = template.config.clone();
        for step in &mut config.steps {
            step.agents = vec![agent.into()];
        }
        config
    };
    let claude = with_agents("claude");
    let local = with_agents("local");
    let prepared = crate::settings::Settings {
        preferred_provider: "claude".into(),
        default_orientation_agent: "claude".into(),
        default_merge_agent: "claude".into(),
        local_base_url: "https://old.example/v1".into(),
        ..Default::default()
    };
    let paper = Some("/papers/paper.md");
    let current = device("https://new.example/v1", "key-for-new");

    assert!(!uses_local_server(&prepared, &claude, paper, None));
    let mut settings = prepared.clone();
    bind_device_credentials(&mut settings, &current, false).unwrap();
    assert_eq!(settings.anthropic_api_key, "anthropic-key");
    assert!(settings.local_api_key.is_empty());

    assert!(uses_local_server(&prepared, &local, paper, None));
    let backup = crate::settings::Settings {
        usage_limit_fallback_agent: "local".into(),
        ..prepared.clone()
    };
    assert!(uses_local_server(&backup, &claude, paper, None));
    let mut settings = backup;
    assert_eq!(
        bind_device_credentials(&mut settings, &current, true),
        Err(LocalServerChanged)
    );
}

/// The dependency check contacts the local server with its key before any
/// model call, so the refusal must come first. Settings are read from HOME,
/// which a test thread cannot switch in place, so this runs in a child process.
#[cfg(unix)]
#[tokio::test]
async fn an_automation_review_refuses_before_its_old_local_server_is_contacted() {
    use std::io::{Read as _, Write as _};
    use std::sync::{Arc, Mutex};
    const CHILD: &str = "PIPELINE_AUTOMATION_LOCAL_KEY_TEST_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let home = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "an_automation_review_refuses_before_its_old_local_server_is_contacted",
                ),
                "--nocapture",
            ])
            .env(CHILD, home.path())
            .env("HOME", home.path())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(home.path().join("verified").exists());
        return;
    };
    let home = std::path::PathBuf::from(home);
    assert_eq!(
        crate::storage::local_root().unwrap(),
        home.join(".pipeline")
    );
    // The server the automation was prepared with records what reaches it.
    let old_server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let old_url = format!("http://{}/v1", old_server.local_addr().unwrap());
    let received = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = received.clone();
    std::thread::spawn(move || {
        for mut stream in old_server.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(1)));
            let mut request = [0u8; 4096];
            let read = stream.read(&mut request).unwrap_or(0);
            seen.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&request[..read]).into_owned());
            let _ = stream.write_all(b"HTTP/1.1 503 Unavailable\r\nContent-Length: 0\r\n\r\n");
        }
    });
    let current = crate::settings::Settings {
        preferred_provider: "local".into(),
        default_orientation_agent: "local".into(),
        local_base_url: "http://127.0.0.1:9/v1".into(),
        local_api_key: "key-for-the-new-server".into(),
        local_model: "fixture".into(),
        ..Default::default()
    };
    crate::settings::save(&current).unwrap();
    let template = crate::pipeline_config::workflow_template().unwrap();
    let mut profile =
        crate::pipeline_config::ProfileData::from_config(template.name, &template.config);
    for step in &mut profile.steps {
        step.agents = vec!["local".into()];
    }
    let document = crate::pipeline_config::WorkflowDocument::from_profile_data(profile).unwrap();
    let pinned = PinnedReview {
        profile_id: "a".into(),
        profile_name: "Fixture".into(),
        workflow_json: document.canonical_json,
        settings: crate::settings::Settings {
            local_base_url: old_url,
            local_api_key: String::new(),
            ..current.clone()
        },
        catalog_revision: String::new(),
    };
    let input = home.join("paper.md");
    std::fs::write(&input, "# Paper\n\nA short paper.").unwrap();
    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    for (refreshable, remedy) in [
        (true, "Use current conversation settings"),
        (false, "Set up this automation again"),
    ] {
        let (_stop, stop) = tokio::sync::watch::channel(false);
        let error = execute(
            TaskOwner {
                operation: format!("operation-{refreshable}"),
                record_run: Arc::new(|_| Ok(())),
            },
            pinned.clone(),
            input.to_string_lossy().into_owned(),
            "document".into(),
            Default::default(),
            refreshable,
            bus.clone(),
            stop,
        )
        .await
        .unwrap_err();
        assert!(error.contains("local model server"), "{error}");
        assert!(error.contains(remedy), "{error}");
    }
    assert!(
        received.lock().unwrap().is_empty(),
        "{:?}",
        received.lock().unwrap()
    );
    std::fs::write(home.join("verified"), "").unwrap();
}
