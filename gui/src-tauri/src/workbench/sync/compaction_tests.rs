//! A long history is compacted on this computer only: nothing current is lost,
//! nothing deleted comes back, and the other computers keep syncing.
use super::super::tests::{seed, Device};
use super::super::{cycle, status, ResolveRequest};
use super::*;
use crate::workbench::store::Store;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

const CHAT_REVISIONS: &str = "SELECT COUNT(*) FROM sync_versions WHERE entity_id='chat'";

fn count(device: &Device, sql: &str) -> i64 {
    device
        .store
        .connection()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}

fn root(device: &Device) -> PathBuf {
    PathBuf::from(status(&device.store).unwrap().config.unwrap().folder)
}

fn rename(device: &Device, id: &str, title: &str) {
    device.sql(&format!(
        "UPDATE sessions SET title='{title}' WHERE id='{id}'"
    ));
    device.run();
}

/// Compacts `device`'s history now, whatever its size.
fn compact_now(device: &Device) -> usize {
    let connection = device.store.connection().unwrap();
    let metas = index(&connection, false).unwrap();
    let heads = protocol::heads(&metas).unwrap();
    let synced = baselines(&connection, false).unwrap();
    let (forgotten, _) = inventory(&connection).unwrap();
    compact(&connection, &metas, &heads, &synced, &forgotten).unwrap()
}

/// The id of the revision titled `title` that `device` has forgotten.
fn forgotten_revision(device: &Device, title: &str) -> String {
    let connection = device.store.connection().unwrap();
    let mut statement = connection.prepare("SELECT id FROM sync_pruned").unwrap();
    let ids = statement
        .query_map([], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    let revisions = root(device).join("revisions");
    ids.into_iter()
        .find(|id| {
            fs::read(revisions.join(format!("{id}.json")))
                .ok()
                .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
                .is_some_and(|version| version["value"]["title"] == title)
        })
        .unwrap()
}

#[test]
fn compaction_keeps_what_is_current_and_other_computers_keep_syncing() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.sql("INSERT INTO sessions(id,workspace_id,title,draft,created_at,updated_at) VALUES('gone','project','Gone','','2026-12-01','2026-12-01')");
    a.run();
    b.run();
    // B edits a revision A is about to forget, and doesn't sync yet.
    b.sql("UPDATE sessions SET title='Offline on B' WHERE id='chat'");
    for title in ["Two", "Three", "Four"] {
        rename(&a, "chat", title);
    }
    rename(&a, "gone", "Renamed");
    a.sql("DELETE FROM sessions WHERE id='gone'");
    a.run();
    let revisions = root(&a).join("revisions");
    let files = fs::read_dir(&revisions).unwrap().count();
    // The conversation keeps "Four" and "Three"; the deleted one keeps its
    // deletion and "Renamed". Dropbox keeps everything.
    assert_eq!(compact_now(&a), 3);
    assert_eq!(count(&a, CHAT_REVISIONS), 2);
    assert_eq!(fs::read_dir(&revisions).unwrap().count(), files);
    // A Dropbox copy of the oldest forgotten revision stays forgotten, so it
    // never becomes current again.
    let oldest = forgotten_revision(&a, "Analysis");
    fs::copy(
        revisions.join(format!("{oldest}.json")),
        revisions.join(format!("{oldest} (A's conflicted copy).json")),
    )
    .unwrap();
    let result = a.run();
    assert_eq!(result.conflict_count, 0, "{:?}", result.conflicts);
    assert!(result.pending.is_empty(), "{:?}", result.pending);
    assert_eq!(a.title(), "Four");
    assert_eq!(
        count(&a, "SELECT COUNT(*) FROM sessions WHERE id='gone'"),
        0
    );
    assert_eq!(count(&a, CHAT_REVISIONS), 2);
    // B kept everything. Its offline edit conflicts with A's, and it has a
    // deletion to review, so it has nothing settled to compact.
    let result = b.run();
    assert!(result.conflicts.iter().any(|c| c.entity_id == "chat"));
    assert_eq!(compact_now(&b), 0);
    // B's edit is complete on A although A forgot the revision it edited.
    let result = a.run();
    let waiting = result
        .pending
        .iter()
        .any(|p| p.contains("Waiting for Dropbox history"));
    assert!(!waiting, "{:?}", result.pending);
    let conflict = result
        .conflicts
        .iter()
        .find(|c| c.entity_id == "chat")
        .unwrap();
    let offline = conflict
        .versions
        .iter()
        .find(|v| v.device_name == "B")
        .unwrap();
    cycle(
        &a.store,
        json!({}),
        Some(ResolveRequest {
            kind: conflict.kind.clone(),
            entity_id: conflict.entity_id.clone(),
            expected_heads: conflict.heads.clone(),
            version_id: Some(offline.id.clone()),
        }),
    )
    .unwrap();
    assert_eq!(a.title(), "Offline on B");
    b.run();
    assert_eq!(b.title(), "Offline on B");
    // A computer that joins now reads the whole history from Dropbox.
    let c = Device::new(folder.path(), "C");
    c.run();
    assert_eq!(c.title(), "Offline on B");
}

#[test]
fn records_with_unpublished_revisions_are_not_compacted() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    rename(&a, "chat", "Two");
    rename(&a, "chat", "Three");
    a.sql("UPDATE sync_versions SET published=0 WHERE entity_id='chat'");
    assert_eq!(compact_now(&a), 0);
    // Publishing them settles the record: only its first revision goes.
    a.run();
    assert_eq!(compact_now(&a), 1);
    assert_eq!(count(&a, CHAT_REVISIONS), 2);
    assert_eq!(a.run().conflict_count, 0);
}

#[test]
fn a_history_past_the_former_limit_still_loads() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("library")).unwrap();
    let connection = store.connection().unwrap();
    // The index used to stop at 250,000 revisions.
    let rows: i64 = 250_001;
    connection
        .execute(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<?1) INSERT INTO sync_versions(id,kind,entity_id,body_json,published,parents_json,value_hash) SELECT printf('%064x',i),'sessions','s'||i,'{}',1,'[]',?2 FROM n",
            rusqlite::params![rows, *NULL_HASH],
        )
        .unwrap();
    assert_eq!(index(&connection, false).unwrap().len() as i64, rows);
}
