//! Claude CLI transport: shared-context sessions, one process per call, and
//! its JSON result envelope. The command line and its permission rules live
//! in `argv.rs`; a failed fork's files are set aside before its retry.

use super::argv::{refuse_secret_roots, review_args, ClaudeSessionMode, ReviewArgs};
use super::{
    capture_stderr, capture_text_stdout, emit_stderr_tail, finish_streams, last_stderr_hint, log,
    normalize_cli_root, plan_cli_workspace, prepare_cli_prompt, prepare_cli_system_prompt,
    spawn_tracked, validate_cli_command_length, verbose_log, wait_for_child, LlmOverrides,
    MAX_STDOUT_BYTES,
};
use crate::review_run::ReviewRun as _;
use std::process::Stdio;

pub(super) fn is_cli_session_capability_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "unknown option",
        "unexpected argument",
        "fork-session",
        "session not found",
        "cannot resume",
        "failed to resume",
        // Claude CLI resolves `--resume` against a session store scoped by
        // working directory; a session it cannot see fails with
        // "No conversation found with session ID: <uuid>".
        "no conversation found",
        "conversation not found",
        "no such session",
    ]
    .iter()
    .any(|needle| error.contains(needle))
}

/// Whether a failed forked call should be retried as a self-contained call.
/// Cancellation (run- or pass-level, matching `is_cancellation_error` in the
/// executor) must propagate, and a timeout would only double the step's wall
/// clock; every other failure of a fork whose warm-up already succeeded is
/// worth one self-contained attempt rather than failing the step.
pub(super) fn fork_failure_uses_fallback(error: &str) -> bool {
    !crate::cancellation::is_pipeline_cancellation_error(error)
        && !error.contains("timed out after")
        && !crate::pipeline::provider_error::is_usage_limit_error(error)
        && !crate::pipeline::provider_error::is_non_retryable_error(error)
}

const SESSION_UNAVAILABLE_PREFIX: &str = "unavailable:";

pub(super) fn remember_warmup_failure(base: &mut Option<String>, error: &str) {
    if !error.contains("[claude-auth")
        && !crate::cancellation::is_pipeline_cancellation_error(error)
        && is_cli_session_capability_error(error)
    {
        *base = Some(format!("{SESSION_UNAVAILABLE_PREFIX}{error}"));
    }
}

/// Use one warmed Claude session per compatible model/configuration, then fork
/// it for every task. If the installed CLI cannot create the base session, the
/// call falls back to an ordinary self-contained prompt.
#[allow(clippy::too_many_arguments)]
pub async fn call_claude(
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    system_prompt: Option<&str>,
    output_format: &str,
    timeout_secs: u64,
    label: &str,
    cwd: Option<&str>,
    extra_read_dirs: &[&str],
    overrides: &LlmOverrides<'_>,
) -> Result<String, String> {
    let Some(context) = overrides.shared_context.as_ref() else {
        return call_claude_inner(
            app,
            prompt,
            allowed_tools,
            system_prompt,
            output_format,
            timeout_secs,
            label,
            cwd,
            extra_read_dirs,
            overrides,
            None,
        )
        .await;
    };

    let model = overrides.model.unwrap_or("");
    let effort = overrides.effort.unwrap_or("");
    let session_key = context.compatibility_key(
        "claude-cli",
        [
            model,
            effort,
            system_prompt.unwrap_or(""),
            overrides.claude_auth.runtime(),
        ],
    );
    let slot = context.slot(session_key).await;

    let base_result = {
        let mut base = slot.lock().await;
        if let Some(id) = base.as_ref() {
            if let Some(reason) = id.strip_prefix(SESSION_UNAVAILABLE_PREFIX) {
                Err(reason.to_string())
            } else {
                Ok(id.clone())
            }
        } else {
            match crate::pipeline::context_cache::new_session_id() {
                Err(error) => Err(error),
                Ok(id) => {
                    let primer = format!(
                        "{}\n\nReply with exactly: Context prepared.",
                        context.content()
                    );
                    let mut primer_overrides = overrides.clone();
                    primer_overrides.shared_context = None;
                    primer_overrides.write_dir = None;
                    primer_overrides.output_schema = None;
                    let primer_label = format!("{label} · cache warm-up");
                    match call_claude_inner(
                        app,
                        &primer,
                        &[],
                        system_prompt,
                        "text",
                        timeout_secs,
                        &primer_label,
                        Some(context.workspace_dir()),
                        &[],
                        &primer_overrides,
                        Some(ClaudeSessionMode::Start(&id)),
                    )
                    .await
                    {
                        Ok(_) => {
                            *base = Some(id.clone());
                            Ok(id)
                        }
                        Err(error) => {
                            // Only a known session capability failure belongs
                            // in this cache. Authentication and transient probe
                            // failures must be checked afresh by later units.
                            remember_warmup_failure(&mut base, &error);
                            Err(error)
                        }
                    }
                }
            }
        }
    };

    match base_result {
        Ok(base_id) => {
            log(
                app,
                format!("{label}: using forked Claude shared-context session"),
            );
            let result = call_claude_inner(
                app,
                prompt,
                allowed_tools,
                system_prompt,
                output_format,
                timeout_secs,
                label,
                cwd,
                extra_read_dirs,
                overrides,
                Some(ClaudeSessionMode::ResumeFork {
                    id: &base_id,
                    workspace: context.workspace_dir(),
                }),
            )
            .await;
            if let Err(error) = &result {
                if fork_failure_uses_fallback(error)
                    && crate::pipeline::cli_process::elapsed_call_deadline().is_none()
                {
                    if is_cli_session_capability_error(error) {
                        // The base session is unusable for forking (for
                        // example, this CLI resolves `--resume` against a
                        // different per-directory session store than the one
                        // the warm-up wrote to). Record that so every sibling
                        // unit and retry goes straight to a self-contained
                        // call instead of re-forking the same dead session.
                        let mut state = slot.lock().await;
                        *state = Some(format!("{SESSION_UNAVAILABLE_PREFIX}{error}"));
                        drop(state);
                        log(
                            app,
                            format!(
                                "WARNING: {label}: installed Claude CLI cannot fork the warmed session ({error}); using a self-contained call"
                            ),
                        );
                    } else {
                        log(
                            app,
                            format!(
                                "WARNING: {label}: forked Claude call failed ({error}); retrying as a self-contained call"
                            ),
                        );
                    }
                    // The failed fork may have written into the unit. Those
                    // files are a rejected attempt's, never the retry's.
                    if let Some(root) = overrides.write_dir {
                        if let Err(set_aside) =
                            crate::pipeline::unit_files::set_aside_files(root).await
                        {
                            return Err(format!(
                                "{error}; the self-contained retry was not run because {set_aside}"
                            ));
                        }
                    }
                    let fallback = context.prefixed_prompt(prompt)?;
                    let mut fallback_overrides = overrides.clone();
                    fallback_overrides.shared_context = None;
                    return call_claude_inner(
                        app,
                        &fallback,
                        allowed_tools,
                        system_prompt,
                        output_format,
                        timeout_secs,
                        label,
                        cwd,
                        extra_read_dirs,
                        &fallback_overrides,
                        None,
                    )
                    .await;
                }
            }
            result
        }
        Err(error) => {
            if crate::cancellation::is_pipeline_cancellation_error(&error) {
                return Err(error);
            }
            if crate::pipeline::provider_error::is_usage_limit_error(&error)
                || crate::pipeline::provider_error::is_non_retryable_error(&error)
                || crate::pipeline::cli_process::elapsed_call_deadline().is_some()
            {
                return Err(error);
            }
            log(
                app,
                format!(
                    "WARNING: {label}: Claude session cache was unavailable ({error}); using a self-contained call"
                ),
            );
            let fallback = context.prefixed_prompt(prompt)?;
            let mut fallback_overrides = overrides.clone();
            fallback_overrides.shared_context = None;
            call_claude_inner(
                app,
                &fallback,
                allowed_tools,
                system_prompt,
                output_format,
                timeout_secs,
                label,
                cwd,
                extra_read_dirs,
                &fallback_overrides,
                None,
            )
            .await
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn call_claude_inner(
    app: &crate::emit::EventBus,
    prompt: &str,
    allowed_tools: &[&str],
    system_prompt: Option<&str>,
    output_format: &str,
    timeout_secs: u64,
    label: &str,
    cwd: Option<&str>,
    extra_read_dirs: &[&str],
    overrides: &LlmOverrides<'_>,
    session_mode: Option<ClaudeSessionMode<'_>>,
) -> Result<String, String> {
    let prepared_prompt = prepare_cli_prompt(prompt)?;
    if let Some(path) = &prepared_prompt.path {
        log(
            app,
            format!("Wrote {} chars to temp file: {path}", prompt.len()),
        );
    }
    // A forked call must run from the warm-up workspace: the CLI resolves
    // `--resume` against a per-directory session store, so any other cwd
    // cannot see the warmed session and every unit would pay a full
    // self-contained fallback. The task's own cwd and write root are granted
    // as additional directories instead.
    let mut workspace = if let Some(ClaudeSessionMode::ResumeFork { workspace, .. }) = &session_mode
    {
        let mut fork_read_dirs: Vec<&str> = extra_read_dirs.to_vec();
        fork_read_dirs.extend(cwd);
        fork_read_dirs.extend(overrides.write_dir);
        plan_cli_workspace(
            Some(workspace),
            &fork_read_dirs,
            prepared_prompt.read_root.as_deref(),
            None,
        )?
    } else {
        plan_cli_workspace(
            cwd,
            extra_read_dirs,
            prepared_prompt.read_root.as_deref(),
            overrides.write_dir,
        )?
    };
    // A call with no folder of its own (a short helper prompt) runs in a
    // fresh empty folder, removed when the call ends, never in the shared
    // temporary folder where other runs keep their staged files.
    let _private_cwd = match workspace.cwd {
        Some(_) => None,
        None => {
            let folder = tempfile::Builder::new()
                .prefix("pipeline_claude_call_")
                .tempdir()
                .map_err(|e| format!("Failed to create a private Claude folder: {e}"))?;
            workspace.cwd = Some(
                normalize_cli_root(&folder.path().to_string_lossy())
                    .ok_or("Failed to resolve the private Claude folder")?,
            );
            Some(folder)
        }
    };
    refuse_secret_roots(
        &workspace,
        overrides.write_dir,
        crate::home::dir()
            .as_deref()
            .and_then(std::path::Path::to_str),
    )?;

    let system_prompt_file = system_prompt.map(prepare_cli_system_prompt).transpose()?;
    // No call site passes a non-text output_format: the JSON envelope is
    // always requested and `.result` unwrapped, so callers receive the raw
    // model text. The parameter is retained for API symmetry.
    let _ = output_format;
    let cmd_args = review_args(&ReviewArgs {
        prompt: &prepared_prompt.argument,
        allowed_tools,
        session_mode,
        workspace: &workspace,
        write_dir: overrides.write_dir,
        system_prompt_file: system_prompt_file.as_ref().map(|file| file.path.as_str()),
        output_schema: overrides.output_schema,
        model: overrides.model.unwrap_or(""),
        effort: overrides.effort.unwrap_or(""),
    })?;

    // Log the command (truncated)
    let display_args: String = cmd_args
        .iter()
        .map(|a| {
            if a.len() > 80 {
                format!("{}...", a.chars().take(80).collect::<String>())
            } else {
                a.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    verbose_log(app, format!("$ claude {display_args}"));

    // In write mode, run from the artifact dir: with acceptEdits, edits are
    // auto-approved in the cwd, and the scoped allow/deny rules above keep
    // everything else closed.
    let effective_cwd = workspace.cwd.as_deref();
    // Recheck every process, including warm-ups and forks: native login can change.
    let scope = crate::run_scope::current();
    let claude = if scope.is_fallback() {
        crate::agent_runtime::claude::verified_auth(overrides.claude_auth).await?
    } else {
        // Reuse only the executable path. The account can change between calls.
        let command = scope
            .claude_command()
            .get_or_try_init(|| async {
                crate::env::resolve_command("claude")
                    .ok_or_else(|| "Install Claude Code first.".to_string())
            })
            .await?;
        crate::agent_runtime::claude::verified_resolved_auth(command.clone(), overrides.claude_auth)
            .await?
            .0
    };
    let mut cmd = crate::agent_runtime::claude::verified_auth_command(
        &claude,
        overrides.claude_auth,
        None,
        &cmd_args,
        effective_cwd,
    );
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    validate_cli_command_length(cmd.as_std(), cfg!(windows))?;
    crate::pipeline::budget::dispatch::reserve(
        (overrides.claude_auth == crate::agent_runtime::claude::AuthMode::Api).then_some((
            crate::usage_allowance::CLAUDE_CODE_API_BILLING,
            0,
            0,
        )),
        true,
    )?;
    let (mut child, registration, start_time) = spawn_tracked(&mut cmd, app, label)
        .map_err(|e| format!("Failed to spawn claude: {e}. Is Claude Code installed?"))?;

    // Stream stderr to the frontend, and retain the tail for failure
    // diagnostics regardless of the verbose setting.
    let sess = crate::pipeline::logging::current();
    let stderr_task = capture_stderr(child.stderr.take(), app.clone(), sess.clone());

    // Stream stdout to the frontend (Claude outputs result here)
    let stdout_task = capture_text_stdout(child.stdout.take(), app.clone(), sess);

    let wait_result = wait_for_child(
        &mut child,
        &registration,
        timeout_secs,
        "Claude",
        "claude",
        label,
        app,
    )
    .await;

    let streams = finish_streams(stdout_task, stderr_task, &registration, "Claude").await;
    let status = wait_result?;

    // Collect stdout and unwrap the JSON result envelope (see the
    // --output-format json note above). A successful process must produce the
    // envelope: accepting arbitrary stdout here would let CLI narration or
    // warnings become the report.
    let ((raw_stdout, stdout_overflowed), stderr_tail) = streams?;
    if stdout_overflowed {
        emit_stderr_tail(app, &stderr_tail);
        return Err(format!(
            "Claude stdout exceeded the {} MB safety limit",
            MAX_STDOUT_BYTES / 1024 / 1024
        ));
    }
    let exit_code = status.code().unwrap_or(-1);
    // A failed result envelope still reports the tokens it spent, so record
    // usage (exactly once) before any error return below.
    let (outcome, claude_usage) = match parse_claude_envelope(&raw_stdout) {
        Ok(envelope) => {
            if let Some(model) = &envelope.model {
                crate::pipeline::logging::record_reported_model(model);
            }
            if let Some(usage) = envelope.usage {
                crate::pipeline::logging::emit_usage(app, usage);
            }
            (envelope.outcome, envelope.usage)
        }
        Err(error) => (Err(error), None),
    };
    let text = match outcome {
        Ok(text) => text,
        Err(error) if !status.success() => error
            .strip_prefix("provider error: ")
            .unwrap_or_else(|| raw_stdout.trim())
            .to_string(),
        Err(error) if error.starts_with("provider error: ") => {
            emit_stderr_tail(app, &stderr_tail);
            let detail = error.trim_start_matches("provider error: ");
            let hint =
                claude_failure_hint(detail, &stderr_tail).unwrap_or_else(|| detail.to_string());
            let msg = format!("Claude call failed: {hint}");
            log(app, format!("ERROR: {msg}"));
            return Err(msg);
        }
        Err(error) => {
            emit_stderr_tail(app, &stderr_tail);
            let msg = format!("Claude returned an invalid JSON result envelope: {error}");
            log(app, format!("ERROR: {msg}"));
            return Err(msg);
        }
    };
    let elapsed = start_time.elapsed().as_secs();
    let token_info = match claude_usage {
        Some(usage) if usage.input_tokens > 0 || usage.output_tokens > 0 => format!(
            ", {}+{} tokens, {} cached/{} cache-write",
            usage.input_tokens,
            usage.output_tokens,
            usage.cached_input_tokens,
            usage.cache_write_input_tokens
        ),
        _ => String::new(),
    };
    log(
        app,
        format!(
            "{label} finished ({elapsed}s, exit code {exit_code}, {} chars output{token_info})",
            text.len()
        ),
    );

    if !status.success() {
        if let Some(terminated) = classify_terminated_exit("Claude", &status, exit_code) {
            log(app, format!("{label}: {terminated}"));
            return Err(terminated);
        }
        emit_stderr_tail(app, &stderr_tail);
        let hint = claude_failure_hint(&text, &stderr_tail);
        let msg = if let Some(hint) = hint {
            format!("Claude call failed (exit {exit_code}): {hint}")
        } else {
            format!(
                "Claude call failed (exit {exit_code}). See this call's session log for details."
            )
        };
        log(app, format!("ERROR: {msg}"));
        return Err(msg);
    }

    if text.is_empty() {
        emit_stderr_tail(app, &stderr_tail);
        let msg = "Claude returned empty output. This is a known issue with large prompts.";
        log(app, format!("ERROR: {msg}"));
        return Err(msg.to_string());
    }

    Ok(text)
}

/// The model that produced a result envelope. `modelUsage` is keyed by model
/// ID; a call that also used a helper model (for example a small model for
/// tool summaries) reports both, so take the one that wrote the most output.
fn claude_result_model(envelope: &serde_json::Value) -> Option<String> {
    let usage = envelope.get("modelUsage")?.as_object()?;
    let tokens = |entry: &serde_json::Value, key: &str| {
        entry
            .get(key)
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0)
    };
    usage
        .iter()
        .filter(|(model, _)| !model.trim().is_empty())
        .max_by_key(|(_, entry)| {
            (
                tokens(entry, "outputTokens"),
                tokens(entry, "inputTokens")
                    .saturating_add(tokens(entry, "cacheReadInputTokens"))
                    .saturating_add(tokens(entry, "cacheCreationInputTokens")),
            )
        })
        .map(|(model, _)| model.trim().to_string())
}

/// A parsed `type: result` envelope. Error envelopes still carry the usage,
/// turns and model of the work they did, so those are kept beside the outcome.
pub(super) struct ClaudeEnvelope {
    /// The model's result text, or a `provider error: ...` detail for an
    /// error envelope (or another message for a malformed success envelope).
    pub(super) outcome: Result<String, String>,
    pub(super) usage: Option<crate::models::CallUsage>,
    pub(super) model: Option<String>,
}

/// Parse `claude -p --output-format json` output into the model's result text,
/// cache-aware token usage when present, and the model Claude Code reports it
/// used. `input_tokens` remains the logical total and includes cache
/// reads/creation. Successful CLI calls are required to use this envelope so
/// incidental stdout can never be promoted to model output. Returns `Err` only
/// when stdout is not a `type: result` JSON envelope at all.
pub(super) fn parse_claude_envelope(raw: &str) -> Result<ClaudeEnvelope, String> {
    let trimmed = raw.trim();
    let v = serde_json::from_str::<serde_json::Value>(trimmed)
        .map_err(|error| format!("invalid JSON: {error}"))?;
    if v.get("type").and_then(|t| t.as_str()) != Some("result") {
        return Err("missing `type: result`".to_string());
    }
    Ok(ClaudeEnvelope {
        outcome: claude_result_outcome(&v),
        usage: claude_result_usage(&v),
        model: claude_result_model(&v),
    })
}

/// [`parse_claude_envelope`] with the outcome folded into the result.
#[cfg(test)]
pub(super) fn parse_claude_result(
    raw: &str,
) -> Result<(String, Option<crate::models::CallUsage>, Option<String>), String> {
    let envelope = parse_claude_envelope(raw)?;
    Ok((envelope.outcome?, envelope.usage, envelope.model))
}

fn claude_result_outcome(v: &serde_json::Value) -> Result<String, String> {
    if v.get("is_error").and_then(|value| value.as_bool()) == Some(true) {
        let detail = claude_result_error_detail(v)
            .unwrap_or_else(|| "Claude marked the result as an error".to_string());
        return Err(format!("provider error: {detail}"));
    }
    if let Some(subtype) = v.get("subtype").and_then(|value| value.as_str()) {
        if subtype != "success" {
            let detail = claude_result_error_detail(v)
                .unwrap_or_else(|| format!("non-success result subtype `{subtype}`"));
            return Err(format!("provider error: {detail}"));
        }
    }
    if let Some(structured) = v.get("structured_output").filter(|value| !value.is_null()) {
        serde_json::to_string(structured)
            .map_err(|error| format!("invalid `structured_output`: {error}"))
    } else {
        Ok(v.get("result")
            .and_then(|r| r.as_str())
            .ok_or("missing string `result`")?
            .trim()
            .to_string())
    }
}

fn claude_result_usage(v: &serde_json::Value) -> Option<crate::models::CallUsage> {
    let model_round_trips = v
        .get("num_turns")
        .and_then(|value| value.as_u64())
        .unwrap_or(0);
    let mut tool_calls = crate::models::ToolCallCounts::default();
    if let Some(server_tools) = v
        .get("usage")
        .and_then(|usage| usage.get("server_tool_use"))
        .and_then(|value| value.as_object())
    {
        for (name, value) in server_tools {
            let count = value.as_u64().unwrap_or(0);
            tool_calls.add_kind(crate::pipeline::logging::classify_tool_name(name), count);
        }
    }
    let usage = v.get("usage").map(|u| {
        let field = |k: &str| u.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
        let cached = field("cache_read_input_tokens");
        let cache_write = field("cache_creation_input_tokens");
        crate::models::CallUsage {
            input_tokens: field("input_tokens")
                .saturating_add(cached)
                .saturating_add(cache_write),
            output_tokens: field("output_tokens"),
            cached_input_tokens: cached,
            cache_write_input_tokens: cache_write,
            model_round_trips,
            tool_calls,
            ..Default::default()
        }
    });
    usage.or_else(|| {
        (model_round_trips > 0 || !tool_calls.is_empty()).then_some(crate::models::CallUsage {
            model_round_trips,
            tool_calls,
            ..Default::default()
        })
    })
}

fn claude_result_error_detail(value: &serde_json::Value) -> Option<String> {
    value
        .get("result")
        .and_then(|item| item.as_str())
        .or_else(|| value.get("message").and_then(|item| item.as_str()))
        .or_else(|| {
            value.get("error").and_then(|error| {
                error
                    .as_str()
                    .or_else(|| error.get("message").and_then(|item| item.as_str()))
            })
        })
        .map(str::trim)
        .filter(|detail| !detail.is_empty())
        .map(str::to_string)
}

/// Classify an unsuccessful CLI exit. Returns the cancellation error when
/// Pipeline itself stopped the call (global cancel or this call's pass), the
/// timeout error when this call's own deadline did, and a retryable
/// signal-death error when the child was killed by something else — the OOM
/// killer, a crash, or an external kill. SIGTERM's conventional 143 exit is
/// grouped with signal deaths because Pipeline's own kills also surface that
/// way; the cancellation and deadline flags distinguish them.
pub fn classify_terminated_exit(
    provider: &str,
    status: &std::process::ExitStatus,
    exit_code: i32,
) -> Option<String> {
    let pass_cancelled = crate::pipeline::logging::current_pass()
        .is_some_and(|pass| crate::cancellation::is_pass_cancelled(&pass));
    if crate::cancellation::is_cancelled() || pass_cancelled {
        return Some("Pipeline cancelled".to_string());
    }
    if let Some(seconds) = crate::pipeline::cli_process::elapsed_call_deadline() {
        return Some(format!("{provider} call timed out after {seconds}s"));
    }
    if exit_code == 143 || status.code().is_none() {
        return Some(format!(
            "{provider} CLI terminated by a signal ({status}) that Pipeline did not send — \
             possibly killed by the system (out of memory) or crashed; retrying"
        ));
    }
    None
}

pub(super) const CLAUDE_LOGIN_HINT: &str =
    "Claude Code could not authenticate. Run `claude auth login` in Terminal, then try again.";

fn is_claude_auth_error(output: &str) -> bool {
    let lower = output.to_lowercase();
    [
        "not logged in",
        "not signed in",
        "not authenticated",
        "authentication required",
        "authentication failed",
        "please sign in",
        "please log in",
        "run /login",
        "401 unauthorized",
        "http 401",
        "status code 401",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
}

/// Prefer one actionable authentication instruction over the CLI's raw
/// stdout/stderr diagnostics. Other failures retain the shared concise hint.
pub(super) fn claude_failure_hint(output: &str, stderr_tail: &[String]) -> Option<String> {
    if is_claude_auth_error(output) || stderr_tail.iter().any(|line| is_claude_auth_error(line)) {
        return Some(CLAUDE_LOGIN_HINT.to_string());
    }
    // Commander prints the whole offending argument after its `error:` line,
    // so the last stderr line can be arbitrary prompt text.
    let commander_error = || {
        stderr_tail
            .iter()
            .map(|line| line.trim())
            .find(|line| line.starts_with("error:"))
            .map(str::to_string)
    };
    extract_error_hint(output)
        .or_else(commander_error)
        .or_else(|| last_stderr_hint(stderr_tail))
}

/// Extract a provider-neutral user-facing error hint from CLI output.
pub fn extract_error_hint(output: &str) -> Option<String> {
    let lower = output.to_lowercase();
    if lower.contains("api key") {
        Some("API key not configured. Check your API key settings.".into())
    } else if lower.contains("rate limit") || lower.contains("too many requests") {
        Some("Rate limited. Wait a moment and try again.".into())
    } else if lower.contains("overloaded") || lower.contains("capacity") {
        Some("Service overloaded. Try again in a few minutes.".into())
    } else {
        // Return first non-empty line of output as a generic hint
        output
            .lines()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.trim().to_string())
    }
}
