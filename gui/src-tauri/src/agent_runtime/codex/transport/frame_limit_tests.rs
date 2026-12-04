//! An oversized response fails only its own request.
use super::*;
use tokio::io::AsyncBufReadExt as _;

#[tokio::test]
async fn an_oversized_response_fails_only_its_request() {
    let (client_io, server_io) = tokio::io::duplex(64 * 1024);
    let (client_reader, client_writer) = tokio::io::split(client_io);
    let client = AppServerClient::from_io_with_limit(3, client_reader, client_writer, 1024);
    let mut events = client.subscribe();
    let (server_reader, mut server_writer) = tokio::io::split(server_io);
    let server = tokio::spawn(async move {
        let mut reader = BufReader::new(server_reader);
        let mut ids = Vec::new();
        let mut line = String::new();
        while ids.len() < 2 && reader.read_line(&mut line).await.unwrap() > 0 {
            let request: Value = serde_json::from_str(&line).unwrap();
            ids.push(request["id"].clone());
            line.clear();
        }
        let large = json!({"id":ids[0],"result":{"data":"x".repeat(4096)}});
        let small = json!({"id":ids[1],"result":{"data":"ok"}});
        let event = json!({"method":"simulator/progress","params":{"index":1}});
        for frame in [large, small, event] {
            server_writer
                .write_all(format!("{frame}\n").as_bytes())
                .await
                .unwrap();
        }
        server_writer
    });
    let (first, second) = tokio::join!(
        client.request("thread/turns/list", json!({}), Duration::from_secs(5)),
        client.request("thread/turns/list", json!({}), Duration::from_secs(5)),
    );
    let _server_writer = server.await.unwrap();
    let error = first.unwrap_err();
    assert_eq!(error.code, FRAME_TOO_LARGE);
    assert!(!error.retryable);
    assert_eq!(second.unwrap()["data"], "ok");
    let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
        .await
        .unwrap()
        .unwrap();
    assert!(!matches!(event, NormalizedEvent::ConnectionClosed { .. }));
    assert!(!client.is_closed());
}

#[test]
fn only_a_response_prefix_names_a_request() {
    assert_eq!(
        truncated_response_id(r#"{"id":12,"result":{"data":"#),
        Some(12)
    );
    assert_eq!(
        truncated_response_id(r#"{"id":7,"error":{"code":"#),
        Some(7)
    );
    // A server request has an id too, but its owner needs the whole frame.
    assert_eq!(
        truncated_response_id(r#"{"id":3,"method":"item/tool/call""#),
        None
    );
    assert_eq!(truncated_response_id(r#"{"id":"tool-1","result":"#), None);
    assert_eq!(truncated_response_id(r#"{"method":"turn/started""#), None);
    assert_eq!(truncated_response_id(r#"{"id":"#), None);
}
