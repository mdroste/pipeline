//! Tool calls within a turn: mistakes, time limits and refusals.
use super::*;

fn tool_items(store: &Store, session: &str) -> Vec<Value> {
    store
        .conversation_snapshot(session)
        .unwrap()
        .items
        .into_iter()
        .filter(|item| item.payload["type"] == "toolCall")
        .map(|item| item.payload)
        .collect()
}

#[tokio::test]
async fn a_tool_mistake_goes_back_to_the_model_and_the_turn_continues() {
    let (endpoint, server) = scripted_server(vec![
        (
            "200 OK",
            scripted_reply(&[
                ("scripted_read", r#"{"path":"a.tex","extra":true}"#),
                ("scripted_read", "{}"),
                ("project_delete_everything", r#"{"path":"a.tex"}"#),
                ("scripted_read", r#"{"path":"a.tex"}"#),
            ]),
        ),
        ("200 OK", scripted_reply(&[])),
    ])
    .await;
    let mut conn = connection(Provider::Local);
    conn.endpoint = endpoint;
    let (store, session, turn) = scripted_turn("tool-mistake");
    let (_cancel, receiver) = watch::channel(false);
    let events = super::super::super::turn_loop::RecordedEvents::default();
    Box::pin(drive::run(
        &wire::client().unwrap(),
        &conn,
        &events,
        &turn,
        "instructions",
        "question",
        &[read_tool()],
        drive::turn_clock(),
        receiver,
    ))
    .await
    .unwrap();

    // The model saw each failure and could correct its call.
    let requests = server.await.unwrap();
    let sent = requests[1].to_string();
    assert!(sent.contains("do not match its schema"), "{sent}");
    assert!(sent.contains("not enabled for this conversation"), "{sent}");
    assert!(sent.contains("not bound to an active Workspace"), "{sent}");

    let items = tool_items(&store, &session);
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|item| item["status"] == "failed"));
    assert_eq!(items[2]["tool"], "project_delete_everything");
}

#[tokio::test]
async fn a_tool_outlasting_the_model_limit_does_not_end_the_turn() {
    let (endpoint, server) = scripted_server(vec![
        (
            "200 OK",
            scripted_reply(&[("scripted_read", r#"{"path":"a.tex"}"#)]),
        ),
        ("200 OK", scripted_reply(&[])),
    ])
    .await;
    let mut conn = connection(Provider::Local);
    conn.endpoint = endpoint;
    let (_store, _session, turn) = scripted_turn("slow-tool");
    let (_cancel, receiver) = watch::channel(false);
    let events = super::super::super::turn_loop::RecordedEvents {
        tool_delay: std::time::Duration::from_millis(1500),
        ..Default::default()
    };
    let result = Box::pin(drive::run(
        &wire::client().unwrap(),
        &conn,
        &events,
        &turn,
        "instructions",
        "question",
        &[read_tool()],
        crate::workbench::turn_loop::ModelClock::new(
            std::time::Duration::from_secs(1),
            std::time::Duration::from_secs(60),
        ),
        receiver,
    ))
    .await;
    assert_eq!(result, Ok(()));
    assert_eq!(server.await.unwrap().len(), 2);
}

#[tokio::test]
async fn a_tool_past_the_host_allowance_ends_the_turn_in_plain_words() {
    let (endpoint, server) = scripted_server(vec![(
        "200 OK",
        scripted_reply(&[("scripted_read", r#"{"path":"a.tex"}"#)]),
    )])
    .await;
    let mut conn = connection(Provider::Local);
    conn.endpoint = endpoint;
    let (_store, _session, turn) = scripted_turn("host-limit");
    let (_cancel, receiver) = watch::channel(false);
    let events = super::super::super::turn_loop::RecordedEvents::default();
    let error = Box::pin(drive::run(
        &wire::client().unwrap(),
        &conn,
        &events,
        &turn,
        "instructions",
        "question",
        &[read_tool()],
        crate::workbench::turn_loop::ModelClock::new(
            std::time::Duration::from_secs(30),
            std::time::Duration::ZERO,
        ),
        receiver,
    ))
    .await
    .unwrap_err();
    assert!(error.contains("4 hours"), "{error}");
    server.await.unwrap();
}
