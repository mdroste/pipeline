use super::*;
use serde_json::json;
use std::fs;
use tempfile::TempDir;

pub(super) struct Device {
    _temp: TempDir,
    pub(super) store: Store,
}
impl Device {
    /// One of the researcher's own computers, joining whatever the folder holds.
    pub(super) fn new(folder: &Path, name: &str) -> Self {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(&temp.path().join("library")).unwrap();
        configure(
            &store,
            ConfigureRequest {
                folder: Some(folder.to_string_lossy().into_owned()),
                device_name: name.into(),
                enabled: true,
                join_existing: true,
            },
        )
        .unwrap();
        Self { _temp: temp, store }
    }
    pub(super) fn sql(&self, sql: &str) {
        self.store.connection().unwrap().execute_batch(sql).unwrap();
    }
    /// One Sync now, as the app runs it: copy files ahead, then the pass.
    pub(super) fn run(&self) -> Status {
        let _ = export_files(&self.store);
        cycle(&self.store, json!({}), None).unwrap()
    }
    pub(super) fn title(&self) -> String {
        self.title_of("chat")
    }
    pub(super) fn title_of(&self, session: &str) -> String {
        self.store
            .connection()
            .unwrap()
            .query_row("SELECT title FROM sessions WHERE id=?1", [session], |r| {
                r.get(0)
            })
            .unwrap()
    }
}
pub(super) fn seed(device: &Device) {
    device.sql("INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('project','Study','2026-12-01','2026-12-01'); INSERT INTO sessions(id,workspace_id,title,draft,created_at,updated_at) VALUES('chat','project','Analysis','local draft','2026-12-01','2026-12-01');");
}

#[test]
fn projects_conversations_and_device_layout_round_trip_without_roots_or_permissions() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "Laptop");
    let b = Device::new(folder.path(), "Desktop");
    seed(&a);
    a.sql("UPDATE workspaces SET root='/local/research',root_identity='local-only'; UPDATE sessions SET overrides_json='{\"permission\":\"unrestricted\"}';");
    cycle(
        &a.store,
        json!({"pipeline.workspace.workspaceId":"project"}),
        None,
    )
    .unwrap();
    let result = b.run();
    assert!(result.received >= 2);
    assert_eq!(b.title(), "Analysis");
    let conn = b.store.connection().unwrap();
    assert!(conn
        .query_row("SELECT root FROM workspaces WHERE id='project'", [], |r| {
            r.get::<_, Option<String>>(0)
        })
        .unwrap()
        .is_none());
    assert_eq!(
        conn.query_row(
            "SELECT overrides_json FROM sessions WHERE id='chat'",
            [],
            |r| r.get::<_, String>(0)
        )
        .unwrap(),
        "{}"
    );
    let device = result
        .devices
        .iter()
        .find(|d| d.device_name == "Laptop")
        .unwrap();
    assert_eq!(
        read_version(&b.store, &device.version_id).unwrap()["pipeline.workspace.workspaceId"],
        "project"
    );
    assert_eq!(b.run().received, 0);
}

#[test]
fn concurrent_edits_are_preserved_and_resolution_converges() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    a.sql("UPDATE sessions SET title='A revision' WHERE id='chat'");
    b.sql("UPDATE sessions SET title='B revision' WHERE id='chat'");
    a.run();
    let conflict = b.run();
    assert_eq!(b.title(), "B revision");
    assert_eq!(conflict.conflict_count, 1);
    let conflict = &conflict.conflicts[0];
    let incoming = conflict
        .versions
        .iter()
        .find(|v| v.device_name == "A")
        .unwrap();
    let resolved = cycle(
        &b.store,
        json!({}),
        Some(ResolveRequest {
            kind: conflict.kind.clone(),
            entity_id: conflict.entity_id.clone(),
            expected_heads: conflict.heads.clone(),
            version_id: Some(incoming.id.clone()),
        }),
    )
    .unwrap();
    assert_eq!(resolved.conflict_count, 0);
    assert_eq!(b.title(), "A revision");
    a.run();
    assert_eq!(a.title(), "A revision");
    assert!(versions(&a.store.connection().unwrap())
        .unwrap()
        .iter()
        .any(|v| v.value["title"] == "B revision"));
}

#[test]
fn independent_records_merge_and_stale_conflict_choices_are_rejected() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    a.sql("UPDATE workspaces SET name='New study' WHERE id='project'");
    b.sql("UPDATE sessions SET title='New chat' WHERE id='chat'");
    a.run();
    assert_eq!(b.run().conflict_count, 0);
    a.run();
    assert_eq!(a.title(), "New chat");
    a.sql("UPDATE sessions SET title='A' WHERE id='chat'");
    b.sql("UPDATE sessions SET title='B' WHERE id='chat'");
    a.run();
    let result = b.run();
    let c = &result.conflicts[0];
    b.sql("UPDATE sessions SET title='Changed after preview' WHERE id='chat'");
    let error = cycle(
        &b.store,
        json!({}),
        Some(ResolveRequest {
            kind: c.kind.clone(),
            entity_id: c.entity_id.clone(),
            expected_heads: c.heads.clone(),
            version_id: None,
        }),
    )
    .unwrap_err();
    assert!(error.message.contains("changed since"));
    assert_eq!(b.title(), "Changed after preview");
}

#[test]
fn synced_transcripts_use_retired_bindings_and_never_resume_remote_provider_ids() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','chat','claude','secret-native-thread',1,'2026-12-01'); INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('turn','binding','submission','completed','2026-12-01','2026-12-01','2026-12-01'); INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('message','binding','turn','native-message','agentMessage','{\"text\":\"The estimate is 0.5\"}',1,'2026-12-01','2026-12-01');");
    a.run();
    b.run();
    let conn = b.store.connection().unwrap();
    assert_eq!(
        conn.query_row("SELECT COUNT(*) FROM transcript_items", [], |r| r
            .get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(conn.query_row("SELECT COUNT(*) FROM session_bindings WHERE retired_at IS NULL OR provider_thread_id='secret-native-thread'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    let body = versions(&conn)
        .unwrap()
        .iter()
        .map(|v| serde_json::to_string(v).unwrap())
        .collect::<String>();
    assert!(!body.contains("secret-native-thread"));
    assert_eq!(a.run().conflict_count, 0);
    assert_eq!(b.run().received, 0);
}

#[test]
fn incomplete_history_waits_and_malformed_delivery_cannot_change_local_data() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    let root = Path::new(&status(&a.store).unwrap().config.unwrap().folder).to_path_buf();
    let initial = versions(&a.store.connection().unwrap())
        .unwrap()
        .into_iter()
        .find(|v| v.kind == "sessions")
        .unwrap();
    a.sql("UPDATE sessions SET title='New title' WHERE id='chat'");
    a.run();
    let parent = root.join("revisions").join(format!("{}.json", initial.id));
    fs::remove_file(&parent).unwrap();
    let result = b.run();
    assert!(!result.pending.is_empty());
    assert_eq!(
        b.store
            .connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    a.run();
    assert!(parent.exists());
    b.run();
    assert_eq!(b.title(), "New title");
    // A damaged file is reported and left out; it never stops other records.
    fs::write(root.join("revisions/broken.json"), b"{partial").unwrap();
    let result = cycle(&b.store, json!({}), None).unwrap();
    assert!(result.pending.iter().any(|p| p.contains("broken.json")));
    assert_eq!(b.title(), "New title");
}

#[test]
fn deletion_requires_review_and_keep_local_restores_the_record() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    a.sql("DELETE FROM sessions WHERE id='chat'");
    a.run();
    let result = b.run();
    assert_eq!(b.title(), "Analysis");
    assert_eq!(result.conflict_count, 1);
    let c = &result.conflicts[0];
    cycle(
        &b.store,
        json!({}),
        Some(ResolveRequest {
            kind: c.kind.clone(),
            entity_id: c.entity_id.clone(),
            expected_heads: c.heads.clone(),
            version_id: None,
        }),
    )
    .unwrap();
    a.run();
    assert_eq!(a.title(), "Analysis");
}

#[test]
fn failed_publication_retries_the_durable_outbox_without_duplicates() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    a.store
        .connection()
        .unwrap()
        .execute("UPDATE sync_versions SET published=0", [])
        .unwrap();
    let before = versions(&a.store.connection().unwrap()).unwrap().len();
    let result = a.run();
    assert_eq!(result.unpublished, 0);
    assert!(result.published > 0);
    assert_eq!(
        versions(&a.store.connection().unwrap()).unwrap().len(),
        before
    );
}

#[test]
fn document_blobs_are_content_checked_and_paths_are_portable() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let blob = a.store.root_path().join("blobs/document.txt");
    fs::write(&blob, b"portable document").unwrap();
    a.store.connection().unwrap().execute("INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES('artifact','project','hash','text',17,'import',?1,'2026-12-01')",[blob.to_string_lossy().as_ref()]).unwrap();
    a.run();
    b.run();
    let restored: String = b
        .store
        .connection()
        .unwrap()
        .query_row("SELECT storage_reference FROM artifacts", [], |r| r.get(0))
        .unwrap();
    assert!(Path::new(&restored).starts_with(b.store.root_path()));
    assert_eq!(fs::read(restored).unwrap(), b"portable document");
    assert_eq!(a.run().conflict_count, 0);
}

#[test]
fn protocol_rejects_tampering_unknown_authorities_and_layout_credentials() {
    let mut v =
        protocol::Version::new("layout", "device", vec![], json!({}), "device", "Laptop").unwrap();
    v.value = json!({"secret":"token"});
    assert!(v.validate().is_err());
    assert!(protocol::Version::new(
        "execution_authorizations",
        "authorization",
        vec![],
        json!({}),
        "device",
        "Laptop"
    )
    .is_err());
    assert!(records::validate_layout(&json!({"openai_api_key":"secret"})).is_err());
    assert!(records::validate_layout(&json!({"pipeline.files.draft.ws":"unsaved text"})).is_err());
}

#[test]
fn paused_or_missing_folder_does_not_publish_or_replace_data() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    configure(
        &a.store,
        ConfigureRequest {
            folder: None,
            device_name: "A".into(),
            enabled: false,
            join_existing: false,
        },
    )
    .unwrap();
    assert!(cycle(&a.store, json!({}), None)
        .unwrap_err()
        .message
        .contains("paused"));
    configure(
        &a.store,
        ConfigureRequest {
            folder: None,
            device_name: "A".into(),
            enabled: true,
            join_existing: false,
        },
    )
    .unwrap();
    let root = status(&a.store).unwrap().config.unwrap().folder;
    fs::rename(&root, folder.path().join("offline")).unwrap();
    assert!(cycle(&a.store, json!({}), None).is_err());
    assert_eq!(a.title(), "Analysis");
}

#[test]
fn identical_concurrent_edits_coalesce_and_three_devices_converge() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    let c = Device::new(folder.path(), "C");
    seed(&a);
    a.run();
    b.run();
    c.run();
    a.sql("UPDATE sessions SET title='Same choice' WHERE id='chat'");
    b.sql("UPDATE sessions SET title='Same choice' WHERE id='chat'");
    a.run();
    assert_eq!(b.run().conflict_count, 0);
    c.run();
    a.run();
    assert_eq!(a.title(), "Same choice");
    assert_eq!(c.title(), "Same choice");
    assert_eq!(c.run().received, 0);
    assert_eq!(a.run().conflict_count, 0);
}

#[test]
fn missing_or_corrupt_document_bytes_wait_without_replacing_existing_research() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    let blob = a.store.root_path().join("blobs/document.txt");
    fs::write(&blob, b"document").unwrap();
    a.store.connection().unwrap().execute("INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES('artifact','project','hash','text',8,'import',?1,'2026-12-01')",[blob.to_string_lossy().as_ref()]).unwrap();
    a.run();
    let root = Path::new(&status(&a.store).unwrap().config.unwrap().folder).to_path_buf();
    let transport_blob = root.join("blobs").join(crate::sha256::hex(b"document"));
    fs::remove_file(&transport_blob).unwrap();
    let result = b.run();
    assert!(!result.pending.is_empty());
    assert!(!status(&b.store).unwrap().pending.is_empty());
    fs::write(&transport_blob, b"tampered").unwrap();
    assert!(!b.run().pending.is_empty());
    assert_eq!(
        b.store
            .connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    fs::remove_file(&transport_blob).unwrap();
    a.run();
    assert!(b.run().pending.is_empty());
    assert_eq!(
        b.store
            .connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM artifacts", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
}

#[test]
fn incoming_edits_preserve_local_root_and_seed_fresh_assistant_history() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    b.sql("UPDATE workspaces SET root='/my/local/copy',root_identity='local-identity'; INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('local-binding','chat','codex','local-provider-thread',1,'now');");
    a.sql("UPDATE workspaces SET name='Renamed'; UPDATE sessions SET title='Renamed chat'; INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','chat','claude','remote-thread',1,'now'); INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('history','binding','native-message','agentMessage','{\"text\":\"The estimate is 0.5\"}',1,'now','now');");
    a.run();
    b.run();
    let connection = b.store.connection().unwrap();
    assert_eq!(
        connection
            .query_row("SELECT root FROM workspaces", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "/my/local/copy"
    );
    assert_eq!(
        connection
            .query_row(
                "SELECT COUNT(*) FROM session_bindings WHERE retired_at IS NULL",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        0
    );
    assert!(
        crate::workbench::history::codex_context(&b.store, "chat", None, "new-local-session")
            .unwrap()
            .unwrap()
            .contains("The estimate is 0.5")
    );
}

#[test]
fn partial_files_are_ignored_and_verified_dropbox_conflicted_copies_are_idempotent() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    let root = Path::new(&status(&a.store).unwrap().config.unwrap().folder).to_path_buf();
    let version = versions(&a.store.connection().unwrap()).unwrap().remove(0);
    let path = root.join("revisions").join(format!("{}.json", version.id));
    fs::copy(
        &path,
        root.join("revisions")
            .join(format!("{} (Laptop's conflicted copy).json", version.id)),
    )
    .unwrap();
    fs::write(root.join("revisions/.partial.tmp"), b"incomplete").unwrap();
    assert_eq!(b.run().conflict_count, 0);
    assert_eq!(b.title(), "Analysis");
    assert_eq!(b.run().received, 0);
}

#[test]
fn publication_failure_keeps_the_outbox_and_retries_after_transport_repair() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    let root = Path::new(&status(&a.store).unwrap().config.unwrap().folder).to_path_buf();
    let version = versions(&a.store.connection().unwrap()).unwrap().remove(0);
    let path = root.join("revisions").join(format!("{}.json", version.id));
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"corrupt").unwrap();
    a.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE sync_versions SET published=0 WHERE id=?1",
            [&version.id],
        )
        .unwrap();
    a.sql("UPDATE sessions SET title='Durably pending' WHERE id='chat'");
    assert!(cycle(&a.store, json!({}), None).is_err());
    assert!(status(&a.store).unwrap().unpublished > 0);
    assert_eq!(a.title(), "Durably pending");
    fs::write(&path, original).unwrap();
    assert_eq!(a.run().unpublished, 0);
    let b = Device::new(folder.path(), "B");
    b.run();
    assert_eq!(b.title(), "Durably pending");
}

#[test]
fn research_archives_do_not_clone_sync_identity_or_reenable_sync() {
    use crate::workbench::release::{
        export_archive, import_archive, ExportArchiveRequest, ImportArchiveRequest,
    };
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.run();
    let path = folder
        .path()
        .join("backup.pwrx")
        .to_string_lossy()
        .into_owned();
    export_archive(&a.store, ExportArchiveRequest { path: path.clone() }).unwrap();
    let destination = tempfile::tempdir().unwrap();
    let restored = Store::open_at(destination.path()).unwrap();
    import_archive(
        &restored,
        ImportArchiveRequest {
            path,
            root_mappings: Default::default(),
        },
    )
    .unwrap();
    assert!(status(&restored).unwrap().config.is_none());
    assert!(versions(&restored.connection().unwrap())
        .unwrap()
        .is_empty());
    assert!(status(&a.store).unwrap().config.unwrap().enabled);
}

#[test]
fn provider_history_replay_does_not_duplicate_or_delete_synced_messages() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at,retired_at) VALUES('first','chat','codex','thread',1,'1','2'); INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at,terminal_at) VALUES('turn','first','submission','native-turn','completed','1','1','2'); INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('message','first','turn','native-message','agentMessage','{\"text\":\"original\"}',1,'1','1');");
    a.run();
    b.run();
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('second','chat','codex-reconnected','thread',2,'3'); INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at,terminal_at) VALUES('replay-turn','second','replay-submission','native-turn','completed','3','3','4'); INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('replay-message','second','replay-turn','native-message','agentMessage','{\"text\":\"original\"}',1,'3','3');");
    assert_eq!(a.run().conflict_count, 0);
    let result = b.run();
    assert_eq!(result.conflict_count, 0);
    assert_eq!(result.received, 0);
    assert_eq!(
        b.store
            .connection()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM transcript_items", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        1
    );
    b.sql(
        "UPDATE transcript_items SET payload_json='{\"text\":\"correction\"}' WHERE id='message'",
    );
    b.run();
    a.run();
    assert!(crate::workbench::history::recent_context(&a.store, "chat")
        .unwrap()
        .contains("correction"));
    assert_eq!(a.run().received, 0);
    assert_eq!(b.run().conflict_count, 0);
}

#[test]
fn unsent_drafts_stay_local_and_cannot_create_sync_conflicts_or_overwrites() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let b = Device::new(folder.path(), "B");
    seed(&a);
    a.run();
    b.run();
    b.sql("UPDATE sessions SET draft='Unsent on B' WHERE id='chat'");
    a.sql("UPDATE sessions SET title='New conversation title',draft='Unsent on A' WHERE id='chat'");
    a.run();
    assert_eq!(b.run().conflict_count, 0);
    assert_eq!(b.title(), "New conversation title");
    assert_eq!(
        b.store
            .connection()
            .unwrap()
            .query_row("SELECT draft FROM sessions", [], |r| r.get::<_, String>(0))
            .unwrap(),
        "Unsent on B"
    );
    assert!(!versions(&a.store.connection().unwrap())
        .unwrap()
        .iter()
        .any(|v| v.value.get("draft").is_some()));
}

#[test]
fn sync_metadata_scans_read_covering_indexes() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let connection = store.connection().unwrap();
    for (query, index) in [
        (
            "SELECT id,kind,entity_id,parents_json,value_hash FROM sync_versions",
            "sync_versions_meta",
        ),
        (
            "SELECT kind,entity_id,heads_json,value_hash FROM sync_applied",
            "sync_applied_meta",
        ),
    ] {
        let plan: String = connection
            .query_row(&format!("EXPLAIN QUERY PLAN {query}"), [], |r| r.get(3))
            .unwrap();
        assert!(plan.contains(&format!("COVERING INDEX {index}")), "{plan}");
    }
}

// The transcript queries before they were narrowed, to check the rows match.
const OLD_TURNS: &str = r#"
WITH portable_turns AS (
 SELECT t.*, b.session_id,
 FIRST_VALUE(t.id) OVER history AS portable_id,
 FIRST_VALUE(t.created_at) OVER history AS first_created_at,
 MIN(t.terminal_at) OVER (PARTITION BY b.session_id,b.provider_thread_id,COALESCE(t.provider_turn_id,t.id)) AS first_terminal_at,
 ROW_NUMBER() OVER (PARTITION BY b.session_id,b.provider_thread_id,COALESCE(t.provider_turn_id,t.id) ORDER BY b.incarnation DESC,t.id DESC) AS latest
 FROM turns t JOIN session_bindings b ON b.id=t.binding_id
 WINDOW history AS (PARTITION BY b.session_id,b.provider_thread_id,COALESCE(t.provider_turn_id,t.id) ORDER BY b.incarnation,t.id)
)
"#;

fn old_messages() -> String {
    format!(
        r#"{OLD_TURNS}, portable_messages AS (
 SELECT i.*,b.session_id,t.portable_id AS portable_turn_id,t.terminal_at,
 FIRST_VALUE(i.id) OVER history AS portable_id,
 FIRST_VALUE(i.created_at) OVER history AS first_created_at,
 ROW_NUMBER() OVER (PARTITION BY b.session_id,b.provider_thread_id,i.provider_item_id ORDER BY b.incarnation DESC,i.id DESC) AS latest
 FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id
 LEFT JOIN portable_turns t ON t.id=i.turn_id
 WINDOW history AS (PARTITION BY b.session_id,b.provider_thread_id,i.provider_item_id ORDER BY b.incarnation,i.id)
)
SELECT portable_id,session_id,portable_turn_id,item_kind,payload_json,first_created_at
FROM portable_messages WHERE latest=1 AND is_final=1 AND (turn_id IS NULL OR terminal_at IS NOT NULL) ORDER BY portable_id"#
    )
}

fn old_turns() -> String {
    format!("{OLD_TURNS} SELECT portable_id,session_id,state,error_json,first_created_at,first_terminal_at,(SELECT client_submission_id FROM turns WHERE id=portable_id) FROM portable_turns WHERE latest=1 AND terminal_at IS NOT NULL ORDER BY portable_id")
}

#[test]
fn narrowed_transcript_queries_return_the_same_rows() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at,retired_at) VALUES('first','chat','codex','thread',1,'1','2');         INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('second','chat','codex-reconnected','thread',2,'3');         INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at,terminal_at,error_json) VALUES('turn','first','s1','native-turn','completed','1','1','2',NULL),('replay-turn','second','s2','native-turn','failed','3','3','4','{\"message\":\"x\"}'),('open-turn','second','s3',NULL,'running','5','5',NULL,NULL),('own-turn','second','s4',NULL,'completed','6','6','7',NULL);         INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES         ('m1','first','turn','native-message','agentMessage','{\"text\":\"original\"}',1,'1','1'),         ('m2','second','replay-turn','native-message','agentMessage','{\"text\":\"replayed\"}',1,'3','3'),         ('m3','second','open-turn','pending','agentMessage','{\"text\":\"open\"}',1,'5','5'),         ('m4','second','own-turn','draft','agentMessage','{\"text\":\"draft\"}',0,'6','6'),         ('m5','second',NULL,'loose','userMessage','{\"text\":\"loose\"}',1,'6','6'),         ('m6','second','own-turn','final','agentMessage','{\"text\":\"final\"}',1,'7','7');");
    let connection = a.store.connection().unwrap();
    let rows = |query: String| -> Vec<Vec<rusqlite::types::Value>> {
        let mut statement = connection.prepare(&query).unwrap();
        let width = statement.column_count();
        statement
            .query_map([], |r| (0..width).map(|i| r.get(i)).collect())
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let messages = rows(super::transcripts::messages());
    assert_eq!(messages, rows(old_messages()));
    assert_eq!(messages.len(), 3, "{messages:?}");
    let turns = rows(super::transcripts::turns());
    assert_eq!(turns, rows(old_turns()));
    assert_eq!(turns.len(), 2, "{turns:?}");
    let tx = connection.unchecked_transaction().unwrap();
    let verify = |direct: bool| {
        let (turns, messages) = super::transcripts::queries(&tx).unwrap();
        assert_eq!(!turns.contains("OVER history"), direct);
        assert_eq!(rows(turns), rows(old_turns()));
        assert_eq!(rows(messages), rows(old_messages()));
    };
    verify(false);
    tx.execute(
        "UPDATE session_bindings SET provider_thread_id='other' WHERE id='first'",
        [],
    )
    .unwrap();
    verify(true);
    // A real provider ID can also equal the local ID of a turn with no provider ID.
    tx.execute(
        "UPDATE turns SET provider_turn_id='own-turn' WHERE id='replay-turn'",
        [],
    )
    .unwrap();
    verify(false);
}

#[test]
fn a_projects_further_folder_arrives_without_its_place_and_can_be_set_up_there() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "Office");
    let b = Device::new(folder.path(), "Laptop");
    seed(&a);
    a.sql("INSERT INTO workspaces(id,name,root,root_identity,parent_id,created_at,updated_at) VALUES('code','Code','/office/code','office','project','2026-12-01','2026-12-01');");
    a.run();
    assert_eq!(b.run().conflict_count, 0);
    let there = b.store.project_folders("project").unwrap();
    assert_eq!(
        there
            .iter()
            .map(|f| (f.name.as_str(), f.root.is_none()))
            .collect::<Vec<_>>(),
        [("Main folder", true), ("Code", true)]
    );
    assert_eq!(b.store.list_workspaces(true).unwrap().workspaces.len(), 1);
    // Its name syncs back; where each computer keeps it does not.
    b.sql("UPDATE workspaces SET name='Analysis',root='/laptop/code',root_identity='laptop' WHERE id='code'");
    b.run();
    a.run();
    let here = &a.store.project_folders("project").unwrap()[1];
    assert_eq!(
        (here.name.as_str(), here.root.as_deref()),
        ("Analysis", Some("/office/code"))
    );
    // A library synced before projects had folders has nothing to send again.
    a.sql("UPDATE sync_applied SET value_json=json_remove(value_json,'$.parent_id'),value_hash=NULL WHERE kind='workspaces' AND entity_id='project'");
    assert_eq!(a.run().published, 0);
}

#[test]
fn publishing_stops_when_its_turn_is_over_and_goes_on_from_there() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    let incoming = gather(&a.store).unwrap();
    pass(&a.store, incoming, None, None).unwrap();
    // The project and its conversation, one file in each turn.
    let first = outbox::publish_for(&a.store, false, std::time::Duration::ZERO).unwrap();
    assert_eq!((first.published, first.remaining), (1, 1));
    assert!(first.last_sync_at.is_none(), "not everything is sent yet");
    let last = outbox::publish_for(&a.store, false, std::time::Duration::ZERO).unwrap();
    assert_eq!((last.published, last.remaining), (1, 0));
    assert!(last.last_sync_at.is_some());
    let b = Device::new(folder.path(), "B");
    b.run();
    assert_eq!(b.title(), "Analysis");
}
