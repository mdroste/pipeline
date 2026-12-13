use super::*;
use crate::dashboard::sign_in_tests::SERVICE;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use tauri::ipc::InvokeResponseBody;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn data(message: InvokeResponseBody) -> Value {
    let InvokeResponseBody::Json(body) = message else {
        panic!()
    };
    serde_json::from_str(&body).unwrap()
}

#[tokio::test(start_paused = true)]
async fn device_sign_in_waits_for_consent_and_returns_only_issue_fields() {
    let polls = std::sync::atomic::AtomicUsize::new(0);
    let service = Box::new(
        move |url: &Url, bearer: Option<&str>, form: Option<&[(&str, &str)]>| {
            if url.host_str() == Some("github.com") {
                assert!(bearer.is_none());
                if url.path() == "/login/device/code" {
                    return json!({"user_code":"ABCD-1234","device_code":"secret","expires_in":900,"interval":5});
                }
                assert_eq!(url.as_str(), GITHUB_TOKEN);
                assert!(form.unwrap().contains(&("device_code", "secret")));
                return match polls.fetch_add(1, std::sync::atomic::Ordering::Relaxed) {
                    0 => json!({"error":"authorization_pending"}),
                    1 => json!({"error":"slow_down"}),
                    _ => {
                        json!({"access_token":"granted","refresh_token":"refresh","expires_in":28800})
                    }
                };
            }
            assert_eq!(url.host_str(), Some("api.github.com"));
            assert_eq!(bearer, Some("granted"));
            match url.path() {
                "/user" => json!({"login":"reader"}),
                "/user/repos" => json!([{"full_name":"team/paper","private":true}]),
                "/repos/team/paper/issues" => {
                    json!([{"title":"Todo","number":2,"body":"private","html_url":"https://github.com/team/paper/issues/2"},{"pull_request":{}}])
                }
                _ => panic!(),
            }
        },
    );
    SERVICE
        .scope(service, async {
            let prompt = Channel::new(|message| {
                let row = data(message);
                assert_eq!(row["userCode"], "ABCD-1234");
                assert!(!row.to_string().contains("secret"));
                Ok(())
            });
            let start = tokio::time::Instant::now();
            let ready = sign_in(
                Login::Github {
                    client_id: "app".into(),
                },
                prompt,
            )
            .await
            .unwrap();
            assert!(start.elapsed() >= Duration::from_secs(20));
            let rows = providers::feed(&ready.grant, &ready.choices.resources[0].address, false)
                .await
                .unwrap();
            assert!(rows.contains("Todo"));
            assert!(!rows.contains("private"));
            assert!(!rows.contains("pull_request"));
        })
        .await;
}

#[tokio::test]
async fn desktop_login_uses_loopback_and_exchanges_the_matching_verifier() {
    let challenge = std::sync::Arc::new(Mutex::new(String::new()));
    let expected = challenge.clone();
    let service = Box::new(
        move |url: &Url, bearer: Option<&str>, form: Option<&[(&str, &str)]>| {
            if url.as_str() == GOOGLE_TOKEN {
                assert!(bearer.is_none());
                let fields: HashMap<_, _> = form.unwrap().iter().copied().collect();
                assert_eq!(fields["code"], "verified");
                assert_eq!(
                    *expected.lock().unwrap(),
                    URL_SAFE_NO_PAD.encode(Sha256::digest(fields["code_verifier"]))
                );
                return json!({"access_token":"google","refresh_token":"private","expires_in":3600});
            }
            assert_eq!(url.host_str(), Some("www.googleapis.com"));
            assert_eq!(bearer, Some("google"));
            match url.path() {
                "/calendar/v3/users/me/calendarList" => {
                    json!({"items":[{"id":"primary","primary":true,"summary":"Calendar"}]})
                }
                "/calendar/v3/calendars/primary/events" => {
                    json!({"items":[{"id":"a","summary":"hidden title","description":"private"}]})
                }
                _ => panic!(),
            }
        },
    );
    SERVICE
        .scope(service, async move {
            let prompt = Channel::new(move |message| {
                let prompt = data(message);
                let url = Url::parse(prompt["url"].as_str().unwrap()).unwrap();
                assert_eq!(url.host_str(), Some("accounts.google.com"));
                let params: HashMap<_, _> = url.query_pairs().into_owned().collect();
                assert_eq!(params["code_challenge_method"], "S256");
                assert!(!params.contains_key("client_secret"));
                assert!(params["scope"]
                    .split_whitespace()
                    .all(|scope| scope.ends_with(".readonly")));
                *challenge.lock().unwrap() = params["code_challenge"].clone();
                tokio::spawn(async move {
                    let redirect = Url::parse(&params["redirect_uri"]).unwrap();
                    assert_eq!(redirect.host_str(), Some("127.0.0.1"));
                    let addr = redirect.socket_addrs(|| None).unwrap()[0];
                    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
                    stream
                        .write_all(
                            format!(
                                "GET /?code=verified&state={} HTTP/1.1\r\nHost: {addr}\r\n\r\n",
                                params["state"]
                            )
                            .as_bytes(),
                        )
                        .await
                        .unwrap();
                    let mut response = String::new();
                    stream.read_to_string(&mut response).await.unwrap();
                    assert!(response.contains("200 OK"));
                });
                Ok(())
            });
            let login = Login::Google {
                client_id: "test.apps.googleusercontent.com".into(),
                client_secret: "secret".into(),
            };
            let ready = tokio::time::timeout(Duration::from_secs(5), sign_in(login, prompt))
                .await
                .unwrap()
                .unwrap();
            let rows = providers::feed(&ready.grant, &ready.choices.resources[0].address, true)
                .await
                .unwrap();
            assert!(!rows.contains("hidden title") && !rows.contains("private"));
        })
        .await;
}
