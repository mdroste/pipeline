use crate::agent_runtime::codex::chatgpt;
use crate::agent_runtime::codex::session::{private_directory, private_write, NativeSession};
use crate::agent_runtime::codex::AccountState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::{Mutex, RwLock};

pub(super) const PROFILE: &str = "pipeline-workflow-host-tools";
static EPOCH: AtomicU64 = AtomicU64::new(1);
static CONNECTION: OnceLock<Mutex<Option<Arc<Connection>>>> = OnceLock::new();

pub(super) struct Connection {
    pub native: NativeSession,
    pub home: PathBuf,
    pub cwd: PathBuf,
    pub attempts: PathBuf,
    pub activity: Arc<RwLock<()>>,
    pub(super) recovery: Mutex<Vec<super::journal::UnresolvedAttempt>>,
    /// Settled receipts' native threads still to delete after startup.
    pub(super) stale_threads: Mutex<Vec<super::journal::StaleThread>>,
    pub account: Option<Arc<chatgpt::ChatgptAccount>>,
    _lock: std::fs::File,
}

pub(super) fn config(launcher: &Path) -> Result<String, String> {
    // JSON string escaping is also valid for these TOML basic strings.
    let launcher = serde_json::to_string(&launcher.to_string_lossy()).unwrap();
    let platform = crate::agent_runtime::codex::process::platform_config();
    let (provider, provider_tables) = chatgpt::provider_config()?;
    Ok(format!(
        r#"{platform}{provider}cli_auth_credentials_store = "ephemeral"
project_doc_max_bytes = 0
web_search = "disabled"
default_permissions = "{PROFILE}"
[features]
shell_tool = false
multi_agent = false
multi_agent_v2 = false
hooks = false
apps = false
remote_plugin = false
plugins = false
plugin_hooks = false
recommended_plugins = false
view_image = false
image_generation = false
skip_host_skill_discovery = true
[agents]
enabled = false
[permissions.{PROFILE}]
description = "Workflow tools are executed by Pipeline within each invocation's artifact view"
[permissions.{PROFILE}.filesystem]
":minimal" = "read"
{launcher} = "read"
[permissions.{PROFILE}.network]
enabled = false
{provider_tables}"#
    ))
}

impl Connection {
    #[cfg(test)]
    pub(super) fn simulated(
        root: &Path,
        client: crate::agent_runtime::codex::AppServerClient,
    ) -> Arc<Self> {
        let home = root.join("codex");
        let cwd = root.join("empty");
        let attempts = root.join("attempts");
        for path in [&home, &cwd, &attempts] {
            private_directory(path).unwrap();
        }
        Arc::new(Self {
            native: NativeSession::simulated(client),
            home,
            cwd,
            attempts,
            activity: Arc::new(RwLock::new(())),
            recovery: Mutex::new(Vec::new()),
            stale_threads: Mutex::new(Vec::new()),
            account: None,
            _lock: std::fs::File::create(root.join("runtime.lock")).unwrap(),
        })
    }

    pub async fn launch(root: PathBuf) -> Result<Arc<Self>, String> {
        let prepared = tokio::task::spawn_blocking(move || {
            private_directory(&root)?;
            let lock_path = root.join("runtime.lock");
            let mut options = std::fs::OpenOptions::new();
            options.create(true).read(true).write(true).truncate(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
            }
            let lock = options.open(lock_path).map_err(|e| e.to_string())?;
            lock.try_lock().map_err(|_| {
                "The ChatGPT connection for reviews is in use by another Pipeline process"
                    .to_string()
            })?;
            let home = root.join("codex");
            let cwd = root.join("empty");
            let attempts = root.join("attempts");
            for path in [&home, &cwd, &attempts] {
                private_directory(path)?;
            }
            let resolved = crate::deps::resolve_command("codex").ok_or("Codex is not installed")?;
            let launcher = resolved.canonical_program()?;
            private_write(&home.join("config.toml"), config(&launcher)?.as_bytes())?;
            let startup = super::journal::startup(&attempts)?;
            Ok::<_, String>((home, cwd, attempts, lock, startup, resolved))
        })
        .await
        .map_err(|e| e.to_string())??;
        let (home, cwd, attempts, lock, startup, resolved) = prepared;
        let native = NativeSession::launch_resolved(
            &resolved,
            &home,
            &cwd,
            EPOCH.fetch_add(1, Ordering::Relaxed),
            chatgpt::provider::CLIENT_NAME,
            chatgpt::provider::CLIENT_TITLE,
            &[],
        )
        .await?;
        Ok(Arc::new(Self {
            native,
            home,
            cwd,
            attempts,
            activity: Arc::new(RwLock::new(())),
            recovery: Mutex::new(startup.unresolved),
            stale_threads: Mutex::new(startup.stale_threads),
            account: None,
            _lock: lock,
        }))
    }
}

pub(super) async fn connect() -> Result<Arc<Connection>, String> {
    connect_reporting().await.map(|(connection, _)| connection)
}

/// The live connection, if one is running. Never starts one.
async fn live_connection() -> Option<Arc<Connection>> {
    let slot = CONNECTION.get()?.lock().await;
    slot.as_ref()
        .filter(|connection| !connection.native.client.is_closed())
        .cloned()
}

fn workflows_root() -> Result<PathBuf, String> {
    Ok(dirs::home_dir()
        .ok_or("Cannot locate Pipeline home")?
        .join(".pipeline/providers/workflows"))
}

/// [`connect`], also saying whether this call started the connection.
async fn connect_reporting() -> Result<(Arc<Connection>, bool), String> {
    let mut slot = CONNECTION.get_or_init(|| Mutex::new(None)).lock().await;
    if let Some(connection) = slot.as_ref() {
        if !connection.native.client.is_closed() {
            return Ok((connection.clone(), false));
        }
        if Arc::strong_count(connection) > 1 {
            return Err("[codex-outcome-unknown] The previous ChatGPT connection for reviews is still finishing. Try again after its calls stop.".into());
        }
        connection.native.shutdown().await;
    }
    slot.take();
    let root = workflows_root()?;
    let account = chatgpt::connect().await?;
    let mut connection = Connection::launch(root).await?;
    account.attach(&connection.native.client).await;
    Arc::get_mut(&mut connection)
        .ok_or("New Review connection has unexpected owners")?
        .account = Some(account);
    *slot = Some(connection.clone());
    tokio::spawn(forget_stale_threads(connection.clone()));
    Ok((connection, true))
}

/// The connection a recovery action runs on. `epoch` is the one the shown
/// status came from; `None` means the status was read from disk with no live
/// connection, which is only still true if this action started it.
async fn connect_for_action(epoch: Option<u64>) -> Result<Arc<Connection>, String> {
    let (connection, started) = connect_reporting().await?;
    match epoch {
        Some(epoch) if connection.native.client.epoch() == epoch => Ok(connection),
        None if started => Ok(connection),
        _ => Err("The ChatGPT connection for reviews changed. Refresh its status.".into()),
    }
}

/// Delete the native threads of settled receipts that still have one: calls
/// from before threads were deleted, calls whose delete failed, and receipts
/// pruned at this startup. Best-effort; a receipt that is kept and whose
/// delete fails is tried again at the next startup.
pub(super) async fn forget_stale_threads(c: Arc<Connection>) {
    let stale = std::mem::take(&mut *c.stale_threads.lock().await);
    for thread in stale {
        match super::attempt::delete_thread(&c, &thread.thread_id).await {
            Ok(_) => {
                let receipt = thread.receipt;
                let _ = tokio::task::spawn_blocking(move || {
                    super::journal::mark_thread_deleted(&receipt)
                })
                .await;
            }
            // The server refused this thread; try the others.
            Err(error) if error.rpc_code.is_some() => {}
            // The connection is failing; stop until the next startup.
            Err(_) => break,
        }
    }
}

pub async fn shutdown() {
    if let Some(slot) = CONNECTION.get() {
        if let Some(connection) = slot.lock().await.take() {
            connection.native.shutdown().await;
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionStatus {
    pub account: AccountState,
    pub version: String,
    pub epoch: u64,
    pub home: String,
    pub login_in_progress: bool,
    pub unresolved_attempts: Vec<super::journal::UnresolvedAttempt>,
}

/// What Settings shows: attempts waiting for a saved-result check. Reading it
/// never starts Codex. Without a live connection the list comes from the
/// receipts on disk and `epoch` is `None`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryStatus {
    pub epoch: Option<u64>,
    pub unresolved_attempts: Vec<super::journal::UnresolvedAttempt>,
}

#[tauri::command]
pub async fn workflow_codex_status() -> Result<RecoveryStatus, String> {
    if let Some(c) = live_connection().await {
        return Ok(RecoveryStatus {
            epoch: Some(c.native.client.epoch()),
            unresolved_attempts: c.recovery.lock().await.clone(),
        });
    }
    let attempts = workflows_root()?.join("attempts");
    let unresolved_attempts =
        tokio::task::spawn_blocking(move || super::journal::list_unresolved(&attempts))
            .await
            .map_err(|e| e.to_string())??;
    Ok(RecoveryStatus {
        epoch: None,
        unresolved_attempts,
    })
}

/// The run preflight's check, which needs a live handshake: it starts the
/// connection and reads the account.
pub async fn workflow_codex_connection_status() -> Result<ConnectionStatus, String> {
    let c = connect().await?;
    let shared = chatgpt::connect().await?.status(false).await?;
    let account = shared.account;
    let login_in_progress = shared.login_in_progress;
    let unresolved_attempts = c.recovery.lock().await.clone();
    Ok(ConnectionStatus {
        unresolved_attempts,
        login_in_progress,
        account,
        version: c.native.version.clone(),
        epoch: c.native.client.epoch(),
        home: c.home.display().to_string(),
    })
}

/// Explicit user acknowledgement; never called from an automatic retry path.
#[tauri::command]
pub async fn workflow_codex_acknowledge_attempt(
    id: String,
    epoch: Option<u64>,
) -> Result<(), String> {
    let c = connect_for_action(epoch).await?;
    let _permit = c
        .activity
        .try_write()
        .map_err(|_| "Wait for active Workflow calls and sign-in to finish")?;
    let mut recovery = c.recovery.lock().await;
    if !recovery.iter().any(|attempt| attempt.id == id) {
        return Err("This attempt does not require acknowledgement".into());
    }
    super::journal::acknowledge(&c.attempts, &id)?;
    recovery.retain(|attempt| attempt.id != id);
    Ok(())
}

#[tauri::command]
pub async fn workflow_codex_reconcile_attempt(
    id: String,
    epoch: Option<u64>,
) -> Result<serde_json::Value, String> {
    let c = connect_for_action(epoch).await?;
    reconcile(&c, &id).await
}

/// Shows a saved attempt receipt in the file manager. It takes the attempt's
/// identity, not a path, and needs no live connection.
#[tauri::command]
pub async fn workflow_codex_reveal_attempt(id: String) -> Result<(), String> {
    let attempts = workflows_root()?.join("attempts");
    tokio::task::spawn_blocking(move || {
        let path = super::journal::record_path(&attempts, &id)?;
        crate::file_viewer::reveal(&path)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Read the attempt's turn back from its thread (never a new turn). A turn
/// that finished, however it ended, settles the receipt and leaves the
/// recovery list; one still running stays for another check.
pub(super) async fn reconcile(c: &Connection, id: &str) -> Result<serde_json::Value, String> {
    use serde_json::json;
    // Exclusive, like acknowledgement: no call may start while the list the
    // user acts on is being changed.
    let _permit = c
        .activity
        .try_write()
        .map_err(|_| "Wait for active Workflow calls and sign-in to finish")?;
    let mut recovery = c.recovery.lock().await;
    if !recovery.iter().any(|attempt| attempt.id == id) {
        return Err("This attempt does not require reconciliation".into());
    }
    super::journal::validate_id(id)?;
    let path = c.attempts.join(format!("{id}.json"));
    let mut record = super::journal::read(&path)?;
    if super::attempt::is_ephemeral(&record) {
        return Err("This reviewer shared one copy of the document with others, so ChatGPT kept no record of its call to check. Choose Continue without it to run reviews again.".into());
    }
    let thread = record["thread_id"]
        .as_str()
        .ok_or("Submission identity was not received; its result cannot be confirmed")?
        .to_string();
    let snapshot = c
        .native
        .client
        .request(
            "thread/read",
            json!({"threadId":thread,"includeTurns":true}),
            crate::agent_runtime::codex::DEFAULT_REQUEST_TIMEOUT,
        )
        .await
        .map_err(|e| e.to_string())?;
    // A missing turn acknowledgement must not be guessed from a different turn.
    let turn = record["turn_id"]
        .as_str()
        .ok_or("Turn identity was not received; its result cannot be confirmed")?;
    let found = snapshot["thread"]["turns"]
        .as_array()
        .and_then(|turns| turns.iter().find(|t| t["id"] == turn))
        .ok_or("The recorded turn is not available")?
        .clone();
    let resolved = matches!(
        found["status"].as_str(),
        Some("completed" | "failed" | "interrupted")
    );
    record["reconciliation"] = found.clone();
    record["reconciled_at"] = json!(chrono::Utc::now().to_rfc3339());
    if resolved {
        // The marker the cleanup task writes, which settles the receipt.
        record["cleanup"] = json!("terminal_reconciled");
    }
    private_write(
        &path,
        &serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?,
    )?;
    if resolved {
        recovery.retain(|attempt| attempt.id != id);
        // A settled receipt never reads its thread again.
        if super::attempt::delete_thread(c, &thread).await.is_ok() {
            let receipt = path.clone();
            let _ =
                tokio::task::spawn_blocking(move || super::journal::mark_thread_deleted(&receipt))
                    .await;
        }
    }
    let output = found["items"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|item| item["type"] == "agentMessage" && item["phase"] == "final_answer")
                .filter_map(|item| item["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .unwrap_or_default();
    Ok(
        json!({"status":found["status"],"resolved":resolved,"preview":output.chars().take(32000).collect::<String>(),"recordPath":path}),
    )
}
