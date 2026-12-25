//! GitHub App device flow and Google Desktop authorization code + PKCE.
//! The loopback listener only accepts a matching, single-use state on IPv4.
use super::{
    post, random, Grant, Prompt, Provider, Tokens, EXPIRED, GITHUB_TOKEN, GOOGLE_TOKEN, INVALID,
};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use reqwest::Url;
use serde::Deserialize;
use std::time::{Duration, Instant};
use tauri::ipc::Channel;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    time::{sleep, timeout},
};

#[derive(Deserialize)]
struct Device {
    device_code: String,
    user_code: String,
    interval: Option<u64>,
    expires_in: u64,
}

pub(super) async fn github(client_id: String, prompt: Channel<Prompt>) -> Result<Grant, String> {
    let response = post(
        "https://github.com/login/device/code",
        &[("client_id", &client_id)],
    )
    .await?;
    let device: Device = serde_json::from_value(response)
        .map_err(|_| "Check your GitHub App client ID and enable device flow.")?;
    prompt
        .send(Prompt {
            url: "https://github.com/login/device".into(),
            user_code: Some(device.user_code),
        })
        .map_err(|_| EXPIRED)?;
    let deadline = Instant::now() + Duration::from_secs(device.expires_in.min(900));
    let mut delay = device.interval.unwrap_or(5).clamp(5, 900);
    loop {
        sleep(Duration::from_secs(delay)).await;
        if Instant::now() >= deadline {
            return Err(EXPIRED.into());
        }
        let response = post(
            GITHUB_TOKEN,
            &[
                ("client_id", &client_id),
                ("device_code", &device.device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )
        .await?;
        match response["error"].as_str() {
            Some("authorization_pending") => continue,
            Some("slow_down") => delay += 5,
            Some("access_denied") => return Err("GitHub sign-in declined.".into()),
            Some(_) => return Err(EXPIRED.into()),
            None => {
                let tokens = serde_json::from_value(response).map_err(|_| INVALID)?;
                return Grant::new(Provider::Github, client_id, String::new(), tokens);
            }
        }
    }
}

fn callback(request: &str, host: &str, state: &str) -> Option<Result<String, String>> {
    let mut lines = request.lines();
    let mut first = lines.next()?.split_ascii_whitespace();
    if first.next()? != "GET" {
        return None;
    }
    let path = first.next()?;
    if !path.starts_with("/?")
        || !lines.any(|l| {
            l.split_once(':')
                .is_some_and(|(k, v)| k.eq_ignore_ascii_case("host") && v.trim() == host)
        })
    {
        return None;
    }
    let parsed = Url::parse(&format!("http://{host}{path}")).ok()?;
    let mut states = parsed.query_pairs().filter(|(k, _)| k == "state");
    if states.next()?.1 != state || states.next().is_some() {
        return None;
    }
    Some(
        parsed
            .query_pairs()
            .find(|(k, v)| k == "code" && !v.is_empty())
            .map(|(_, v)| v.into_owned())
            .ok_or_else(|| "Google sign-in was declined.".into()),
    )
}

async fn receive(mut socket: TcpStream, host: &str, state: &str) -> Option<Result<String, String>> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 1024];
    while bytes.len() < 16 * 1024 {
        let n = socket.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(end) = bytes.windows(4).position(|b| b == b"\r\n\r\n") {
            let result = callback(std::str::from_utf8(&bytes[..end]).ok()?, host, state);
            let response = if result.is_some() {
                "200 OK\r\nContent-Type: text/plain\r\n\r\nReturn to Pipeline to finish connecting. You can close this tab."
            } else {
                "400 Bad Request\r\n\r\nInvalid request."
            };
            let _ = socket
                .write_all(format!("HTTP/1.1 {response}").as_bytes())
                .await;
            return result;
        }
    }
    None
}

pub(super) async fn google(
    client_id: String,
    secret: String,
    prompt: Channel<Prompt>,
) -> Result<Grant, String> {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "Could not open a local sign-in window.")?;
    let host = listener.local_addr().map_err(|_| INVALID)?.to_string();
    let redirect = format!("http://{host}/");
    let state = random()?;
    let verifier = random()?;
    let challenge = URL_SAFE_NO_PAD.encode(crate::sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").unwrap();
    let scopes = concat!(
        "https://www.googleapis.com/auth/calendar.calendarlist.readonly ",
        "https://www.googleapis.com/auth/calendar.events.readonly"
    );
    url.query_pairs_mut().extend_pairs([
        ("client_id", client_id.as_str()),
        ("redirect_uri", &redirect),
        ("response_type", "code"),
        ("scope", scopes),
        ("access_type", "offline"),
        ("prompt", "consent select_account"),
        ("state", &state),
        ("code_challenge", &challenge),
        ("code_challenge_method", "S256"),
    ]);
    prompt
        .send(Prompt {
            url: url.into(),
            user_code: None,
        })
        .map_err(|_| EXPIRED)?;
    let code = loop {
        let (socket, _) = listener.accept().await.map_err(|_| INVALID)?;
        if let Ok(Some(result)) =
            timeout(Duration::from_secs(3), receive(socket, &host, &state)).await
        {
            break result?;
        }
    };
    drop(listener);
    let mut fields = vec![
        ("client_id", client_id.as_str()),
        ("code", &code),
        ("code_verifier", &verifier),
        ("redirect_uri", &redirect),
        ("grant_type", "authorization_code"),
    ];
    if !secret.is_empty() {
        fields.push(("client_secret", &secret));
    }
    let tokens: Tokens =
        serde_json::from_value(post(GOOGLE_TOKEN, &fields).await?).map_err(|_| INVALID)?;
    if tokens.refresh_token.is_none() {
        return Err("Google did not grant offline access. Sign in again.".into());
    }
    Grant::new(Provider::Google, client_id, secret, tokens)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_unrelated_callbacks_and_checks_state() {
        let host = "127.0.0.1:4321";
        let request = "GET /?code=a%2Bb&state=abc HTTP/1.1\r\nHost: 127.0.0.1:4321";
        assert_eq!(callback(request, host, "abc").unwrap().unwrap(), "a+b");
        assert!(callback(request, host, "other").is_none());
        assert!(callback(request, "localhost", "abc").is_none());
        assert!(callback(&request.replace("abc", "abc&state=b"), host, "abc").is_none());
    }
}
