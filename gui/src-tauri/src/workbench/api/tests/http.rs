//! Requests over HTTP: credentials, silence, redirects and streaming.
use super::*;

#[tokio::test]
async fn a_slow_model_keeps_going_while_its_reply_keeps_arriving() {
    use std::time::Duration;
    let word = |text: &str| sse(&[json!({"choices":[{"delta":{"content":text}}]})]);
    let mut chunks: Vec<String> = (0..8).map(|_| word("word ")).collect();
    chunks.push(sse(&[
        json!({"choices":[{"delta":{},"finish_reason":"stop"}]}),
    ]));
    chunks.push("data: [DONE]\n\n".into());
    let mut conn = connection(Provider::Local);
    // The whole reply takes about 1.5 seconds, three times the silence limit.
    let pause = Duration::from_millis(150);
    conn.endpoint = trickling_server(chunks, pause, Duration::ZERO).await;
    let client = wire::client_with_silence(Duration::from_millis(500)).unwrap();
    let mut text = String::new();
    let mut body = wire::body(&conn, "instructions", &[], &[]);
    wire::exchange(
        &client,
        &conn,
        &mut body,
        Some(&mut |delta: &str| text.push_str(delta)),
    )
    .await
    .unwrap();
    assert_eq!(text, "word ".repeat(8));
}

#[tokio::test]
async fn a_silent_model_is_reported_as_silent_and_not_as_a_dropped_connection() {
    use std::time::Duration;
    let first = sse(&[json!({"choices":[{"delta":{"content":"word "}}]})]);
    let mut conn = connection(Provider::Local);
    let pause = Duration::from_millis(50);
    conn.endpoint = trickling_server(vec![first], pause, Duration::from_secs(5)).await;
    let client = wire::client_with_silence(Duration::from_millis(300)).unwrap();
    let mut body = wire::body(&conn, "instructions", &[], &[]);
    let error = wire::exchange(&client, &conn, &mut body, Some(&mut |_: &str| ()))
        .await
        .unwrap_err();
    assert!(error.contains("sent nothing for 10 minutes"), "{error}");
}

#[tokio::test]
async fn http_transport_uses_selected_auth_and_never_retries_errors() {
    for provider in [
        Provider::OpenAi,
        Provider::Local,
        Provider::Anthropic,
        Provider::Google,
    ] {
        let (endpoint, task) = server("200 OK", "{\"ok\":true}".into()).await;
        let mut connection = connection(provider);
        connection.endpoint = endpoint;
        let response = wire::request(
            &wire::client().unwrap(),
            &connection,
            &json!({"test":"prompt"}),
        )
        .await
        .unwrap();
        assert_eq!(response["ok"], true);
        let request = task.await.unwrap().to_ascii_lowercase();
        assert!(request.contains(match provider {
            Provider::Anthropic => "x-api-key: test-key",
            Provider::Google => "x-goog-api-key: test-key",
            _ => "authorization: bearer test-key",
        }));
        assert!(request.contains("prompt"));
    }
    let (endpoint, task) = server("429 Too Many Requests", "secret provider error".into()).await;
    let mut connection = connection(Provider::Local);
    connection.endpoint = endpoint;
    let error = wire::request(&wire::client().unwrap(), &connection, &json!({}))
        .await
        .unwrap_err();
    assert!(error.contains("429"));
    assert!(!error.contains("secret"));
    task.await.unwrap();
}

#[tokio::test]
async fn cancellation_drops_inflight_work_without_waiting_for_the_server() {
    struct Guard(std::sync::Arc<std::sync::atomic::AtomicBool>);
    impl Drop for Guard {
        fn drop(&mut self) {
            self.0.store(true, Ordering::SeqCst);
        }
    }
    let dropped = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let guard = Guard(dropped.clone());
    let (cancel, receiver) = watch::channel(false);
    let (started, ready) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(drive::cancellable(
        async move {
            let _guard = guard;
            let _ = started.send(());
            std::future::pending::<()>().await;
            Ok::<_, String>(())
        },
        receiver,
    ));
    ready.await.unwrap();
    cancel.send(true).unwrap();
    assert_eq!(
        tokio::time::timeout(std::time::Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err(),
        "interrupted"
    );
    assert!(dropped.load(Ordering::SeqCst));
}

#[tokio::test]
async fn connection_uses_only_selected_credentials_and_validates_custom_urls() {
    let settings = crate::settings::Settings {
        openai_api_key: "openai-key".into(),
        anthropic_api_key: "anthropic-key".into(),
        google_api_key: "google-key".into(),
        local_api_key: String::new(),
        local_base_url: "http://127.0.0.1:9999/v1/".into(),
        ..Default::default()
    };
    for (provider, key) in [
        (Provider::OpenAi, "openai-key"),
        (Provider::Anthropic, "anthropic-key"),
        (Provider::Google, "google-key"),
        (Provider::Local, ""),
    ] {
        let connection =
            crate::model_catalog::api_connection(provider, Some("model"), None, &settings)
                .await
                .unwrap();
        assert_eq!(connection.key, key);
        if provider == Provider::Local {
            assert_eq!(
                connection.endpoint,
                "http://127.0.0.1:9999/v1/chat/completions"
            );
        }
        if provider == Provider::Google {
            assert!(connection
                .endpoint
                .ends_with("models/model:generateContent"));
        }
    }
    for url in [
        "http://remote.example/v1",
        "https://user:password@example.com/v1",
        "https://example.com/v1?key=secret",
    ] {
        let mut settings = settings.clone();
        settings.local_base_url = url.into();
        assert!(crate::model_catalog::api_connection(
            Provider::Local,
            Some("model"),
            None,
            &settings
        )
        .await
        .is_err());
    }
    assert!(crate::model_catalog::api_connection(
        Provider::OpenAi,
        Some("model"),
        None,
        &Default::default()
    )
    .await
    .is_err());
    assert!(crate::model_catalog::api_connection(
        Provider::Google,
        Some("model"),
        Some("high"),
        &settings
    )
    .await
    .is_err());
}

#[tokio::test]
async fn transport_bounds_payloads_and_rejects_redirects() {
    let client = wire::client().unwrap();
    let mut connection = connection(Provider::Local);
    let too_large = json!({"text":"x".repeat(wire::MAX_BODY)});
    assert!(wire::request(&client, &connection, &too_large)
        .await
        .unwrap_err()
        .contains("8 MB request"));
    let (endpoint, task) = server(
        "302 Found\r\nLocation: http://127.0.0.1:1/other",
        String::new(),
    )
    .await;
    connection.endpoint = endpoint;
    assert!(wire::request(&client, &connection, &json!({}))
        .await
        .unwrap_err()
        .contains("302"));
    task.await.unwrap();
    let (endpoint, task) = server("200 OK", "x".repeat(wire::MAX_BODY + 1)).await;
    connection.endpoint = endpoint;
    assert!(wire::request(&client, &connection, &json!({}))
        .await
        .unwrap_err()
        .contains("exceeded 8 MB"));
    task.await.unwrap();
}

#[tokio::test]
async fn streaming_http_requests_and_json_fallback_use_one_exchange() {
    for provider in [
        Provider::OpenAi,
        Provider::Local,
        Provider::Anthropic,
        Provider::Google,
    ] {
        let event = match provider {
            Provider::Anthropic => "data: {\"type\":\"message_stop\"}\n\n",
            Provider::Google => "data: {\"candidates\":[{\"finishReason\":\"STOP\"}]}\n\n",
            Provider::OpenAi => "data: {\"type\":\"response.completed\",\"response\":{\"status\":\"completed\"}}\n\n",
            Provider::Local => "data: [DONE]\n\n",
        };
        let (endpoint, server) =
            server_with_type("200 OK", event.into(), "text/event-stream; charset=utf-8").await;
        let mut conn = connection(provider);
        conn.endpoint = endpoint.replace(
            "/v1/chat/completions",
            "/v1beta/models/test:generateContent",
        );
        wire::exchange(
            &wire::client().unwrap(),
            &conn,
            &mut json!({}),
            Some(&mut |_| {}),
        )
        .await
        .unwrap();
        let request = server.await.unwrap();
        let body: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        if provider == Provider::Google {
            assert!(request.contains(":streamGenerateContent?alt=sse"));
            assert!(body.get("stream").is_none());
        } else {
            assert_eq!(body["stream"], true);
        }
    }
    let (endpoint,server)=server("200 OK",json!({"choices":[{"message":{"role":"assistant","content":"complete"},"finish_reason":"stop"}]}).to_string()).await;
    let mut conn = connection(Provider::Local);
    conn.endpoint = endpoint;
    let value = wire::exchange(
        &wire::client().unwrap(),
        &conn,
        &mut json!({}),
        Some(&mut |_| {}),
    )
    .await
    .unwrap();
    assert_eq!(
        wire::parse(Provider::Local, value).unwrap().text,
        "complete"
    );
    server.await.unwrap();
}
