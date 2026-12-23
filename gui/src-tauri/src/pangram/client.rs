//! Requests to Pangram's API. Each goes to one fixed host with the
//! researcher's key in a header marked sensitive, follows no redirect, and
//! reads a bounded answer. Errors never repeat the key or Pangram's response.
//!
//! Only `submit` sends document text, and only it can cost anything. Its
//! outcome says whether Pangram could have received the text, so a caller
//! never sends it again by mistake.

use reqwest::header::HeaderValue;
use serde::Deserialize;
use std::time::Duration;

pub(super) const API: &str = "https://text.external-api.pangram.com";
/// The series whose price Pipeline shows. Pangram picks the version in it.
const MODEL: &str = "pangram-4";
const TIMEOUT: Duration = Duration::from_secs(20);
/// Sending a long paper on a slow connection takes a while.
const SEND_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_ACCOUNT: usize = 64 * 1024;
/// A result repeats the text twice.
const MAX_RESULT: usize = 32 * 1024 * 1024;
const UNREACHABLE: &str = "Couldn’t reach Pangram. Check your internet connection and try again.";
const UNREADABLE: &str = "Pangram sent an answer Pipeline couldn’t read. Try again later.";

fn refused(status: u16) -> String {
    match status {
        401 | 403 => "Pangram didn’t accept this key. Check that you copied all of it.".to_string(),
        429 => "Pangram is getting too many requests. Wait a minute and try again.".to_string(),
        500.. => "Pangram isn’t available right now. Try again later.".to_string(),
        other => format!("Pangram refused the request (HTTP {other})."),
    }
}

fn client(timeout: Duration) -> Result<reqwest::Client, String> {
    crate::http_client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(concat!("Pipeline/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|_| UNREACHABLE.into())
}

fn secret(key: &str) -> Result<HeaderValue, String> {
    let mut secret = HeaderValue::from_str(key).map_err(|_| refused(401))?;
    secret.set_sensitive(true);
    Ok(secret)
}

async fn body(mut response: reqwest::Response, most: usize) -> Result<Vec<u8>, String> {
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| UNREACHABLE)? {
        if body.len() + chunk.len() > most {
            return Err(UNREADABLE.into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// The credit left on the account in US dollars. `None` when the key works but
/// the answer has no amount.
pub(super) async fn credits(api: &str, key: &str) -> Result<Option<f64>, String> {
    let response = client(TIMEOUT)?
        .get(format!("{api}/balance"))
        .header("x-api-key", secret(key)?)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| UNREACHABLE)?;
    if !response.status().is_success() {
        return Err(refused(response.status().as_u16()));
    }
    let answer: serde_json::Value =
        serde_json::from_slice(&body(response, MAX_ACCOUNT).await?).map_err(|_| UNREADABLE)?;
    Ok(amount(&answer["available_balance_usd"]))
}

/// Pangram writes amounts as decimal text, such as "12.50000".
fn amount(value: &serde_json::Value) -> Option<f64> {
    value
        .as_f64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .filter(|amount: &f64| amount.is_finite())
}

/// What became of the text.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Submitted {
    /// Pangram took it and gave this task number.
    Task(String),
    /// Pangram didn't take it, for this reason. Sending it again is safe.
    Refused(String),
    /// Too many requests: not taken, and worth another try after a wait.
    Busy(Duration),
    /// The connection ended without an answer. Pangram may have it.
    Unknown,
}

pub(super) async fn submit(api: &str, key: &str, text: &str) -> Result<Submitted, String> {
    let request = client(SEND_TIMEOUT)?
        .post(format!("{api}/task"))
        .header("x-api-key", secret(key)?)
        // The link would be a public web page with the text on it.
        .json(&serde_json::json!({
            "text": text,
            "model": MODEL,
            "public_dashboard_link": false,
        }));
    let response = match request.send().await {
        Ok(response) => response,
        // Without a connection nothing left this computer.
        Err(error) if error.is_connect() || error.is_builder() => {
            return Ok(Submitted::Refused(UNREACHABLE.into()))
        }
        Err(_) => return Ok(Submitted::Unknown),
    };
    let status = response.status().as_u16();
    match status {
        200..=299 => {}
        402 => {
            return Ok(Submitted::Refused(
                "Your Pangram account doesn’t have enough credits for this check. Add credits, then try again."
                    .into(),
            ))
        }
        413 | 422 => {
            return Ok(Submitted::Refused(
                "Pangram couldn’t take this text. It may be too long for one check, or your account may not have this Pangram model."
                    .into(),
            ))
        }
        429 => {
            let wait = response
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|value| value.to_str().ok()?.trim().parse().ok())
                .unwrap_or(5);
            return Ok(Submitted::Busy(Duration::from_secs(u64::clamp(wait, 1, 60))));
        }
        // These say the request wasn't taken. Any other server error might
        // have come after Pangram had the text.
        400..=499 | 503 => return Ok(Submitted::Refused(refused(status))),
        _ => return Ok(Submitted::Unknown),
    }
    let task = body(response, MAX_ACCOUNT)
        .await
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|answer| Some(answer.get("task_id")?.as_str()?.to_string()))
        .filter(|task| is_task(task));
    Ok(task.map_or(Submitted::Unknown, Submitted::Task))
}

/// A task number goes into an address, so it can hold nothing else.
fn is_task(task: &str) -> bool {
    !task.is_empty()
        && task.len() <= 128
        && task
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// One labeled segment. Positions count characters of the returned text.
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct Window {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub confidence: String,
    pub start_index: usize,
    pub end_index: usize,
    #[serde(default)]
    pub ai_assistance_score: Option<f64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct Answer {
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub fraction_ai: Option<f64>,
    #[serde(default)]
    pub fraction_ai_assisted: Option<f64>,
    #[serde(default)]
    pub fraction_human: Option<f64>,
    #[serde(default)]
    pub windows: Vec<Window>,
}

pub(super) enum Collected {
    Working,
    /// The answer, and the same as Pangram sent it, without the text it
    /// repeats.
    Done(Box<Answer>, serde_json::Value),
    Failed,
    /// Pangram no longer has this task.
    Gone,
}

/// Asks for a task's result. Asking is free and sends no text.
pub(super) async fn collect(api: &str, key: &str, task: &str) -> Result<Collected, String> {
    if !is_task(task) {
        return Ok(Collected::Gone);
    }
    let response = client(SEND_TIMEOUT)?
        .get(format!("{api}/task/{task}"))
        .header("x-api-key", secret(key)?)
        .header("Accept", "application/json")
        .send()
        .await
        .map_err(|_| UNREACHABLE)?;
    match response.status().as_u16() {
        200..=299 => {}
        404 | 410 => return Ok(Collected::Gone),
        403 => return Err(
            "This check belongs to another Pangram key. Connect that key to collect its result."
                .into(),
        ),
        status => return Err(refused(status)),
    }
    let bytes = body(response, MAX_RESULT).await?;
    let mut raw: serde_json::Value = serde_json::from_slice(&bytes).map_err(|_| UNREADABLE)?;
    match raw["stage"].as_str().unwrap_or_default() {
        "STAGE_SUCCESS" => {}
        "STAGE_FAILED" => return Ok(Collected::Failed),
        _ => return Ok(Collected::Working),
    }
    let answer: Answer = serde_json::from_value(raw.clone()).map_err(|_| UNREADABLE)?;
    if let Some(fields) = raw.as_object_mut() {
        fields.remove("text");
        fields.remove("dashboard_link");
        for window in fields
            .get_mut("windows")
            .and_then(serde_json::Value::as_array_mut)
            .into_iter()
            .flatten()
        {
            if let Some(window) = window.as_object_mut() {
                window.remove("text");
            }
        }
    }
    Ok(Collected::Done(Box::new(answer), raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// Answers one request with `response` and returns what was asked.
    async fn serve(response: String) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let served = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.windows(4).any(|end| end == b"\r\n\r\n") {
                let read = stream.read(&mut buffer).await.unwrap();
                request.extend_from_slice(&buffer[..read]);
            }
            stream.write_all(response.as_bytes()).await.unwrap();
            String::from_utf8(request).unwrap()
        });
        (address, served)
    }

    fn reply(status: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
    }

    #[tokio::test]
    async fn the_balance_is_read_with_the_key_in_a_header() {
        let body = r#"{"purchased_balance_usd":"2.50000","subscription_included_balance_usd":"10.00000","available_balance_usd":"12.50000"}"#;
        let (api, served) = serve(reply("200 OK", body)).await;
        assert_eq!(credits(&api, "pk-secret").await.unwrap(), Some(12.5));
        let request = served.await.unwrap();
        assert!(
            request.starts_with("GET /balance HTTP/1.1\r\n"),
            "{request}"
        );
        assert!(request.contains("x-api-key: pk-secret\r\n"), "{request}");
        assert_eq!(request.matches("pk-secret").count(), 1);
    }

    #[tokio::test]
    async fn a_working_key_without_an_amount_still_counts() {
        let (api, _served) = serve(reply("200 OK", r#"{"available_balance_usd":null}"#)).await;
        assert_eq!(credits(&api, "pk-secret").await.unwrap(), None);
    }

    #[tokio::test]
    async fn refusals_say_what_to_do_and_never_repeat_the_answer() {
        for (status, expected) in [
            ("401 Unauthorized", "didn’t accept this key"),
            ("403 Forbidden", "didn’t accept this key"),
            ("429 Too Many Requests", "Wait a minute"),
            ("503 Service Unavailable", "isn’t available"),
            ("418 Teapot", "HTTP 418"),
        ] {
            let (api, _served) = serve(reply(status, "pk-secret leaked detail")).await;
            let error = credits(&api, "pk-secret").await.unwrap_err();
            assert!(error.contains(expected), "{status}: {error}");
            assert!(!error.contains("pk-secret") && !error.contains("detail"));
        }
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed_with_the_key() {
        let away = "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let (api, _served) = serve(away.into()).await;
        let error = credits(&api, "pk-secret").await.unwrap_err();
        assert!(error.contains("HTTP 302"), "{error}");
    }

    #[tokio::test]
    async fn an_unreadable_or_oversized_answer_is_an_error() {
        let (api, _served) = serve(reply("200 OK", "<html>")).await;
        assert_eq!(credits(&api, "k").await.unwrap_err(), UNREADABLE);
        let (api, _served) = serve(reply("200 OK", &" ".repeat(MAX_ACCOUNT + 1))).await;
        assert_eq!(credits(&api, "k").await.unwrap_err(), UNREADABLE);
        assert_eq!(
            credits("http://127.0.0.1:1", "k").await.unwrap_err(),
            UNREACHABLE
        );
    }

    #[test]
    fn amounts_come_as_text_or_numbers() {
        use serde_json::json;
        assert_eq!(amount(&json!("12.50000")), Some(12.5));
        assert_eq!(amount(&json!(3)), Some(3.0));
        for missing in [json!(null), json!("NaN"), json!("soon"), json!({})] {
            assert_eq!(amount(&missing), None);
        }
    }
}
