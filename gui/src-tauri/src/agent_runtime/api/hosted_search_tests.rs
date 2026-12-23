use super::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

pub(crate) fn stream(events: &[Value]) -> String {
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {event}\n\n",
                event["type"].as_str().unwrap()
            )
        })
        .collect()
}

fn results(results: Value) -> String {
    stream(&[
        json!({"type":"response.created","response":{}}),
        json!({"type":"response.output_item.done","item":{"type":"web_search_call",
            "action":{"type":"search"},"results":results}}),
        json!({"type":"response.output_item.done","item":{"type":"message"}}),
        json!({"type":"response.completed","response":{}}),
    ])
}

/// Answers one request and returns what it asked for.
pub(crate) async fn answer(
    status: u16,
    reply: String,
) -> (String, tokio::task::JoinHandle<(String, Value)>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = format!("http://{}/v1", listener.local_addr().unwrap());
    let served = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        let mut chunk = [0; 8192];
        loop {
            let count = socket.read(&mut chunk).await.unwrap();
            bytes.extend_from_slice(&chunk[..count]);
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let Some((head, body)) = text.split_once("\r\n\r\n") else {
                continue;
            };
            if let Ok(body) = serde_json::from_str(body) {
                let reply = format!(
                    "HTTP/1.1 {status} Reply\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                    reply.len()
                );
                socket.write_all(reply.as_bytes()).await.unwrap();
                return (head.to_owned(), body);
            }
        }
    });
    (api, served)
}

fn client() -> reqwest::Client {
    crate::http_client::builder().no_proxy().build().unwrap()
}

fn route<'a>(client: &'a reqwest::Client, api: &'a str) -> Route<'a> {
    Route {
        client,
        api,
        token: "fixture-token",
        model: "small",
        max_tool_calls: None,
    }
}

#[tokio::test]
async fn a_search_returns_clean_results_from_one_request() {
    let (api, served) = answer(
        200,
        results(json!([
            {"type":"text_result","title":"Difference-in-differences","url":"https://a.example/paper?utm_source=openai",
             "snippet":"\u{e200}cite\u{e202}turn1search0\u{e201} [wordlim: 200] Published: 1 year ago; \u{3010}3\u{2020}Staggered\u{3011} design"},
            {"type":"text_result","title":"Again","url":"https://a.example/paper","snippet":"repeat"},
            {"type":"text_result","title":"Bad","url":"javascript:alert(1)","snippet":"no"},
            {"type":"text_result","title":"B","url":"https://b.example/?q=1&utm_source=openai","snippet":"b"}
        ])),
    )
    .await;
    let found = search(&route(&client(), &api), " staggered adoption ")
        .await
        .unwrap();
    assert_eq!(
        found[0],
        Found {
            title: "Difference-in-differences".into(),
            url: "https://a.example/paper".into(),
            extract: "Published: 1 year ago; Staggered design".into(),
        }
    );
    assert_eq!(found.len(), 2);
    assert_eq!(found[1].url, "https://b.example/?q=1");
    let (head, body) = served.await.unwrap();
    assert!(head.starts_with("POST /v1/responses "));
    assert!(head
        .to_lowercase()
        .contains("authorization: bearer fixture-token"));
    assert_eq!(body["store"], false);
    assert_eq!(body["stream"], true);
    assert_eq!(body["tool_choice"], "required");
    assert!(body.get("max_tool_calls").is_none());
    assert!(body["input"][0]["content"]
        .as_str()
        .unwrap()
        .contains("staggered adoption\n"));
}

/// A search that found `count` pages and reports its tokens.
pub(crate) fn counted(count: usize) -> String {
    let found: Vec<_> = (0..count)
        .map(|n| json!({"type":"text_result","title":format!("Paper {n}"),"url":format!("https://example.org/{n}"),"snippet":"x".repeat(3000)}))
        .collect();
    stream(&[
        json!({"type":"response.output_item.done","item":{"type":"web_search_call","results":found}}),
        json!({"type":"response.completed","response":{"usage":{"input_tokens":4000,"output_tokens":20,"input_tokens_details":{"cached_tokens":1000}}}}),
    ])
}

#[tokio::test]
async fn a_counted_search_reports_what_it_used_and_can_limit_its_calls() {
    let (api, served) = answer(200, counted(1)).await;
    let client = client();
    let mut limited = route(&client, &api);
    limited.max_tool_calls = Some(1);
    let searched = search_counted(&limited, "q").await;
    assert_eq!(spent(&searched), Some([4000, 20, 1000, 0]));
    assert_eq!(searched.unwrap().0.len(), 1);
    assert_eq!(served.await.unwrap().1["max_tool_calls"], 1);

    // OpenAI answered that it did nothing.
    let (api, _served) = answer(400, json!({"error":{"message":"No"}}).to_string()).await;
    let refused = search_counted(&route(&client, &api), "q").await;
    assert_eq!(spent(&refused), Some([0; 4]));
    // Nobody can say what a cut-off reply cost.
    let (api, _served) = answer(200, String::new()).await;
    let lost = search_counted(&route(&client, &api), "q").await;
    assert!(lost.is_err());
    assert_eq!(spent(&lost), None);
}

#[tokio::test]
async fn a_page_keeps_its_text_without_line_marks() {
    let (api, _served) = answer(
        200,
        results(json!([{"url":"https://a.example","title":"A",
            "snippet":"\u{e200}cite\u{e202}turn0view0\u{e201} [wordlim: 200] Total lines: 2\nL0: First\nL1: Second"}])),
    )
    .await;
    assert_eq!(
        open(&route(&client(), &api), "https://a.example")
            .await
            .unwrap(),
        "Total lines: 2\nFirst\nSecond"
    );
    let (api, _served) = answer(200, results(json!([]))).await;
    assert!(open(&route(&client(), &api), "https://a.example")
        .await
        .is_err());
}

#[tokio::test]
async fn refusals_keep_openais_code_and_a_cut_stream_is_not_a_result() {
    let limit = json!({"error":{"code":"subscription_sharing_usage_limit_exceeded","message":"Limit reached"}});
    let (api, _served) = answer(429, limit.to_string()).await;
    let refused = search(&route(&client(), &api), "q").await.unwrap_err();
    assert_eq!(refused.status, Some(StatusCode::TOO_MANY_REQUESTS));
    assert_eq!(refused.code, "subscription_sharing_usage_limit_exceeded");
    assert_eq!(refused.to_string(), "Limit reached");

    let failed =
        json!({"type":"response.failed","response":{"error":{"code":"busy","message":"Busy"}}});
    let (api, _served) = answer(200, stream(&[failed])).await;
    assert_eq!(
        search(&route(&client(), &api), "q").await.unwrap_err().code,
        "busy"
    );

    let cut =
        json!({"type":"response.output_item.done","item":{"type":"web_search_call","results":[]}});
    let (api, _served) = answer(200, stream(&[cut])).await;
    assert!(search(&route(&client(), &api), "q")
        .await
        .unwrap_err()
        .message
        .contains("before it finished"));
    for query in ["", "a\nb", &"x".repeat(3000)] {
        assert!(search(&route(&client(), "http://unused"), query)
            .await
            .is_err());
    }
}
