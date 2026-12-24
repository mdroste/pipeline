//! Per-call log session tagging.
//!
//! Every `pipeline:log` event carries an optional `session` id and `label` so
//! the frontend can separate the interleaved output of concurrently running
//! headless LLM invocations. A tokio task-local holds the active session for
//! the duration of one `call_llm` invocation; the free `log()` helpers in each
//! provider module route through `emit()` here, which stamps the event with the
//! current session, its label, and a coarse severity `level`.
//!
//! Task-locals do not propagate across `tokio::spawn`, so the subprocess
//! stdout/stderr reader tasks capture the session with `current()` and re-enter
//! it via `with_session_opt()`. Log calls made outside any session scope
//! (extraction, orchestration) emit with `session: null` and land in the
//! frontend's shared "General" bucket / master view.

use std::future::Future;
use std::io::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
mod response;
pub use response::{emit_finished, emit_response, ResponsePreview};

pub const MAX_CLI_LINE_BYTES: usize = 8 * 1024 * 1024;

pub use crate::agent_runtime::io::next_bounded_line;

/// The active log session: a process-unique id plus the call's display label
/// (e.g. "Orientation map", "Step: Technical (Claude)").
#[derive(Clone)]
pub struct LogSession {
    pub id: u64,
    pub label: String,
}

/// Token usage for one LLM call (or accumulated across several).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CallUsage {
    pub input_tokens: u64,
    /// Largest individual input actually observed, including cache hits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_input_tokens: Option<u64>,
    pub output_tokens: u64,
    /// Input tokens served from a provider cache. This is a subset of
    /// `input_tokens`, which remains the total logical input size.
    #[serde(default)]
    pub cached_input_tokens: u64,
    /// Input tokens written into a provider cache during this call. Also a
    /// subset of `input_tokens` where the provider reports it.
    #[serde(default)]
    pub cache_write_input_tokens: u64,
    /// Top-level provider invocations, including shared-context warm-ups and
    /// CLI session fallbacks. This is distinct from logical step retries.
    #[serde(default)]
    pub provider_attempts: u64,
    /// Model generations reported within those provider invocations. Direct
    /// API tool loops can contain several round trips in one invocation.
    #[serde(default)]
    pub model_round_trips: u64,
    /// Model-issued tool calls, grouped into stable cross-provider categories.
    #[serde(default)]
    pub tool_calls: crate::models::ToolCallCounts,
}

impl CallUsage {
    pub fn add(&mut self, input: u64, output: u64) {
        self.input_tokens += input;
        self.output_tokens += output;
    }

    pub fn add_usage(&mut self, other: CallUsage) {
        self.peak_input_tokens = self.peak_input_tokens.max(other.peak_input_tokens);
        self.input_tokens = self.input_tokens.saturating_add(other.input_tokens);
        self.output_tokens = self.output_tokens.saturating_add(other.output_tokens);
        self.cached_input_tokens = self
            .cached_input_tokens
            .saturating_add(other.cached_input_tokens);
        self.cache_write_input_tokens = self
            .cache_write_input_tokens
            .saturating_add(other.cache_write_input_tokens);
        self.provider_attempts = self
            .provider_attempts
            .saturating_add(other.provider_attempts);
        self.model_round_trips = self
            .model_round_trips
            .saturating_add(other.model_round_trips);
        self.tool_calls.add_counts(other.tool_calls);
    }
}

tokio::task_local! {
    static LOG_SESSION: LogSession;
    // Set by `measure_usage`; `emit_usage` folds each call's tokens into it so a
    // caller can read back exactly what one step consumed without threading the
    // count through `call_llm`'s return type.
    static USAGE_ACCUM: Arc<Mutex<CallUsage>>;
    // Set by `observe_reported_model`; provider adapters record the model the
    // provider says it ran, which can differ from what Pipeline requested
    // (or be the only record of it when the CLI chose the model itself).
    static REPORTED_MODEL: Arc<Mutex<Option<String>>>;
    static RESOLVED_MODEL: Arc<Mutex<Option<String>>>;
    // The pipeline pass (step key, e.g. "technical/claude") currently running on
    // this task. `register_child_pid` reads it so a specific pass's subprocess
    // can be cancelled by name. Set by the executor around each `call_llm`.
    static PASS_KEY: String;
}

/// Run `fut` tagged with a pass key so child processes it spawns can be
/// attributed to (and cancelled by) that pass.
pub async fn with_pass<F: Future>(key: String, fut: F) -> F::Output {
    PASS_KEY.scope(key, fut).await
}

/// The pass key active on the current task, if any.
pub fn current_pass() -> Option<String> {
    PASS_KEY.try_with(|k| k.clone()).ok()
}

static NEXT_SESSION: AtomicU64 = AtomicU64::new(1);

/// Reset the run-wide token total. Call once at the start of a run.
pub fn reset_run_usage() {
    crate::run_scope::current().reset_usage();
}

/// The run-wide token total accumulated since the last `reset_run_usage`.
/// Every `emit_usage` call adds to it, so the manifest records the whole run's
/// usage (steps plus orientation, merge, extraction — everything).
pub fn run_usage() -> CallUsage {
    crate::run_scope::current().usage()
}

/// Direct the run's console transcript to `file` (or `None` to stop
/// mirroring). `emit` appends every line here (timestamped) in addition to
/// sending the event, so the run directory keeps a persistent transcript.
pub fn set_log_sink(file: Option<std::fs::File>) {
    crate::run_scope::current().set_log_sink(file);
}

/// Run `fut` while accumulating the token usage of every `call_llm` it makes,
/// returning the future's output alongside the total. Nesting is fine (the
/// task-locals are independent), but the accumulator only sees calls polled on
/// the same task — the executor uses it around a single `call_llm`.
pub async fn measure_usage<F: Future>(fut: F) -> (F::Output, CallUsage) {
    let cell = Arc::new(Mutex::new(CallUsage::default()));
    let out = USAGE_ACCUM.scope(cell.clone(), fut).await;
    let usage = *cell.lock().unwrap_or_else(|e| e.into_inner());
    (out, usage)
}

/// Run `fut` while capturing the model a provider reports for it. The last
/// report wins: a CLI session fallback re-runs the same request.
pub async fn observe_reported_model<F: Future>(fut: F) -> (F::Output, Option<String>) {
    let cell = Arc::new(Mutex::new(None));
    let out = REPORTED_MODEL.scope(cell.clone(), fut).await;
    let model = cell.lock().unwrap_or_else(|e| e.into_inner()).take();
    (out, model)
}

/// Preserve dispatch resolution for pricing even when a provider returns no
/// model identity (including failed calls with reported token usage).
pub async fn observe_resolved_model<F: Future>(fut: F) -> (F::Output, Option<String>) {
    let cell = Arc::new(Mutex::new(None));
    let out = RESOLVED_MODEL.scope(cell.clone(), fut).await;
    let model = cell.lock().unwrap_or_else(|e| e.into_inner()).take();
    (out, model)
}

pub fn record_resolved_model(model: &str) {
    let _ = RESOLVED_MODEL.try_with(|cell| {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some(model.to_string());
    });
}

/// Record the model the provider says ran the current call. Outside an
/// `observe_reported_model` scope this does nothing.
pub fn record_reported_model(model: &str) {
    let model = model.trim();
    if model.is_empty() {
        return;
    }
    let _ = REPORTED_MODEL.try_with(|cell| {
        *cell.lock().unwrap_or_else(|e| e.into_inner()) = Some(model.to_string());
    });
}

/// Allocate a fresh, process-unique session id.
pub fn next_session_id() -> u64 {
    NEXT_SESSION.fetch_add(1, Ordering::Relaxed)
}

/// Run `fut` with an active log session. Every `emit()` call made while this
/// future is polled on the current task is tagged with `id` and `label`.
pub async fn with_session<F: Future>(id: u64, label: impl Into<String>, fut: F) -> F::Output {
    LOG_SESSION
        .scope(
            LogSession {
                id,
                label: label.into(),
            },
            fut,
        )
        .await
}

/// The session active on the current task, if any. Cheap to clone.
pub fn current() -> Option<LogSession> {
    LOG_SESSION.try_with(|s| s.clone()).ok()
}

/// Re-enter a captured session on a spawned task (task-locals do not propagate
/// across `tokio::spawn`). `None` runs the future unscoped.
pub async fn with_session_opt<F: Future>(session: Option<LogSession>, fut: F) -> F::Output {
    match session {
        Some(s) => LOG_SESSION.scope(s, fut).await,
        None => fut.await,
    }
}

/// Coarse severity for frontend coloring, derived from the message prefix so
/// existing call sites keep working unchanged.
fn classify(line: &str) -> &'static str {
    if line.starts_with("ERROR") {
        "error"
    } else if line.starts_with("WARNING") {
        "warn"
    } else if line.starts_with("[stderr]") {
        "stderr"
    } else if line.starts_with("[out]") || line.starts_with("[codex]") || line.starts_with("[api]")
    {
        "stdout"
    } else {
        "info"
    }
}

/// Fold a call's token usage into the active per-call accumulator (if any) and
/// the run-wide total. Split out from `emit_usage` so it can be tested without
/// an `AppHandle`.
fn record_usage(usage: CallUsage) {
    let _ = USAGE_ACCUM.try_with(|cell| {
        cell.lock()
            .unwrap_or_else(|e| e.into_inner())
            .add_usage(usage);
    });
    crate::run_scope::current().add_usage(usage);
}

/// Record one provider invocation before dispatch. Keeping this separate from
/// token reporting counts failed calls and CLI calls that expose no usage.
pub fn record_provider_attempt() -> Result<(), String> {
    super::review_budget::before_attempt()?;
    record_usage(CallUsage {
        provider_attempts: 1,
        ..Default::default()
    });
    Ok(())
}

/// Map provider-specific tool names into the stable categories persisted in a
/// run. Match only high-confidence names; preserving an unknown count is more
/// useful than silently misclassifying future provider tools.
pub fn classify_tool_name(name: &str) -> crate::models::ToolCallKind {
    use crate::models::ToolCallKind;

    let normalized = name.trim().to_ascii_lowercase().replace(['-', '.'], "_");
    let compact = normalized.replace('_', "");
    if normalized.is_empty() {
        return ToolCallKind::Unknown;
    }
    if normalized.contains("image")
        || normalized.contains("screenshot")
        || normalized.contains("vision")
        || normalized.contains("document_asset")
        || compact.contains("documentasset")
        || compact == "readpdfpage"
    {
        ToolCallKind::Image
    } else if normalized.contains("web_search")
        || normalized.contains("web_fetch")
        || normalized.contains("google_search")
        || normalized.contains("url_context")
        || normalized.starts_with("browser")
        || compact.contains("websearch")
        || compact.contains("webfetch")
        || compact.contains("googlesearch")
        || compact.contains("urlcontext")
    {
        ToolCallKind::Web
    } else if normalized.contains("read_file")
        || normalized.contains("write_file")
        || normalized.contains("file_change")
        || normalized.contains("notebook")
        || normalized.contains("apply_patch")
        || normalized == "read"
        || normalized == "write"
        || normalized == "edit"
        || normalized == "glob"
        || normalized == "grep"
        || normalized == "replace"
        || compact.contains("readtext")
        || compact.contains("readfile")
        || compact.contains("writefile")
    {
        ToolCallKind::TextFile
    } else if normalized.contains("command")
        || normalized.contains("shell")
        || normalized.contains("terminal")
        || normalized.contains("computer")
        || normalized.contains("code_execution")
        || normalized == "bash"
        || normalized == "exec"
        || normalized == "python"
    {
        ToolCallKind::ShellOrOther
    } else {
        ToolCallKind::Unknown
    }
}

/// Record and emit provider-reported tool calls. Counts may be partially
/// classified; the `unknown` bucket is intentionally retained.
pub fn emit_tool_calls(app: &crate::emit::EventBus, counts: crate::models::ToolCallCounts) {
    if counts.is_empty() {
        return;
    }
    emit_usage(
        app,
        CallUsage {
            tool_calls: counts,
            ..Default::default()
        },
    );
}

/// Emit a `pipeline:usage` event with token counts for the current call,
/// tagged with the active session. Calls with no token data (both zero) are
/// skipped — CLI text-mode providers can't report usage.
pub fn emit_usage(app: &crate::emit::EventBus, usage: CallUsage) {
    if usage.input_tokens == 0
        && usage.output_tokens == 0
        && usage.cached_input_tokens == 0
        && usage.cache_write_input_tokens == 0
        && usage.model_round_trips == 0
        && usage.tool_calls.is_empty()
    {
        return;
    }
    // Fold into the per-call accumulator (if a `measure_usage` scope is active)
    // and the run-wide total, before emitting the event.
    record_usage(usage);
    let (session, label) = match current() {
        Some(s) => (Some(s.id), Some(s.label)),
        None => (None, None),
    };
    app.emit_event(
        "pipeline:usage",
        serde_json::json!({
            "session": session,
            "label": label,
            "input_tokens": usage.input_tokens,
            "output_tokens": usage.output_tokens,
            "cached_input_tokens": usage.cached_input_tokens,
            "cache_write_input_tokens": usage.cache_write_input_tokens,
            "provider_attempts": usage.provider_attempts,
            "model_round_trips": usage.model_round_trips,
            "tool_calls": usage.tool_calls,
        }),
    )
    .ok();
}

/// Emit a `pipeline:log` event tagged with the current session (if any), and
/// mirror it to the run's on-disk transcript when a sink is set.
pub fn emit(app: &crate::emit::EventBus, line: String) {
    let (session, label) = match current() {
        Some(s) => (Some(s.id), Some(s.label)),
        None => (None, None),
    };
    let level = classify(&line);
    write_to_sink(&line, level, session, label.as_deref());
    app.emit_event(
        "pipeline:log",
        serde_json::json!({
            "line": line,
            "session": session,
            "label": label,
            "level": level,
            "pass": current_pass(),
        }),
    )
    .ok();
}

/// Emit the summary and structured details for one LLM request. The concise
/// summary is mirrored to the run transcript; a bounded diagnostic preview is
/// carried only in the live event and revealed explicitly by the console.
pub fn emit_request(app: &crate::emit::EventBus, line: String, request: serde_json::Value) {
    let (session, label) = match current() {
        Some(s) => (Some(s.id), Some(s.label)),
        None => (None, None),
    };
    let level = "info";
    write_to_sink(&line, level, session, label.as_deref());
    app.emit_event(
        "pipeline:log",
        serde_json::json!({
            "line": line,
            "session": session,
            "label": label,
            "level": level,
            "pass": current_pass(),
            "request": request,
        }),
    )
    .ok();
}

/// Append one line to the on-disk transcript, if mirroring is active. Best
/// effort: a write failure is dropped silently so logging never breaks a run.
fn write_to_sink(line: &str, level: &str, session: Option<u64>, label: Option<&str>) {
    crate::run_scope::current().with_log_sink(|file| {
        let ts = chrono::Local::now().format("%H:%M:%S");
        let tag = match (session, label) {
            (Some(id), Some(l)) => format!(" [{id}:{l}]"),
            (Some(id), None) => format!(" [{id}]"),
            _ => String::new(),
        };
        // One write per line: `writeln!` on the unbuffered file issues one
        // per piece. No buffering, so a crash still keeps every line written.
        let entry = format!("[{ts}] [{level}]{tag} {line}\n");
        let _ = file.write_all(entry.as_bytes());
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line sent straight to the event bus shows while the review runs and
    /// is missing from its saved Activity log.
    #[test]
    fn every_log_line_goes_through_this_module() {
        fn visit(dir: &std::path::Path, found: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    if !path.ends_with("tests") {
                        visit(&path, found);
                    }
                    continue;
                }
                let name = path.file_name().unwrap().to_string_lossy();
                if !name.ends_with(".rs") || name.ends_with("tests.rs") {
                    continue;
                }
                let source = std::fs::read_to_string(&path).unwrap();
                let production = source.split("#[cfg(test)]").next().unwrap();
                if production.contains("\"pipeline:log\"") {
                    found.push(path);
                }
            }
        }
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut found = Vec::new();
        visit(&root, &mut found);
        found.sort();
        let expected = [
            // Prints the lines the command-line app receives.
            "emit.rs",
            "pipeline/logging/response.rs",
            "pipeline/logging.rs",
        ];
        assert_eq!(found, expected.map(|name| root.join(name)));
    }

    #[test]
    fn classify_by_prefix() {
        assert_eq!(classify("ERROR: boom"), "error");
        assert_eq!(classify("WARNING: hmm"), "warn");
        assert_eq!(classify("[stderr] noise"), "stderr");
        assert_eq!(classify("[out] progress"), "stdout");
        assert_eq!(classify("just info"), "info");
    }

    #[test]
    fn bounded_line_reader_drains_without_overallocating() {
        use tokio::io::AsyncWriteExt as _;
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (reader, mut writer) = tokio::io::duplex(32);
                let writer_task = tokio::spawn(async move {
                    writer.write_all(&[b'x'; 200]).await.unwrap();
                    writer.write_all(b"\nnext\n").await.unwrap();
                });
                let mut reader = tokio::io::BufReader::new(reader);
                let first = next_bounded_line(&mut reader, 16).await.unwrap().unwrap();
                assert_eq!(first.text.len(), 16);
                assert!(first.truncated);
                let second = next_bounded_line(&mut reader, 16).await.unwrap().unwrap();
                assert_eq!(second.text, "next");
                assert!(!second.truncated);
                writer_task.await.unwrap();
            });
    }

    // These assert the task-local per-call accumulator, which is isolated per
    // test task. The run-wide total is deliberately not asserted here because
    // tests run in parallel and share the fallback run scope. (tokio's `macros` feature isn't
    // enabled, so we drive the futures on a small current-thread runtime.)
    fn block_on<F: Future>(fut: F) -> F::Output {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(fut)
    }

    #[test]
    fn measure_usage_sums_calls_in_scope() {
        let (_, usage) = block_on(measure_usage(async {
            record_usage(CallUsage {
                peak_input_tokens: Some(73),
                input_tokens: 100,
                output_tokens: 20,
                cached_input_tokens: 40,
                cache_write_input_tokens: 10,
                provider_attempts: 1,
                model_round_trips: 3,
                tool_calls: crate::models::ToolCallCounts {
                    text_file: 2,
                    web: 1,
                    ..Default::default()
                },
            });
            record_usage(CallUsage {
                peak_input_tokens: Some(50),
                input_tokens: 50,
                output_tokens: 10,
                cached_input_tokens: 5,
                cache_write_input_tokens: 0,
                provider_attempts: 2,
                model_round_trips: 4,
                tool_calls: crate::models::ToolCallCounts {
                    image: 1,
                    unknown: 2,
                    ..Default::default()
                },
            });
        }));
        assert_eq!(usage.input_tokens, 150);
        assert_eq!(usage.peak_input_tokens, Some(73));
        assert_eq!(usage.output_tokens, 30);
        assert_eq!(usage.cached_input_tokens, 45);
        assert_eq!(usage.cache_write_input_tokens, 10);
        assert_eq!(usage.provider_attempts, 3);
        assert_eq!(usage.model_round_trips, 7);
        assert_eq!(usage.tool_calls.text_file, 2);
        assert_eq!(usage.tool_calls.image, 1);
        assert_eq!(usage.tool_calls.web, 1);
        assert_eq!(usage.tool_calls.unknown, 2);
        assert_eq!(usage.tool_calls.total(), 6);
    }

    #[test]
    fn observe_reported_model_keeps_the_last_report() {
        let (_, model) = block_on(observe_reported_model(async {
            record_reported_model("claude-sonnet-5-5");
            record_reported_model("  ");
            record_reported_model("claude-opus-5-5");
        }));
        assert_eq!(model.as_deref(), Some("claude-opus-5-5"));
        let (_, none) = block_on(observe_reported_model(async {}));
        assert_eq!(none, None);
        // Outside a scope, recording is a harmless no-op.
        record_reported_model("ignored");
    }

    #[test]
    fn measure_usage_zero_when_no_calls() {
        let (_, usage) = block_on(measure_usage(async {}));
        assert_eq!(usage.input_tokens, 0);
        assert_eq!(usage.output_tokens, 0);
        assert_eq!(usage.provider_attempts, 0);
    }

    #[test]
    fn record_usage_outside_scope_does_not_panic() {
        // No active accumulator — must be a no-op for the task-local, and still
        // fold into the run total.
        record_usage(CallUsage {
            input_tokens: 1,
            output_tokens: 1,
            ..Default::default()
        });
    }

    #[test]
    fn provider_tool_names_map_only_to_stable_categories() {
        use crate::models::ToolCallKind;

        assert_eq!(classify_tool_name("Read"), ToolCallKind::TextFile);
        assert_eq!(classify_tool_name("ReadTextBatch"), ToolCallKind::TextFile);
        assert_eq!(classify_tool_name("ReadDocumentAsset"), ToolCallKind::Image);
        assert_eq!(
            classify_tool_name("ReadDocumentAssetsBatch"),
            ToolCallKind::Image
        );
        assert_eq!(classify_tool_name("web_search"), ToolCallKind::Web);
        assert_eq!(
            classify_tool_name("command_execution"),
            ToolCallKind::ShellOrOther
        );
        assert_eq!(
            classify_tool_name("future_provider_tool"),
            ToolCallKind::Unknown
        );
    }
}
