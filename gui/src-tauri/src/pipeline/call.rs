//! One measured, attributed LLM invocation.
//!
//! Retry policy and output interpretation belong to callers. Every provider
//! invocation is converted to an owned request and run in its own supervised
//! Tokio task. The scheduler boundary keeps provider polling off the much
//! deeper Tauri/orchestration stack, while boxed futures keep task-local
//! logging scopes from embedding (and duplicating) the full dispatcher state.

mod local_turn;

use super::cli_process::{mark_call_deadline, with_call_deadline};
use super::providers::call_llm;
use super::providers::LlmOverrides;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::AtomicU64;
use std::sync::Arc;
use std::time::{Duration, Instant};

type BoxCallFuture<'a> =
    Pin<Box<dyn Future<Output = std::result::Result<String, String>> + Send + 'a>>;
/// A provider call paired with the model the provider reported for it.
type BoxObservedCallFuture<'a> = Pin<
    Box<dyn Future<Output = (std::result::Result<String, String>, Option<String>)> + Send + 'a>,
>;

/// Borrowed convenience request used by the executor and merge paths. It is
/// immediately converted to [`OwnedRequest`] before any scheduler boundary.
pub struct Request<'a> {
    pub author_note: Option<&'a str>,
    pub app: &'a crate::emit::EventBus,
    pub pass_key: &'a str,
    pub log_label: &'a str,
    pub prompt: &'a str,
    pub system_prompt: Option<&'a str>,
    pub tools: &'a [String],
    pub output_schema: Option<&'a serde_json::Value>,
    pub timeout_secs: u64,
    pub agent: Option<&'a str>,
    pub cwd: Option<&'a str>,
    pub read_dirs: &'a [String],
    pub write_dir: Option<&'a str>,
    pub command_model: Option<&'a str>,
    pub display_model: &'a str,
    pub model_policy: &'a str,
    pub effort: &'a str,
    pub settings: &'a crate::settings::Settings,
    pub shared_context: Option<Arc<crate::pipeline::context_cache::PreparedContext>>,
    pub correction: Option<super::correction::Correction>,
}

/// Fully owned input to one provider call. Keeping all data owned makes the
/// call `Send + 'static`, so every caller (including sequential/orientation
/// paths) gets the same independently scheduled task boundary.
pub struct OwnedRequest {
    pub author_note: Option<String>,
    pub app: crate::emit::EventBus,
    pub pass_key: String,
    pub log_label: String,
    pub prompt: String,
    pub tools: Vec<String>,
    pub system_prompt: Option<String>,
    pub output_format: String,
    pub output_schema: Option<serde_json::Value>,
    pub timeout_secs: u64,
    pub agent: Option<String>,
    pub cwd: Option<String>,
    pub read_dirs: Vec<String>,
    pub write_dir: Option<String>,
    pub command_model: Option<String>,
    pub display_model: Option<String>,
    pub model_policy: Option<String>,
    pub effort: Option<String>,
    pub model_resolved: bool,
    pub settings: Arc<crate::settings::Settings>,
    pub shared_context: Option<Arc<crate::pipeline::context_cache::PreparedContext>>,
    pub correction: Option<super::correction::Correction>,
    pub pdf_attachment: Option<std::path::PathBuf>,
    pub max_output_tokens: Option<u32>,
    /// The caller already holds this call's slot (`crate::model_calls`).
    pub slot_held: bool,
}

impl OwnedRequest {
    /// Construct a helper/orientation/extraction call whose model is resolved
    /// by the dispatcher. Step calls use the borrowed [`Request`] conversion
    /// because their model policy was already resolved by the executor.
    pub fn new(
        app: &crate::emit::EventBus,
        pass_key: impl Into<String>,
        log_label: impl Into<String>,
        prompt: impl Into<String>,
        timeout_secs: u64,
    ) -> Self {
        Self {
            author_note: None,
            app: app.clone(),
            pass_key: pass_key.into(),
            log_label: log_label.into(),
            prompt: prompt.into(),
            tools: Vec::new(),
            system_prompt: None,
            output_format: "text".to_string(),
            output_schema: None,
            timeout_secs,
            agent: None,
            cwd: None,
            read_dirs: Vec::new(),
            write_dir: None,
            command_model: None,
            display_model: None,
            model_policy: None,
            effort: None,
            model_resolved: false,
            settings: Arc::new(crate::settings::load()),
            shared_context: None,
            correction: None,
            pdf_attachment: None,
            max_output_tokens: None,
            slot_held: false,
        }
    }
}

impl From<Request<'_>> for OwnedRequest {
    fn from(request: Request<'_>) -> Self {
        Self {
            author_note: request.author_note.map(str::to_string),
            app: request.app.clone(),
            pass_key: request.pass_key.to_string(),
            log_label: request.log_label.to_string(),
            prompt: request.prompt.to_string(),
            tools: request.tools.to_vec(),
            system_prompt: request.system_prompt.map(str::to_string),
            output_format: "text".to_string(),
            output_schema: request.output_schema.cloned(),
            timeout_secs: request.timeout_secs,
            agent: request.agent.map(str::to_string),
            cwd: request.cwd.map(str::to_string),
            read_dirs: request.read_dirs.to_vec(),
            write_dir: request.write_dir.map(str::to_string),
            command_model: request.command_model.map(str::to_string),
            display_model: Some(request.display_model.to_string()),
            model_policy: Some(request.model_policy.to_string()),
            effort: Some(request.effort.to_string()),
            model_resolved: true,
            settings: Arc::new(request.settings.clone()),
            shared_context: request.shared_context,
            correction: request.correction,
            pdf_attachment: None,
            max_output_tokens: None,
            slot_held: false,
        }
    }
}

pub struct Result {
    pub output: std::result::Result<String, String>,
    pub usage: super::logging::CallUsage,
    pub duration_secs: u64,
    /// The model the primary provider said it ran, when it says. CLI
    /// Automatic calls have no other record of the model.
    pub reported_model: Option<String>,
    /// Present when a durable provider usage limit caused one configured
    /// cross-provider fallback call. Step outputs use this to retain accurate
    /// provider/model provenance for both calls.
    pub usage_limit_fallback: Option<UsageLimitFallback>,
}

#[derive(Debug, Clone)]
pub struct UsageLimitFallback {
    pub provider: String,
    pub resolution: crate::model_catalog::ResolvedModel,
    pub effort: String,
    /// The model the fallback provider said it ran, when it says.
    pub reported_model: Option<String>,
    pub primary_usage: super::logging::CallUsage,
    pub primary_duration_secs: u64,
    pub fallback_usage: super::logging::CallUsage,
    pub fallback_duration_secs: u64,
}

struct ProviderCallResult {
    output: std::result::Result<String, String>,
    usage: super::logging::CallUsage,
    duration_secs: u64,
    reported_model: Option<String>,
}

/// A call task must never detach: dropping its waiter kills registered
/// subprocesses and aborts the task. Normal cancellation is handled inside
/// the task first so providers retain their existing grace period to reap
/// children and drain output pipes.
struct CallTask {
    handle: Option<tokio::task::JoinHandle<Result>>,
    pass_key: String,
    started: Instant,
}

impl CallTask {
    fn spawn(request: OwnedRequest) -> Self {
        let pass_key = request.pass_key.clone();
        Self {
            handle: Some(crate::run_scope::spawn(async move {
                execute_inner(request).await
            })),
            pass_key,
            started: Instant::now(),
        }
    }

    #[cfg(test)]
    fn spawn_test(
        pass_key: impl Into<String>,
        future: impl Future<Output = Result> + Send + 'static,
    ) -> Self {
        Self {
            handle: Some(crate::run_scope::spawn(future)),
            pass_key: pass_key.into(),
            started: Instant::now(),
        }
    }

    async fn join(mut self) -> Result {
        // Keep the handle inside `self` while awaiting. If this join future is
        // dropped, `Drop` still owns the handle and cannot accidentally detach
        // the provider task.
        let joined = self
            .handle
            .as_mut()
            .expect("call task handle missing")
            .await;
        let _ = self.handle.take();
        match joined {
            Ok(result) => result,
            Err(error) => {
                crate::process_tree::kill_pass_children(&self.pass_key);
                Result {
                    output: Err(if error.is_panic() {
                        format!("Provider task panicked: {error}")
                    } else {
                        format!("Provider task was cancelled unexpectedly: {error}")
                    }),
                    usage: super::logging::CallUsage::default(),
                    duration_secs: self.started.elapsed().as_secs(),
                    reported_model: None,
                    usage_limit_fallback: None,
                }
            }
        }
    }
}

impl Drop for CallTask {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            crate::process_tree::kill_pass_children(&self.pass_key);
            handle.abort();
        }
    }
}

/// Execute a step/merge call after converting its borrowed inputs to owned
/// task data. The returned future stays small because it only awaits a
/// supervised `JoinHandle`.
pub async fn execute(request: Request<'_>) -> Result {
    execute_owned(request.into()).await
}

/// Execute any owned call through the single scheduler-rooted dispatch path.
pub async fn execute_owned(mut request: OwnedRequest) -> Result {
    sanitize_model_request(&mut request);
    if let Err(error) = prepare_instructions(&mut request) {
        return Result {
            output: Err(error),
            usage: Default::default(),
            duration_secs: 0,
            reported_model: None,
            usage_limit_fallback: None,
        };
    }
    CallTask::spawn(request).join().await
}

/// Convenience for helper paths that need only the provider text. Usage and
/// duration are still emitted/accumulated by the unified runner.
pub async fn execute_text(request: OwnedRequest) -> std::result::Result<String, String> {
    execute_owned(request).await.output
}

// Cached calls already include the note before the document. Compose uncached
// calls once here, after task sanitization and before provider retries/fallbacks.
fn prepare_instructions(request: &mut OwnedRequest) -> std::result::Result<(), String> {
    let system = request.system_prompt.get_or_insert_with(String::new);
    crate::safety::push_str_limited(
        system,
        "\n\nThis Review runs unattended. Do not ask the user questions, offer choices or wait for input. \
         If a clarification is unavailable, proceed with the supplied evidence and the narrowest defensible interpretation. \
         Never infer consent, invent evidence or claim an unchecked result. Identify unresolved questions and material \
         assumptions where the requested format allows. Complete the assigned task in that format.",
        crate::safety::MAX_EXPANDED_PROMPT_BYTES,
        "Review instructions",
    )?;
    if request.shared_context.is_none() && request.author_note.is_some() {
        request.prompt =
            super::author_note::prepend(&request.prompt, request.author_note.as_deref())?;
    }
    Ok(())
}

fn sanitize_model_request(request: &mut OwnedRequest) {
    if let std::borrow::Cow::Owned(prompt) = crate::safety::strip_span_tags(&request.prompt) {
        request.prompt = prompt;
    }
    if let Some(system_prompt) = request.system_prompt.as_mut() {
        if let std::borrow::Cow::Owned(clean) = crate::safety::strip_span_tags(system_prompt) {
            *system_prompt = clean;
        }
    }
}

async fn execute_provider_once(
    request: &OwnedRequest,
    overrides: &LlmOverrides<'_>,
    provider: Option<&str>,
    label: &str,
    timeout_secs: u64,
) -> ProviderCallResult {
    let permit = match super::review_budget::admit() {
        Ok(permit) => permit,
        Err(error) => {
            return ProviderCallResult {
                output: Err(error),
                usage: Default::default(),
                duration_secs: 0,
                reported_model: None,
            }
        }
    };
    let tool_refs: Vec<&str> = request.tools.iter().map(String::as_str).collect();
    let read_dirs: Vec<&str> = request.read_dirs.iter().map(String::as_str).collect();
    let started = Instant::now();
    let deadline = Arc::new(AtomicU64::new(0));
    let bounded: BoxCallFuture<'_> = Box::pin(async {
        // Heap-pin the cross-provider state machine. In debug builds, placing
        // it beneath generic task-local wrappers caused large nested poll
        // frames on the orchestration worker stack.
        let mut call: BoxCallFuture<'_> = Box::pin(with_call_deadline(
            deadline.clone(),
            call_llm(
                &request.app,
                &request.prompt,
                &tool_refs,
                request.system_prompt.as_deref(),
                &request.output_format,
                timeout_secs,
                label,
                provider,
                request.cwd.as_deref(),
                &read_dirs,
                overrides,
            ),
        ));
        match tokio::time::timeout(
            Duration::from_secs(timeout_secs),
            crate::cancellation::await_or_cancel(call.as_mut(), Some(&request.pass_key)),
        )
        .await
        {
            Ok(Ok(output)) => output,
            Ok(Err(error)) => {
                // Cancellation already terminates registered children. Keep
                // polling briefly so CLI providers can reap them cleanly.
                let _ = tokio::time::timeout(Duration::from_secs(5), call.as_mut()).await;
                Err(error)
            }
            Err(_) => {
                mark_call_deadline(&deadline, timeout_secs);
                crate::process_tree::kill_pass_children(&request.pass_key);
                // Keep polling briefly after termination so CLI providers can
                // reap their child and drain/close reader tasks.
                let cleanup = tokio::time::timeout(Duration::from_secs(5), call.as_mut())
                    .await
                    .ok();
                timeout_outcome(request, provider, label, timeout_secs, cleanup)
            }
        }
    });
    // Type-erase before entering each generic task-local scope. Otherwise the
    // generated TaskLocalFuture states duplicate the entire concrete call
    // future and grow rapidly in debug builds.
    let observed: BoxObservedCallFuture<'_> =
        Box::pin(super::logging::observe_reported_model(bounded));
    let (((output, reported_model), resolved_model), usage) = permit
        .scope(super::logging::measure_usage(
            super::logging::observe_resolved_model(observed),
        ))
        .await;
    permit.complete(
        provider.unwrap_or(&request.settings.preferred_provider),
        reported_model
            .as_deref()
            .or(resolved_model.as_deref())
            .unwrap_or(""),
        usage,
        &request.settings,
    );

    ProviderCallResult {
        output,
        usage,
        duration_secs: started.elapsed().as_secs(),
        reported_model,
    }
}

/// Transport identity, rather than provider error prose, determines whether a
/// deadline may have interrupted an accepted native turn. Preserve late success.
fn timeout_outcome(
    request: &OwnedRequest,
    provider: Option<&str>,
    label: &str,
    seconds: u64,
    cleanup: Option<std::result::Result<String, String>>,
) -> std::result::Result<String, String> {
    if let Some(Ok(text)) = cleanup {
        return Ok(text);
    }
    let provider = provider.unwrap_or(&request.settings.preferred_provider);
    let native_submission = provider == "codex"
        && request.settings.model_transport(provider) != "api"
        && request.settings.codex_backend == "app_server";
    if native_submission {
        Err(format!("[codex-outcome-unknown] {label} exceeded its {seconds}s deadline; review the native attempt before retrying. {}", cleanup.and_then(|r| r.err()).unwrap_or_default()))
    } else {
        // The deadline killed the call, so whatever the dying provider reported
        // is a symptom. Only a cancellation that raced the deadline outranks it.
        match cleanup {
            Some(Err(error)) if crate::cancellation::is_pipeline_cancellation_error(&error) => {
                Err(error)
            }
            _ => Err(format!(
                "{label} timed out after {seconds}s (including context preparation and fallbacks)"
            )),
        }
    }
}

/// The thinking level to send a model for the one chosen. A level that came
/// with another model, such as the default one, must not end the step.
pub(crate) fn thinking_for(
    app: &crate::emit::EventBus,
    label: &str,
    resolution: &crate::model_catalog::ResolvedModel,
    chosen: String,
) -> String {
    let wanted = chosen.trim();
    // A Gemini request carries only a level this build knows for the model, so
    // that decides here too, and what is recorded is what was sent.
    let gemini = resolution.connection == Some(crate::connections::ConnectionId::GeminiApi);
    let listed = if gemini {
        crate::connections::thinking::google_efforts(&resolution.resolved_model)
    } else {
        resolution.supported_efforts.clone()
    };
    if wanted.is_empty()
        || (listed.is_empty() && !gemini)
        || listed.iter().any(|level| level == wanted)
    {
        return chosen;
    }
    let sent = crate::connections::thinking::nearest(listed.iter().map(String::as_str), wanted)
        .unwrap_or_default();
    super::logging::emit(
        app,
        format!(
            "{label}: {} doesn't list {wanted} thinking; using {}",
            resolution.resolved_model,
            if sent.is_empty() { "its default" } else { sent }
        ),
    );
    sent.to_string()
}

fn emit_usage_limit_event(
    request: &OwnedRequest,
    provider: &str,
    error: &str,
    status: &str,
    fallback_provider: Option<&str>,
    fallback_model: Option<&str>,
) {
    // An API key and a plan from the same provider run out separately.
    let connection = |provider: &str| {
        crate::connections::ConnectionId::for_review(provider, &request.settings).ok()
    };
    let _ = request.app.emit_event(
        "pipeline:provider-limit",
        serde_json::json!({
            "connection": connection(provider),
            "fallback_connection": fallback_provider.and_then(connection),
            "pass_key": request.pass_key,
            "label": request.log_label,
            "provider": provider,
            "message": error,
            "status": status,
            "fallback_provider": fallback_provider,
            "fallback_model": fallback_model,
        }),
    );
}

fn announce_usage_fallback(
    request: &OwnedRequest,
    provider: &str,
    error: &str,
    fallback: Option<&str>,
) -> std::result::Result<(), String> {
    if let Some(target) = fallback {
        let primary = crate::connections::ConnectionId::for_review(provider, &request.settings);
        let backup = crate::connections::ConnectionId::for_review(target, &request.settings);
        if matches!((primary, backup), (Ok(primary), Ok(backup)) if !primary.permits_usage_fallback(backup))
        {
            let blocked = format!("[claude-auth] {error}; Claude subscription mode cannot switch to an API-billed backup. Choose an API connection explicitly to use API billing. No API fallback was attempted.");
            emit_usage_limit_event(
                request,
                provider,
                &blocked,
                "fallback_blocked",
                fallback,
                None,
            );
            return Err(blocked);
        }
    }
    emit_usage_limit_event(
        request,
        provider,
        error,
        if fallback.is_some() {
            "fallback_starting"
        } else {
            "exhausted"
        },
        fallback,
        None,
    );
    Ok(())
}

/// Waits for one of the app's model-call slots. The wait comes before the
/// call's own time limit starts, and a cancelled review leaves the line.
async fn wait_for_slot(
    request: &OwnedRequest,
) -> std::result::Result<Option<crate::model_calls::Slots>, String> {
    if request.slot_held {
        return Ok(None);
    }
    if let Some(slot) = crate::model_calls::try_take() {
        return Ok(Some(slot));
    }
    super::logging::emit(
        &request.app,
        format!(
            "{}: waiting for another model call to finish (Pipeline makes up to {} at once)",
            request.log_label,
            crate::model_calls::LIMIT
        ),
    );
    crate::cancellation::await_or_cancel(crate::model_calls::take(1), Some(&request.pass_key))
        .await
        .map(Some)
}

async fn execute_inner(request: OwnedRequest) -> Result {
    let mut primary_overrides = LlmOverrides::from_step_strings(
        request.command_model.as_deref().unwrap_or(""),
        request.effort.as_deref().unwrap_or(""),
    );
    primary_overrides.model_display = request.display_model.as_deref();
    primary_overrides.model_policy = request.model_policy.as_deref();
    primary_overrides.model_resolved = request.model_resolved;
    primary_overrides.pdf_attachment = request.pdf_attachment.as_deref();
    primary_overrides.max_output_tokens = request.max_output_tokens;
    primary_overrides.output_schema = request.output_schema.as_ref();
    primary_overrides.write_dir = request.write_dir.as_deref();
    primary_overrides.settings = Some(request.settings.as_ref());
    primary_overrides.shared_context = request.shared_context.clone();
    primary_overrides.correction = request.correction.clone();

    let pass_key = request.pass_key.clone();
    super::logging::with_pass(pass_key, async {
        let primary_provider = request
            .agent
            .as_deref()
            .unwrap_or(&request.settings.preferred_provider);
        let primary_provider = if primary_provider.trim().is_empty() {
            "claude"
        } else {
            primary_provider
        };
        let stopped = |error| Result {
            output: Err(error),
            usage: Default::default(),
            duration_secs: 0,
            reported_model: None,
            usage_limit_fallback: None,
        };
        let model = request.command_model.as_deref();
        let local = match local_turn::wait(&request, primary_provider, model).await {
            Ok(local) => local,
            Err(error) => return stopped(error),
        };
        // Held through a backup provider's call too: only one runs at a time. A
        // model on this computer needs no slot, so its line can't use them up.
        let _slot = match &local {
            Some(_) => None,
            None => match wait_for_slot(&request).await {
                Ok(slot) => slot,
                Err(error) => return stopped(error),
            },
        };
        let total_started = Instant::now();
        let timeout_secs = local.as_ref().map_or(request.timeout_secs, |turn| turn.timeout_secs);
        let primary = execute_provider_once(
            &request,
            &primary_overrides,
            request.agent.as_deref(),
            &request.log_label,
            timeout_secs,
        )
        .await;
        drop(local);
        let primary_error = match &primary.output {
            Err(error) => error.clone(),
            Ok(_) => {
                return Result {
                    output: primary.output,
                    usage: primary.usage,
                    duration_secs: total_started.elapsed().as_secs(),
                    reported_model: primary.reported_model,
                    usage_limit_fallback: None,
                };
            }
        };
        if !super::provider_error::Failure::from_legacy(&primary_error).permits_fallback() {
            return Result {
                output: primary.output,
                usage: primary.usage,
                duration_secs: total_started.elapsed().as_secs(),
                reported_model: primary.reported_model,
                usage_limit_fallback: None,
            };
        }

        let fallback_provider = request.settings.usage_limit_fallback_agent();
        super::logging::emit(
            &request.app,
            format!(
                "ERROR: {} reached an account usage limit during {}: {}",
                primary_provider, request.log_label, primary_error
            ),
        );
        if let Err(error) = announce_usage_fallback(&request, primary_provider, &primary_error, fallback_provider) {
            return Result {
                output: Err(error), usage: primary.usage,
                duration_secs: total_started.elapsed().as_secs(),
                reported_model: primary.reported_model, usage_limit_fallback: None,
            };
        }

        let Some(fallback_provider) = fallback_provider else {
            return Result {
                output: primary.output,
                usage: primary.usage,
                duration_secs: total_started.elapsed().as_secs(),
                reported_model: primary.reported_model,
                usage_limit_fallback: None,
            };
        };

        if request.pdf_attachment.is_some() && fallback_provider == "local" {
            let fallback_error = "the Local fallback cannot receive the PDF attachment required by this call";
            emit_usage_limit_event(
                &request,
                primary_provider,
                &primary_error,
                "fallback_failed",
                Some(fallback_provider),
                None,
            );
            return Result {
                output: Err(format!(
                    "{primary_error}; usage-limit fallback was not run because {fallback_error}"
                )),
                usage: primary.usage,
                duration_secs: total_started.elapsed().as_secs(),
                reported_model: primary.reported_model,
                usage_limit_fallback: None,
            };
        }

        let selection = request
            .settings
            .usage_limit_fallback_model_selection(fallback_provider);
        let resolution = match crate::cancellation::await_or_cancel(
            crate::model_catalog::resolve(
                fallback_provider,
                request.settings.as_ref(),
                selection.as_ref(),
            ),
            Some(&request.pass_key),
        )
        .await
        {
            Ok(Ok(resolution)) => resolution,
            Ok(Err(error)) | Err(error) => {
                emit_usage_limit_event(
                    &request,
                    primary_provider,
                    &primary_error,
                    "fallback_failed",
                    Some(fallback_provider),
                    None,
                );
                return Result {
                    output: Err(format!(
                        "{primary_error}; could not resolve usage-limit fallback provider '{fallback_provider}': {error}"
                    )),
                    usage: primary.usage,
                    duration_secs: total_started.elapsed().as_secs(),
                    reported_model: primary.reported_model,
                    usage_limit_fallback: None,
                };
            }
        };
        let effort = thinking_for(
            &request.app,
            &request.log_label,
            &resolution,
            request
                .settings
                .usage_limit_fallback_effort(fallback_provider),
        );
        let model_policy = resolution.selection.label();
        // Never surface the CLI Automatic placeholder: name the expected model
        // and who picks it.
        let fallback_model_label =
            crate::model_catalog::describe_resolution(fallback_provider, &resolution);
        let mut fallback_overrides = primary_overrides.clone();
        fallback_overrides.model = resolution.command_model.as_deref();
        fallback_overrides.model_display = Some(&resolution.resolved_model);
        fallback_overrides.model_policy = Some(&model_policy);
        fallback_overrides.model_resolved = true;
        // The next attempt starts with the primary again, so the fallback
        // neither continues a conversation nor leaves one open.
        fallback_overrides.correction = None;
        fallback_overrides.effort = (!effort.trim().is_empty()).then_some(effort.as_str());

        // A model on this computer may be busy with another step of the review.
        let model = resolution.command_model.as_deref();
        let backup_turn = match local_turn::wait(&request, fallback_provider, model).await {
            Ok(turn) => turn,
            Err(error) => {
                return Result {
                    output: Err(error),
                    usage: primary.usage,
                    duration_secs: total_started.elapsed().as_secs(),
                    reported_model: primary.reported_model,
                    usage_limit_fallback: None,
                }
            }
        };
        let elapsed = total_started.elapsed().as_secs();
        let remaining = backup_turn.as_ref().map_or_else(
            || request.timeout_secs.saturating_sub(elapsed).max(1),
            |turn| turn.timeout_secs,
        );
        // The primary attempt failed, so its files are not the fallback's.
        let set_aside = match request.write_dir.as_deref() {
            Some(root) => super::unit_files::set_aside_files(root).await,
            None => Ok(()),
        };
        if let Err(error) = set_aside {
            emit_usage_limit_event(
                &request,
                primary_provider,
                &primary_error,
                "fallback_failed",
                Some(fallback_provider),
                Some(&fallback_model_label),
            );
            return Result {
                output: Err(format!(
                    "{primary_error}; usage-limit fallback was not run because {error}"
                )),
                usage: primary.usage,
                duration_secs: total_started.elapsed().as_secs(),
                reported_model: primary.reported_model,
                usage_limit_fallback: None,
            };
        }
        let fallback_label = format!("{} · usage-limit fallback", request.log_label);
        super::logging::emit(
            &request.app,
            format!(
                "WARNING: {}: continuing with usage-limit fallback {} / {}",
                request.log_label, fallback_provider, fallback_model_label
            ),
        );
        let fallback = execute_provider_once(
            &request,
            &fallback_overrides,
            Some(fallback_provider),
            &fallback_label,
            remaining,
        )
        .await;
        drop(backup_turn);
        let mut total_usage = primary.usage;
        total_usage.add_usage(fallback.usage);
        let status = if fallback.output.is_ok() {
            "recovered"
        } else {
            "fallback_failed"
        };
        let fallback_model_label = fallback
            .reported_model
            .clone()
            .unwrap_or(fallback_model_label);
        emit_usage_limit_event(
            &request,
            primary_provider,
            &primary_error,
            status,
            Some(fallback_provider),
            Some(&fallback_model_label),
        );
        let output = fallback.output.map_err(|fallback_error| {
            format!(
                "{primary_error}; usage-limit fallback {fallback_provider} / {fallback_model_label} also failed: {fallback_error}"
            )
        });

        Result {
            output,
            usage: total_usage,
            duration_secs: total_started.elapsed().as_secs(),
            reported_model: primary.reported_model,
            usage_limit_fallback: Some(UsageLimitFallback {
                provider: fallback_provider.to_string(),
                resolution,
                effort,
                reported_model: fallback.reported_model,
                primary_usage: primary.usage,
                primary_duration_secs: primary.duration_secs,
                fallback_usage: fallback.usage,
                fallback_duration_secs: fallback.duration_secs,
            }),
        }
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    #[test]
    fn a_blocked_billing_switch_never_announces_starting() {
        #[derive(Default)]
        struct Events(std::sync::Mutex<Vec<serde_json::Value>>);
        impl crate::emit::Events for Events {
            fn emit_event(
                &self,
                _: &str,
                payload: serde_json::Value,
            ) -> std::result::Result<(), crate::emit::EmitError> {
                self.0.lock().unwrap().push(payload);
                Ok(())
            }
        }
        let events = Arc::new(Events::default());
        let app: crate::emit::EventBus = events.clone();
        let mut req = OwnedRequest::new(&app, "test", "test", "test", 60);
        let settings = crate::settings::Settings {
            claude_access_mode: "subscription".into(),
            codex_access_mode: "api".into(),
            ..Default::default()
        };
        req.settings = Arc::new(settings);
        assert!(
            announce_usage_fallback(&req, "claude", "usage limit reached", Some("codex")).is_err()
        );
        let values = events.0.lock().unwrap();
        assert_eq!(values.len(), 1);
        assert_eq!(values[0]["status"], "fallback_blocked");
        assert_eq!(values[0]["connection"], "claude");
        assert_eq!(values[0]["fallback_connection"], "openai-api");
    }

    #[test]
    fn a_stage_model_gets_a_thinking_level_it_lists() {
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let mut resolution: crate::model_catalog::ResolvedModel =
            serde_json::from_value(serde_json::json!({
                "selection": {"mode": "pinned", "model": "mini"},
                "command_model": "mini", "resolved_model": "mini",
                "transport": "cli", "source": "test", "catalog_updated_at": "",
                "supported_efforts": ["low", "medium", "high"],
            }))
            .unwrap();
        let sent = |resolution: &_, chosen: &str| {
            thinking_for(&app, "Follow-up", resolution, chosen.to_string())
        };
        // The default model's Max, inherited by a stage on a smaller model.
        assert_eq!(sent(&resolution, "max"), "high");
        assert_eq!(sent(&resolution, "low"), "low");
        assert_eq!(sent(&resolution, ""), "");
        resolution.supported_efforts.clear();
        assert_eq!(sent(&resolution, "max"), "max", "unknown levels are kept");
    }

    #[test]
    fn a_level_changed_for_a_model_is_named_in_the_run_log() {
        #[derive(Default)]
        struct Events(std::sync::Mutex<Vec<String>>);
        impl crate::emit::Events for Events {
            fn emit_event(
                &self,
                _: &str,
                payload: serde_json::Value,
            ) -> std::result::Result<(), crate::emit::EmitError> {
                self.0.lock().unwrap().push(payload.to_string());
                Ok(())
            }
        }
        let events = Arc::new(Events::default());
        let app: crate::emit::EventBus = events.clone();
        let sent = |model: &str, chosen: &str| {
            let resolution: crate::model_catalog::ResolvedModel =
                serde_json::from_value(serde_json::json!({
                    "connection": "google-api",
                    "selection": {"mode": "pinned", "model": model},
                    "command_model": model, "resolved_model": model,
                    "transport": "api", "source": "test", "catalog_updated_at": "",
                    "supported_efforts": [],
                }))
                .unwrap();
            thinking_for(&app, "Referee", &resolution, chosen.to_string())
        };
        assert_eq!(sent("gemini-3-pro-preview", "low"), "low");
        assert!(events.0.lock().unwrap().is_empty());
        assert_eq!(sent("gemini-3-pro-preview", "medium"), "low");
        assert!(events.0.lock().unwrap()[0].contains("using low"));
        // The request leaves the level out for a model this build doesn't know.
        assert_eq!(sent("gemini-9-new", "medium"), "");
        assert!(events.0.lock().unwrap()[1].contains("using its default"));
    }

    fn empty_result() -> Result {
        Result {
            output: Ok(String::new()),
            usage: super::super::logging::CallUsage::default(),
            duration_secs: 0,
            reported_model: None,
            usage_limit_fallback: None,
        }
    }

    #[test]
    fn native_outer_deadline_preserves_success_and_blocks_uncertain_retry() {
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let mut request = OwnedRequest::new(&app, "timeout", "Timeout", "prompt", 1);
        let settings = crate::settings::Settings {
            codex_backend: "app_server".into(),
            ..Default::default()
        };
        request.settings = Arc::new(settings);
        let error = timeout_outcome(&request, Some("codex"), "test", 1, None).unwrap_err();
        assert!(super::super::provider_error::is_non_retryable_error(&error));
        let error = timeout_outcome(
            &request,
            Some("codex"),
            "test",
            1,
            Some(Err("late timeout".into())),
        )
        .unwrap_err();
        assert!(super::super::provider_error::is_non_retryable_error(&error));
        assert_eq!(
            timeout_outcome(
                &request,
                Some("codex"),
                "test",
                1,
                Some(Ok("complete".into()))
            )
            .unwrap(),
            "complete"
        );
    }

    #[test]
    fn cli_deadline_reports_its_own_timeout_over_the_killed_child() {
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let request = OwnedRequest::new(&app, "timeout", "Timeout", "prompt", 1);
        let error = timeout_outcome(
            &request,
            Some("claude"),
            "Step",
            7,
            Some(Err("Claude CLI terminated by a signal".into())),
        )
        .unwrap_err();
        assert!(error.starts_with("Step timed out after 7s"), "{error}");
        assert_eq!(
            timeout_outcome(
                &request,
                Some("claude"),
                "Step",
                7,
                Some(Err("Pipeline cancelled".into()))
            )
            .unwrap_err(),
            "Pipeline cancelled"
        );
        assert_eq!(
            timeout_outcome(&request, Some("claude"), "Step", 7, Some(Ok("late".into()))).unwrap(),
            "late"
        );
    }

    #[test]
    fn unattended_guidance_preserves_custom_instructions_and_structured_inputs() {
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let mut request = OwnedRequest::new(&app, "orientation", "Plan", "Document", 60);
        request.system_prompt = Some("Select specialist roles.".into());
        prepare_instructions(&mut request).unwrap();
        let instructions = request.system_prompt.as_deref().unwrap();
        assert!(instructions.starts_with("Select specialist roles."));
        assert!(instructions.contains("Do not ask the user"));
        assert_eq!(request.prompt, "Document");
    }

    #[test]
    fn public_execute_future_stays_small() {
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let settings = crate::settings::Settings::default();
        let future = execute(Request {
            author_note: None,
            app: &app,
            pass_key: "size-test",
            log_label: "Size test",
            prompt: "",
            system_prompt: None,
            tools: &[],
            output_schema: None,
            timeout_secs: 60,
            agent: None,
            cwd: None,
            read_dirs: &[],
            write_dir: None,
            command_model: None,
            display_model: "test",
            model_policy: "test",
            effort: "",
            settings: &settings,
            shared_context: None,
            correction: None,
        });
        let size = std::mem::size_of_val(&future);
        assert!(
            size <= 8 * 1024,
            "call::execute future grew to {size} bytes; keep provider state behind boxed/spawned boundaries"
        );
    }

    #[test]
    fn model_request_drops_span_markup_but_keeps_its_contents() {
        let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
        let mut request = OwnedRequest::new(
            &app,
            "sanitize-test",
            "Sanitize test",
            r#"Review <span id="claim-1">this claim</span>."#,
            60,
        );
        request.system_prompt =
            Some("Use <SPAN class='context'>the supplied context</SPAN>.".to_string());

        sanitize_model_request(&mut request);

        assert_eq!(request.prompt, "Review this claim.");
        assert_eq!(
            request.system_prompt.as_deref(),
            Some("Use the supplied context.")
        );
    }

    #[test]
    fn boxed_call_context_runs_on_a_small_debug_stack() {
        std::thread::Builder::new()
            .name("small-stack-call-test".to_string())
            .stack_size(256 * 1024)
            .spawn(|| {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                runtime.block_on(async {
                    let operation: BoxCallFuture<'_> = Box::pin(async {
                        for _ in 0..32 {
                            tokio::task::yield_now().await;
                        }
                        Ok("done".to_string())
                    });
                    let measured = Box::pin(super::super::logging::measure_usage(operation));
                    let scoped = Box::pin(super::super::logging::with_pass(
                        "small".to_string(),
                        measured,
                    ));
                    assert_eq!(scoped.await.0.unwrap(), "done");
                });
            })
            .unwrap()
            .join()
            .unwrap();
    }

    #[test]
    fn task_panic_becomes_a_call_error() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let task = CallTask::spawn_test("panic-test", async {
                    panic!("intentional call-task panic");
                });
                let result = task.join().await;
                assert!(result.output.unwrap_err().contains("panicked"));
            });
    }

    #[test]
    fn dropping_waiter_aborts_in_flight_task() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                struct DropFlag(Arc<AtomicBool>);
                impl Drop for DropFlag {
                    fn drop(&mut self) {
                        self.0.store(true, Ordering::SeqCst);
                    }
                }

                let dropped = Arc::new(AtomicBool::new(false));
                let task_dropped = dropped.clone();
                let task = CallTask::spawn_test("drop-test", async move {
                    let _flag = DropFlag(task_dropped);
                    std::future::pending::<()>().await;
                    empty_result()
                });
                tokio::task::yield_now().await;
                drop(task);
                for _ in 0..20 {
                    if dropped.load(Ordering::SeqCst) {
                        break;
                    }
                    tokio::task::yield_now().await;
                }
                assert!(dropped.load(Ordering::SeqCst));
            });
    }
}
