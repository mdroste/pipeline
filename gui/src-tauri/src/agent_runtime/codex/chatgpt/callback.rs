//! The browser's way back from ChatGPT: a listener on this computer that takes
//! one reply. It answers only on IPv4 loopback, only at the address it gave
//! out, and only to the matching state, so another page or program can neither
//! finish nor use up a sign-in.

use reqwest::Url;
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

const PATH: &str = "/auth/callback";
const MAX_REQUEST: usize = 16 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reply {
    /// A one-time code, and the client ID a first registration was issued.
    Code {
        code: String,
        client_id: Option<String>,
    },
    Declined,
}

pub(super) struct Listener {
    socket: TcpListener,
    host: String,
}

impl Listener {
    pub async fn open() -> Result<Self, String> {
        let failed = |_| "Could not open a local address for ChatGPT sign-in".to_string();
        let socket = TcpListener::bind("127.0.0.1:0").await.map_err(failed)?;
        let host = socket.local_addr().map_err(failed)?.to_string();
        Ok(Self { socket, host })
    }

    pub fn address(&self) -> String {
        format!("http://{}{PATH}", self.host)
    }

    /// Waits for the reply carrying `state`. Anything else is refused and the
    /// wait goes on.
    pub async fn reply(&self, state: &str) -> Reply {
        loop {
            let Ok((socket, _)) = self.socket.accept().await else {
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            };
            let answer =
                tokio::time::timeout(Duration::from_secs(10), receive(socket, &self.host, state));
            if let Ok(Some(reply)) = answer.await {
                return reply;
            }
        }
    }
}

async fn receive(mut socket: TcpStream, host: &str, state: &str) -> Option<Reply> {
    let mut bytes = Vec::new();
    let mut chunk = [0; 1024];
    while bytes.len() < MAX_REQUEST {
        let count = socket.read(&mut chunk).await.ok()?;
        if count == 0 {
            return None;
        }
        bytes.extend_from_slice(&chunk[..count]);
        let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") else {
            continue;
        };
        let reply = std::str::from_utf8(&bytes[..end])
            .ok()
            .and_then(|request| parse(request, host, state));
        let (status, text) = match &reply {
            Some(Reply::Code { .. }) => (
                "200 OK",
                "Return to Pipeline to finish signing in. You can close this tab.",
            ),
            Some(Reply::Declined) => (
                "200 OK",
                "Pipeline wasn't connected to ChatGPT. You can close this tab.",
            ),
            None => ("400 Bad Request", "Invalid request."),
        };
        let page = format!(
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
             Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        let _ = socket.write_all(page.as_bytes()).await;
        let _ = socket.shutdown().await;
        return reply;
    }
    None
}

fn parse(request: &str, host: &str, state: &str) -> Option<Reply> {
    let mut lines = request.lines();
    let mut first = lines.next()?.split_ascii_whitespace();
    if first.next()? != "GET" {
        return None;
    }
    let target = first.next()?;
    let ours = lines.any(|line| {
        line.split_once(':')
            .is_some_and(|(name, value)| name.eq_ignore_ascii_case("host") && value.trim() == host)
    });
    if !ours || !target.starts_with('/') {
        return None;
    }
    let url = Url::parse(&format!("http://{host}{target}")).ok()?;
    if url.path() != PATH {
        return None;
    }
    // A repeated field is ambiguous, so it counts as missing.
    let only = |name: &str| {
        let mut values = url.query_pairs().filter(|(key, _)| key == name);
        let value = values.next()?.1.into_owned();
        (values.next().is_none() && !value.is_empty()).then_some(value)
    };
    // Comparing digests says nothing through timing about where they differ.
    if Sha256::digest(only("state")?.as_bytes()) != Sha256::digest(state.as_bytes()) {
        return None;
    }
    Some(match only("code") {
        Some(code) if only("error").is_none() => Reply::Code {
            code,
            client_id: only("client_id"),
        },
        _ => Reply::Declined,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "127.0.0.1:4321";

    fn get(target: &str) -> Option<Reply> {
        parse(
            &format!("GET {target} HTTP/1.1\r\nHost: {HOST}"),
            HOST,
            "abc",
        )
    }

    #[test]
    fn only_the_matching_reply_is_taken() {
        assert_eq!(
            get("/auth/callback?code=a%2Bb&state=abc&client_id=oaiapp_1"),
            Some(Reply::Code {
                code: "a+b".into(),
                client_id: Some("oaiapp_1".into())
            })
        );
        assert_eq!(
            get("/auth/callback?error=access_denied&state=abc"),
            Some(Reply::Declined)
        );
        for refused in [
            "/auth/callback?code=a&state=other",
            "/auth/callback?code=a",
            "/auth/callback?code=a&state=abc&state=abc",
            "/callback?code=a&state=abc",
            "http://elsewhere/auth/callback?code=a&state=abc",
        ] {
            assert_eq!(get(refused), None, "{refused}");
        }
        assert_eq!(
            parse(
                "GET /auth/callback?code=a&state=abc HTTP/1.1\r\nHost: evil.example",
                HOST,
                "abc"
            ),
            None
        );
        assert_eq!(
            parse(
                &format!("POST /auth/callback?code=a&state=abc HTTP/1.1\r\nHost: {HOST}"),
                HOST,
                "abc"
            ),
            None
        );
    }
}
