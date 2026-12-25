use super::*;
#[cfg(unix)]
use crate::review_run::ReviewRun as _;

#[test]
fn transient_warmup_failures_leave_sibling_units_free_to_verify_again() {
    let mut slot = None;
    for error in [
        "[claude-auth-probe] Authentication check timed out",
        "[claude-auth-probe] Could not read authentication status",
        "[claude-auth-probe] unknown option --settings",
        "Pipeline cancelled",
        "Pipeline cancelled during --fork-session",
        "[claude-auth] wrong account",
        "[claude-auth] unknown option in account diagnostics",
    ] {
        claude_cli::remember_warmup_failure(&mut slot, error);
        assert!(slot.is_none(), "later units must verify again: {error}");
    }
    assert!(
        crate::pipeline::provider_error::Failure::from_legacy("[claude-auth] wrong account")
            .stops_retries()
    );
    assert!(!crate::pipeline::provider_error::Failure::from_legacy(
        "[claude-auth-probe] timed out"
    )
    .stops_retries());
    claude_cli::remember_warmup_failure(&mut slot, "unknown option --fork-session");
    assert!(slot.unwrap().contains("unknown option"));
}

#[test]
fn read_only_calls_deny_every_write_tool() {
    // A read-only call (no producer write root) runs with acceptEdits and a
    // cwd that may be the user's real source folder. Edit/Write/NotebookEdit
    // must be denied outright so an injected instruction cannot write there.
    let denies = cli_disallowed_tools(&["Read"], &["/Users/x/Paper".to_string()], false);
    assert!(denies.contains(&"Edit".to_string()));
    assert!(denies.contains(&"Write".to_string()));
    assert!(denies.contains(&"NotebookEdit".to_string()));
    assert!(denies.contains(&"WebSearch".to_string()));
    assert!(denies.contains(&"Bash".to_string()));
    assert!(denies.contains(&"WebFetch".to_string()));
    assert!(denies.contains(&"mcp__*".to_string()));
    assert!(denies.contains(&"Task".to_string()));
}

#[test]
fn write_enabled_calls_scope_edits_to_read_roots_only() {
    // With a write root, writes are allowed in the cwd but must not leak
    // into selected read roots; Edit is not denied wholesale.
    let denies = cli_disallowed_tools(
        &["Read"],
        &["/Users/x/src".to_string(), "/Users/x/data".to_string()],
        true,
    );
    assert!(denies
        .iter()
        .any(|d| d.starts_with("Edit(") && d.contains("/Users/x/src")));
    assert!(denies
        .iter()
        .any(|d| d.starts_with("Edit(") && d.contains("/Users/x/data")));
    assert!(!denies.iter().any(|d| d == "Edit"));
    assert!(!denies.iter().any(|d| d == "Write"));
}

#[test]
fn allowed_websearch_is_not_denied() {
    let denies = cli_disallowed_tools(&["Read", "WebSearch"], &[], false);
    assert!(!denies.contains(&"WebSearch".to_string()));
    // Read-only still denies writes even when no read roots are present.
    assert!(denies.contains(&"Write".to_string()));
}

#[test]
fn ambient_read_and_discovery_tools_are_denied() {
    let denies = cli_disallowed_tools(&["Read"], &[], false);
    for tool in ["Glob", "Grep", "Agent", "Skill", "AskUserQuestion"] {
        assert!(
            denies.contains(&tool.to_string()),
            "missing deny for {tool}"
        );
    }
}

#[test]
fn webview_request_previews_are_utf8_safe_and_bounded() {
    let short = event_text_preview("short request");
    assert_eq!(short.text, "short request");
    assert!(!short.truncated);

    let large = "é".repeat(MAX_EVENT_TEXT_PREVIEW_BYTES);
    let preview = event_text_preview(&large);
    assert!(preview.truncated);
    assert!(preview.text.len() <= MAX_EVENT_TEXT_PREVIEW_BYTES);
    assert!(preview.text.is_char_boundary(preview.text.len()));
    assert!(large.starts_with(&preview.text));
}

#[test]
fn request_provider_labels_do_not_repeat_the_transport() {
    assert_eq!(request_provider_label("claude", "cli"), "Claude Code");
    assert_eq!(request_provider_label("codex", "cli"), "Codex");
    assert_eq!(request_provider_label("claude", "api"), "Anthropic");
    assert_eq!(request_provider_label("codex", "api"), "OpenAI");
    assert_eq!(request_provider_label("antigravity", "api"), "Google");
}

#[test]
fn request_effort_reports_what_each_transport_sends() {
    let settings = crate::settings::Settings {
        claude_effort: "high".to_string(),
        codex_effort: "medium".to_string(),
        antigravity_effort: "low".to_string(),
        ..Default::default()
    };
    let overrides = LlmOverrides::default();

    assert_eq!(
        request_effort("claude", "api", "claude-sonnet-4-6", &settings, &overrides),
        "Anthropic default"
    );
    assert_eq!(
        request_effort("claude", "cli", "", &settings, &overrides),
        "Claude Code default"
    );
    let claude_high = LlmOverrides {
        effort: Some("high"),
        ..Default::default()
    };
    // The fact follows the encoder: every level it sends is shown as sent.
    // A level the model does not list is dropped before this is computed.
    assert_eq!(
        request_effort("claude", "api", "claude-haiku-4-5", &settings, &claude_high),
        "high"
    );
    let claude_xhigh = LlmOverrides {
        effort: Some("xhigh"),
        ..Default::default()
    };
    assert_eq!(
        request_effort("claude", "api", "claude-opus-5-5", &settings, &claude_xhigh),
        "xhigh"
    );
    let claude_minimal = LlmOverrides {
        effort: Some("minimal"),
        ..Default::default()
    };
    assert_eq!(
        request_effort(
            "claude",
            "api",
            "claude-opus-5-5",
            &settings,
            &claude_minimal
        ),
        "Not sent (unsupported value)"
    );
    let codex_medium = LlmOverrides {
        effort: Some("medium"),
        ..Default::default()
    };
    assert_eq!(
        request_effort("codex", "cli", "gpt-5.6", &settings, &codex_medium),
        "medium"
    );
    assert_eq!(
        request_effort(
            "antigravity",
            "api",
            "gemini-3.6-flash",
            &settings,
            &overrides
        ),
        "Google default"
    );
    assert_eq!(
        request_effort(
            "antigravity",
            "api",
            "gemini-3.6-flash",
            &settings,
            &claude_high
        ),
        "high"
    );
}

#[test]
#[cfg(unix)]
fn configured_child_owns_a_dedicated_process_group() {
    let mut command = std::process::Command::new("sleep");
    crate::agent_runtime::process::configure_silent_command(&mut command);
    let mut child = command.arg("5").spawn().unwrap();
    let pid = child.id();
    let process_group = unsafe { libc::getpgid(pid as i32) };
    assert_eq!(process_group, pid as i32);
    crate::process_tree::kill_process(pid);
    let _ = child.wait();
}

#[test]
fn unwraps_result_envelope_and_sums_input_tokens() {
    let raw = r#"{"type":"result","subtype":"success","result":"hello world","num_turns":4,
        "usage":{"input_tokens":100,"output_tokens":20,"cache_read_input_tokens":5,
        "cache_creation_input_tokens":3,"server_tool_use":{"web_search_requests":2,
        "code_execution_requests":1,"future_tool_requests":3}}}"#;
    let (text, usage, model) = parse_claude_result(raw).unwrap();
    assert_eq!(model, None);
    assert_eq!(text, "hello world");
    assert_eq!(
        usage,
        Some(crate::pipeline::logging::CallUsage {
            input_tokens: 108,
            output_tokens: 20,
            cached_input_tokens: 5,
            cache_write_input_tokens: 3,
            model_round_trips: 4,
            tool_calls: crate::models::ToolCallCounts {
                web: 2,
                shell_or_other: 1,
                unknown: 3,
                ..Default::default()
            },
            ..Default::default()
        })
    );
}

#[test]
fn session_capability_errors_are_distinguished_from_model_failures() {
    assert!(is_cli_session_capability_error(
        "error: unknown option '--fork-session'"
    ));
    assert!(is_cli_session_capability_error(
        "failed to resume: session not found"
    ));
    // The exact shape the CLI emits when --resume cannot see the warmed
    // session (observed killing all parallel steps of a run).
    assert!(is_cli_session_capability_error(
        "Claude call failed (exit 1): No conversation found with session ID: \
         9b2ab2be-13d2-435c-8ea4-4710684fee5c"
    ));
    assert!(!is_cli_session_capability_error(
        "service overloaded; try again"
    ));
}

#[test]
fn fork_failures_fall_back_except_cancellation_timeout_and_usage_exhaustion() {
    assert!(fork_failure_uses_fallback(
        "Claude call failed (exit 1): No conversation found with session ID: abc"
    ));
    assert!(fork_failure_uses_fallback(
        "Claude call failed (exit 1): service overloaded"
    ));
    assert!(!fork_failure_uses_fallback("Pipeline cancelled"));
    assert!(!fork_failure_uses_fallback(
        "Pass 'technical/claude' cancelled"
    ));
    assert!(!fork_failure_uses_fallback(
        "claude call timed out after 900s"
    ));
    assert!(!fork_failure_uses_fallback(
        "Claude call failed: You've hit your limit · resets 3am"
    ));
    assert!(fork_failure_uses_fallback(
        "Claude call failed: subscription cancelled"
    ));
}

#[test]
fn envelope_reports_the_model_that_wrote_the_most_output() {
    // Shape observed from Claude Code 2.1: `modelUsage` keyed by model ID.
    let raw = r#"{"type":"result","subtype":"success","result":"ok",
        "modelUsage":{
            "claude-haiku-4-5":{"inputTokens":900,"outputTokens":12},
            "claude-opus-5-5":{"inputTokens":2,"outputTokens":40,"cacheReadInputTokens":38819}
        }}"#;
    let (_, _, model) = parse_claude_result(raw).unwrap();
    assert_eq!(model.as_deref(), Some("claude-opus-5-5"));
}

#[test]
fn envelope_without_usage_yields_result_and_no_tokens() {
    let (text, usage, _) = parse_claude_result(r#"{"type":"result","result":"ok"}"#).unwrap();
    assert_eq!(text, "ok");
    assert_eq!(usage, None);
}

#[test]
fn structured_result_envelope_returns_canonical_json_text() {
    let (text, usage, _) =
        parse_claude_result(r#"{"type":"result","result":"","structured_output":{"ok":true}}"#)
            .unwrap();
    assert_eq!(text, r#"{"ok":true}"#);
    assert_eq!(usage, None);
}

#[test]
fn claude_cli_receives_native_json_schema_argument() {
    let schema = serde_json::json!({
        "type": "object",
        "required": ["ok"],
        "properties": {"ok": {"type": "boolean"}}
    });
    let mut args = Vec::new();
    append_claude_output_schema(&mut args, Some(&schema)).unwrap();
    assert_eq!(args[0], "--json-schema");
    let sent: serde_json::Value = serde_json::from_str(&args[1]).unwrap();
    assert_eq!(sent["required"], serde_json::json!(["ok"]));
}

#[test]
fn error_envelope_preserves_subscription_limit_detail() {
    let error = parse_claude_result(
        r#"{"type":"result","subtype":"error_during_execution","is_error":true,
            "result":"You've hit your limit · resets 3am (America/Los_Angeles)"}"#,
    )
    .unwrap_err();
    assert!(error.contains("You've hit your limit"));
    assert!(super::super::provider_error::is_usage_limit_error(&error));
}

#[test]
fn envelope_preserves_reported_turns_without_token_usage() {
    let (_, usage, _) =
        parse_claude_result(r#"{"type":"result","result":"ok","num_turns":3}"#).unwrap();
    assert_eq!(
        usage,
        Some(crate::pipeline::logging::CallUsage {
            model_round_trips: 3,
            ..Default::default()
        })
    );
}

#[test]
fn plain_text_is_rejected_as_a_result_envelope() {
    assert!(parse_claude_result("  just some plain text  ").is_err());
}

#[test]
fn model_json_output_is_rejected_without_the_cli_envelope() {
    let model = r#"{"metadata":{"title":"X"},"result":"not an envelope"}"#;
    assert!(parse_claude_result(model).is_err());
}

#[test]
fn error_result_envelopes_are_rejected() {
    assert!(parse_claude_result(
        r#"{"type":"result","subtype":"error_max_turns","result":"partial"}"#
    )
    .is_err());
    assert!(
        parse_claude_result(r#"{"type":"result","is_error":true,"result":"partial"}"#).is_err()
    );
}

#[test]
fn error_result_envelopes_keep_their_usage_and_model() {
    let envelope = claude_cli::parse_claude_envelope(
        r#"{"type":"result","subtype":"error_max_structured_output_retries","is_error":true,
            "num_turns":4,"usage":{"input_tokens":10,"output_tokens":5},
            "modelUsage":{"claude-opus-5-5":{"inputTokens":10,"outputTokens":5}}}"#,
    )
    .unwrap();
    let error = envelope.outcome.unwrap_err();
    assert!(error.starts_with("provider error: "), "{error}");
    assert_eq!(
        envelope.usage,
        Some(crate::pipeline::logging::CallUsage {
            input_tokens: 10,
            output_tokens: 5,
            model_round_trips: 4,
            ..Default::default()
        })
    );
    assert_eq!(envelope.model.as_deref(), Some("claude-opus-5-5"));
    // Output that is not an envelope still has no usage to report.
    assert!(claude_cli::parse_claude_envelope("plain text").is_err());
}

#[test]
fn claude_auth_failures_get_one_actionable_console_hint() {
    for error in [
        "Authentication required",
        "Not logged in. Please run /login.",
        "HTTP 401 Unauthorized",
    ] {
        assert_eq!(
            claude_failure_hint(error, &[]).as_deref(),
            Some(CLAUDE_LOGIN_HINT)
        );
    }
    assert_eq!(
        claude_failure_hint("", &["authentication failed".to_string()]).as_deref(),
        Some(CLAUDE_LOGIN_HINT)
    );
}

#[test]
fn ordinary_auth_substrings_do_not_trigger_the_login_hint() {
    let hint = claude_failure_hint("The authoring tool rejected the file", &[]).unwrap();
    assert_eq!(hint, "The authoring tool rejected the file");
}

#[test]
fn folder_orientation_uses_folder_as_cwd_without_broadening_roots() {
    let plan = plan_cli_workspace(
        Some("/Users/Mike/Documents/Paper Folder"),
        &["/Users/Mike/Documents/Paper Folder"],
        None,
        None,
    )
    .unwrap();
    assert_eq!(
        plan.cwd.as_deref(),
        Some("/Users/Mike/Documents/Paper Folder")
    );
    assert!(plan.read_dirs.is_empty());
}

#[test]
fn windows_write_workspace_keeps_all_read_roots_and_artifacts_as_cwd() {
    let plan = plan_cli_workspace(
        Some(r"C:\Users\Mike\Documents\Paper"),
        &[
            r"C:\Users\Mike\Documents\Paper",
            r"C:\Users\Mike\AppData\Local\Temp\pipeline_run",
            r"C:\Users\Mike\AppData\Local\Temp\pipeline_run\named",
            r"D:\Shared Inputs\Rubric",
        ],
        Some(r"C:\Users\Mike\AppData\Local\Temp\pipeline_prompt"),
        Some(r"C:\Users\Mike\.pipeline\runs\r1\artifacts"),
    )
    .unwrap();

    assert_eq!(
        plan.cwd.as_deref(),
        Some("C:/Users/Mike/.pipeline/runs/r1/artifacts")
    );
    assert_eq!(
        plan.read_dirs,
        vec![
            "C:/Users/Mike/AppData/Local/Temp/pipeline_prompt",
            "C:/Users/Mike/AppData/Local/Temp/pipeline_run",
            "C:/Users/Mike/Documents/Paper",
            "D:/Shared Inputs/Rubric",
        ]
    );
}

#[test]
fn invalid_write_workspace_fails_closed() {
    let error = plan_cli_workspace(Some("/safe/source"), &[], None, Some("relative/artifacts"))
        .unwrap_err();
    assert!(error.contains("working directory must be absolute"));
}

#[test]
fn short_prompts_that_start_with_a_dash_are_not_read_as_options() {
    for prompt in [
        "- Focus on the identification strategy",
        "---\ntitle: x\n---",
    ] {
        let prepared = prepare_cli_prompt(prompt).unwrap();
        assert!(!prepared.argument.starts_with('-'), "{prompt}");
        assert_eq!(prepared.argument.strip_prefix('\n'), Some(prompt));
        assert!(prepared.path.is_none());
    }
    assert_eq!(prepare_cli_prompt("plain").unwrap().argument, "plain");
    // The added byte keeps a direct prompt within the length bound.
    let at_bound = format!("-{}", "x".repeat(MAX_DIRECT_PROMPT_LENGTH - 2));
    assert!(prepare_cli_prompt(&at_bound).unwrap().argument.len() <= MAX_DIRECT_PROMPT_LENGTH);
    assert!(prepare_cli_prompt(&"x".repeat(MAX_DIRECT_PROMPT_LENGTH))
        .unwrap()
        .path
        .is_some());
}

#[test]
fn the_commander_error_line_beats_trailing_prompt_text() {
    let stderr = vec![
        "error: unknown option '- Focus on the identification strategy".to_string(),
        "and the exclusion restriction.'".to_string(),
    ];
    assert_eq!(
        claude_failure_hint("", &stderr).as_deref(),
        Some("error: unknown option '- Focus on the identification strategy")
    );
}

#[test]
fn long_prompt_gets_its_own_read_root() {
    let prompt = "x".repeat(MAX_DIRECT_PROMPT_LENGTH + 1);
    let prepared = prepare_cli_prompt(&prompt).unwrap();
    let path = prepared.path.as_deref().unwrap();
    let root = prepared.read_root.as_deref().unwrap();
    assert_eq!(cli_parent_dir(path).as_deref(), Some(root));
    assert_eq!(std::fs::read_to_string(path).unwrap(), prompt);

    let isolated = plan_cli_workspace(None, &[], Some(root), None).unwrap();
    assert_eq!(isolated.cwd.as_deref(), Some(root));
    assert!(isolated.read_dirs.is_empty());

    let alongside_source =
        plan_cli_workspace(Some("/Users/Mike/Paper"), &[], Some(root), None).unwrap();
    assert_eq!(alongside_source.read_dirs, vec![root.to_string()]);
    assert!(!alongside_source
        .read_dirs
        .contains(&std::env::temp_dir().to_string_lossy().replace('\\', "/")));
}

#[test]
fn cli_paths_normalize_mac_windows_and_permission_rules() {
    assert_eq!(
        normalize_cli_root("/Users/Mike/Documents/../Paper").as_deref(),
        Some("/Users/Mike/Paper")
    );
    assert_eq!(
        normalize_cli_root(r"C:\Users\Mike\Documents\..\Paper\").as_deref(),
        Some("C:/Users/Mike/Paper")
    );
    assert_eq!(
        absolute_rule_path("/Users/Mike/Paper"),
        "//Users/Mike/Paper"
    );
    assert_eq!(
        absolute_rule_path("C:/Users/Mike/Paper"),
        "//C:/Users/Mike/Paper"
    );
}

#[test]
fn live_artifact_monitor_rejects_oversized_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::File::create(dir.path().join("too-large.bin")).unwrap();
    file.set_len(MAX_LIVE_ARTIFACT_FILE_BYTES + 1).unwrap();
    assert!(check_live_artifact_quota(dir.path())
        .unwrap_err()
        .contains("quota exceeded"));
}

#[cfg(unix)]
#[test]
fn live_artifact_monitor_rejects_special_files() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("fifo");
    let fifo_c = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);
    assert!(check_live_artifact_quota(dir.path())
        .unwrap_err()
        .contains("non-regular"));
}

#[test]
fn forked_write_calls_keep_their_write_root_editable_and_lock_the_shared_workspace() {
    // Fork mode plans from the shared warm-up workspace, so the task's write
    // root arrives as an extra read root. Denying it would refuse every
    // supporting-file write; the shared cwd must be denied instead.
    let workspace = plan_cli_workspace(
        Some("/tmp/shared"),
        &["/Users/x/src", "/runs/r1/by-step/s1"],
        None,
        None,
    )
    .unwrap();
    let denies = cli_deny_list(
        &["Read", "Write"],
        &workspace.read_dirs,
        Some("/runs/r1/by-step/s1"),
        Some("/tmp/shared"),
    );
    assert!(!denies
        .iter()
        .any(|d| d.starts_with("Edit(") && d.contains("/runs/r1/by-step/s1")));
    assert!(denies
        .iter()
        .any(|d| d.starts_with("Edit(") && d.contains("/Users/x/src")));
    assert!(denies
        .iter()
        .any(|d| d.starts_with("Edit(") && d.contains("/tmp/shared")));
    // Read-only forks keep denying every write tool outright.
    let read_only = cli_deny_list(&["Read"], &workspace.read_dirs, None, Some("/tmp/shared"));
    assert!(read_only.iter().any(|d| d == "Edit"));
}

/// The call supervisor's deadline kills a forked call. The researcher must be
/// told it timed out, and no self-contained fallback may start in the cleanup
/// window. The script stands in for the Claude CLI and logs each start.
#[cfg(unix)]
#[tokio::test]
async fn a_deadline_killed_fork_reports_a_timeout_and_starts_no_fallback() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    let directory = tempfile::tempdir().unwrap();
    let calls = directory.path().join("calls");
    let script = directory.path().join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *\"auth status\"*) printf '%s\\n' '{{\"loggedIn\":true,\"authMethod\":\"claude.ai\",\"apiProvider\":\"firstParty\",\"forcedLoginMethod\":\"claudeai\",\"subscriptionType\":\"max\"}}'; exit 0 ;;\n  *--fork-session*) echo fork >> '{calls}'; exec sleep 30 ;;\n  *--resume*) echo fallback >> '{calls}'; exec sleep 30 ;;\n  *\"Context prepared\"*) echo warm-up >> '{calls}'; printf '%s\\n' '{{\"type\":\"result\",\"result\":\"Context prepared.\"}}' ;;\n  *) echo fallback >> '{calls}'; exec sleep 30 ;;\nesac\n",
            calls = calls.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let run = crate::run_scope::ActiveScope::begin("claude-deadline-fork-test");
    run.scope()
        .claude_command()
        .set(crate::deps::ResolvedCommand::direct(script))
        .unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let context = crate::pipeline::context_cache::PreparedContext::new(
        "Paper text",
        &serde_json::json!({"metadata": {}}),
    )
    .unwrap();
    let mut request = crate::pipeline::call::OwnedRequest::new(&app, "step", "Step", "Review", 2);
    request.agent = Some("claude".to_string());
    request.model_resolved = true;
    request.settings = Arc::new(crate::settings::Settings {
        claude_plan_notice: crate::agent_runtime::claude::PLAN_NOTICE,
        ..Default::default()
    });
    request.shared_context = Some(Arc::new(context));

    let error = crate::run_scope::scoped(
        run.scope().clone(),
        crate::pipeline::call::execute_text(request),
    )
    .await
    .unwrap_err();

    assert!(error.contains("timed out after 2s"), "{error}");
    let started = std::fs::read_to_string(&calls).unwrap();
    assert_eq!(started.lines().collect::<Vec<_>>(), ["warm-up", "fork"]);
}

/// Until the Claude plan notice is confirmed, a review call on the plan ends
/// before Claude Code is started at all, and is not retried. The script stands
/// in for the Claude CLI and logs each start.
#[cfg(unix)]
#[tokio::test]
async fn a_claude_plan_call_starts_nothing_until_the_notice_is_confirmed() {
    use std::os::unix::fs::PermissionsExt;
    use std::sync::Arc;

    let directory = tempfile::tempdir().unwrap();
    let calls = directory.path().join("calls");
    let script = directory.path().join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\necho started >> '{calls}'\nprintf '%s\\n' '{{\"type\":\"result\",\"result\":\"Done.\"}}'\n",
            calls = calls.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();

    let run = crate::run_scope::ActiveScope::begin("claude-plan-notice-test");
    run.scope()
        .claude_command()
        .set(crate::deps::ResolvedCommand::direct(script))
        .unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let mut request = crate::pipeline::call::OwnedRequest::new(&app, "step", "Step", "Review", 30);
    request.agent = Some("claude".to_string());
    request.model_resolved = true;
    request.settings = Arc::new(crate::settings::Settings::default());

    let error = crate::run_scope::scoped(
        run.scope().clone(),
        crate::pipeline::call::execute_text(request),
    )
    .await
    .unwrap_err();

    assert!(error.contains("Confirm the Claude plan notice"), "{error}");
    assert!(!calls.exists(), "Claude Code was started: {error}");
}

#[test]
fn authentication_failures_never_retry_or_use_any_fallback() {
    let error = "[claude-auth] subscription limit; sign in with the selected billing mode";
    assert!(!super::claude_cli::fork_failure_uses_fallback(error));
    let failure = crate::pipeline::provider_error::Failure::from_legacy(error);
    assert_eq!(
        failure.kind,
        crate::pipeline::provider_error::FailureKind::Authentication
    );
    assert!(failure.stops_retries());
    assert!(!failure.permits_fallback());
}

fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|arg| arg == name)
        .and_then(|index| args.get(index + 1))
        .map(String::as_str)
}

fn plan_args(
    allowed: &[&str],
    session_mode: Option<ClaudeSessionMode<'_>>,
    workspace: &CliWorkspacePlan,
    write_dir: Option<&str>,
) -> Vec<String> {
    review_args(&ReviewArgs {
        prompt: "Review the paper.",
        allowed_tools: allowed,
        session_mode,
        workspace,
        write_dir,
        system_prompt_file: None,
        output_schema: None,
        model: "",
        effort: "",
    })
    .unwrap()
}

/// A bare file-tool allow rule approves that tool on every path, so a
/// prompt-injected paper could read ~/.ssh. Reads inside the working folders
/// need no rule; every plan must leave bare names out of the allow list, list
/// only the tools the step needs, and deny reads of credential folders.
#[test]
fn review_argv_never_pre_approves_a_bare_file_tool() {
    let read_only = plan_cli_workspace(
        Some("/Users/x/Paper"),
        &["/runs/r1/view", "/Users/x/Paper"],
        None,
        None,
    )
    .unwrap();
    let write = plan_cli_workspace(
        Some("/Users/x/Paper"),
        &["/runs/r1/view"],
        None,
        Some("/runs/r1/by-step/s1/u1"),
    )
    .unwrap();
    let fork = plan_cli_workspace(
        Some("/tmp/shared"),
        &["/runs/r1/view", "/runs/r1/by-step/s1/u1"],
        None,
        None,
    )
    .unwrap();
    let warm_up = plan_cli_workspace(Some("/tmp/shared"), &[], None, None).unwrap();
    let resume = Some(ClaudeSessionMode::ResumeFork {
        id: "base",
        workspace: "/tmp/shared",
    });
    let cases = [
        (
            plan_args(&["Read", "WebSearch"], None, &read_only, None),
            "Read,WebSearch",
        ),
        (
            plan_args(
                &["Read", "Write"],
                None,
                &write,
                Some("/runs/r1/by-step/s1/u1"),
            ),
            "Read,Edit,Write",
        ),
        (plan_args(&["Read"], resume, &fork, None), "Read"),
        (
            plan_args(
                &["Read", "Write", "WebSearch"],
                resume,
                &fork,
                Some("/runs/r1/by-step/s1/u1"),
            ),
            "Read,WebSearch,Edit,Write",
        ),
        (
            plan_args(&[], Some(ClaudeSessionMode::Start("base")), &warm_up, None),
            "Read",
        ),
    ];
    for (args, tools) in cases {
        assert_eq!(flag(&args, "--tools"), Some(tools), "{args:?}");
        let allowed = flag(&args, "--allowedTools").unwrap_or("");
        for rule in allowed.split(',').filter(|rule| !rule.is_empty()) {
            assert!(
                !matches!(rule, "Read" | "Edit" | "Write" | "NotebookEdit"),
                "bare allow rule {rule} in {args:?}"
            );
            assert!(
                rule == "WebSearch" || rule == "Edit(//runs/r1/by-step/s1/u1/**)",
                "unexpected allow rule {rule}"
            );
        }
        let denies: Vec<&str> = flag(&args, "--disallowedTools")
            .unwrap()
            .split(',')
            .collect();
        for secret in [
            "Read(~/.ssh/**)",
            "Read(~/.codex/**)",
            "Read(~/.claude/**)",
            "Read(~/.pipeline/keyfile*)",
            "Read(~/.pipeline/settings.json*)",
            "Read(~/.pipeline/providers/**)",
            "PowerShell",
            "Bash",
        ] {
            assert!(denies.contains(&secret), "missing deny {secret}");
        }
        // Run folders and handoffs under the data folder stay readable.
        assert!(!denies.contains(&"Read(~/.pipeline)"));
        assert!(!denies.contains(&"Read(~/.pipeline/**)"));
        assert!(!args.iter().any(|arg| arg == "--permission-prompts"));
    }
}

#[test]
fn profile_file_tools_never_become_bare_allow_rules() {
    let workspace = plan_cli_workspace(Some("/Users/x/Paper"), &[], None, None).unwrap();
    let args = plan_args(
        &[
            "Read",
            "Write",
            "Edit",
            "NotebookEdit",
            "Glob",
            "ReadDocumentAsset",
            "WebSearch",
        ],
        None,
        &workspace,
        None,
    );
    assert_eq!(flag(&args, "--allowedTools"), Some("WebSearch"));
    assert_eq!(flag(&args, "--tools"), Some("Read,WebSearch"));
    // A read-only step with no search approves nothing at all.
    let quiet = plan_args(&["Read"], None, &workspace, None);
    assert_eq!(flag(&quiet, "--allowedTools"), None);
    assert_eq!(flag(&quiet, "--tools"), Some("Read"));
}

#[test]
fn credential_folders_cannot_be_review_roots() {
    let home = Some("/Users/x");
    let plan = |root: &str| plan_cli_workspace(Some(root), &[], None, None).unwrap();
    for refused in [
        "/Users/x/.ssh",
        "/Users/x/.config/gh",
        "/Users/x/.pipeline/providers/chatgpt",
    ] {
        let error = argv::refuse_secret_roots(&plan(refused), None, home).unwrap_err();
        assert!(error.contains("sign-in credentials"), "{error}");
    }
    for allowed in [
        "/Users/x/Paper",
        "/Users/x/.pipeline/runs/r1/by-step/s1",
        "/Users/x/.pipeline/workbench/handoffs/h1",
        "/Users/x/.sshkeys-notes",
    ] {
        argv::refuse_secret_roots(&plan(allowed), None, home).unwrap();
    }
    let error = argv::refuse_secret_roots(&plan("/Users/x/Paper"), Some("/Users/x/.aws/out"), home)
        .unwrap_err();
    assert!(error.contains("/Users/x/.aws"), "{error}");
}

#[cfg(unix)]
fn fake_claude(directory: &std::path::Path, body: &str) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = directory.join("claude");
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\ncase \"$*\" in\n  *\"auth status\"*) printf '%s\\n' '{{\"loggedIn\":true,\"authMethod\":\"claude.ai\",\"apiProvider\":\"firstParty\",\"forcedLoginMethod\":\"claudeai\",\"subscriptionType\":\"max\"}}'; exit 0 ;;\nesac\n{body}"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A helper call with no folder of its own must not run in the shared
/// temporary folder, where other runs keep their staged files.
#[cfg(unix)]
#[tokio::test]
async fn a_call_without_a_folder_runs_in_an_empty_private_folder() {
    use std::sync::Arc;
    let directory = tempfile::tempdir().unwrap();
    let record = directory.path().join("cwd");
    let script = fake_claude(
        directory.path(),
        &format!(
            "pwd -P > '{record}'\nls -A | wc -l | tr -d ' ' >> '{record}'\nprintf '%s\\n' '{{\"type\":\"result\",\"result\":\"ok\"}}'\n",
            record = record.display()
        ),
    );
    let run = crate::run_scope::ActiveScope::begin("claude-private-cwd-test");
    run.scope()
        .claude_command()
        .set(crate::deps::ResolvedCommand::direct(script))
        .unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let text = crate::run_scope::scoped(
        run.scope().clone(),
        call_claude(
            &app,
            "Say hi.",
            &[],
            None,
            "text",
            30,
            "Helper",
            None,
            &[],
            &LlmOverrides::default(),
        ),
    )
    .await
    .unwrap();
    assert_eq!(text, "ok");
    let recorded = std::fs::read_to_string(&record).unwrap();
    let mut lines = recorded.lines();
    let cwd = std::path::PathBuf::from(lines.next().unwrap());
    assert_eq!(lines.next(), Some("0"), "the folder must start empty");
    let shared = std::env::temp_dir().canonicalize().unwrap();
    assert_ne!(cwd, shared);
    assert!(cwd
        .file_name()
        .unwrap()
        .to_string_lossy()
        .starts_with("pipeline_claude_call_"));
    assert!(
        !cwd.exists(),
        "the private folder is removed after the call"
    );
}

/// A forked call that wrote files and failed must not leave them for the
/// self-contained retry: they move aside as a rejected attempt's files.
#[cfg(unix)]
#[tokio::test]
async fn a_failed_fork_sets_its_files_aside_before_the_retry() {
    use std::sync::Arc;
    let directory = tempfile::tempdir().unwrap();
    let artifacts = directory.path().canonicalize().unwrap().join("artifacts");
    let unit = artifacts.join("by-step/s1/u1");
    std::fs::create_dir_all(unit.join("files")).unwrap();
    let script = fake_claude(
        directory.path(),
        &format!(
            "case \"$*\" in\n  *--fork-session*) echo a > '{files}/a.md'; printf '%s\\n' '{{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,\"result\":\"model stopped\"}}'; exit 1 ;;\n  *\"Context prepared\"*) printf '%s\\n' '{{\"type\":\"result\",\"result\":\"Context prepared.\"}}' ;;\n  *) mkdir -p '{files}'; echo b > '{files}/b.md'; printf '%s\\n' '{{\"type\":\"result\",\"result\":\"done\"}}' ;;\nesac\n",
            files = unit.join("files").display()
        ),
    );
    let run = crate::run_scope::ActiveScope::begin("claude-fork-set-aside-test");
    run.scope()
        .claude_command()
        .set(crate::deps::ResolvedCommand::direct(script))
        .unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let context = crate::pipeline::context_cache::PreparedContext::new(
        "Paper text",
        &serde_json::json!({"metadata": {}}),
    )
    .unwrap();
    let unit_root = unit.to_string_lossy().into_owned();
    let overrides = LlmOverrides {
        write_dir: Some(&unit_root),
        shared_context: Some(Arc::new(context)),
        ..Default::default()
    };
    let text = crate::run_scope::scoped(
        run.scope().clone(),
        call_claude(
            &app,
            "Write the notes.",
            &["Read", "Write"],
            None,
            "text",
            30,
            "Step",
            None,
            &[],
            &overrides,
        ),
    )
    .await
    .unwrap();
    assert_eq!(text, "done");
    assert!(unit.join("files/b.md").is_file());
    assert!(!unit.join("files/a.md").exists());
    assert!(artifacts
        .join("rejected-files/s1/u1/attempt-01/a.md")
        .is_file());
}
