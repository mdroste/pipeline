//! Idle connections to the default store, reused instead of reopened. Opening
//! one parses the whole schema each time; a reused one goes through the same
//! checks and settings as a new one, so refusals and pragmas stay the same.
//!
//! Only a database that a keeper connection holds open is pooled. The keeper
//! already keeps the file and its write-ahead log open between operations, so
//! idle connections beside it change nothing on disk. A connection goes back
//! only with no transaction or statement open, and at most `MAX_IDLE` wait:
//! a nested checkout opens another connection rather than waiting for one.

use rusqlite::Connection;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

const MAX_IDLE: usize = 4;

struct Pool {
    database: PathBuf,
    /// The file when pooling began. One replaced or removed underneath the
    /// keeper ends pooling, so new checkouts open whatever is at the path now.
    #[cfg(unix)]
    identity: Option<(u64, u64)>,
    idle: Vec<Connection>,
}

static POOLS: Mutex<Vec<Pool>> = Mutex::new(Vec::new());

fn pools() -> MutexGuard<'static, Vec<Pool>> {
    POOLS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Windows cannot delete or rename a file SQLite holds open, so only Unix
/// needs to look.
#[cfg(unix)]
fn identity(database: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt as _;
    std::fs::metadata(database)
        .ok()
        .map(|metadata| (metadata.dev(), metadata.ino()))
}

/// Starts pooling `database`. Call only while a keeper holds it open.
pub(super) fn enable(database: &Path) {
    let mut pools = pools();
    if !pools.iter().any(|pool| pool.database == database) {
        pools.push(Pool {
            database: database.to_path_buf(),
            #[cfg(unix)]
            identity: identity(database),
            idle: Vec::new(),
        });
    }
}

/// Stops all pooling and closes every idle connection, before the keepers close.
pub(super) fn disable_all() {
    let closed = std::mem::take(&mut *pools());
    drop(closed);
}

#[cfg(test)]
pub(super) fn disable(database: &Path) {
    let closed = {
        let mut pools = pools();
        let index = pools.iter().position(|pool| pool.database == database);
        index.map(|index| pools.swap_remove(index))
    };
    drop(closed);
}

#[cfg(test)]
pub(super) fn idle_count(database: &Path) -> Option<usize> {
    pools()
        .iter()
        .find(|pool| pool.database == database)
        .map(|pool| pool.idle.len())
}

/// An idle connection to `database`, if one waits, and whether this checkout
/// may go back to the pool when it ends.
pub(super) fn take(database: &Path) -> (Option<Connection>, bool) {
    #[cfg(unix)]
    let current = identity(database);
    let mut pools = pools();
    let Some(index) = pools.iter().position(|pool| pool.database == database) else {
        return (None, false);
    };
    #[cfg(unix)]
    if current.is_none() || current != pools[index].identity {
        let ended = pools.swap_remove(index);
        drop(pools);
        drop(ended);
        return (None, false);
    }
    (pools[index].idle.pop(), true)
}

fn give_back(database: &Path, connection: Connection) {
    let surplus = {
        let mut pools = pools();
        match pools.iter_mut().find(|pool| pool.database == database) {
            Some(pool) if pool.idle.len() < MAX_IDLE => {
                pool.idle.push(connection);
                None
            }
            _ => Some(connection),
        }
    };
    drop(surplus);
}

/// A checked-out connection. Ending it returns the connection to its pool when
/// it can be reused, and otherwise closes it as before.
pub(crate) struct PooledConnection {
    connection: Option<Connection>,
    pooled: Option<PathBuf>,
}

impl PooledConnection {
    pub(super) fn new(connection: Connection, pooled: Option<PathBuf>) -> Self {
        Self {
            connection: Some(connection),
            pooled,
        }
    }
}

impl Deref for PooledConnection {
    type Target = Connection;

    fn deref(&self) -> &Connection {
        self.connection
            .as_ref()
            .expect("a checked-out connection is present until it ends")
    }
}

impl DerefMut for PooledConnection {
    fn deref_mut(&mut self) -> &mut Connection {
        self.connection
            .as_mut()
            .expect("a checked-out connection is present until it ends")
    }
}

impl Drop for PooledConnection {
    fn drop(&mut self) {
        let (Some(connection), Some(database)) = (self.connection.take(), self.pooled.take())
        else {
            return;
        };
        // An open transaction or statement, or a panic mid-use, closes it.
        if std::thread::panicking() || !connection.is_autocommit() || connection.is_busy() {
            return;
        }
        give_back(&database, connection);
    }
}

#[cfg(test)]
mod tests {
    use super::{disable, enable, idle_count, MAX_IDLE};
    use crate::workbench::store::{connection_opens, Store, CURRENT_SCHEMA_VERSION};

    fn pooled_store() -> (tempfile::TempDir, Store, rusqlite::Connection) {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let keeper = store.connection().unwrap();
        enable(store.database_path());
        (temp, store, keeper)
    }

    #[test]
    fn an_ended_checkout_is_reused_and_still_counted() {
        let (_temp, store, _keeper) = pooled_store();
        let database = store.database_path().to_path_buf();
        assert_eq!(idle_count(&database), Some(0));
        let before = connection_opens();
        drop(store.pooled_connection().unwrap());
        assert_eq!(idle_count(&database), Some(1));
        let connection = store.pooled_connection().unwrap();
        assert_eq!(idle_count(&database), Some(0));
        assert_eq!(connection_opens() - before, 2);
        drop(connection);
        disable(&database);
        assert_eq!(idle_count(&database), None);
        drop(store.pooled_connection().unwrap());
        assert_eq!(idle_count(&database), None);
    }

    #[test]
    fn a_connection_with_an_open_transaction_is_closed_not_reused() {
        let (_temp, store, _keeper) = pooled_store();
        let database = store.database_path().to_path_buf();
        let connection = store.pooled_connection().unwrap();
        connection.execute_batch("BEGIN IMMEDIATE").unwrap();
        drop(connection);
        assert_eq!(idle_count(&database), Some(0));
        // The close rolled back, so the store is free for the next writer.
        let connection = store.pooled_connection().unwrap();
        connection.execute_batch("BEGIN IMMEDIATE; COMMIT").unwrap();
        drop(connection);
        assert_eq!(idle_count(&database), Some(1));
        disable(&database);
    }

    #[test]
    fn a_reused_connection_refuses_a_newer_schema_and_resets_its_settings() {
        let (_temp, store, keeper) = pooled_store();
        let database = store.database_path().to_path_buf();
        let connection = store.pooled_connection().unwrap();
        connection
            .execute_batch("PRAGMA foreign_keys = OFF; PRAGMA synchronous = OFF;")
            .unwrap();
        drop(connection);
        assert_eq!(idle_count(&database), Some(1));
        let connection = store.pooled_connection().unwrap();
        let foreign_keys: i64 = connection
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        let synchronous: i64 = connection
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!((foreign_keys, synchronous), (1, 2));
        drop(connection);

        keeper
            .pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION + 1)
            .unwrap();
        let error = store.pooled_connection().err().unwrap();
        assert_eq!(error.code, "newer_store_schema");
        assert_eq!(idle_count(&database), Some(0));
        keeper
            .pragma_update(None, "user_version", CURRENT_SCHEMA_VERSION)
            .unwrap();
        disable(&database);
    }

    #[test]
    fn only_a_few_idle_connections_wait() {
        let (_temp, store, _keeper) = pooled_store();
        let database = store.database_path().to_path_buf();
        let open = (0..MAX_IDLE + 2)
            .map(|_| store.pooled_connection().unwrap())
            .collect::<Vec<_>>();
        drop(open);
        assert_eq!(idle_count(&database), Some(MAX_IDLE));
        disable(&database);
    }
}
