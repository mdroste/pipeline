//! The browser's way to ChatGPT and back: a listener on this computer that
//! sends the browser on to the sign-in page and takes one reply. It answers
//! only on IPv4 loopback, only at the addresses it gave out, and only to the
//! matching state, so another page or program can neither finish nor use up a
//! sign-in.
//!
//! The browser starts here, not at ChatGPT, so Pipeline can tell whether it
//! ever came. One that updates itself as it opens drops the page it was given.

use reqwest::Url;
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;

const PATH: &str = "/auth/callback";
const MAX_REQUEST: usize = 16 * 1024;
/// Browsers open spare connections that stay silent, so several are read at
/// once and none holds up the reply.
const MAX_VISITS: usize = 16;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Reply {
    /// A one-time code, and the client ID a first registration was issued.
    Code {
        code: String,
        client_id: Option<String>,
    },
    /// No code, with the reason OpenAI gave when it is one of its fixed words.
    Refused(Option<String>),
}

#[derive(Debug, PartialEq, Eq)]
enum Visit {
    /// The browser came for the sign-in page.
    Start,
    Reply(Reply),
}

/// What this listener answers to.
struct Expected {
    host: String,
    start: String,
    state: String,
    /// The sign-in page.
    page: String,
}

pub(super) struct Listener {
    socket: TcpListener,
    host: String,
    /// The path the browser opens first. Only this sign-in knows it.
    start: String,
}

impl Listener {
    pub async fn open() -> Result<Self, String> {
        let failed = |_| "Could not open a local address for ChatGPT sign-in".to_string();
        let start = format!("/auth/start/{}", super::oauth::random()?);
        let socket = TcpListener::bind("127.0.0.1:0").await.map_err(failed)?;
        let host = socket.local_addr().map_err(failed)?.to_string();
        Ok(Self {
            socket,
            host,
            start,
        })
    }

    /// Where ChatGPT sends the browser back.
    pub fn address(&self) -> String {
        format!("http://{}{PATH}", self.host)
    }

    /// Where the browser starts.
    pub fn start_address(&self) -> String {
        format!("http://{}{}", self.host, self.start)
    }

    /// Sends the browser on to `page`, marking `arrived`, and waits for the
    /// reply carrying `state`. Anything else is refused and the wait goes on.
    pub async fn reply(&self, page: &str, state: &str, arrived: &watch::Sender<bool>) -> Reply {
        let expected = Arc::new(Expected {
            host: self.host.clone(),
            start: self.start.clone(),
            state: state.into(),
            page: page.into(),
        });
        let mut visits = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.socket.accept(), if visits.len() < MAX_VISITS => {
                    let Ok((socket, _)) = accepted else {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        continue;
                    };
                    let expected = expected.clone();
                    visits.spawn(async move {
                        let visit = receive(socket, &expected);
                        tokio::time::timeout(Duration::from_secs(10), visit).await.ok()?
                    });
                }
                Some(visit) = visits.join_next() => match visit {
                    Ok(Some(Visit::Reply(reply))) => return reply,
                    Ok(Some(Visit::Start)) => {
                        arrived.send_replace(true);
                    }
                    _ => {}
                },
            }
        }
    }
}

async fn receive(mut socket: TcpStream, expected: &Expected) -> Option<Visit> {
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
        let visit = std::str::from_utf8(&bytes[..end])
            .ok()
            .and_then(|request| parse(request, expected));
        let (status, text) = match &visit {
            Some(Visit::Start) => ("302 Found", "Opening ChatGPT."),
            Some(Visit::Reply(Reply::Code { .. })) => (
                "200 OK",
                "Return to Pipeline to finish signing in. You can close this tab.",
            ),
            Some(Visit::Reply(Reply::Refused(_))) => (
                "200 OK",
                "Pipeline wasn't connected to ChatGPT. You can close this tab.",
            ),
            None => ("400 Bad Request", "Invalid request."),
        };
        let location = match &visit {
            Some(Visit::Start) => format!("Location: {}\r\n", expected.page),
            _ => String::new(),
        };
        let page = format!(
            "HTTP/1.1 {status}\r\n{location}Content-Type: text/plain; charset=utf-8\r\n\
             Content-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
             Connection: close\r\n\r\n{text}",
            text.len()
        );
        let _ = socket.write_all(page.as_bytes()).await;
        let _ = socket.shutdown().await;
        return visit;
    }
    None
}

fn parse(request: &str, expected: &Expected) -> Option<Visit> {
    let host = &expected.host;
    let mut lines = request.lines();
    let mut first = lines.next()?.split_ascii_whitespace();
    if first.next()? != "GET" {
        return None;
    }
    let target = first.next()?;
    let ours = lines.any(|line| {
        line.split_once(':').is_some_and(|(name, value)| {
            name.eq_ignore_ascii_case("host") && value.trim() == host.as_str()
        })
    });
    if !ours || !target.starts_with('/') {
        return None;
    }
    // Comparing digests says nothing through timing about where they differ.
    let same =
        |given: &str, own: &str| Sha256::digest(given.as_bytes()) == Sha256::digest(own.as_bytes());
    if same(target, &expected.start) {
        return Some(Visit::Start);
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
    if !same(&only("state")?, &expected.state) {
        return None;
    }
    Some(Visit::Reply(match only("code") {
        Some(code) if only("error").is_none() => Reply::Code {
            code,
            client_id: only("client_id"),
        },
        // Free text from outside isn't shown, only a code such as `server_error`.
        _ => Reply::Refused(only("error").filter(|code| {
            code.len() <= 64
                && code
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        })),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "127.0.0.1:4321";

    fn read(request: &str) -> Option<Visit> {
        let expected = Expected {
            host: HOST.into(),
            start: "/auth/start/xyz".into(),
            state: "abc".into(),
            page: "https://chatgpt.example/authorize?a=1&b=2".into(),
        };
        parse(request, &expected)
    }

    fn get(target: &str) -> Option<Visit> {
        read(&format!("GET {target} HTTP/1.1\r\nHost: {HOST}"))
    }

    #[test]
    fn only_the_matching_reply_is_taken() {
        assert_eq!(
            get("/auth/callback?code=a%2Bb&state=abc&client_id=oaiapp_1"),
            Some(Visit::Reply(Reply::Code {
                code: "a+b".into(),
                client_id: Some("oaiapp_1".into())
            }))
        );
        assert_eq!(
            get("/auth/callback?error=access_denied&state=abc"),
            Some(Visit::Reply(Reply::Refused(Some("access_denied".into()))))
        );
        for unexplained in [
            "/auth/callback?state=abc",
            "/auth/callback?error=call+0800+numbers&state=abc",
        ] {
            assert_eq!(
                get(unexplained),
                Some(Visit::Reply(Reply::Refused(None))),
                "{unexplained}"
            );
        }
        for refused in [
            "/auth/callback?code=a&state=other",
            "/auth/callback?code=a",
            "/auth/callback?code=a&state=abc&state=abc",
            "/callback?code=a&state=abc",
            "http://elsewhere/auth/callback?code=a&state=abc",
        ] {
            assert_eq!(get(refused), None, "{refused}");
        }
        for request in [
            "GET /auth/callback?code=a&state=abc HTTP/1.1\r\nHost: evil.example".to_string(),
            format!("POST /auth/callback?code=a&state=abc HTTP/1.1\r\nHost: {HOST}"),
        ] {
            assert_eq!(read(&request), None, "{request}");
        }
    }

    #[test]
    fn only_the_private_start_address_leads_to_the_sign_in_page() {
        assert_eq!(get("/auth/start/xyz"), Some(Visit::Start));
        for refused in [
            "/auth/start/",
            "/auth/start/other",
            "/auth/start/xyz?a=1",
            "/",
        ] {
            assert_eq!(get(refused), None, "{refused}");
        }
        assert_eq!(
            read("GET /auth/start/xyz HTTP/1.1\r\nHost: evil.example"),
            None
        );
    }

    #[tokio::test]
    async fn a_silent_connection_holds_up_neither_the_page_nor_the_reply() {
        let listener = Listener::open().await.unwrap();
        let (arrived, seen) = watch::channel(false);
        let page = "https://chatgpt.example/authorize?a=1&b=2";
        // A browser's spare connections, opened first and never used.
        let mut spare = Vec::new();
        for _ in 0..3 {
            spare.push(TcpStream::connect(&listener.host).await.unwrap());
        }
        let client = crate::http_client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap();
        let visitor = async {
            let start = client.get(listener.start_address()).send().await.unwrap();
            assert_eq!(start.status().as_u16(), 302);
            assert_eq!(start.headers()["location"], page);
            let back = format!("{}?code=a&state=abc", listener.address());
            assert_eq!(client.get(back).send().await.unwrap().status(), 200);
        };
        let both = async { tokio::join!(listener.reply(page, "abc", &arrived), visitor) };
        let (reply, ()) = tokio::time::timeout(Duration::from_secs(5), both)
            .await
            .unwrap();
        assert!(matches!(reply, Reply::Code { .. }));
        assert!(*seen.borrow());
    }
}
