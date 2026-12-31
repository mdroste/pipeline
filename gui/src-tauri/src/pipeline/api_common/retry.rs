//! HTTP retry and error policy for direct API providers.

use super::{
    await_or_cancel, log, response_bytes_limited, MAX_API_ERROR_BYTES, MIN_REMAINING_SECS,
};
use crate::connections::ApiProvider;

pub(super) fn provider_label(provider: ApiProvider) -> &'static str {
    match provider {
        ApiProvider::Local => "Local server",
        ApiProvider::OpenAi => "OpenAI",
        ApiProvider::Google => "Google",
        ApiProvider::Anthropic => "Anthropic",
    }
}

/// Backoff before each retry of a transient status, when the response
/// carries no usable Retry-After header.
const TRANSIENT_STATUS_BACKOFF_SECS: [u64; 2] = [2, 8];
/// Ceiling on a server-requested Retry-After delay.
const MAX_RETRY_AFTER_SECS: u64 = 60;

/// Rate-limit and overload statuses worth an in-client retry.
pub(super) fn transient_api_status(status: u16) -> bool {
    matches!(status, 429 | 503 | 529)
}

/// A delta-seconds Retry-After header, or OpenAI's `retry-after-ms`.
fn retry_after_delay(resp: &reqwest::Response) -> Option<std::time::Duration> {
    let header = |name: &str| {
        resp.headers()
            .get(name)?
            .to_str()
            .ok()?
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| value.is_finite() && *value >= 0.0)
    };
    header(reqwest::header::RETRY_AFTER.as_str())
        .or_else(|| header("retry-after-ms").map(|ms| ms / 1000.0))
        .map(capped_delay)
}

fn capped_delay(secs: f64) -> std::time::Duration {
    std::time::Duration::from_secs_f64(secs.min(MAX_RETRY_AFTER_SECS as f64))
}

/// Google's quota errors name each exhausted quota (`QuotaFailure`) and how
/// long to wait (`RetryInfo`) in `error.details`.
fn google_details(body: &serde_json::Value) -> &[serde_json::Value] {
    body.pointer("/error/details")
        .and_then(serde_json::Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

fn quota_ids(body: &serde_json::Value) -> Vec<&str> {
    google_details(body)
        .iter()
        .filter_map(|detail| detail.get("violations")?.as_array())
        .flatten()
        .filter_map(|violation| violation.get("quotaId")?.as_str())
        .collect()
}

/// A quota that refills within a minute: a request-rate limit, not exhausted
/// credit, even though Google words it "You exceeded your current quota".
pub(super) fn per_minute_quota(body: &str) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return false;
    };
    let ids = quota_ids(&value);
    ids.iter().any(|id| id.contains("PerMinute")) && !ids.iter().any(|id| id.contains("PerDay"))
}

/// RetryInfo's `retryDelay`, such as "33s" or "1.5s".
pub(super) fn body_retry_delay(body: &str) -> Option<std::time::Duration> {
    let value = serde_json::from_str::<serde_json::Value>(body).ok()?;
    google_details(&value)
        .iter()
        .filter_map(|detail| detail.get("retryDelay")?.as_str())
        .find_map(|delay| delay.trim().strip_suffix('s')?.parse::<f64>().ok())
        .filter(|secs| secs.is_finite() && *secs >= 0.0)
        .map(capped_delay)
}

/// A 429 that waiting cannot fix: exhausted credit or a spend or daily limit.
pub(super) fn durable_exhaustion(body: &str) -> bool {
    !per_minute_quota(body)
        && crate::pipeline::provider_error::is_usage_limit_error(&api_error_detail(body))
}

/// One request of a step's conversation: what the log calls it, what it may
/// cost, and how long it may take.
pub(super) struct RequestScope<'a> {
    pub(super) label: &'a str,
    pub(super) pass_key: Option<&'a str>,
    pub(super) model: &'a str,
    /// The most the reply can hold, reserved before it is sent.
    pub(super) output_tokens: u64,
    /// The first request of a model call, which counts toward a call limit.
    pub(super) logical_start: bool,
    pub(super) deadline: std::time::Instant,
}

/// Send a request, retrying HTTP 429/503/529 up to two extra attempts with
/// Retry-After-aware, cancellation-aware backoff. The final failing response
/// is returned unchanged so callers keep their existing error formatting.
pub(super) async fn send_with_status_retry(
    app: &crate::emit::EventBus,
    identity: ApiProvider,
    request: reqwest::RequestBuilder,
    scope: RequestScope<'_>,
) -> Result<
    (
        reqwest::Response,
        crate::pipeline::budget::dispatch::Reservation,
    ),
    String,
> {
    let RequestScope {
        label,
        pass_key,
        model,
        output_tokens,
        mut logical_start,
        deadline,
    } = scope;
    // JSON bodies are buffered by reqwest. Text is estimated from its length;
    // images and PDFs at what providers bill for them.
    let input = request
        .try_clone()
        .and_then(|builder| builder.build().ok())
        .and_then(|request| {
            request
                .body()
                .and_then(|body| body.as_bytes())
                .map(super::input_estimate::input_tokens)
        })
        .unwrap_or(0);
    let provider = provider_label(identity);
    let class = if identity == ApiProvider::Local {
        crate::usage_allowance::Class::Local
    } else {
        crate::usage_allowance::Class::Api
    };
    // A request that fits once running requests report their cost waits for
    // them; only spend already settled refuses it.
    let admit = |logical_start: bool| {
        crate::pipeline::budget::dispatch::reserve_waiting(
            Some((model, input, output_tokens)),
            logical_start,
            class,
            pass_key,
        )
    };

    for backoff_secs in TRANSIENT_STATUS_BACKOFF_SECS {
        // A non-cloneable (streaming) body cannot be retried; fall through to
        // the single attempt below.
        let Some(attempt) = request.try_clone() else {
            break;
        };
        // A retry gets only the time left before the call's deadline.
        let attempt =
            attempt.timeout(deadline.saturating_duration_since(std::time::Instant::now()));
        let receipt = admit(std::mem::take(&mut logical_start)).await?;
        let (resp, receipt) = unsent_costs_nothing(
            await_or_cancel(attempt.send(), pass_key).await?,
            receipt,
            provider,
            model,
        )?;
        let status = resp.status().as_u16();
        if !transient_api_status(status) {
            return Ok((resp, receipt));
        }
        receipt.settle(model, 0, 0, 0, 0);
        let header_delay = retry_after_delay(&resp);
        let near_deadline = |delay: std::time::Duration| {
            deadline.saturating_duration_since(std::time::Instant::now())
                < delay + std::time::Duration::from_secs(MIN_REMAINING_SECS)
        };
        let delay = if status == 429 {
            // Read the reason before waiting: exhausted credit is final, and a
            // per-minute quota says how long until it refills.
            let bytes = response_bytes_limited(resp, MAX_API_ERROR_BYTES, pass_key).await?;
            let body = String::from_utf8_lossy(&bytes);
            let delay = header_delay
                .or_else(|| body_retry_delay(&body))
                .unwrap_or_else(|| std::time::Duration::from_secs(backoff_secs));
            // Waiting would leave no time for the retry: report this response.
            if durable_exhaustion(&body) || near_deadline(delay) {
                return Err(format_api_error(provider, status, &body));
            }
            delay
        } else {
            let delay =
                header_delay.unwrap_or_else(|| std::time::Duration::from_secs(backoff_secs));
            if near_deadline(delay) {
                let bytes = response_bytes_limited(resp, MAX_API_ERROR_BYTES, pass_key).await?;
                return Err(format_api_error(
                    provider,
                    status,
                    &String::from_utf8_lossy(&bytes),
                ));
            }
            delay
        };
        log(
            app,
            format!(
                "{label}: {provider} returned HTTP {status}; retrying in {}s",
                delay.as_secs()
            ),
        );
        await_or_cancel(tokio::time::sleep(delay), pass_key).await?;
    }
    let request = request.timeout(deadline.saturating_duration_since(std::time::Instant::now()));
    let receipt = admit(std::mem::take(&mut logical_start)).await?;
    unsent_costs_nothing(
        await_or_cancel(request.send(), pass_key).await?,
        receipt,
        provider,
        model,
    )
}

/// Pairs a sent request with its reservation. A request that never connected
/// was not sent, so its reservation settles at zero and the caller's
/// allowance gets its estimate back. A timeout or a lost reply is ambiguous
/// and keeps the estimate, which dropping the reservation does.
fn unsent_costs_nothing(
    sent: Result<reqwest::Response, reqwest::Error>,
    receipt: crate::pipeline::budget::dispatch::Reservation,
    provider: &str,
    model: &str,
) -> Result<
    (
        reqwest::Response,
        crate::pipeline::budget::dispatch::Reservation,
    ),
    String,
> {
    match sent {
        Ok(resp) => Ok((resp, receipt)),
        Err(error) => {
            if error.is_connect() {
                receipt.settle(model, 0, 0, 0, 0);
            }
            Err(format_http_error(provider, &error))
        }
    }
}

fn format_http_error(provider: &str, e: &reqwest::Error) -> String {
    if e.is_timeout() {
        format!("{provider} API request timed out")
    } else if e.is_connect() {
        format!("Failed to connect to {provider} API: {e}")
    } else {
        format!("{provider} API request failed: {e}")
    }
}

/// How much of a provider's own message an error repeats.
const MAX_DETAIL_CHARS: usize = 1_000;

/// Providers name quota exhaustion in structured fields, not always in the
/// message, so OpenAI's `code` and `type` and Google's `status` stay beside it.
/// A plain request-rate `code` must not read as exhaustion.
pub(super) fn api_error_detail(body: &str) -> String {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(body) else {
        return body.chars().take(200).collect();
    };
    let error = value.get("error");
    let Some(message) = error
        .and_then(|e| e.get("message").or(Some(e)))
        .or_else(|| value.get("message"))
    else {
        return body.chars().take(200).collect();
    };
    let message = match message.as_str() {
        Some(message) => message.trim().to_string(),
        // A message with a structure of its own.
        None => message.to_string(),
    };
    let message = match message.char_indices().nth(MAX_DETAIL_CHARS) {
        Some((end, _)) => format!("{}…", &message[..end]),
        None => message,
    };
    // Anthropic puts its code in `error.details.error_code`.
    let quota_code = ["/code", "/type", "/status", "/details/error_code"]
        .iter()
        .filter_map(|field| error?.pointer(field)?.as_str())
        .find(|code| crate::pipeline::provider_error::is_usage_limit_error(code));
    match quota_code {
        Some(code) if !message.contains(code) => format!("{code}: {message}"),
        _ => message,
    }
}

/// Whether an error body says the prompt did not fit the model's context
/// window: Anthropic's "prompt is too long", OpenAI's
/// `context_length_exceeded`, Google's "exceeds the maximum number of tokens",
/// llama.cpp's "exceeds the available context size".
pub(super) fn context_overflow(body: &str) -> bool {
    let lower = body.to_ascii_lowercase();
    [
        "prompt is too long",
        "context_length_exceeded",
        "maximum context length",
        "exceeds the maximum number of tokens",
        // llama.cpp, and Ollama when it is told not to cut the prompt.
        "exceeds the available context size",
    ]
    .iter()
    .any(|pattern| lower.contains(pattern))
}

/// Why a step can't go on after its server refused a request with tools. An
/// answer written without the files or pages a step was told to use is made up,
/// so only a step whose one tool saves files may continue without it.
pub(super) fn refused_evidence(
    tools: &[serde_json::Value],
    provider: &str,
    status: u16,
    body: &str,
) -> Option<String> {
    let detail = format_api_error(provider, status, body);
    if context_overflow(body) {
        return Some(detail);
    }
    if super::web::declared(tools, "WebSearch") {
        return Some(format!("{provider} rejected a request with Web search enabled. Choose a tool-capable model or turn off Web search for this step. {detail}"));
    }
    if tools.iter().all(|tool| tool["function"]["name"] == "Write") {
        return None;
    }
    if !body.to_ascii_lowercase().contains("tool") {
        return Some(detail);
    }
    Some(format!(
        "{} {provider} did not let this model open files, so the step stopped instead of answering without its documents. Choose a model and server that can use tools. {detail}",
        crate::pipeline::provider_error::API_CAPABILITY_MARKER
    ))
}

pub(super) fn format_api_error(provider: &str, status: u16, body: &str) -> String {
    let detail = api_error_detail(body);

    match status {
        401 => format!("{provider}: Invalid API key. Check your key in Settings."),
        429 if per_minute_quota(body) => format!(
            "{provider}: Rate limited by a per-minute quota.{} Wait a moment and try again.",
            body_retry_delay(body)
                .map(|delay| format!(" Retry in {}s.", delay.as_secs_f64().ceil()))
                .unwrap_or_default()
        ),
        429 if crate::pipeline::provider_error::is_usage_limit_error(&detail) => {
            format!("{provider}: Usage limit reached: {detail}")
        }
        429 => format!("{provider}: Rate limited. Wait a moment and try again."),
        400 | 413 if context_overflow(body) => format!(
            "{} {provider}: the request is longer than the model's context window. Use a model with a larger context window, or fewer page images and tool reads. Detail: {detail}",
            crate::pipeline::provider_error::API_CAPABILITY_MARKER
        ),
        529 | 503 => format!("{provider}: Service overloaded. Try again in a few minutes."),
        _ => format!("{provider} API error (HTTP {status}): {detail}"),
    }
}

#[cfg(test)]
fn far_deadline() -> std::time::Instant {
    std::time::Instant::now() + std::time::Duration::from_secs(600)
}

#[cfg(test)]
mod admission_tests {
    use super::*;
    use crate::review_run::ReviewRun as _;
    #[tokio::test]
    async fn a_rate_limit_retry_cannot_send_another_request_after_the_last_slot() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            assert!(stream.read(&mut buffer).await.unwrap() > 0);
            stream.write_all(b"HTTP/1.1 429 Too Many Requests\r\nRetry-After: 0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
            drop(stream);
            listener
        });
        let scope = crate::run_scope::ActiveScope::begin("http-budget-regression");
        crate::run_scope::scoped(scope.scope().clone(), async {
            let settings = crate::settings::Settings {
                review_max_calls: 1,
                ..Default::default()
            };
            let _settings = crate::review_run::settings::freeze_for_run(settings);
            let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
            let request = crate::http_client::builder()
                .build()
                .unwrap()
                .post(format!("http://{address}/chat"))
                .body("test");
            let error = send_with_status_retry(
                &app,
                crate::connections::ApiProvider::OpenAi,
                request,
                RequestScope {
                    label: "fan-out",
                    pass_key: None,
                    model: "fixture",
                    output_tokens: 8,
                    logical_start: true,
                    deadline: far_deadline(),
                },
            )
            .await
            .err()
            .unwrap();
            assert!(
                error.starts_with(crate::pipeline::budget::BUDGET_STOP_PREFIX),
                "{error}"
            );
            assert_eq!(scope.scope().usage().provider_attempts, 1);
        })
        .await;
        let listener = server.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
    }
}

#[cfg(test)]
mod quota_tests {
    use super::*;
    use crate::pipeline::provider_error::{is_usage_limit_error, Failure};
    use crate::review_run::ReviewRun as _;

    const GEMINI_PER_MINUTE: &str = r#"{"error":{"code":429,"message":"You exceeded your current quota, please check your plan and billing details. Please retry in 33.2s.","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[{"quotaMetric":"generativelanguage.googleapis.com/generate_content_free_tier_requests","quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier"}]},{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"33s"}]}}"#;
    const GEMINI_PER_DAY: &str = r#"{"error":{"code":429,"message":"You exceeded your current quota, please check your plan and billing details.","status":"RESOURCE_EXHAUSTED","details":[{"@type":"type.googleapis.com/google.rpc.QuotaFailure","violations":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"},{"quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier"}]},{"@type":"type.googleapis.com/google.rpc.RetryInfo","retryDelay":"20s"}]}}"#;

    #[test]
    fn a_per_minute_gemini_quota_is_a_rate_limit_with_its_own_delay() {
        let error = format_api_error("Google", 429, GEMINI_PER_MINUTE);
        assert!(error.starts_with("Google: Rate limited"), "{error}");
        assert!(error.contains("Retry in 33s"), "{error}");
        let failure = Failure::from_legacy(&error);
        assert!(failure.is_throttled());
        assert!(!failure.permits_fallback() && !failure.stops_retries());
        assert!(!durable_exhaustion(GEMINI_PER_MINUTE));
        assert_eq!(
            body_retry_delay(GEMINI_PER_MINUTE),
            Some(std::time::Duration::from_secs(33))
        );
    }

    #[test]
    fn a_provider_message_is_repeated_as_written_and_cut_when_long() {
        let written = "Unknown field \"effort\".\nUse \"reasoning\"";
        let body = serde_json::json!({"error":{"message":written}}).to_string();
        assert_eq!(api_error_detail(&body), written);
        let long = serde_json::json!({"error":{"message":"é".repeat(5_000)}}).to_string();
        let detail = api_error_detail(&long);
        assert_eq!(detail.chars().count(), MAX_DETAIL_CHARS + 1);
        assert!(detail.ends_with("é…"));
        // The code decides, however far into the message its words are.
        let quota =
            serde_json::json!({"error":{"code":"insufficient_quota","message":"é".repeat(5_000)}});
        assert!(durable_exhaustion(&quota.to_string()));
        assert_eq!(
            api_error_detail(r#"{"error":{"fields":["effort"]}}"#),
            r#"{"fields":["effort"]}"#
        );
    }

    #[test]
    fn a_daily_gemini_quota_and_exhausted_openai_credit_are_final() {
        let daily = format_api_error("Google", 429, GEMINI_PER_DAY);
        assert!(daily.contains("Usage limit reached"), "{daily}");
        assert!(durable_exhaustion(GEMINI_PER_DAY));
        assert!(durable_exhaustion(
            r#"{"error":{"message":"You exceeded your current quota, please check your plan and billing details.","type":"insufficient_quota","code":"insufficient_quota"}}"#
        ));
        assert!(!durable_exhaustion(
            r#"{"error":{"message":"Rate limit reached for gpt-5 on tokens per min.","code":"rate_limit_exceeded"}}"#
        ));
    }

    #[test]
    fn anthropic_spend_limits_are_usage_limits_that_fall_back() {
        for error in [
            format_api_error(
                "Anthropic",
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"You have reached your specified API usage limits. You will regain access on 2026-01-01 at 00:00 UTC."}}"#,
            ),
            format_api_error(
                "Anthropic",
                400,
                r#"{"type":"error","error":{"type":"invalid_request_error","message":"You have reached your specified workspace API usage limits. You will regain access on 2026-01-01 at 00:00 UTC."}}"#,
            ),
            format_api_error(
                "Anthropic",
                429,
                r#"{"type":"error","error":{"type":"rate_limit_error","message":"Your organization has reached its monthly spend limit.","details":{"error_code":"enforced_spend_limit_reached"}}}"#,
            ),
        ] {
            assert!(is_usage_limit_error(&error), "{error}");
            let failure = Failure::from_legacy(&error);
            assert!(
                failure.permits_fallback() && failure.stops_retries(),
                "{error}"
            );
            assert!(!failure.is_throttled(), "{error}");
        }
        let monthly = format_api_error(
            "Anthropic",
            429,
            r#"{"type":"error","error":{"type":"rate_limit_error","message":"You have reached your specified API usage limits.","details":{"error_code":"enforced_spend_limit_reached"}}}"#,
        );
        assert!(
            monthly.starts_with("Anthropic: Usage limit reached:"),
            "{monthly}"
        );
    }

    #[test]
    fn retry_delays_honor_millisecond_headers_and_the_cap() {
        assert_eq!(capped_delay(0.25), std::time::Duration::from_millis(250));
        assert_eq!(
            capped_delay(3600.0),
            std::time::Duration::from_secs(MAX_RETRY_AFTER_SECS)
        );
        assert_eq!(
            body_retry_delay(r#"{"error":{"details":[{"retryDelay":"600s"}]}}"#),
            Some(std::time::Duration::from_secs(MAX_RETRY_AFTER_SECS))
        );
    }

    #[tokio::test]
    async fn exhausted_credit_is_reported_after_one_attempt_without_waiting() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let body = r#"{"error":{"message":"You exceeded your current quota.","type":"insufficient_quota","code":"insufficient_quota"}}"#;
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            assert!(stream.read(&mut buffer).await.unwrap() > 0);
            let response = format!(
                "HTTP/1.1 429 Too Many Requests\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(response.as_bytes()).await.unwrap();
            drop(stream);
            listener
        });
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let request = crate::http_client::builder()
            .build()
            .unwrap()
            .post(format!("http://{address}/chat"))
            .body("test");
        let started = std::time::Instant::now();
        let error = send_with_status_retry(
            &app,
            crate::connections::ApiProvider::OpenAi,
            request,
            RequestScope {
                label: "call",
                pass_key: None,
                model: "fixture",
                output_tokens: 8,
                logical_start: true,
                deadline: far_deadline(),
            },
        )
        .await
        .err()
        .unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(error.contains("Usage limit reached"), "{error}");
        let listener = server.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn a_request_that_never_connected_returns_its_allowance() {
        struct Recording(std::sync::Mutex<Vec<(i64, [u64; 4])>>);
        impl crate::usage_allowance::Meter for Recording {
            fn reserve(
                &self,
                _: crate::usage_allowance::Class,
                _: &str,
                _: u64,
                _: u64,
            ) -> Result<i64, String> {
                Ok(1)
            }
            fn settle(&self, id: i64, _: &str, tokens: [u64; 4]) -> Result<(), String> {
                self.0.lock().unwrap().push((id, tokens));
                Ok(())
            }
        }
        // A port nothing listens on refuses the connection.
        let address = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap();
        let meter = std::sync::Arc::new(Recording(Default::default()));
        let active = crate::run_scope::ActiveScope::begin("retry-unsent-allowance");
        let _ = active.scope().review().allowance.set(meter.clone());
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let request = crate::http_client::builder()
            .build()
            .unwrap()
            .post(format!("http://{address}/chat"))
            .body("test");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let error = crate::run_scope::scoped(active.scope().clone(), async {
            send_with_status_retry(
                &app,
                crate::connections::ApiProvider::OpenAi,
                request,
                RequestScope {
                    label: "call",
                    pass_key: None,
                    model: "claude-sonnet",
                    output_tokens: 8,
                    logical_start: true,
                    deadline,
                },
            )
            .await
            .err()
            .unwrap()
        })
        .await;
        assert!(!error.is_empty());
        assert_eq!(*meter.0.lock().unwrap(), [(1, [0; 4])]);
    }

    #[tokio::test]
    async fn an_overload_is_reported_instead_of_waiting_past_the_deadline() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buffer = [0; 4096];
            assert!(stream.read(&mut buffer).await.unwrap() > 0);
            stream.write_all(b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 5\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
            drop(stream);
            listener
        });
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let request = crate::http_client::builder()
            .build()
            .unwrap()
            .post(format!("http://{address}/chat"))
            .body("test");
        let started = std::time::Instant::now();
        // Ten seconds left: a 5 s wait would leave less than MIN_REMAINING_SECS.
        let deadline = started + std::time::Duration::from_secs(MIN_REMAINING_SECS);
        let error = send_with_status_retry(
            &app,
            crate::connections::ApiProvider::OpenAi,
            request,
            RequestScope {
                label: "call",
                pass_key: None,
                model: "fixture",
                output_tokens: 8,
                logical_start: true,
                deadline,
            },
        )
        .await
        .err()
        .unwrap();
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
        assert!(error.contains("overloaded"), "{error}");
        let listener = server.await.unwrap();
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
    }
}
