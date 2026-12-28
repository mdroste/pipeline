//! Writes revisions the database already holds into the sync folder, after a
//! pass and alongside other work. The outbox is durable: a crash or a missing
//! Dropbox folder before, during or after a write retries the exact same
//! immutable bytes. The caller runs one sync at a time.
use super::{active, config, devices, err, identity, locks, transport, Store, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

/// Files written per call. Each is flushed to disk, so a first sync of a large
/// library takes many calls, and the caller can say how far it has come.
const BATCH: usize = 250;
/// How long one call writes files. Work that needs the whole database waits for
/// it, and everything else waits behind that work.
const TURN: Duration = Duration::from_secs(1);

/// What one call wrote and what is left.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Published {
    pub published: usize,
    /// Files still to write: call again until none are left.
    pub remaining: usize,
    pub unpublished: usize,
    pub computers: Vec<devices::Computer>,
    pub last_sync_at: Option<String>,
}

fn ids(connection: &Connection, sql: &str) -> WorkbenchResult<Vec<String>> {
    let mut statement = connection.prepare(sql).map_err(err)?;
    let rows = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err);
    rows
}

/// Reuse the inventory gathered while receiving revisions. The transaction
/// records missing files in the durable outbox. A restart just drains it, and
/// the next sync takes a fresh inventory of the verified folder.
pub(super) fn queue_missing(
    connection: &Connection,
    missing: &HashSet<String>,
) -> WorkbenchResult<()> {
    let mut queue = connection
        .prepare("UPDATE sync_versions SET published=0 WHERE id=?1 AND published=1")
        .map_err(err)?;
    for id in missing {
        queue.execute([id]).map_err(err)?;
    }
    Ok(())
}

const NEXT: &str = "SELECT id FROM sync_versions WHERE published=0 ORDER BY id LIMIT ?1";

/// Writes the next files, and once none are left this computer's file locks
/// and report. `closing` reports even when nothing changed.
pub fn publish(store: &Store, closing: bool) -> WorkbenchResult<Published> {
    publish_for(store, closing, TURN)
}

pub(super) fn publish_for(
    store: &Store,
    closing: bool,
    turn: Duration,
) -> WorkbenchResult<Published> {
    let started = Instant::now();
    let mut connection = store.connection()?;
    let settings = active(&connection)?;
    let root = identity::verified_root(&connection, Path::new(&settings.folder))?;
    let outbox = connection
        .prepare(NEXT)
        .map_err(err)?
        .query_map([BATCH as i64], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let mut written = Vec::new();
    let mut result = Ok(());
    for id in &outbox {
        result = write(&connection, &root, id);
        if result.is_err() {
            break;
        }
        written.push(id);
        if started.elapsed() >= turn {
            break;
        }
    }
    // What landed before a failure stays marked as sent.
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(err)?;
    let mut published = 0;
    for id in written {
        published += tx
            .execute(
                "UPDATE sync_versions SET published=1 WHERE id=?1 AND published=0",
                [id],
            )
            .map_err(err)?;
    }
    tx.commit().map_err(err)?;
    result?;
    let remaining = connection
        .query_row(
            "SELECT outbox_count FROM sync_config WHERE singleton=1",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(err)? as usize;
    let computers = if remaining == 0 {
        finish(&connection, &root, closing)?;
        devices::others(&connection, &settings.device_id)?
    } else {
        // Recount the other computers only when the last batch lands.
        Vec::new()
    };
    Ok(Published {
        published,
        remaining,
        unpublished: remaining,
        computers,
        last_sync_at: config(&connection)?.and_then(|config| config.last_sync_at),
    })
}

fn write(connection: &Connection, root: &Path, id: &str) -> WorkbenchResult<()> {
    let body: Option<String> = connection
        .query_row(
            "SELECT body_json FROM sync_versions WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    match body {
        Some(body) => transport::publish(
            &root.join("revisions").join(format!("{id}.json")),
            body.as_bytes(),
        ),
        None => Ok(()),
    }
}

/// Everything this computer had to send is in the folder.
fn finish(connection: &Connection, root: &Path, closing: bool) -> WorkbenchResult<()> {
    // This device's superseded layouts, now replaced by a published newer one.
    for id in ids(
        connection,
        "SELECT id FROM sync_pruned WHERE remove_remote=1",
    )? {
        let path = root.join("revisions").join(format!("{id}.json"));
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => continue,
        }
        connection
            .execute(
                "UPDATE sync_pruned SET remove_remote=0 WHERE id=?1",
                params![id],
            )
            .map_err(err)?;
    }
    let settings = active(connection)?;
    locks::publish(connection, root, &settings.device_id)?;
    connection
        .execute(
            "UPDATE sync_config SET last_sync_at=?1 WHERE singleton=1",
            [chrono::Utc::now().to_rfc3339()],
        )
        .map_err(err)?;
    // A report that can't be written only leaves an older date on the other
    // computers; the research itself is already published.
    let _ = devices::receive(connection, root, &settings.device_id);
    let _ = devices::report(connection, root, &settings, closing);
    Ok(())
}

#[cfg(test)]
mod tests;
