//! Whole turns against a stand-in local server: a model that goes in circles,
//! one that is sent a message while it works, and one that slips in a call.
use super::tests::{connection, read_tool, scripted_turn, turn_on};
use super::*;
use crate::local_models::server::tests::serve;
use crate::workbench::runtime::tool_calls::tests::{assert_told, unreadable_run};
use tokio::sync::watch;

type Reply = (u16, &'static str, String);

fn reply(message: Value, reason: &str) -> Reply {
    let body = json!({"choices":[{"finish_reason":reason,"message":message}],
        "usage":{"prompt_tokens":4000,"completion_tokens":9}});
    (200, "application/json", body.to_string())
}

fn says(text: &str) -> Reply {
    reply(json!({"role":"assistant","content":text}), "stop")
}

fn calls(id: usize, name: &str, arguments: &str) -> Reply {
    let call = json!({"id":format!("call-{id}"),"type":"function","function":{"name":name,"arguments":arguments}});
    reply(
        json!({"role":"assistant","content":"","tool_calls":[call]}),
        "tool_calls",
    )
}

async fn run(url: &str, turn: &Turn) -> Result<(), String> {
    run_with(url, turn, &[read_tool()]).await
}

async fn run_with(url: &str, turn: &Turn, specs: &[Value]) -> Result<(), String> {
    let mut conn = connection(Provider::Local);
    conn.endpoint = format!("{url}/v1/chat/completions");
    let (_cancel, receiver) = watch::channel(false);
    let events = crate::workbench::turn_loop::RecordedEvents::default();
    Box::pin(drive::run(
        &wire::client().unwrap(),
        &conn,
        &events,
        turn,
        "instructions",
        "question",
        specs,
        drive::turn_clock(),
        receiver,
    ))
    .await
}

fn answers(store: &Store, session: &str) -> Vec<String> {
    let items = store.conversation_snapshot(session).unwrap().items;
    let said = items.iter().filter(|item| item.item_kind == "agentMessage");
    said.filter_map(|item| item.payload["text"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn a_model_going_in_circles_is_told_and_then_has_to_answer() {
    let (url, requests) = serve(|_, body| {
        if body["tool_choice"] == "none" {
            return says("I could not open it.");
        }
        let round = body["messages"].as_array().unwrap().len();
        calls(round, "missing", "{\"path\":\"a.tex\"}")
    });
    let (store, session, turn) = scripted_turn("circle");
    run(&url, &turn).await.unwrap();
    assert_eq!(answers(&store, &session), ["I could not open it."]);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 7);
    let messages = |at: usize| requests[at].1["messages"].as_array().unwrap().clone();
    let last = |at: usize| messages(at).last().unwrap()["content"].to_string();
    assert!(last(2).contains("not enabled"));
    assert!(last(3).contains("made this exact call several times"));
    assert!(last(6).contains("tools are now turned off"));
    // Every message keeps an order any model's chat format takes.
    let roles: Vec<_> = messages(6).iter().map(|m| m["role"].clone()).collect();
    assert_eq!(roles[..4], ["system", "user", "assistant", "tool"]);
    assert_eq!(roles.iter().filter(|role| *role == "user").count(), 1);
}

#[tokio::test]
async fn a_message_sent_while_it_works_is_answered_in_the_same_turn() {
    let (store, session, turn) = scripted_turn("added");
    let inbox = turn.inbox.clone();
    let (url, requests) = serve(move |_, body| {
        let text = body["messages"].to_string();
        if text.contains("Table 3") && text.contains("Table 4") {
            says("Both agree.")
        } else if text.contains("Table 3") {
            inbox.add("And Table 4").unwrap();
            says("Table 3 agrees.")
        } else {
            inbox.add("Also check Table 3").unwrap();
            calls(1, "missing", "{}")
        }
    });
    run(&url, &turn).await.unwrap();
    assert_eq!(
        answers(&store, &session),
        ["Table 3 agrees.", "Both agree."]
    );
    assert!(turn.inbox.add("Too late").is_err());
    let requests = requests.lock().unwrap();
    let last = requests.last().unwrap().1["messages"].clone();
    let last = last.as_array().unwrap();
    // Never two user messages in a row, nor one right after a tool's result.
    for pair in last.windows(2) {
        if pair[1]["role"] == "user" {
            assert!(pair[0]["role"] == "assistant" || pair[0]["role"] == "system");
        }
    }
}

#[tokio::test]
async fn arguments_that_cant_be_read_go_back_to_the_model() {
    let (url, requests) = serve(|_, body| {
        let round = body["messages"].as_array().unwrap().len();
        if round > 2 {
            says("Fixed.")
        } else {
            calls(round, "scripted_read", "{\"path\": \"tab")
        }
    });
    let (store, session, turn) = scripted_turn("unreadable");
    run(&url, &turn).await.unwrap();
    assert_eq!(answers(&store, &session), ["Fixed."]);
    // A cut-off value is never completed, and what goes back can be read.
    let requests = requests.lock().unwrap();
    let messages = requests[1].1["messages"].as_array().unwrap();
    let result = messages[3]["content"].as_str().unwrap();
    assert!(result.contains("valid JSON"), "{result}");
    let said = &messages[2]["tool_calls"][0]["function"]["arguments"];
    let said: Value = serde_json::from_str(said.as_str().unwrap()).unwrap();
    assert_eq!(said, json!({"unreadable":"{\"path\": \"tab"}));
}

/// Run by hand with a small model: `PIPELINE_TOY_SERVER=http://127.0.0.1:18181`
/// and a server with an 8,192-token window.
#[tokio::test]
#[ignore = "needs a local model server"]
async fn a_real_small_model_remembers_a_long_conversation_and_reads_a_file() {
    use crate::workbench::conversation_tools::file_changes::tests::conversation;
    let Ok(url) = std::env::var("PIPELINE_TOY_SERVER") else {
        return;
    };
    let _turns = crate::test_support::exclusive_turn_state().await;
    let mut past = vec![
        json!({"role":"user","text":"I am studying county minimum wages. Our do-file is code/table2.do."}),
        json!({"role":"assistant","text":"Decision: we cluster the standard errors by county, because treatment varies by county."}),
    ];
    for n in 0..36 {
        let role = if n % 2 == 0 { "user" } else { "assistant" };
        let text = format!(
            "Note {n} on the draft's wording: paragraph {n} reads better with shorter sentences. {}",
            "The introduction should say plainly what the paper does and why it matters. ".repeat(12)
        );
        past.push(json!({"role":role,"text":text}));
    }
    let history = format!(
        "{}\n{}\nHistory truncated: false\n\nCurrent user message:\n",
        crate::workbench::history::HEADER,
        json!(past)
    );
    for (label, question, expected) in [
        (
            "toy-memory",
            "At which level did we decide to cluster the standard errors? Answer in one sentence.",
            "county",
        ),
        (
            "toy-reads",
            "Use project_read to read results/table2.md, then tell me the elasticity it reports.",
            "0.417",
        ),
    ] {
        let f = conversation(label, "local", "sandbox", "direct");
        std::fs::create_dir(f.root.join("results")).unwrap();
        std::fs::write(
            f.root.join("results/table2.md"),
            "# Table 2\n\nEmployment elasticity: 0.417 (s.e. 0.052). N = 48,213.\n",
        )
        .unwrap();
        let mut turn = super::tests::turn(&f.thread);
        turn.local.id = "turn".into();
        turn.local.epoch = f.epoch;
        turn.local.binding = f.store.active_binding(&f.session).unwrap().unwrap().id;
        let mut conn = connection(Provider::Local);
        conn.endpoint = format!("{url}/v1/chat/completions");
        conn.local.window = Some(8_192);
        let harness = crate::workbench::research::prepare_turn(&f.store, &f.session).unwrap();
        let mut offered = harness.effective.dynamic_tools.clone();
        offered.retain(|tool| tool["name"] == "project_read" || tool["name"] == "project_files");
        assert_eq!(offered.len(), 2);
        let instructions = guidance::instructions(&conn, None, "");
        let (_cancel, receiver) = watch::channel(false);
        let started = std::time::Instant::now();
        let prompt = format!("{history}{question}");
        assert!(prompt.len() > 30_000);
        let result = Box::pin(drive::run(
            &wire::client().unwrap(),
            &conn,
            f.events.as_ref(),
            &turn,
            &instructions,
            &prompt,
            &guidance::tools(&conn, &offered),
            drive::turn_clock(),
            receiver,
        ))
        .await;
        let items = f.store.conversation_snapshot(&f.session).unwrap().items;
        for item in &items {
            let shown = item.payload.to_string();
            eprintln!(
                "{} {}",
                item.item_kind,
                shown.chars().take(500).collect::<String>()
            );
        }
        eprintln!(
            "{label}: {result:?} in {:.1} s",
            started.elapsed().as_secs_f32()
        );
        result.unwrap();
        let said = answers(&f.store, &f.session).join(" ");
        assert!(said.contains(expected), "{said}");
    }
}

#[tokio::test]
async fn an_api_model_is_told_that_a_finished_run_cannot_be_read() {
    let (thread, id) = ("api-thread-lost-run", "api-turn-lost-run");
    let lost = unreadable_run("api", API_NAMESPACE, thread, id, &format!("{id}-tool-0-0"));
    let turn = turn_on(Provider::Local, thread, id, &lost.binding);
    let (url, requests) = serve(|_, body| {
        if body["messages"].as_array().unwrap().len() > 2 {
            return says("The run ended, but I can't read it.");
        }
        calls(1, "workbench_research_run", r#"{"command":"Analysis"}"#)
    });
    run_with(&url, &turn, &lost.specs).await.unwrap();
    let requests = requests.lock().unwrap();
    let told = requests[1].1["messages"]
        .as_array()
        .unwrap()
        .last()
        .unwrap();
    assert_told(told["content"].as_str().unwrap(), &lost);
}

#[tokio::test]
async fn a_message_sent_during_the_last_step_is_refused_rather_than_left_unanswered() {
    let (store, session, turn) = scripted_turn("last-step");
    let inbox = turn.inbox.clone();
    let (url, requests) = serve(move |_, body| {
        if body["tool_choice"] == "none" {
            assert!(inbox.add("And Table 4").is_err());
            return says("Tables 1 to 3 agree.");
        }
        // Each call is a new one, so the model isn't going in circles.
        let round = body["messages"].as_array().unwrap().len();
        let _ = inbox.add(&format!("Also check Table {round}"));
        calls(round, "missing", &format!("{{\"page\":{round}}}"))
    });
    run(&url, &turn).await.unwrap();
    assert_eq!(answers(&store, &session), ["Tables 1 to 3 agree."]);
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), drive::MODEL_CALLS);
    // What arrived before it is in the last request.
    let (last, before) = requests.split_last().unwrap();
    let sent = before.last().unwrap().1["messages"].as_array().unwrap();
    let added = format!("Also check Table {}", sent.len());
    assert!(last.1["messages"].to_string().contains(&added));
}

#[tokio::test]
async fn a_reply_whose_calls_are_not_objects_fails_the_turn_in_plain_words() {
    for (label, call) in [
        ("call-text", json!("read_file")),
        (
            "call-function",
            json!({"id":"call-1","function":"read_file"}),
        ),
    ] {
        let (_store, _session, turn) = scripted_turn(label);
        let (url, _requests) = serve(move |_, _| {
            let message = json!({"role":"assistant","content":"","tool_calls":[call.clone()]});
            reply(message, "tool_calls")
        });
        let error = run(&url, &turn).await.unwrap_err();
        assert!(error.contains("Invalid assistant reply"), "{error}");
    }
}
