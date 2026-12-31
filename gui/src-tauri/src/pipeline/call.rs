//! One measured, attributed LLM invocation.
//!
//! Retry policy and output interpretation belong to callers. Every provider
//! invocation is converted to an owned request and run in its own supervised
//! Tokio task. The scheduler boundary keeps provider polling off the much
//! deeper Tauri/orchestration stack, while boxed futures keep task-local
//! logging scopes from embedding (and duplicating) the full dispatcher state.

mod local_turn;
mod usage_fallback;

use super::cli_process::{mark_call_deadline, with_call_deadline};
use super::providers::call_llm;
use super::request::{LlmOverrides, ProviderCall};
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
            settings: Arc::new(crate::review_run::settings::load()),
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
    pub usage: crate::models::CallUsage,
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
    pub primary_usage: crate::models::CallUsage,
    pub primary_duration_secs: u64,
    pub fallback_usage: crate::models::CallUsage,
    pub fallback_duration_secs: u64,
}

struct ProviderCallResult {
    output: std::result::Result<String, String>,
    usage: crate::models::CallUsage,
    duration_secs: u64,
    reported_model: Option<String>,
}

impl ProviderCallResult {
    /// The whole call's result when no other provider was asked.
    fn finish(self, started: Instant) -> Result {
        Result {
            output: self.output,
            usage: self.usage,
            duration_secs: started.elapsed().as_secs(),
            reported_model: self.reported_model,
            usage_limit_fallback: None,
        }
    }

    /// The same, with `error` in place of what the provider returned.
    fn failed(self, error: String, started: Instant) -> Result {
        Self {
            output: Err(error),
            ..self
        }
        .finish(started)
    }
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
                    usage: crate::models::CallUsage::default(),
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
    let permit = match super::budget::review::admit() {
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
                ProviderCall {
                    app: &request.app,
                    prompt: &request.prompt,
                    allowed_tools: &tool_refs,
                    system_prompt: request.system_prompt.as_deref(),
                    output_format: &request.output_format,
                    timeout_secs,
                    label,
                    cwd: request.cwd.as_deref(),
                    read_dirs: &read_dirs,
                    overrides,
                },
                provider,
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
        let mut error = format!(
            "[codex-outcome-unknown] {label} timed out after {seconds}s. ChatGPT may have finished it anyway. If this call is listed in Settings → Models → OpenAI, check its saved result there before running it again."
        );
        // Whatever else the call said as it ended, without a second marker.
        if let Some(detail) = cleanup
            .and_then(std::result::Result::err)
            .filter(|detail| detail != super::codex_server::TIMED_OUT)
        {
            let detail = detail.trim_start_matches("[codex-outcome-unknown]").trim();
            error.push_str(&format!(" Detail: {detail}"));
        }
        Err(error)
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
        let timeout_secs = local
            .as_ref()
            .map_or(request.timeout_secs, |turn| turn.timeout_secs);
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
                return primary.finish(total_started);
            }
        };
        if !super::provider_error::Failure::from_legacy(&primary_error).permits_fallback() {
            return primary.finish(total_started);
        }

        usage_fallback::after_usage_limit(
            &request,
            &primary_overrides,
            primary_provider,
            primary,
            primary_error,
            total_started,
        )
        .await
    })
    .await
}

#[cfg(test)]
mod tests;
