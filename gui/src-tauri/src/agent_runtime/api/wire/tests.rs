use super::exchange::build_client;
use super::request::request_bytes;
use super::room::{is_thinking, IMAGE_LEFT_OUT};
use super::*;
use crate::connections::{ApiConnection as Connection, ApiProvider as Provider};
use serde_json::{json, Value};
use std::time::Duration;

#[test]
fn counting_matches_the_encoded_request() {
    for value in [
        json!(null),
        json!(["é", "\n\t\"", "😄", null, 123.45, true]),
        json!({"name":"a".repeat(500000)}),
    ] {
        assert_eq!(encoded(&value), value.to_string().len());
    }
}

#[test]
fn stream_encoding_keeps_exact_bytes_and_the_retry_body() {
    for provider in [
        Provider::OpenAi,
        Provider::Google,
        Provider::Anthropic,
        Provider::Local,
    ] {
        for mut body in [
            json!({"messages":["Δ","\n"]}),
            json!({"stream":false,"store":false}),
        ] {
            let before = body.clone();
            let mut expected = before.clone();
            if provider != Provider::Google {
                expected["stream"] = json!(true);
            }
            if provider == Provider::Local {
                expected["stream_options"] = json!({"include_usage": true});
            }
            assert_eq!(
                request_bytes(&mut body, provider, true).unwrap(),
                serde_json::to_vec(&expected).unwrap()
            );
            assert_eq!(
                serde_json::to_vec(&body).unwrap(),
                serde_json::to_vec(&before).unwrap()
            );
        }
    }
}

pub(crate) async fn request(
    client: &reqwest::Client,
    connection: &Connection,
    body: &Value,
) -> Result<Value, String> {
    exchange(client, connection, &mut body.clone(), None).await
}

pub(crate) fn client() -> Result<reqwest::Client, String> {
    build_client(true)
}

/// A client with a short silence limit, so a test needn't wait 10 minutes.
pub(crate) fn client_with_silence(silence: Duration) -> Result<reqwest::Client, String> {
    crate::http_client::api::client(true, Some(silence))
}

fn anthropic() -> Connection {
    Connection {
        provider: Provider::Anthropic,
        endpoint: "http://127.0.0.1:1/v1/messages".into(),
        key: "test-key".into(),
        model: "test-model".into(),
        effort: None,
        thinking: None,
        local: Default::default(),
    }
}

fn thinking(number: usize) -> Value {
    json!({"type":"thinking","thinking":"","signature":format!("signed-{number}")})
}

/// One tool round: a reply that opens with `opening` and calls a tool, then
/// the call's result, holding one small image when `image` is set.
fn round(number: usize, opening: Value, image: bool) -> Vec<Value> {
    let call = Call {
        id: format!("call-{number}"),
        name: "workbench_paper_page".into(),
        response_id: None,
        arguments: json!({}),
    };
    let text = format!("page-{number}");
    let mut items = vec![json!({"type":"inputText","text":text})];
    if image {
        let url = format!("data:image/png;base64,PAGE{number:04}");
        items.push(json!({"type":"inputImage","imageUrl":url}));
    }
    let reply = json!({"role":"assistant","content":[
        opening,
        {"type":"text","text":format!("Reading page {number}")},
        {"type":"tool_use","id":call.id,"name":call.name,"input":{}}
    ]});
    let result = json!({"success":true,"contentItems":items});
    let mut messages = vec![reply];
    messages.extend(tool_results(Provider::Anthropic, vec![(&call, result)]));
    messages
}

/// The thinking blocks sent, in order.
fn thinking_sent(messages: &[Value]) -> Vec<&Value> {
    messages
        .iter()
        .flat_map(|message| message["content"].as_array().into_iter().flatten())
        .filter(|block| is_thinking(block))
        .collect()
}

#[test]
fn an_anthropic_request_sends_no_thinking_after_an_image_it_left_out() {
    let conn = anthropic();
    let mut messages = initial(Provider::Anthropic, "instructions", "question");
    for number in 0..20 {
        messages.extend(round(number, thinking(number), true));
    }
    // Twenty images fit, so the turn's thinking is all sent.
    let before = messages.clone();
    make_room(&conn, "instructions", &mut messages, &[]);
    assert_eq!(messages, before);
    assert_eq!(thinking_sent(&messages).len(), 20);

    // A twenty-first leaves out the oldest, in messages[2]. The thinking
    // before it goes as it was and none after it does; every reply keeps
    // its text and its call.
    let sealed = json!({"type":"redacted_thinking","data":"sealed-20"});
    messages.extend(round(20, sealed, true));
    make_room(&conn, "instructions", &mut messages, &[]);
    let request = body(&conn, "instructions", &messages, &[]);
    let sent = request["messages"].as_array().unwrap();
    assert_eq!(sent.len(), 43);
    assert_eq!(request.to_string().matches("was left out").count(), 1);
    assert_eq!(sent[2]["content"][0]["content"][1]["text"], IMAGE_LEFT_OUT);
    assert_eq!(sent[1], before[1]);
    assert_eq!(thinking_sent(sent), [&thinking(0)]);
    for (number, reply) in sent.iter().skip(1).step_by(2).enumerate() {
        let blocks = reply["content"].as_array().unwrap();
        assert_eq!(blocks.len(), if number == 0 { 3 } else { 2 });
        let [.., text, call] = blocks.as_slice() else {
            panic!("{reply}");
        };
        assert_eq!(text["text"], format!("Reading page {number}"));
        assert_eq!(call["id"], format!("call-{number}"));
    }

    // The next round leaves out the next image, in messages[4], so the
    // newest reply, produced before that change, loses its thinking too.
    messages.extend(round(21, thinking(21), true));
    make_room(&conn, "instructions", &mut messages, &[]);
    assert_eq!(
        messages[4]["content"][0]["content"][1]["text"],
        IMAGE_LEFT_OUT
    );
    assert_eq!(thinking_sent(&messages), [&thinking(0)]);

    // Thinking produced after the last change stays while nothing else
    // changes, because it follows the same blocks it was produced after.
    messages.extend(round(22, thinking(22), false));
    let fits = messages.clone();
    make_room(&conn, "instructions", &mut messages, &[]);
    assert_eq!(messages, fits);
    assert_eq!(thinking_sent(&messages), [&thinking(0), &thinking(22)]);
}
