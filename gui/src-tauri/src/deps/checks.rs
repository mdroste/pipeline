//! Readiness probes behind the dependency check.
//!
//! A provider is required only when the selected workflow uses it. Google Reviews
//! call the Gemini API under the saved provider ID `antigravity`; that ID stays for
//! settings compatibility and has no CLI behind it.

use super::{
    cli_setup_recommendation, configure_probe_command, dependency_ready, env, find_on_path,
    probe_resolved, resolve_command, CliAuthStatus, DepStatus, DepsReport, ResolvedCommand,
    PROBE_OUTPUT_LIMIT, PROBE_TIMEOUT,
};
use std::path::PathBuf;

struct ProbeResult {
    command: Option<ResolvedCommand>,
    version: String,
    path: String,
}

/// Resolve and run a version probe. A discovered path is retained for
/// diagnostics, but a spawn error or non-zero exit is not considered found.
fn probe(name: &str, version_args: &[&str]) -> ProbeResult {
    let Some(command) = resolve_command(name) else {
        return ProbeResult {
            command: None,
            version: String::new(),
            path: String::new(),
        };
    };
    let path = command.discovered_path().to_string_lossy().to_string();
    let Some(version) = probe_resolved(&command, version_args) else {
        return ProbeResult {
            command: None,
            version: String::new(),
            path,
        };
    };
    ProbeResult {
        command: Some(command),
        version,
        path,
    }
}

/// Check if Claude CLI is authenticated via `claude auth status`. Claude
/// returns JSON even when the user is signed out, and documents exit 0 as
/// signed in and exit 1 as signed out. Require both signals for a positive
/// result: a stale `loggedIn: true` payload must not override the CLI's own
/// failing status. Execution or parse failures are unknown, not evidence that
/// the user signed out.
#[cfg(all(test, unix))]
pub(super) fn check_claude_auth(command: &ResolvedCommand) -> Option<bool> {
    check_claude_auth_mode(
        command,
        crate::agent_runtime::claude::AuthMode::Subscription,
    )
    .map(|sign_in| sign_in.valid)
}

/// What `claude auth status` says about the selected sign-in.
pub(super) struct ClaudeSignIn {
    pub(super) valid: bool,
    /// Reported by Claude Code 2.1.318 and later.
    pub(super) ends: Option<String>,
}

pub(super) fn check_claude_auth_mode(
    command: &ResolvedCommand,
    mode: crate::agent_runtime::claude::AuthMode,
) -> Option<ClaudeSignIn> {
    let args = crate::agent_runtime::claude::sandbox_auth_args(
        mode,
        None,
        &["auth".into(), "status".into()],
    );
    let mut process = command.command(args);
    crate::agent_runtime::claude::configure_native_auth(&mut process);
    configure_probe_command(&mut process);
    let output =
        crate::process::run_bounded(&mut process, PROBE_TIMEOUT, PROBE_OUTPUT_LIMIT).ok()?;
    if output.stdout_truncated || output.stderr_truncated {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    let value = serde_json::from_str::<serde_json::Value>(stdout.trim()).ok()?;
    value.get("loggedIn")?.as_bool()?;
    let valid =
        crate::agent_runtime::claude::validate_auth_status(mode, &value, output.status.success())
            .is_ok();
    let ends = value["loginExpiresAt"]
        .as_str()
        .filter(|ends| valid && chrono::DateTime::parse_from_rfc3339(ends).is_ok())
        .map(str::to_owned);
    Some(ClaudeSignIn { valid, ends })
}

/// Only the explicitly selected legacy subscription backend consults ambient
/// CLI credentials. App Server and API mode own separate authentication.
pub(super) fn check_codex_auth(
    command: &ResolvedCommand,
    settings: &crate::settings::Settings,
) -> Option<bool> {
    if settings.codex_backend != "legacy_cli" || settings.model_transport("codex") != "cli" {
        return None;
    }
    // Check env var first
    if std::env::var("OPENAI_API_KEY")
        .map(|k| !k.is_empty())
        .unwrap_or(false)
    {
        return Some(true);
    }
    let mut process = command.command(["login", "status"]);
    configure_probe_command(&mut process);
    let output =
        crate::process::run_bounded(&mut process, PROBE_TIMEOUT, PROBE_OUTPUT_LIMIT).ok()?;
    if output.stdout_truncated || output.stderr_truncated {
        return None;
    }
    if !output.status.success() {
        let diagnostic = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .to_ascii_lowercase();
        if diagnostic.contains("unrecognized")
            || diagnostic.contains("unexpected argument")
            || diagnostic.contains("unknown command")
        {
            return None;
        }
    }
    Some(output.status.success())
}

/// Google readiness uses only the configured API key, including legacy profiles.
/// It has no executable, version, or CLI authentication probe.
pub(super) fn google_dependency(settings: &crate::settings::Settings, required: bool) -> DepStatus {
    let configured = !settings.google_api_key.trim().is_empty();
    DepStatus {
        plan_notice_needed: false,
        name: "Google API".into(),
        found: configured,
        version: "direct API".into(),
        path: String::new(),
        required,
        hint: if configured {
            "API key configured.".into()
        } else {
            "Add a Gemini API key in Settings → Models → Google.".into()
        },
        help_url: None,
        authenticated: Some(configured),
        sign_in_ends: None,
        cli_auth_status: None,
    }
}

pub(super) fn cli_auth_status(found: bool, authenticated: Option<bool>) -> Option<CliAuthStatus> {
    found.then_some(match authenticated {
        Some(true) => CliAuthStatus::SignedIn,
        Some(false) => CliAuthStatus::SignedOut,
        None => CliAuthStatus::Unknown,
    })
}

/// Parse "http(s)://host[:port]/..." into (host, port) for a TCP probe.
/// Returns None for URLs we can't parse; the probe then reports unreachable.
pub(super) fn parse_host_port(base_url: &str) -> Option<(String, u16)> {
    let url = reqwest::Url::parse(base_url.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    Some((url.host_str()?.to_owned(), url.port_or_known_default()?))
}

/// Whether the server of the chosen local model answers, or that of a model one
/// of the workflow's steps names.
fn probe_local_models(
    settings: &crate::settings::Settings,
    config: Option<&crate::pipeline_config::PipelineConfig>,
) -> (bool, String) {
    use crate::local_models::app_routes::{split, LocalApp, Status};
    let own = split(&settings.local_model).0;
    let typed_in = || probe_local_server(&settings.local_base_url, &settings.local_api_key);
    let answers = |app: LocalApp| {
        if app == LocalApp::Pipeline {
            // It loads the model just before the first call, so being ready
            // means that it is set up and the file is here.
            let model = split(&settings.local_model).1;
            let ready = crate::local_models::engine::install::installed().is_some()
                && crate::local_models::store::find(model).is_some();
            return (ready, app.label().to_owned());
        }
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        match runtime.map(|runtime| runtime.block_on(app.status())) {
            Ok(Status::Running(address)) => probe_local_server(&address, ""),
            // Its key can only be the typed-in server's.
            Ok(Status::NeedsKey(_)) => typed_in(),
            _ => (false, app.label().to_owned()),
        }
    };
    let first = own.map_or_else(typed_in, answers);
    if first.0 {
        return first;
    }
    // A step can name a model of its own. That app answering is enough to
    // start; each call still checks the server it needs.
    let steps = config.and_then(|config| serde_json::to_string(&config.steps).ok());
    let steps = steps.unwrap_or_default();
    LocalApp::ALL
        .into_iter()
        .filter(|app| Some(*app) != own && steps.contains(&format!("\"{}", app.qualified(""))))
        .map(answers)
        .find(|(found, _)| *found)
        .unwrap_or(first)
}

/// Protocol-level probe for the local OpenAI-compatible server. A listener is
/// ready only if `/v1/models` returns a bounded OpenAI-style model list.
fn probe_local_server(base_url: &str, api_key: &str) -> (bool, String) {
    if crate::settings::validate_local_base_url(base_url).is_err() {
        return (false, String::new());
    }
    let Some((host, port)) = parse_host_port(base_url) else {
        return (false, String::new());
    };
    let desc = format!("{host}:{port}");
    let models_url = if base_url.trim_end_matches('/').ends_with("/v1") {
        format!("{}/models", base_url.trim_end_matches('/'))
    } else {
        format!("{}/v1/models", base_url.trim_end_matches('/'))
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(_) => return (false, desc),
    };
    let reachable = runtime.block_on(async {
        let mut request = crate::pipeline::api_common::custom_endpoint_client(base_url)
            .get(models_url)
            .timeout(std::time::Duration::from_secs(3));
        if !api_key.is_empty() {
            request = request.bearer_auth(api_key);
        }
        let response = request.send().await.ok()?;
        if !response.status().is_success()
            || response
                .content_length()
                .is_some_and(|length| length > 1024 * 1024)
        {
            return None;
        }
        let mut response = response;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.ok()? {
            if chunk.len() > (1024 * 1024usize).saturating_sub(body.len()) {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        let value: serde_json::Value = serde_json::from_slice(&body).ok()?;
        value
            .get("data")
            .and_then(|data| data.as_array())
            .map(|_| ())
    });
    (reachable.is_some(), desc)
}

fn effective_pdf_extractor<'a>(
    settings: &'a crate::settings::Settings,
    config: &'a crate::pipeline_config::PipelineConfig,
) -> &'a str {
    let method = config.extraction.method.trim();
    let configured = if method.is_empty() || method == "auto" {
        settings.pdf_extractor.as_str()
    } else {
        method
    };
    crate::engines::resolve_pdf_extractor(configured)
}

fn document_path_may_need_pdf(path: &str) -> bool {
    let path = std::path::Path::new(path);
    if path.is_dir() {
        // A primary directory is ingested as a folder. Named document inputs
        // normally come from a file picker; treating a directory as possibly
        // PDF-backed is the conservative choice for direct IPC callers.
        return true;
    }
    !path
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["tex", "docx", "pptx", "md", "markdown", "txt"]
                .iter()
                .any(|kind| extension.eq_ignore_ascii_case(kind))
        })
}

pub(super) fn pdf_extraction_may_run(
    config: &crate::pipeline_config::PipelineConfig,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> bool {
    let primary_may_need_pdf = input_path
        .map(|path| {
            crate::pipeline_config::effective_input_mode(&config.extraction.input_mode, path)
                == "document"
                && document_path_may_need_pdf(path)
        })
        .unwrap_or_else(|| !matches!(config.extraction.input_mode.trim(), "folder" | "none"));
    if primary_may_need_pdf {
        return true;
    }

    let Some(extra_inputs) = extra_inputs else {
        return false;
    };
    crate::pipeline::attachments::slots(config, extra_inputs).any(|slot| {
        slot.mode != "folder"
            && extra_inputs
                .get(&slot.key)
                .map(|path| path.trim())
                .filter(|path| !path.is_empty())
                .is_some_and(|path| {
                    !(crate::pipeline::attachments::kind(&slot.key).is_some()
                        && crate::pipeline::attachments::research_text(path))
                        && document_path_may_need_pdf(path)
                })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PdfDependencyRequirements {
    pub(super) extraction: bool,
    pub(super) pdftotext: bool,
    pub(super) pdftoppm: bool,
    pub(super) paddle_full: bool,
    pub(super) configuration_ready: bool,
}

pub(super) fn pdf_dependency_requirements(
    settings: &crate::settings::Settings,
    config: Option<&crate::pipeline_config::PipelineConfig>,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> PdfDependencyRequirements {
    let Some(config) = config else {
        return PdfDependencyRequirements {
            extraction: false,
            pdftotext: false,
            pdftoppm: false,
            paddle_full: false,
            configuration_ready: true,
        };
    };
    let extraction = pdf_extraction_may_run(config, input_path, extra_inputs);
    let method = effective_pdf_extractor(settings, config);
    PdfDependencyRequirements {
        extraction,
        // LLM and PaddleOCR-VL extraction treat the pdftotext page map as a
        // mandatory page cap and completeness check rather than a
        // best-effort enhancement.
        pdftotext: extraction && matches!(method, "llm" | "paddleocr-vl-full" | "pdftotext"),
        pdftoppm: false,
        paddle_full: extraction && method == "paddleocr-vl-full",
        configuration_ready: !extraction
            || matches!(method, "llm" | "paddleocr-vl-full" | "pdftotext")
                && !(method == "llm" && settings.preferred_provider == "local"),
    }
}

pub(crate) fn uses_model_extraction(
    settings: &crate::settings::Settings,
    config: &crate::pipeline_config::PipelineConfig,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> bool {
    effective_pdf_extractor(settings, config) == "llm"
        && pdf_extraction_may_run(config, input_path, extra_inputs)
}

pub(super) fn required_providers(
    settings: &crate::settings::Settings,
    config: Option<&crate::pipeline_config::PipelineConfig>,
    diff: bool,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> std::collections::HashSet<String> {
    let mut required = std::collections::HashSet::new();
    let preferred = settings.preferred_provider.clone();
    let Some(config) = config else {
        required.insert(preferred);
        return required;
    };

    let extraction_uses_preferred =
        uses_model_extraction(settings, config, input_path, extra_inputs);

    // A workflow of Pipeline checks makes no overview and no automatic
    // comparison with the previous review, so it needs no connection.
    let calls_model = config.calls_model();
    if config.makes_overview() {
        required.insert(settings.orientation_agent().to_string());
    }
    if (calls_model && settings.auto_revision_reconciliation) || diff || extraction_uses_preferred {
        required.insert(preferred.clone());
    }

    let enabled = config
        .steps
        .iter()
        .filter(|step| step.enabled && step.kind.is_model());
    let mut needs_merge = false;
    for step in enabled {
        if step.agents.is_empty() {
            required.insert(preferred.clone());
        } else {
            required.extend(step.agents.iter().cloned());
            needs_merge |= step.agents.len() > 1;
        }
    }
    if crate::auto_review::uses_auto_review_contract(config) {
        if let Some(specialists) = &settings.specialist_models {
            required.extend(specialists.agents.iter().cloned());
            needs_merge |= specialists.agents.len() > 1;
        }
    }
    if config.merge.enabled && needs_merge {
        required.insert(
            config
                .merge
                .agents
                .first()
                .cloned()
                .unwrap_or_else(|| settings.merge_agent().to_string()),
        );
    }
    required
}

/// Providers a run may call, in display order. This is the set readiness
/// requires plus the usage-limit backup, which isn't needed to start but can
/// still receive material, so a run preview can't name fewer providers than the
/// run can reach.
pub fn run_providers(
    settings: &crate::settings::Settings,
    config: &crate::pipeline_config::PipelineConfig,
    diff: bool,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> Vec<String> {
    const DISPLAY_ORDER: [&str; 4] = ["claude", "codex", "antigravity", "local"];
    let mut required = required_providers(settings, Some(config), diff, input_path, extra_inputs);
    // A backup only ever takes over a call another provider was making.
    if let Some(fallback) = settings
        .usage_limit_fallback_agent()
        .filter(|_| !required.is_empty())
    {
        required.insert(fallback.to_string());
    }
    let mut providers = required.into_iter().collect::<Vec<_>>();
    providers.sort_by_key(|provider| {
        DISPLAY_ORDER
            .iter()
            .position(|known| known == provider)
            .unwrap_or(DISPLAY_ORDER.len())
    });
    providers
}

/// Settings and setup need every connection. Preview and launch only need
/// providers this review can use, including the optional usage-limit backup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum ProbeScope {
    Setup,
    Review,
}

impl ProbeScope {
    fn includes(
        self,
        provider: &str,
        required: &std::collections::HashSet<String>,
        backup: Option<&str>,
    ) -> bool {
        self == Self::Setup || required.contains(provider) || backup == Some(provider)
    }
}

/// Run all dependency checks against one already-loaded settings/profile
/// snapshot. Codex CLI sign-in is consulted only for the advanced legacy
/// subscription connection; the managed account is checked by run preflight.
fn check_all_for(
    scope: ProbeScope,
    settings: &crate::settings::Settings,
    config: Option<&crate::pipeline_config::PipelineConfig>,
    diff: bool,
    input_path: Option<&str>,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> DepsReport {
    let required_providers = required_providers(settings, config, diff, input_path, extra_inputs);
    let pdf_requirements = pdf_dependency_requirements(settings, config, input_path, extra_inputs);
    let effective_extractor = config.map(|config| effective_pdf_extractor(settings, config));
    let has_anthropic_key = !settings.anthropic_api_key.trim().is_empty();
    let has_openai_key = !settings.openai_api_key.trim().is_empty();
    let claude_api_mode = settings.model_transport("claude") == "api";
    let claude_auth_mode = if settings.claude_access_mode == "code_api" {
        crate::agent_runtime::claude::AuthMode::Api
    } else {
        crate::agent_runtime::claude::AuthMode::Subscription
    };
    let codex_api_mode = settings.model_transport("codex") == "api";

    let includes = |provider| {
        scope.includes(
            provider,
            &required_providers,
            settings.usage_limit_fallback_agent(),
        )
    };
    let check_claude = includes("claude") && (scope == ProbeScope::Setup || !claude_api_mode);
    // The managed account handshake supplies its own version and login state.
    let check_codex =
        includes("codex") && !codex_api_mode && settings.codex_backend != "app_server";
    let check_local = includes("local");

    // Run all independent probes in parallel.
    std::thread::scope(|s| {
        // Claude still reports its CLI state independently of API readiness.
        // Codex consults CLI login only for the legacy subscription backend.
        let claude_h = s.spawn(move || {
            if !check_claude {
                return (false, String::new(), String::new(), None);
            }
            let ProbeResult {
                command,
                version,
                path,
            } = probe("claude", &["--version"]);
            let auth = command
                .as_ref()
                .and_then(|command| check_claude_auth_mode(command, claude_auth_mode));
            (command.is_some(), version, path, auth)
        });

        let codex_h = s.spawn(move || {
            if !check_codex {
                return (false, String::new(), String::new(), None);
            }
            let ProbeResult {
                command,
                version,
                path,
            } = probe("codex", &["--version"]);
            let auth = command
                .as_ref()
                .and_then(|command| check_codex_auth(command, settings));
            (command.is_some(), version, path, auth)
        });

        // Poppler binaries are normally bundled, with a system fallback.
        let pdftoppm_h = s.spawn(|| find_on_path("pdftoppm"));

        // pdftotext: just check existence (no subprocess needed)
        let pdftotext_h = s.spawn(|| find_on_path("pdftotext"));

        // The Full Parser is one managed extractor whose implementation spans
        // the native recognition server and the isolated Paddle layout client.
        // Startup readiness uses the bounded commit-marker probe; extraction
        // performs the full multi-GB integrity verification before execution.
        let paddle_full_h = s.spawn(crate::engines::paddle_full_parser_status);

        // The server that runs the chosen local model.
        let local_h = s.spawn(move || {
            if check_local {
                probe_local_models(settings, config)
            } else {
                (false, String::new())
            }
        });

        // Collect results
        let (found, ver, path, claude_sign_in) = claude_h
            .join()
            .unwrap_or_else(|_| (false, String::new(), String::new(), None));
        let claude_auth = claude_sign_in.as_ref().map(|sign_in| sign_in.valid);
        // The notice is separate from the sign-in: a signed-in subscription
        // still waits for it, and Console billing and API keys never do.
        let claude_notice_needed = !claude_api_mode
            && crate::agent_runtime::claude::plan_notice_confirmed(
                claude_auth_mode,
                settings.claude_plan_notice,
            )
            .is_err();
        let claude_setup = cli_setup_recommendation(
            "Claude Code",
            "npm install -g @anthropic-ai/claude-code",
            false,
            cfg!(target_os = "windows"),
        );
        let (claude_hint, claude_help_url) = if claude_api_mode && has_anthropic_key {
            ("API key configured — CLI not required.".to_string(), None)
        } else if claude_api_mode {
            (
                "Claude API mode is selected, but no Anthropic API key is configured. Add one in Settings → Models or switch to Subscription mode."
                    .to_string(),
                None,
            )
        } else if found && claude_auth == Some(false) {
            (claude_auth_mode.error().to_string(), None)
        } else if found && claude_auth.is_none() {
            (
                "Claude CLI is installed, but authentication status could not be verified. Run `claude auth status`."
                    .to_string(),
                None,
            )
        } else if found && claude_notice_needed {
            (
                "Confirm the Claude plan notice in Settings → Models → Anthropic.".to_string(),
                None,
            )
        } else {
            claude_setup
        };
        let claude = DepStatus {
            plan_notice_needed: claude_notice_needed,
            name: "Claude CLI".into(),
            found: if claude_api_mode {
                has_anthropic_key
            } else {
                found
            },
            version: if claude_api_mode {
                "direct API".into()
            } else {
                ver
            },
            path,
            required: required_providers.contains("claude"),
            hint: claude_hint,
            help_url: claude_help_url,
            authenticated: if claude_api_mode {
                Some(has_anthropic_key)
            } else {
                claude_auth
            },
            sign_in_ends: claude_sign_in.and_then(|sign_in| sign_in.ends),
            cli_auth_status: cli_auth_status(found, claude_auth),
        };

        let (found, ver, path, codex_auth) = codex_h
            .join()
            .unwrap_or_else(|_| (false, String::new(), String::new(), None));
        let codex_setup = cli_setup_recommendation(
            "Codex CLI",
            "npm install -g @openai/codex",
            false,
            cfg!(target_os = "windows"),
        );
        let (codex_hint, codex_help_url) = if codex_api_mode && has_openai_key {
            ("API key configured — CLI not required.".to_string(), None)
        } else if codex_api_mode {
            (
                "ChatGPT API mode is selected, but no OpenAI API key is configured. Add one in Settings → Models or switch to Subscription mode."
                    .to_string(),
                None,
            )
        } else if found && codex_auth == Some(false) {
            (
                "Codex CLI is installed but not authenticated. Run `codex login` or set OPENAI_API_KEY."
                    .to_string(),
                None,
            )
        } else if found && codex_auth.is_none() {
            (
                "Codex CLI is installed, but authentication status could not be verified. Run `codex login status`."
                    .to_string(),
                None,
            )
        } else {
            codex_setup
        };
        let codex = DepStatus {
            plan_notice_needed: false,
            name: "Codex CLI".into(),
            found: if codex_api_mode {
                has_openai_key
            } else {
                found
            },
            version: if codex_api_mode {
                "direct API".into()
            } else {
                ver
            },
            path,
            required: required_providers.contains("codex"),
            hint: codex_hint,
            help_url: codex_help_url,
            authenticated: if codex_api_mode {
                Some(has_openai_key)
            } else {
                codex_auth
            },
            sign_in_ends: None,
            cli_auth_status: if settings.codex_backend == "legacy_cli" && !codex_api_mode {
                cli_auth_status(found, codex_auth)
            } else {
                None
            },
        };

        let google = google_dependency(settings, required_providers.contains("antigravity"));

        // Classify a found binary as bundled (under our resource dir) or system.
        let bundled_dir = env::bundled_poppler_dir();
        let classify = |p: &PathBuf| -> &'static str {
            match bundled_dir {
                Some(dir) if p.starts_with(dir) => "bundled",
                _ => "system",
            }
        };
        let install_hint = if cfg!(target_os = "macos") {
            "brew install poppler"
        } else if cfg!(target_os = "windows") {
            "Install poppler: scoop install poppler"
        } else {
            "Install poppler-utils via your package manager"
        };

        let pdftoppm_path = pdftoppm_h.join().unwrap_or(None);
        let pdftoppm = DepStatus {
            plan_notice_needed: false,
            name: "pdftoppm".into(),
            found: pdftoppm_path.is_some(),
            version: pdftoppm_path
                .as_ref()
                .map(|p| classify(p).into())
                .unwrap_or_default(),
            path: pdftoppm_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            required: pdf_requirements.pdftoppm,
            hint: if pdftoppm_path.is_some() {
                "Renders PDF pages for PaddleOCR-VL and run artifacts. Bundled with Pipeline."
                    .into()
            } else if pdf_requirements.pdftoppm {
                format!("{install_hint} — required by the selected PaddleOCR-VL extraction.")
            } else {
                format!("{install_hint} — enables PaddleOCR-VL and PDF page artifacts.")
            },
            help_url: None,
            authenticated: None,
            sign_in_ends: None,
            cli_auth_status: None,
        };

        let pdftotext_path = pdftotext_h.join().unwrap_or(None);
        let pdftotext = DepStatus {
            plan_notice_needed: false,
            name: "pdftotext".into(),
            found: pdftotext_path.is_some(),
            version: pdftotext_path
                .as_ref()
                .map(|p| classify(p).into())
                .unwrap_or_default(),
            path: pdftotext_path
                .as_ref()
                .map(|p| p.to_string_lossy().to_string())
                .unwrap_or_default(),
            required: pdf_requirements.pdftotext,
            hint: if pdftotext_path.is_some() {
                "PDF text extraction and LLM / PaddleOCR-VL completeness verification. \
                 Bundled with Pipeline."
                    .into()
            } else if pdf_requirements.pdftotext {
                format!("{install_hint} — required by the selected PDF extraction workflow.")
            } else {
                format!("{install_hint} — enables pdftotext, LLM, and PaddleOCR-VL PDF extraction.")
            },
            help_url: None,
            authenticated: None,
            sign_in_ends: None,
            cli_auth_status: None,
        };

        let paddle_full_paths = paddle_full_h.join().ok().and_then(Result::ok);
        let paddle_full_found = paddle_full_paths.is_some();
        let paddle_full = DepStatus {
            plan_notice_needed: false,
            name: "PaddleOCR-VL Full Parser".into(),
            found: paddle_full_found,
            version: paddle_full_paths
                .as_ref()
                .map(|paths| format!("managed {}", paths.release))
                .unwrap_or_default(),
            path: paddle_full_paths
                .as_ref()
                .map(|paths| paths.script.to_string_lossy().to_string())
                .unwrap_or_default(),
            required: pdf_requirements.paddle_full,
            hint: if paddle_full_found {
                "Managed PaddleOCR layout client, recognition runtime, and models are installed."
                    .into()
            } else if pdf_requirements.paddle_full {
                "Install or repair it from Settings → PDF extraction.".into()
            } else {
                "Install the Full Parser from Settings → PDF extraction.".into()
            },
            help_url: None,
            authenticated: None,
            sign_in_ends: None,
            cli_auth_status: None,
        };

        let extractor = DepStatus {
            plan_notice_needed: false,
            name: "PDF extractor configuration".into(),
            found: pdf_requirements.configuration_ready,
            version: effective_extractor.unwrap_or("not needed").to_string(),
            path: String::new(),
            required: pdf_requirements.extraction,
            hint: match effective_extractor {
                Some("llm") if settings.preferred_provider == "local" => {
                    "LLM PDF extraction is unavailable for local OpenAI-compatible servers. Choose PaddleOCR-VL or pdftotext extraction."
                        .into()
                }
                Some("llm" | "paddleocr-vl-full" | "pdftotext") | None => {
                    "The selected PDF extraction method is supported.".into()
                }
                Some(_) => {
                    "Choose LLM, PaddleOCR-VL, or pdftotext extraction in Settings.".into()
                }
            },
            help_url: None,
            authenticated: None,
            sign_in_ends: None,
            cli_auth_status: None,
        };

        let (local_reachable, local_desc) = local_h.join().unwrap_or((false, String::new()));
        let local_app = crate::local_models::app_routes::split(&settings.local_model).0;
        let local = DepStatus {
            plan_notice_needed: false,
            name: "Local LLM server".into(),
            found: local_reachable,
            version: if local_reachable {
                "reachable".into()
            } else {
                String::new()
            },
            path: local_desc,
            required: required_providers.contains("local"),
            hint: if local_reachable {
                "The local model is ready.".into()
            } else if local_app == Some(crate::local_models::app_routes::LocalApp::Pipeline) {
                "Pipeline can’t find this model, or its engine isn’t set up. Choose a model in Settings → Models.".into()
            } else if let Some(app) = local_app {
                format!(
                    "{} isn’t running. Start it in Settings → Models.",
                    app.label()
                )
            } else {
                "No server at the configured URL. Install Ollama (ollama.com), run it, \
                 and download a model with `ollama pull`, or point Settings → Models \
                 at another OpenAI-compatible server."
                    .into()
            },
            help_url: None,
            authenticated: None,
            sign_in_ends: None,
            cli_auth_status: None,
        };

        // Every provider the active workflow actually dispatches to must be
        // usable (its `required` flag comes from the profile's agents plus
        // the role defaults). An unrelated available provider — say, a local
        // server answering /v1/models — must not mask a missing required
        // CLI, or this preflight's actionable hint degrades into a mid-run
        // "No launchable … CLI" failure. PDF parsing requirements remain
        // independently enforced.
        let model_access_ready = [&claude, &codex, &google, &local]
            .into_iter()
            .all(dependency_ready);
        let pdf_dependencies_ready = [&pdftoppm, &pdftotext, &paddle_full, &extractor]
            .into_iter()
            .all(dependency_ready);
        let ready = model_access_ready && pdf_dependencies_ready;
        // Omit unprobed connections instead of reporting them as missing.
        let mut deps = Vec::new();
        for (provider, dep) in [
            ("claude", claude),
            ("codex", codex),
            ("antigravity", google),
            ("local", local),
        ] {
            if includes(provider) {
                deps.push(dep);
            }
        }
        deps.extend([pdftoppm, pdftotext, paddle_full, extractor]);
        DepsReport { deps, ready }
    })
}

pub(crate) fn check_snapshot(
    scope: ProbeScope,
    settings: crate::settings::Settings,
    config: crate::pipeline_config::PipelineConfig,
    diff: bool,
    input_path: Option<String>,
    extra_inputs: std::collections::HashMap<String, String>,
) -> DepsReport {
    // Launch uses the same session PATH as provider execution. A setup
    // recheck still discovers PATH changes after a tool is installed.
    if scope == ProbeScope::Setup {
        crate::env::refresh_path();
    }
    check_all_for(
        scope,
        &settings,
        Some(&config),
        diff,
        input_path.as_deref(),
        Some(&extra_inputs),
    )
}

#[test]
fn review_probes_include_the_backup_but_skip_unrelated_connections() {
    let required = std::collections::HashSet::from(["codex".to_string()]);
    let backup = Some("claude");
    assert!(ProbeScope::Review.includes("codex", &required, backup));
    assert!(ProbeScope::Review.includes("claude", &required, backup));
    assert!(!ProbeScope::Review.includes("local", &required, backup));
    assert!(ProbeScope::Setup.includes("local", &required, backup));
}

#[cfg(test)]
mod local_model_tests {
    use super::probe_local_models;
    use crate::local_models::engine::tests::Bench;

    /// Its engine isn't running before the first call, and that is ready.
    #[tokio::test]
    async fn pipelines_own_engine_is_ready_when_it_and_the_model_are_here() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        let settings = crate::settings::Settings {
            local_model: "pipeline::pub/Toy/Toy".into(),
            ..Default::default()
        };
        assert!(!probe_local_models(&settings, None).0);
        let folder = root
            .path()
            .join(crate::local_models::engine::install::VERSION);
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["llama-server", "llama-fit-params", "complete"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        // The engine alone isn't enough without the model's file.
        assert!(!probe_local_models(&settings, None).0);
    }
}
