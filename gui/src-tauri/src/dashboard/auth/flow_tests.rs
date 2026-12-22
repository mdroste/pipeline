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

fn quiet() -> Channel<Prompt> {
    Channel::new(|_| panic!("token sign-in opens no browser"))
}

#[tokio::test]
async fn task_tokens_reach_only_their_service_and_feeds_keep_titles_and_links() {
    let service = Box::new(
        |url: &Url, bearer: Option<&str>, _form: Option<&[(&str, &str)]>| match url.host_str() {
            Some("api.todoist.com") => {
                assert_eq!(bearer, Some("todo-token"));
                match url.path() {
                    "/api/v1/projects" => json!({"results":[{"id":"6X","name":"Paper"}]}),
                    "/api/v1/tasks" => {
                        assert_eq!(
                            url.query_pairs()
                                .find(|(k, _)| k == "project_id")
                                .unwrap()
                                .1,
                            "6X"
                        );
                        json!({"results":[{"id":"9","content":"Email editor","due":{"date":"2026-12-21"},"description":"private"},{"id":"8","content":"Done","checked":true}]})
                    }
                    _ => panic!(),
                }
            }
            Some("api.trello.com") => {
                assert_eq!(bearer, Some("trello-token"));
                match url.path() {
                    "/1/members/me" => json!({"username":"lab"}),
                    "/1/members/me/boards" => {
                        json!([{"id":"64aa","name":"Revisions","prefs":{"permissionLevel":"private"}}])
                    }
                    "/1/boards/64aa/lists" => json!([{"id":"l1","name":"Doing"}]),
                    "/1/boards/64aa/cards/open" => {
                        json!([{"id":"c1","name":"Rerun tables","due":null,"idList":"l1","shortUrl":"https://trello.com/c/abc","desc":"private"}])
                    }
                    _ => panic!(),
                }
            }
            _ => panic!("unexpected host {url}"),
        },
    );
    SERVICE
        .scope(service, async {
            let todoist = sign_in(
                Login::Todoist {
                    token: " todo-token ".into(),
                },
                quiet(),
            )
            .await
            .unwrap();
            assert_eq!(todoist.choices.resources[0].name, "All tasks");
            let rows =
                providers::feed(&todoist.grant, &todoist.choices.resources[1].address, false)
                    .await
                    .unwrap();
            assert!(rows.contains("Email editor") && rows.contains("app.todoist.com/app/task/9"));
            assert!(
                !rows.contains("Done") && !rows.contains("private") && !rows.contains("todo-token")
            );
            let trello = sign_in(
                Login::Trello {
                    key: "k".into(),
                    token: "trello-token".into(),
                },
                quiet(),
            )
            .await
            .unwrap();
            assert_eq!(trello.choices.account, "@lab");
            let rows = providers::feed(&trello.grant, &trello.choices.resources[0].address, false)
                .await
                .unwrap();
            assert!(rows.contains("Rerun tables") && rows.contains("Doing"));
            assert!(!rows.contains("private") && !rows.contains("trello-token"));
            assert!(sign_in(
                Login::Todoist {
                    token: "two words".into()
                },
                quiet()
            )
            .await
            .is_err());
        })
        .await;
}

#[tokio::test]
async fn openalex_finds_the_author_and_lists_new_citations_with_the_cited_title() {
    let service = Box::new(
        |url: &Url, bearer: Option<&str>, _form: Option<&[(&str, &str)]>| {
            assert_eq!(url.host_str(), Some("api.openalex.org"));
            assert!(bearer.is_none());
            assert!(url
                .query_pairs()
                .any(|(k, v)| k == "api_key" && v == "alex-key"));
            match url.path() {
                "/authors/orcid:0000-0002-1825-0097" => {
                    json!({"id":"https://openalex.org/A7","display_name":"Ada","works_count":3})
                }
                "/works" if url.as_str().contains("author.id") => {
                    json!({"results":[{"id":"https://openalex.org/W1","display_name":"My paper"}]})
                }
                "/works" => {
                    json!({"results":[{"id":"https://openalex.org/W9","display_name":"Builds on Ada","publication_date":"2026-12-01","referenced_works":["https://openalex.org/W1"]}]})
                }
                _ => panic!("unexpected {url}"),
            }
        },
    );
    SERVICE
        .scope(service, async {
            let ready = sign_in(
                Login::OpenAlex {
                    key: "alex-key".into(),
                    author: "0000-0002-1825-0097".into(),
                },
                quiet(),
            )
            .await
            .unwrap();
            assert_eq!(ready.choices.resources[0].address, "A7");
            assert_eq!(ready.choices.resources.last().unwrap().address, "search");
            let rows = providers::feed(&ready.grant, "A7", false).await.unwrap();
            assert!(rows.contains("Builds on Ada") && rows.contains("My paper"));
            assert!(!rows.contains("alex-key"));
            assert_eq!(
                providers::feed(&ready.grant, "search", false)
                    .await
                    .unwrap(),
                "[]"
            );
        })
        .await;
}
