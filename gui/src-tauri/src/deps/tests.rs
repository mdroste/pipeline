#[cfg(unix)]
use super::check_claude_auth;
use super::{
    cli_auth_status, cli_setup_recommendation, dependency_ready, google_dependency,
    parse_host_port, pdf_dependency_requirements, pdf_extraction_may_run, required_providers,
    run_providers, unavailable_backup, CliAuthStatus, DepStatus,
};
#[cfg(unix)]
use crate::env::{probe_resolved, resolve_command_in};
#[cfg(unix)]
use std::path::Path;

#[cfg(unix)]
fn write_fixture(path: &Path, contents: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, contents).unwrap();
}

#[test]
fn parse_ollama_default() {
    assert_eq!(
        parse_host_port("http://localhost:11434/v1"),
        Some(("localhost".into(), 11434))
    );
}

#[test]
fn parse_no_port_defaults_by_scheme() {
    assert_eq!(
        parse_host_port("http://myhost/v1"),
        Some(("myhost".into(), 80))
    );
    assert_eq!(
        parse_host_port("https://myhost/v1"),
        Some(("myhost".into(), 443))
    );
}

#[test]
fn parse_no_path() {
    assert_eq!(
        parse_host_port("http://127.0.0.1:1234"),
        Some(("127.0.0.1".into(), 1234))
    );
}

#[test]
fn parse_rejects_garbage() {
    assert_eq!(parse_host_port(""), None);
    assert_eq!(parse_host_port("localhost:11434"), None); // no scheme
    assert_eq!(parse_host_port("http://"), None);
    assert_eq!(parse_host_port("http://host:notaport/v1"), None);
}

#[test]
fn google_readiness_is_api_only_for_legacy_subscription_settings() {
    for key in ["", "   ", "configured-key"] {
        let settings = crate::settings::Settings {
            antigravity_access_mode: "subscription".into(),
            google_api_key: key.into(),
            ..Default::default()
        };
        let dependency = google_dependency(&settings, true);
        assert_eq!(settings.model_transport("antigravity"), "api");
        assert_eq!(dependency.name, "Google API");
        assert_eq!(dependency_ready(&dependency), !key.trim().is_empty());
        assert_eq!(dependency.cli_auth_status, None);
        assert!(dependency.path.is_empty());
        assert!(dependency_ready(&google_dependency(&settings, false)));
    }
}

#[test]
fn active_profile_explicit_agents_are_required() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".to_string(),
        ..Default::default()
    };
    let explicit = crate::pipeline_config::StepConfig {
        id: "antigravity-review".to_string(),
        agents: vec!["antigravity".to_string()],
        ..Default::default()
    };
    let config = crate::pipeline_config::PipelineConfig {
        steps: vec![explicit],
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: crate::pipeline_config::ExtractionConfig {
            method: "pdftotext".to_string(),
            ..Default::default()
        },
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };

    let required = required_providers(&settings, Some(&config), false, None, None);
    assert_eq!(
        required,
        ["claude".to_string(), "antigravity".to_string()]
            .into_iter()
            .collect()
    );
}

#[test]
fn usage_limit_backup_is_not_needed_to_start_a_run() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".to_string(),
        usage_limit_fallback_agent: "codex".to_string(),
        ..Default::default()
    };
    let required = required_providers(&settings, None, false, None, None);
    assert!(required.contains("claude"));
    assert!(!required.contains("codex"));
}

#[test]
fn a_backup_is_flagged_only_when_it_could_not_run() {
    let dependency = |name: &str, found: bool, authenticated: Option<bool>| DepStatus {
        plan_notice_needed: false,
        plan_waits_for_notice: false,
        name: name.into(),
        found,
        version: String::new(),
        path: String::new(),
        required: false,
        hint: String::new(),
        help_url: None,
        authenticated,
        sign_in_ends: None,
        cli_auth_status: None,
    };
    let settings = |backup: &str| crate::settings::Settings {
        usage_limit_fallback_agent: backup.into(),
        ..Default::default()
    };
    let report = crate::deps::DepsReport {
        deps: vec![
            dependency("ChatGPT (reviews)", true, Some(false)),
            dependency("Google API", true, Some(true)),
            dependency("Local LLM server", false, None),
        ],
        ready: true,
    };

    assert_eq!(
        unavailable_backup(&settings("codex"), &report).as_deref(),
        Some("codex")
    );
    assert_eq!(
        unavailable_backup(&settings("local"), &report).as_deref(),
        Some("local")
    );
    assert_eq!(unavailable_backup(&settings("antigravity"), &report), None);
    assert_eq!(unavailable_backup(&settings(""), &report), None);
}

#[test]
fn run_providers_list_every_required_provider_in_display_order() {
    let settings = crate::settings::Settings {
        preferred_provider: "local".to_string(),
        default_orientation_agent: "codex".to_string(),
        default_merge_agent: "codex".to_string(),
        usage_limit_fallback_agent: "antigravity".to_string(),
        auto_revision_reconciliation: true,
        ..Default::default()
    };
    let config = crate::pipeline_config::PipelineConfig {
        steps: vec![crate::pipeline_config::StepConfig {
            id: "review".to_string(),
            agents: vec!["claude".to_string()],
            ..Default::default()
        }],
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: crate::pipeline_config::ExtractionConfig {
            method: "pdftotext".to_string(),
            ..Default::default()
        },
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };

    assert_eq!(
        run_providers(&settings, &config, false, None, None),
        ["claude", "codex", "antigravity", "local"]
    );
}

#[test]
fn inherited_merge_default_is_required_for_multi_provider_steps() {
    let settings = crate::settings::Settings {
        default_merge_agent: "codex".to_string(),
        ..Default::default()
    };
    let config = crate::pipeline_config::PipelineConfig {
        steps: vec![crate::pipeline_config::StepConfig {
            id: "multi-provider-review".to_string(),
            agents: vec!["claude".to_string(), "antigravity".to_string()],
            ..Default::default()
        }],
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: crate::pipeline_config::ExtractionConfig {
            method: "pdftotext".to_string(),
            ..Default::default()
        },
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };

    let required = required_providers(&settings, Some(&config), false, None, None);
    assert!(required.contains("codex"));
}

#[test]
fn llm_extraction_requires_a_provider_only_for_a_possible_pdf_input() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".to_string(),
        pdf_extractor: "llm".to_string(),
        ..Default::default()
    };
    let mut config = crate::pipeline_config::PipelineConfig {
        steps: Vec::new(),
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: Default::default(),
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };
    assert!(required_providers(
        &settings,
        Some(&config),
        false,
        Some("/papers/paper.pdf"),
        None,
    )
    .contains("claude"));
    assert!(required_providers(
        &settings,
        Some(&config),
        false,
        Some("/papers/paper.tex"),
        None,
    )
    .contains("claude"));

    config.extraction.input_mode = "none".to_string();
    assert!(required_providers(&settings, Some(&config), false, None, None).contains("claude"));
    config.extraction.input_mode = "folder".to_string();
    assert!(required_providers(&settings, Some(&config), false, None, None).contains("claude"));
}

#[test]
fn selected_named_pdf_inputs_participate_in_readiness() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".to_string(),
        pdf_extractor: "llm".to_string(),
        ..Default::default()
    };
    let mut config = crate::pipeline_config::PipelineConfig {
        steps: Vec::new(),
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: crate::pipeline_config::ExtractionConfig {
            input_mode: "none".to_string(),
            extra_inputs: vec![crate::pipeline_config::InputSlot {
                key: "appendix".to_string(),
                label: String::new(),
                mode: "document".to_string(),
                required: false,
                ..Default::default()
            }],
            ..Default::default()
        },
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };
    let pdf = std::collections::HashMap::from([(
        "appendix".to_string(),
        "/papers/appendix.PDF".to_string(),
    )]);
    assert!(pdf_extraction_may_run(&config, None, Some(&pdf)));
    assert!(
        required_providers(&settings, Some(&config), false, None, Some(&pdf)).contains("claude")
    );

    let tex = std::collections::HashMap::from([(
        "appendix".to_string(),
        "/papers/appendix.tex".to_string(),
    )]);
    assert!(!pdf_extraction_may_run(&config, None, Some(&tex)));
    assert!(
        required_providers(&settings, Some(&config), false, None, Some(&tex)).contains("claude")
    );

    config.extraction.extra_inputs[0].mode = "folder".to_string();
    assert!(!pdf_extraction_may_run(&config, None, Some(&pdf)));
    let attachment = |file: &str| {
        let inputs = std::collections::HashMap::from([(
            crate::pipeline::attachments::key(1, false),
            file.into(),
        )]);
        pdf_extraction_may_run(&config, Some("paper.tex"), Some(&inputs))
    };
    assert!(attachment("appendix.PDF"));
    assert!(!attachment("appendix.tex"));
    assert!(!attachment("analysis.do"));
}

#[test]
fn pdf_dependencies_follow_the_effective_extractor() {
    let mut settings = crate::settings::Settings {
        preferred_provider: "claude".to_string(),
        pdf_extractor: "llm".to_string(),
        ..Default::default()
    };
    let mut config = crate::pipeline_config::PipelineConfig {
        steps: Vec::new(),
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: Default::default(),
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };

    let llm =
        pdf_dependency_requirements(&settings, Some(&config), Some("/papers/paper.pdf"), None);
    assert!(llm.extraction);
    assert!(llm.pdftotext);
    assert!(!llm.pdftoppm);
    assert!(!llm.paddle_full);
    assert!(llm.configuration_ready);

    config.extraction.method = "paddleocr-vl-full".to_string();
    let full =
        pdf_dependency_requirements(&settings, Some(&config), Some("/papers/paper.pdf"), None);
    assert!(full.extraction);
    // The Full Parser refuses to run without the pdftotext page map, so
    // preflight must flag a missing pdftotext before the run starts.
    assert!(full.pdftotext);
    assert!(!full.pdftoppm);
    assert!(full.paddle_full);
    assert!(full.configuration_ready);

    config.extraction.method = "llm".to_string();
    settings.preferred_provider = "local".to_string();
    let unsupported =
        pdf_dependency_requirements(&settings, Some(&config), Some("/papers/paper.pdf"), None);
    assert!(!unsupported.configuration_ready);

    let tex =
        pdf_dependency_requirements(&settings, Some(&config), Some("/papers/paper.tex"), None);
    assert!(!tex.extraction);
    assert!(tex.configuration_ready);
    let pptx =
        pdf_dependency_requirements(&settings, Some(&config), Some("/slides/deck.PPTX"), None);
    assert!(!pptx.extraction);
    assert!(pptx.configuration_ready);
}

#[test]
#[cfg(unix)]
fn codex_login_is_only_probed_for_explicit_legacy_subscription() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let executable = temp.path().join("codex");
    let marker = temp.path().join("login-probed");
    write_fixture(
        &executable,
        &format!("#!/bin/sh\ntouch '{}'\nexit 0\n", marker.display()),
    );
    std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command = super::ResolvedCommand::direct(executable);
    let mut settings = crate::settings::Settings::default();
    assert_eq!(super::checks::check_codex_auth(&command, &settings), None);
    assert!(!marker.exists());

    settings.codex_backend = "legacy_cli".into();
    settings.codex_access_mode = "api".into();
    assert_eq!(super::checks::check_codex_auth(&command, &settings), None);
    assert!(!marker.exists());

    settings.codex_access_mode = "subscription".into();
    assert_eq!(
        super::checks::check_codex_auth(&command, &settings),
        Some(true)
    );
}

#[test]
#[cfg(unix)]
fn version_and_auth_probes_fail_closed() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin with spaces");
    let failing = bin.join("failing-provider");
    write_fixture(&failing, "#!/bin/sh\nexit 7\n");
    std::fs::set_permissions(&failing, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command =
        resolve_command_in("failing-provider", std::slice::from_ref(&bin), false, None).unwrap();
    assert_eq!(probe_resolved(&command, &["--version"]), None);

    let empty_version = bin.join("empty-version");
    write_fixture(&empty_version, "#!/bin/sh\nexit 0\n");
    std::fs::set_permissions(&empty_version, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command =
        resolve_command_in("empty-version", std::slice::from_ref(&bin), false, None).unwrap();
    assert_eq!(probe_resolved(&command, &["--version"]), None);

    let malformed_auth = bin.join("malformed-auth");
    write_fixture(&malformed_auth, "#!/bin/sh\nprintf 'not-json\\n'\n");
    std::fs::set_permissions(&malformed_auth, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command = resolve_command_in("malformed-auth", &[bin], false, None).unwrap();
    assert_eq!(check_claude_auth(&command), None);
}

#[test]
#[cfg(unix)]
fn claude_auth_uses_json_state_even_when_signed_out_exits_nonzero() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    let signed_out = bin.join("signed-out");
    write_fixture(
        &signed_out,
        "#!/bin/sh\nprintf '{\"loggedIn\":false}\\n'\nexit 1\n",
    );
    std::fs::set_permissions(&signed_out, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command = resolve_command_in("signed-out", &[bin], false, None).unwrap();
    assert_eq!(check_claude_auth(&command), Some(false));
}

#[test]
#[cfg(unix)]
fn claude_auth_requires_success_status_for_signed_in_payload() {
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    let contradictory = bin.join("contradictory-auth");
    write_fixture(
        &contradictory,
        "#!/bin/sh\nprintf '{\"loggedIn\":true}\\n'\nexit 1\n",
    );
    std::fs::set_permissions(&contradictory, std::fs::Permissions::from_mode(0o755)).unwrap();
    let command = resolve_command_in("contradictory-auth", &[bin], false, None).unwrap();
    assert_eq!(check_claude_auth(&command), Some(false));
}

#[test]
#[cfg(unix)]
fn claude_sign_in_end_is_read_only_from_a_valid_sign_in() {
    use super::checks::check_claude_auth_mode;
    use crate::agent_runtime::claude::AuthMode;
    use std::os::unix::fs::PermissionsExt;

    let temp = tempfile::tempdir().unwrap();
    let bin = temp.path().join("bin");
    let signed_in = r#""loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","forcedLoginMethod":"claudeai","subscriptionType":"max""#;
    for (name, fields, exit, ends) in [
        (
            "ends",
            format!(r#"{signed_in},"loginExpiresAt":"2027-01-04T09:30:00Z""#),
            0,
            Some("2027-01-04T09:30:00Z"),
        ),
        ("older-cli", signed_in.to_string(), 0, None),
        (
            "no-date",
            format!(r#"{signed_in},"loginExpiresAt":null"#),
            0,
            None,
        ),
        (
            "unreadable",
            format!(r#"{signed_in},"loginExpiresAt":"soon""#),
            0,
            None,
        ),
        (
            "signed-out",
            r#""loggedIn":false,"loginExpiresAt":"2027-01-04T09:30:00Z""#.to_string(),
            1,
            None,
        ),
    ] {
        let cli = bin.join(name);
        write_fixture(
            &cli,
            &format!("#!/bin/sh\nprintf '%s\\n' '{{{fields}}}'\nexit {exit}\n"),
        );
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        let command = resolve_command_in(name, std::slice::from_ref(&bin), false, None).unwrap();
        let sign_in = check_claude_auth_mode(&command, AuthMode::Subscription).unwrap();
        assert_eq!(sign_in.valid, exit == 0, "{name}");
        assert_eq!(sign_in.ends.as_deref(), ends, "{name}");
    }
}

#[test]
fn cli_auth_status_is_tri_state_and_only_applies_to_installed_clis() {
    assert_eq!(cli_auth_status(false, None), None);
    assert_eq!(
        cli_auth_status(true, Some(true)),
        Some(CliAuthStatus::SignedIn)
    );
    assert_eq!(
        cli_auth_status(true, Some(false)),
        Some(CliAuthStatus::SignedOut)
    );
    assert_eq!(cli_auth_status(true, None), Some(CliAuthStatus::Unknown));
}

#[test]
fn windows_cli_setup_uses_official_guides_instead_of_npm_commands() {
    for (product, command, expected_url) in [
        (
            "Claude Code",
            "npm install -g @anthropic-ai/claude-code",
            "https://code.claude.com/docs/en/installation",
        ),
        (
            "Codex CLI",
            "npm install -g @openai/codex",
            "https://developers.openai.com/codex/cli/",
        ),
    ] {
        let (hint, url) = cli_setup_recommendation(product, command, false, true);
        assert!(!hint.contains("npm") && !hint.contains("curl"));
        assert!(hint.contains("Windows"));
        assert_eq!(url.as_deref(), Some(expected_url));
    }

    let (hint, url) =
        cli_setup_recommendation("Codex CLI", "npm install -g @openai/codex", true, true);
    assert!(hint.starts_with("Upgrade"));
    assert!(!hint.contains("curl"));
    assert!(url.is_some());
}

#[test]
fn non_windows_cli_setup_retains_package_manager_commands() {
    let command = "npm install -g @openai/codex";
    let (hint, url) = cli_setup_recommendation("Codex CLI", command, false, false);
    assert!(hint.contains(command));
    assert_eq!(url, None);
}

#[test]
fn unverified_cli_authentication_fails_closed() {
    let status = |name: &str, found: bool| DepStatus {
        plan_notice_needed: false,
        plan_waits_for_notice: false,
        name: name.to_string(),
        found,
        version: String::new(),
        path: String::new(),
        required: true,
        hint: String::new(),
        help_url: None,
        authenticated: None,
        sign_in_ends: None,
        cli_auth_status: Some(CliAuthStatus::Unknown),
    };
    assert!(!dependency_ready(&status("Codex CLI", true)));
    assert!(!dependency_ready(&status("Codex CLI", false)));
    assert!(!dependency_ready(&status("Claude CLI", true)));
}

#[test]
fn a_signed_in_claude_plan_is_not_ready_until_its_notice_is_confirmed() {
    let claude = |plan_notice_needed: bool| DepStatus {
        plan_notice_needed,
        plan_waits_for_notice: false,
        name: "Claude CLI".to_string(),
        found: true,
        version: "2.1.0".to_string(),
        path: String::new(),
        required: true,
        hint: String::new(),
        help_url: None,
        authenticated: Some(true),
        sign_in_ends: None,
        cli_auth_status: Some(CliAuthStatus::SignedIn),
    };
    assert!(dependency_ready(&claude(false)));
    assert!(!dependency_ready(&claude(true)));
    // The interface is told only when the notice is what is missing.
    let waiting = serde_json::to_value(claude(true)).unwrap();
    assert_eq!(waiting["plan_notice_needed"], true);
    let ready = serde_json::to_value(claude(false)).unwrap();
    assert!(ready.get("plan_notice_needed").is_none());
}

#[test]
fn a_waiting_claude_plan_is_reported_whatever_reviews_are_billed_to() {
    use super::checks::{plan_waits_for_notice, ClaudeSignIn};
    use super::ProbeScope::{Review, Setup};
    use crate::agent_runtime::claude::{AuthMode, PLAN_NOTICE};
    let sign_in = |valid| Some(ClaudeSignIn { valid, ends: None });
    let unasked = || -> Option<ClaudeSignIn> { panic!("Asked about the plan again") };

    // With the plan or an API key selected, the check already asked about it.
    let selected = |valid, confirmed| {
        plan_waits_for_notice(
            Setup,
            AuthMode::Subscription,
            confirmed,
            sign_in(valid).as_ref(),
            unasked,
        )
    };
    assert!(selected(true, 0));
    assert!(!selected(false, 0));
    assert!(!selected(true, PLAN_NOTICE));

    // Console billing asks once more, at set-up and only while it matters.
    let console = |scope, confirmed, plan: &dyn Fn() -> Option<ClaudeSignIn>| {
        plan_waits_for_notice(
            scope,
            AuthMode::Api,
            confirmed,
            sign_in(true).as_ref(),
            plan,
        )
    };
    assert!(console(Setup, 0, &|| sign_in(true)));
    assert!(!console(Setup, 0, &|| sign_in(false)));
    assert!(!console(Setup, 0, &|| None));
    assert!(!console(Setup, PLAN_NOTICE, &unasked));
    assert!(!console(Review, 0, &unasked));
}

#[test]
fn a_waiting_claude_plan_leaves_reviews_on_an_api_key_ready() {
    let claude = DepStatus {
        plan_notice_needed: false,
        plan_waits_for_notice: true,
        name: "Claude CLI".to_string(),
        found: true,
        version: "direct API".to_string(),
        path: String::new(),
        required: true,
        hint: String::new(),
        help_url: None,
        authenticated: Some(true),
        sign_in_ends: None,
        cli_auth_status: Some(CliAuthStatus::SignedIn),
    };
    assert!(dependency_ready(&claude));
    let reported = serde_json::to_value(&claude).unwrap();
    assert_eq!(reported["plan_waits_for_notice"], true);
    assert!(reported.get("plan_notice_needed").is_none());
}

#[test]
fn model_access_requires_every_required_provider() {
    let status = |name: &str, required: bool, found: bool, authenticated: Option<bool>| DepStatus {
        plan_notice_needed: false,
        plan_waits_for_notice: false,
        name: name.to_string(),
        found,
        version: String::new(),
        path: String::new(),
        required,
        hint: String::new(),
        help_url: None,
        authenticated,
        sign_in_ends: None,
        cli_auth_status: None,
    };
    // An available but unrequired provider must not mask a missing required
    // one — readiness is per required provider, not an OR over all of them.
    let missing_required = status("Claude CLI", true, false, None);
    let available_unrequired = status("Codex CLI", false, true, Some(true));
    let available_required = status("Google API", true, true, Some(true));
    assert!(![&missing_required, &available_unrequired]
        .into_iter()
        .all(dependency_ready));
    assert!([&available_required, &available_unrequired]
        .into_iter()
        .all(dependency_ready));
    let missing_unrequired = status("Claude CLI", false, false, None);
    assert!([&missing_unrequired].into_iter().all(dependency_ready));
}

#[test]
fn required_native_dependencies_do_not_need_authentication_metadata() {
    let status = |found| DepStatus {
        plan_notice_needed: false,
        plan_waits_for_notice: false,
        name: "pdftotext".to_string(),
        found,
        version: String::new(),
        path: String::new(),
        required: true,
        hint: String::new(),
        help_url: None,
        authenticated: None,
        sign_in_ends: None,
        cli_auth_status: None,
    };
    assert!(dependency_ready(&status(true)));
    assert!(!dependency_ready(&status(false)));
}

#[test]
fn local_ipv6_urls_use_standard_authority_parsing() {
    assert_eq!(
        parse_host_port("http://[::1]/v1"),
        Some(("[::1]".into(), 80))
    );
    assert_eq!(
        parse_host_port("https://[::1]/v1"),
        Some(("[::1]".into(), 443))
    );
    assert_eq!(
        parse_host_port("http://[::1]:11434/v1"),
        Some(("[::1]".into(), 11434))
    );
}

#[test]
fn generated_markdown_does_not_require_pdf_extraction() {
    let mut config = crate::pipeline_config::PipelineConfig {
        steps: Vec::new(),
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: false,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: Default::default(),
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };
    config.extraction.input_mode = "document".into();
    for extension in ["md", "markdown", "txt"] {
        assert!(!pdf_extraction_may_run(
            &config,
            Some(&format!("/captured/draft.{extension}")),
            None
        ));
    }
}

#[cfg(windows)]
#[tokio::test]
async fn claude_auth_rechecks_reused_native_executable_after_billing_changes() {
    use crate::agent_runtime::claude::{verified_resolved_auth, AuthMode};
    let directory = tempfile::tempdir().unwrap();
    let script = directory.path().join("claude-auth-fixture.cmd");
    let resolved = crate::env::ResolvedCommand::batch_file(script.clone());
    let subscription = serde_json::json!({"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty","forcedLoginMethod":"claudeai","subscriptionType":"max"});
    let console = serde_json::json!({"loggedIn":true,"authMethod":"api_key","apiProvider":"firstParty","forcedLoginMethod":"console","subscriptionType":null});
    for (status, mode, accepted) in [
        (&subscription, AuthMode::Subscription, true),
        (&console, AuthMode::Subscription, false),
        (&console, AuthMode::Api, true),
        (&subscription, AuthMode::Api, false),
        (&subscription, AuthMode::Subscription, true),
    ] {
        std::fs::write(
            &script,
            format!("@echo off\r\necho {status}\r\nexit /b 0\r\n"),
        )
        .unwrap();
        let result = verified_resolved_auth(resolved.clone(), mode).await;
        assert_eq!(result.is_ok(), accepted, "{result:?}");
    }
}

#[test]
fn a_workflow_of_pipeline_checks_needs_no_connection() {
    let settings = crate::settings::Settings {
        preferred_provider: "claude".into(),
        usage_limit_fallback_agent: "codex".into(),
        auto_revision_reconciliation: true,
        pdf_extractor: "pdftotext".into(),
        ..Default::default()
    };
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.steps = vec![crate::pipeline_config::StepConfig {
        id: "package".into(),
        kind: crate::pipeline_config::StepKind::Analyzer,
        phase: crate::pipeline_config::Phase::Sequential,
        ..Default::default()
    }];
    let paper = Some("/papers/draft.pdf");
    assert!(required_providers(&settings, Some(&config), false, paper, None).is_empty());
    assert!(run_providers(&settings, &config, false, paper, None).is_empty());

    // Asking for a comparison, or reading the PDF with a model, still does.
    assert!(required_providers(&settings, Some(&config), true, paper, None).contains("claude"));
    config.extraction.method = "llm".into();
    assert!(required_providers(&settings, Some(&config), false, paper, None).contains("claude"));
}
