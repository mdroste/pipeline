use super::*;
use std::time::Duration;
#[tokio::test]
async fn side_cleanup_never_closes_foreground_or_releases_account_early() {
    for completed in [false, true] {
        let (foreground, _foreground_peer) = tokio::io::duplex(4096);
        let (read, write) = tokio::io::split(foreground);
        let foreground = AppServerClient::from_io(1, read, write);
        let (side, _side_peer) = tokio::io::duplex(4096);
        let (read, write) = tokio::io::split(side);
        let side = Arc::new(NativeSession::simulated(AppServerClient::from_io(
            2, read, write,
        )));
        let account = Arc::new(tokio::sync::RwLock::new(()));
        let home = tempfile::tempdir().unwrap();
        let home_path = home.path().to_path_buf();
        let guard = SideAccountUse {
            permit: Some(account.clone().read_owned().await),
            native: side.clone(),
            completed,
            submitted: true,
            home: Some(home),
        };
        assert!(account.try_write().is_err());
        drop(guard);
        let _write = tokio::time::timeout(Duration::from_secs(2), account.write())
            .await
            .unwrap();
        assert!(side.client.is_closed());
        assert!(!foreground.is_closed());
        assert!(!home_path.exists());
    }
}

#[tokio::test]
async fn a_side_turn_refused_before_it_starts_stops_its_server_before_removing_its_home() {
    let (side, _side_peer) = tokio::io::duplex(4096);
    let (read, write) = tokio::io::split(side);
    let supervisor = AppServerSupervisor::from_test_client(
        3,
        AppServerClient::from_io(3, read, write),
        InitializeResult {
            user_agent: "codex_cli_rs/0.166.0".to_string(),
            platform_family: "windows".to_string(),
            platform_os: "windows".to_string(),
            codex_home: String::new(),
        },
    );
    let home = tempfile::tempdir().unwrap();
    let home_path = home.path().to_path_buf();
    let guard = SideAccountUse {
        permit: None,
        native: supervisor.native.clone(),
        completed: false,
        submitted: false,
        home: Some(home),
    };
    let request = SideTurnRequest {
        cwd: home_path.display().to_string(),
        permissions: "workbench-inspect".to_string(),
        developer_instructions: String::new(),
        text: String::new(),
        model: None,
        effort: None,
        timeout: Duration::from_secs(1),
    };
    let error = supervisor
        .run_owned_side_turn(request, Some(guard))
        .await
        .unwrap_err();
    assert!(
        error.message.contains("Side turn text"),
        "{}",
        error.message
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        while home_path.exists() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    // The home is only removed once the process it hosts has been stopped.
    assert!(supervisor.native.client.is_closed());
}
