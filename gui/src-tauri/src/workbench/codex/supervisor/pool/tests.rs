//! Each conversation's App Server belongs to that conversation alone.

use super::super::{AppServerClient, InitializeResult};
use super::*;

/// A connected App Server with this epoch, and the peer that keeps it open.
fn server(epoch: u64) -> (Arc<AppServerSupervisor>, tokio::io::DuplexStream) {
    let (ours, peer) = tokio::io::duplex(4096);
    let (read, write) = tokio::io::split(ours);
    let supervisor = AppServerSupervisor::from_test_client(
        epoch,
        AppServerClient::from_io(epoch, read, write),
        InitializeResult {
            user_agent: "codex_cli_rs/0.147.0".to_string(),
            platform_family: "unix".to_string(),
            platform_os: "macos".to_string(),
            codex_home: String::new(),
        },
    );
    (Arc::new(supervisor), peer)
}

#[tokio::test]
async fn each_conversation_answers_only_on_its_own_connection() {
    let manager = SupervisorManager::default();
    let (shared, _shared_peer) = server(40);
    let (first, _first_peer) = server(41);
    let (second, _second_peer) = server(42);
    manager.install(shared).await;
    manager.install_for("conversation-a", first);
    manager.install_for("conversation-b", second);

    assert_eq!(
        manager
            .existing_for("conversation-a")
            .unwrap()
            .status()
            .epoch,
        41
    );
    assert_eq!(
        manager
            .existing_for("conversation-b")
            .unwrap()
            .status()
            .epoch,
        42
    );
    assert!(manager.existing_for("conversation-c").is_none());
    assert_eq!(manager.for_epoch(42).await.unwrap().status().epoch, 42);
    assert_eq!(manager.for_epoch(40).await.unwrap().status().epoch, 40);
    assert!(manager.for_epoch(43).await.is_none());
    assert_eq!(manager.all().await.len(), 3);
}

#[tokio::test]
async fn an_unused_server_is_retired_and_a_busy_or_recent_one_is_kept() {
    let manager = SupervisorManager::default();
    let (idle, _idle_peer) = server(51);
    let (busy, _busy_peer) = server(52);
    let (recent, _recent_peer) = server(53);
    manager.install_for("idle", idle);
    manager.install_for("busy", busy);
    manager.install_for("recent", recent);
    for session in ["idle", "busy"] {
        manager.age_for(session, Duration::from_secs(600));
    }
    let retired = manager.take_idle(Duration::from_secs(300), |session, epoch| {
        assert_eq!(
            (session == "busy"),
            epoch == 52,
            "busy is asked with the conversation and its own epoch"
        );
        session == "busy"
    });
    let epochs: Vec<u64> = retired.iter().map(|found| found.status().epoch).collect();
    assert_eq!(epochs, [51]);
    assert!(manager.existing_for("idle").is_none());
    assert!(manager.existing_for("busy").is_some());
    assert!(manager.existing_for("recent").is_some());
    // A busy conversation counts as used, so the next pass keeps it too.
    assert!(manager
        .take_idle(Duration::from_secs(300), |_, _| false)
        .is_empty());
}

#[tokio::test]
async fn a_disconnected_server_is_retired_whatever_its_age() {
    let manager = SupervisorManager::default();
    let (lost, peer) = server(61);
    manager.install_for("lost", lost.clone());
    drop(peer);
    lost.shutdown().await;
    assert!(manager.existing_for("lost").is_none());
    let retired = manager.take_idle(Duration::from_secs(300), |_, _| false);
    assert_eq!(retired.len(), 1);
    assert!(manager.all().await.is_empty());
}

#[tokio::test]
async fn shutdown_stops_every_conversations_server() {
    let manager = SupervisorManager::default();
    let (shared, _shared_peer) = server(70);
    let (first, _first_peer) = server(71);
    let (second, _second_peer) = server(72);
    manager.install(shared.clone()).await;
    manager.install_for("first", first.clone());
    manager.install_for("second", second.clone());
    manager.shutdown().await;
    assert!(manager.all().await.is_empty());
    for stopped in [shared, first, second] {
        assert!(!stopped.status().connected);
    }
}
