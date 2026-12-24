use serde::Serialize;
use std::path::{Path, PathBuf};

pub type Result<T> = std::result::Result<T, String>;
/// Preference holding the last time the coordinator saw an action in progress.
pub const HEARTBEAT: &str = "heartbeat";
/// What reading an automation that is gone says. The Automations page closes
/// its details on it.
pub const DELETED: &str = "This automation was deleted.";
/// How long a record that failed its turn waits, so it can't crowd out the rest.
pub const RECORD_RETRY_SECS: i64 = 60;
pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
pub fn is_operation(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("OS random source unavailable");
    bytes.iter().map(|v| format!("{v:02x}")).collect()
}
pub fn hash(value: &impl Serialize) -> Result<String> {
    use sha2::{Digest, Sha256};
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(value).map_err(err)?)
    ))
}
pub fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
mod automations;
mod chains;
mod damaged;
mod group_clocks;
mod notices;
mod receipts;
mod records;
mod runs;
mod schedule_events;
mod schedules;
mod signals;
pub use automations::{AutomationFilters, AutomationSummary};
pub use notices::OwedNotice;
pub(super) use receipts::retry_event;
pub use records::{
    AfterFailure, BlockingRun, Event, LastRun, Schedule, ScheduleView, Scope, Summary, TaskRun,
};
pub(crate) use runs::insert_run;

#[derive(Debug, Clone)]
pub struct Store {
    pub root: PathBuf,
    /// First instant at which this coordinator can observe file edits.
    pub(super) opened_ms: u64,
}
impl Store {
    pub fn default_root() -> Result<PathBuf> {
        #[cfg(feature = "e2e")]
        if let Some(root) = std::env::var_os("PIPELINE_E2E_TASK_ROOT") {
            return Ok(PathBuf::from(root));
        }
        Ok(crate::storage::data_root()?.join("orchestration"))
    }
    pub fn open(root: &Path) -> Result<Self> {
        std::fs::create_dir_all(root).map_err(err)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o700)).map_err(err)?;
        }
        let store = Self {
            root: root.into(),
            opened_ms: chrono::Utc::now().timestamp_millis().max(0) as u64,
        };
        let c = store.connection()?;
        let version: i64 = c
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .map_err(err)?;
        if version > 5 {
            return Err("Task store was written by a newer Pipeline version".into());
        }
        if version == 0 {
            c.execute_batch("BEGIN IMMEDIATE;
            CREATE TABLE runs(id TEXT PRIMARY KEY, operation TEXT UNIQUE NOT NULL, fingerprint TEXT NOT NULL, revision INTEGER NOT NULL, state TEXT NOT NULL, session_id TEXT, schedule_id TEXT, due_at INTEGER, updated_at INTEGER NOT NULL, body TEXT NOT NULL);
            CREATE INDEX run_ready ON runs(state,due_at); CREATE INDEX run_session ON runs(session_id,updated_at DESC); CREATE INDEX run_schedule ON runs(schedule_id,state);
            CREATE TABLE events(sequence INTEGER PRIMARY KEY AUTOINCREMENT,run_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,at INTEGER NOT NULL,kind TEXT NOT NULL,detail TEXT NOT NULL);
            CREATE INDEX event_run ON events(run_id,sequence);
            CREATE TABLE schedules(id TEXT PRIMARY KEY,revision INTEGER NOT NULL,enabled INTEGER NOT NULL,next_due_at INTEGER,body TEXT NOT NULL);
            CREATE INDEX schedule_due ON schedules(enabled,next_due_at);
            CREATE TABLE occurrences(schedule_id TEXT NOT NULL,activation INTEGER NOT NULL,at INTEGER NOT NULL,run_id TEXT,disposition TEXT NOT NULL,PRIMARY KEY(schedule_id,activation,at));
            CREATE TABLE signals(id TEXT PRIMARY KEY,run_id TEXT NOT NULL REFERENCES runs(id),address TEXT NOT NULL,body TEXT NOT NULL,consumed INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE chains(id TEXT PRIMARY KEY,body TEXT NOT NULL);
            CREATE TABLE preferences(key TEXT PRIMARY KEY,value TEXT NOT NULL);
            PRAGMA user_version=1; COMMIT;").map_err(err)?;
        }
        if version < 2 {
            if version == 1 {
                let backup = root.join("tasks-before-missions-v2.sqlite3");
                if !backup.exists() {
                    c.backup(
                        rusqlite::MAIN_DB,
                        &backup,
                        None::<fn(rusqlite::backup::Progress)>,
                    )
                    .map_err(err)?;
                }
            }
            c.execute_batch(include_str!("missions/schema.sql"))
                .map_err(err)?;
        }
        if version < 3 {
            if version > 0 {
                let backup = root.join("tasks-before-discovery-v3.sqlite3");
                if !backup.exists() {
                    c.backup(
                        rusqlite::MAIN_DB,
                        &backup,
                        None::<fn(rusqlite::backup::Progress)>,
                    )
                    .map_err(err)?;
                }
            }
            c.execute_batch(include_str!("discovery/schema.sql"))
                .map_err(err)?;
        }
        if version < 4 {
            if version > 0 {
                let backup = root.join("tasks-before-repair-v4.sqlite3");
                if !backup.exists() {
                    c.backup(
                        rusqlite::MAIN_DB,
                        &backup,
                        None::<fn(rusqlite::backup::Progress)>,
                    )
                    .map_err(err)?;
                }
            }
            c.execute_batch("BEGIN IMMEDIATE; CREATE TABLE damaged_records(kind TEXT NOT NULL,id TEXT NOT NULL,diagnostic TEXT NOT NULL,PRIMARY KEY(kind,id)); PRAGMA user_version=4; COMMIT;").map_err(err)?;
        }
        if version < 5 {
            if version > 0 {
                let backup = root.join("tasks-before-usage-v5.sqlite3");
                if !backup.exists() {
                    c.backup(
                        rusqlite::MAIN_DB,
                        &backup,
                        None::<fn(rusqlite::backup::Progress)>,
                    )
                    .map_err(err)?;
                }
            }
            c.execute_batch("BEGIN IMMEDIATE;
                CREATE TABLE usage_calls(id INTEGER PRIMARY KEY,task_id TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,owner_id TEXT NOT NULL,address TEXT NOT NULL,operation TEXT NOT NULL,class TEXT NOT NULL,charge INTEGER,settled INTEGER NOT NULL DEFAULT 0,input_tokens INTEGER,output_tokens INTEGER);
                CREATE INDEX usage_owner ON usage_calls(owner_id);
                CREATE INDEX usage_task ON usage_calls(task_id);
                PRAGMA user_version=5; COMMIT;").map_err(err)?;
        }
        // Newest-first list pages stop at their limit through these instead of
        // sorting every record, and deleting a run finds its signals. Indexes
        // only add read paths, so they carry no schema version: builds that
        // refuse a newer version still open this store.
        c.execute_batch(
            "CREATE INDEX IF NOT EXISTS run_updated ON runs(updated_at DESC,id);
            CREATE INDEX IF NOT EXISTS mission_updated ON missions(updated_at DESC,id);
            CREATE INDEX IF NOT EXISTS discovery_updated ON discovery_runs(updated_at DESC,id);
            CREATE INDEX IF NOT EXISTS signal_run ON signals(run_id);",
        )
        .map_err(err)?;
        // The coordinator checks run deadlines on every pass; this keeps it
        // from parsing every active run's full body each time.
        c.execute_batch(&format!(
            "CREATE INDEX IF NOT EXISTS run_active_deadline ON runs({},state) WHERE state IN ('queued','running','waiting');",
            runs::RUN_DEADLINE
        ))
        .map_err(err)?;
        Ok(store)
    }
    pub fn connection(&self) -> Result<rusqlite::Connection> {
        let c = rusqlite::Connection::open(self.root.join("tasks.sqlite3")).map_err(err)?;
        c.busy_timeout(std::time::Duration::from_secs(5))
            .map_err(err)?;
        c.pragma_update(None, "foreign_keys", true).map_err(err)?;
        c.pragma_update(None, "journal_mode", "WAL").map_err(err)?;
        Ok(c)
    }
    /// Keeps `connection` open between operations until shutdown.
    pub(crate) fn hold_idle_connection(connection: rusqlite::Connection) {
        *IDLE_CONNECTION
            .lock()
            .unwrap_or_else(|error| error.into_inner()) = Some(connection);
    }
    /// Lets the last close fold the log into the database, so `tasks.sqlite3`
    /// is complete on its own whenever the app is not running.
    pub(crate) fn close_idle_connection() {
        IDLE_CONNECTION
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
    }
}

/// Held open while this process owns task execution. When its last connection
/// closes, SQLite folds the write-ahead log into the database and deletes it,
/// which would otherwise happen after nearly every operation. Commits stay
/// exactly as durable.
static IDLE_CONNECTION: std::sync::Mutex<Option<rusqlite::Connection>> =
    std::sync::Mutex::new(None);

#[cfg(test)]
mod idle_connection_tests {
    use super::Store;

    #[test]
    fn the_held_connection_keeps_the_log_until_it_closes() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path()).unwrap();
        let wal = root.path().join("tasks.sqlite3-wal");
        assert!(!wal.exists());
        Store::hold_idle_connection(store.connection().unwrap());
        store
            .connection()
            .unwrap()
            .execute("INSERT INTO preferences(key,value) VALUES('held','1')", [])
            .unwrap();
        assert!(wal.exists());
        Store::close_idle_connection();
        assert!(!wal.exists());
        let value: String = store
            .connection()
            .unwrap()
            .query_row("SELECT value FROM preferences WHERE key='held'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(value, "1");
    }
}
