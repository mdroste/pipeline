//! What two computers that share a library do to each other's work: folders,
//! file locks, internal conversations, and leaving the library.
use super::tests::{seed, Device};
use super::*;
use crate::workbench::project::{
    agent_locks, conversation_copy, folders, studio_mutate, StudioAction, StudioMutation,
};
use crate::workbench::store::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;

fn root(d: &Device) -> PathBuf {
    PathBuf::from(status(&d.store).unwrap().config.unwrap().folder)
}
fn count(d: &Device, sql: &str) -> i64 {
    d.store
        .connection()
        .unwrap()
        .query_row(sql, [], |r| r.get(0))
        .unwrap()
}
fn set_up(d: &Device, folder: &Path, join: bool) -> WorkbenchResult<Status> {
    configure(
        &d.store,
        ConfigureRequest {
            folder: Some(folder.to_string_lossy().into_owned()),
            device_name: "Second".into(),
            enabled: true,
            join_existing: join,
        },
    )
}
fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

#[test]
fn a_computer_set_up_before_dropbox_brought_the_library_can_stop_and_join_it() {
    let (server, local) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Device::new(server.path(), "First");
    seed(&a);
    a.run();
    let b = Device::new(local.path(), "Second");
    let layout = json!({"pipeline.ui.workspaceNavRailMode":"auto"});
    cycle(&b.store, layout, None).unwrap();
    // Dropbox delivers the first computer's library, whose identity wins.
    copy_dir(&root(&a), &root(&b));
    assert!(cycle(&b.store, json!({}), None).is_err());
    assert!(set_up(&b, local.path(), true).is_err());
    b.sql("INSERT INTO sessions(id,title,created_at,updated_at) VALUES('own','Mine','2026-12-01','2026-12-01')");

    assert!(stop(&b.store).unwrap().config.is_none());
    assert_eq!(b.title_of("own"), "Mine");
    assert_eq!(
        set_up(&b, local.path(), false).unwrap_err().code,
        EXISTING_LIBRARY
    );
    set_up(&b, local.path(), true).unwrap();
    let status = b.run();
    assert_eq!((status.conflict_count, status.pending.len()), (0, 0));
    assert_eq!(b.title(), "Analysis");
    // It comes back as the same computer, not as another one.
    let names = |computers: &[devices::Computer]| {
        let mut names: Vec<_> = computers.iter().map(|c| c.device_name.clone()).collect();
        names.sort();
        names
    };
    assert_eq!(names(&status.computers), ["First"]);
    stop(&b.store).unwrap();
    set_up(&b, local.path(), true).unwrap();
    assert_eq!(names(&b.run().computers), ["First"]);
}

#[test]
fn a_library_whose_folder_was_deleted_starts_again_without_conflicts() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "First");
    let b = Device::new(folder.path(), "Second");
    seed(&a);
    a.run();
    b.run();
    fs::remove_dir_all(root(&a)).unwrap();
    assert!(set_up(&a, folder.path(), true).is_err());
    stop(&a.store).unwrap();
    stop(&b.store).unwrap();
    a.sql("UPDATE sessions SET title='Renamed since'");
    set_up(&a, folder.path(), false).unwrap();
    assert!(a.run().published > 0);
    set_up(&b, folder.path(), true).unwrap();
    // Only what differs is left to review.
    let status = b.run();
    assert_eq!(status.conflict_count, 1);
    assert_eq!(status.conflicts[0].kind, "sessions");
    assert_eq!(status.conflicts[0].title, "Analysis");
}

struct Pair {
    _dirs: tempfile::TempDir,
    _sync: tempfile::TempDir,
    a: Device,
    b: Device,
    ws: String,
    dir: PathBuf,
}
fn dir(base: &Path, name: &str) -> PathBuf {
    let path = base.join(name);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("main.tex"), "Hello").unwrap();
    path
}
impl Pair {
    /// One project on two computers, its main folder set up on both.
    fn new() -> Self {
        let (sync, dirs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let base = dirs.path().canonicalize().unwrap();
        let (a, b) = (Device::new(sync.path(), "A"), Device::new(sync.path(), "B"));
        let ws = a
            .store
            .create_workspace(CreateWorkspaceRequest {
                name: "Study".into(),
                root: Some(dir(&base, "a/paper").to_string_lossy().into_owned()),
                operation_id: "create".into(),
            })
            .unwrap()
            .record
            .id;
        a.run();
        b.run();
        let pair = Self {
            _dirs: dirs,
            _sync: sync,
            a,
            b,
            ws,
            dir: base,
        };
        pair.place(&pair.b, &pair.ws, "b/paper");
        pair
    }
    fn place(&self, d: &Device, id: &str, name: &str) {
        d.store
            .register_workspace_root(RegisterWorkspaceRootRequest {
                workspace_id: id.into(),
                root: dir(&self.dir, name).to_string_lossy().into_owned(),
                expected_revision: d.store.workspace(id).unwrap().revision,
                operation_id: format!("place-{}", name.replace('/', "-")),
            })
            .unwrap();
    }
    fn add(&self, d: &Device, name: &str, op: &str) -> WorkbenchResult<ProjectFolder> {
        d.store.add_project_folder(AddFolderRequest {
            workspace_id: self.ws.clone(),
            root: dir(&self.dir, name).to_string_lossy().into_owned(),
            name: None,
            operation_id: op.into(),
        })
    }
    fn remove(&self, d: &Device, id: &str, op: &str) {
        d.store
            .remove_project_folder(FolderRequest {
                workspace_id: self.ws.clone(),
                folder_id: id.into(),
                operation_id: op.into(),
            })
            .unwrap();
    }
    fn chat(&self, d: &Device, op: &str, overrides: Value) -> String {
        let session = d
            .store
            .create_session(CreateSessionRequest {
                workspace_id: Some(self.ws.clone()),
                title: "Fix the tables".into(),
                operation_id: op.into(),
            })
            .unwrap()
            .record;
        d.store
            .update_session(UpdateSessionRequest {
                session_id: session.id.clone(),
                expected_revision: session.revision,
                operation_id: format!("{op}-set"),
                title: None,
                draft: None,
                overrides: Some(overrides),
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        session.id
    }
    /// The project's folders besides the main one: name, and whether set up.
    fn folders(&self, d: &Device) -> Vec<(String, bool)> {
        d.store
            .project_folders(&self.ws)
            .unwrap()
            .into_iter()
            .filter(|folder| !folder.main)
            .map(|folder| (folder.name, folder.root.is_some()))
            .collect()
    }
}

#[test]
fn a_folder_removed_elsewhere_waits_for_its_edits_then_leaves_the_conversation_working() {
    let p = Pair::new();
    let code = p.add(&p.a, "a/code", "add").unwrap();
    p.a.run();
    p.b.run();
    p.place(&p.b, &code.id, "b/code");
    let chat = p.chat(
        &p.b,
        "chat",
        json!({"mode":"edit","projectFolderId":code.id}),
    );
    conversation_copy::prepare(&p.b.store, &chat).unwrap();
    let copy = p.b.store.runtime_root(&chat).unwrap();
    fs::write(copy.join("main.tex"), "Edited by the assistant").unwrap();
    p.b.run();
    p.a.run();
    p.remove(&p.a, &code.id, "remove");
    p.a.run();

    let held = p.b.run();
    assert!(
        held.pending.iter().any(|item| item.starts_with("code: ")),
        "{:?}",
        held.pending
    );
    assert_eq!(p.folders(&p.b), [("code".into(), true)]);
    conversation_copy::prepare(&p.b.store, &chat).unwrap();

    // Settled, the removal applies and the conversation goes on.
    let edit = p.b.store.session_snapshot(&chat).unwrap().session.overrides["projectCheckpointId"]
        .as_str()
        .unwrap()
        .to_owned();
    p.b.sql(&format!("UPDATE project_records SET body_json=json_set(body_json,'$.state','rejected') WHERE id='{edit}'"));
    let status = p.b.run();
    assert_eq!((status.conflict_count, status.pending.len()), (0, 0));
    assert!(p.folders(&p.b).is_empty());
    conversation_copy::prepare(&p.b.store, &chat).unwrap();
    let main = p.b.store.session_snapshot(&chat).unwrap();
    assert_eq!(main.working_folder().unwrap().id, p.ws);
    p.b.store.runtime_root(&chat).unwrap();
    assert_eq!(p.add(&p.b, "b/code", "again").unwrap().id, code.id);
}

#[test]
fn an_unchanged_copy_never_holds_back_a_folder_removed_elsewhere() {
    let p = Pair::new();
    let code = p.add(&p.a, "a/code", "add").unwrap();
    p.a.run();
    p.b.run();
    p.place(&p.b, &code.id, "b/code");
    let chat = p.chat(
        &p.b,
        "chat",
        json!({"mode":"edit","projectFolderId":code.id}),
    );
    conversation_copy::prepare(&p.b.store, &chat).unwrap();
    p.remove(&p.a, &code.id, "remove");
    p.a.run();
    assert!(p.b.run().pending.is_empty());
    assert!(p.folders(&p.b).is_empty());
    conversation_copy::prepare(&p.b.store, &chat).unwrap();
}

/// A library synced before a removal was applied in full.
#[test]
fn a_folder_already_stranded_by_an_earlier_version_can_be_left_and_added_again() {
    let p = Pair::new();
    let code = p.add(&p.b, "b/code", "add").unwrap();
    let chat = p.chat(
        &p.b,
        "chat",
        json!({"mode":"edit","projectFolderId":code.id}),
    );
    conversation_copy::prepare(&p.b.store, &chat).unwrap();
    p.b.sql(&format!(
        "UPDATE workspaces SET archived_at='2026-12-20T00:00:00Z' WHERE id='{}'",
        code.id
    ));
    conversation_copy::work_in(&p.b.store, &chat, None).unwrap();
    conversation_copy::prepare(&p.b.store, &chat).unwrap();
    assert_eq!(p.add(&p.b, "b/code", "again").unwrap().id, code.id);
}

#[test]
fn the_same_folder_added_on_both_computers_survives_removing_either_entry() {
    let p = Pair::new();
    p.add(&p.a, "a/code", "add-a").unwrap();
    p.add(&p.b, "b/code", "add-b").unwrap();
    p.a.run();
    p.b.run();
    p.a.run();
    for d in [&p.a, &p.b] {
        assert_eq!(p.folders(d).len(), 2);
        let (id, path) = folders::locate(&d.store, &p.ws, "@code/main.tex").unwrap();
        assert!(d.store.workspace(&id).unwrap().root.is_some());
        assert_eq!(path, "main.tex");
    }
    let used = folders::locate(&p.a.store, &p.ws, "@code/x").unwrap().0;
    let own = folders::locate(&p.b.store, &p.ws, "@code/x").unwrap().0;
    agent_locks::set(&p.a.store, &used, "main.tex", true).unwrap();
    // B unlocked the file in its own entry, which is no word on A's lock.
    agent_locks::set(&p.b.store, &own, "main.tex", true).unwrap();
    agent_locks::set(&p.b.store, &own, "main.tex", false).unwrap();
    p.b.run();
    p.a.run();
    // B removes the entry it can't use, which is the one A uses.
    p.remove(&p.b, &used, "tidy");
    p.b.run();
    p.a.run();
    for d in [&p.a, &p.b] {
        assert_eq!(p.folders(d), [("code".into(), true)]);
    }
    let kept = folders::locate(&p.a.store, &p.ws, "@code/x").unwrap().0;
    assert_ne!(kept, used);
    assert!(agent_locks::list(&p.a.store, &kept)
        .unwrap()
        .contains("main.tex"));
}

#[test]
fn a_folder_removed_before_its_other_entry_arrived_still_gives_it_its_place() {
    let p = Pair::new();
    let added = p.add(&p.a, "a/code", "add-a").unwrap().id;
    // The removed entry comes first by ID, as either may.
    let used = "folder_0".to_string();
    p.a.sql(&format!(
        "UPDATE workspaces SET id='{used}' WHERE id='{added}'"
    ));
    let chat = p.chat(&p.a, "chat", json!({"projectFolderId":used}));
    p.a.run();
    let own = p.add(&p.b, "b/code", "add-b").unwrap().id;
    p.b.run();
    assert_eq!(p.folders(&p.b).len(), 2);
    p.remove(&p.b, &used, "tidy");
    p.b.run();
    p.a.run();
    assert_eq!(p.folders(&p.a), [("code".into(), true)]);
    let working = p.a.store.session_snapshot(&chat).unwrap();
    assert_eq!(working.working_folder().unwrap().id, own);
}

#[test]
fn file_locks_and_unlocks_reach_the_other_computer() {
    let p = Pair::new();
    let locks = |d: &Device| agent_locks::list(&d.store, &p.ws).unwrap();
    let locked = BTreeSet::from(["main.tex".to_string()]);
    agent_locks::set(&p.a.store, &p.ws, "main.tex", true).unwrap();
    p.a.run();
    assert_eq!(p.b.run().received, 1);
    assert_eq!(locks(&p.b), locked);
    assert_eq!(p.b.run().received, 0);
    // An unlock travels too.
    agent_locks::set(&p.b.store, &p.ws, "main.tex", false).unwrap();
    p.b.run();
    p.a.run();
    assert!(locks(&p.a).is_empty() && locks(&p.b).is_empty());
    agent_locks::set(&p.a.store, &p.ws, "main.tex", true).unwrap();
    p.a.run();
    p.b.run();
    assert_eq!(locks(&p.b), locked);
    // A path outside the project, or a damaged file, changes nothing.
    let folder = root(&p.a).join("locks");
    fs::write(
        folder.join("other.json"),
        json!({"locks":[{"workspaceId":p.ws,"path":"../x","locked":true,"changedAt":""},{"workspaceId":"gone","path":"x","locked":true,"changedAt":""}]}).to_string(),
    )
    .unwrap();
    fs::write(folder.join("broken.json"), "{").unwrap();
    let status = p.b.run();
    assert_eq!((status.received, status.pending.len()), (0, 0));
    assert_eq!(locks(&p.b), locked);
}

#[test]
fn a_wrong_clock_neither_takes_off_a_lock_nor_holds_back_an_unlock() {
    for clock in ["2099-01-01T00:00:00.000Z", "2001-01-01T00:00:00.000Z"] {
        let p = Pair::new();
        let locks = |d: &Device| agent_locks::list(&d.store, &p.ws).unwrap();
        let locked = BTreeSet::from(["main.tex".to_string()]);
        let set = |d: &Device, on| {
            agent_locks::set(&d.store, &p.ws, "main.tex", on).unwrap();
        };
        // Locked and unlocked on A by its wrong clock, then locked on B.
        set(&p.a, true);
        p.a.sql(&format!("UPDATE agent_file_locks SET changed_at='{clock}'"));
        set(&p.a, false);
        set(&p.b, true);
        for d in [&p.a, &p.b, &p.a, &p.b] {
            d.run();
        }
        assert_eq!((locks(&p.a), locks(&p.b)), (locked.clone(), locked.clone()));
        // A has the lock now, so its unlock counts everywhere.
        set(&p.a, false);
        p.a.run();
        p.b.run();
        p.a.run();
        assert!(locks(&p.a).is_empty() && locks(&p.b).is_empty(), "{clock}");
    }
}

#[test]
fn a_lock_from_before_dates_is_taken_off_everywhere_by_whoever_has_it() {
    let p = Pair::new();
    let old = format!(
        "INSERT INTO agent_file_locks(workspace_id,path) VALUES('{}','main.tex')",
        p.ws
    );
    p.a.sql(&old);
    p.b.sql(&old);
    p.a.run();
    p.b.run();
    agent_locks::set(&p.b.store, &p.ws, "main.tex", false).unwrap();
    p.b.run();
    p.a.run();
    p.b.run();
    for d in [&p.a, &p.b] {
        assert!(agent_locks::list(&d.store, &p.ws).unwrap().is_empty());
    }
}

/// The project's folder may be a separate copy on each computer, as with Git.
#[test]
fn a_locked_folder_moved_on_one_computer_stays_locked_where_it_still_is() {
    let p = Pair::new();
    let locks = |d: &Device| {
        agent_locks::list(&d.store, &p.ws)
            .unwrap()
            .into_iter()
            .collect::<Vec<_>>()
    };
    for name in ["a/paper/raw", "b/paper/raw"] {
        dir(&p.dir, name);
    }
    agent_locks::set(&p.a.store, &p.ws, "raw", true).unwrap();
    p.a.run();
    p.b.run();
    studio_mutate(
        &p.a.store,
        StudioMutation {
            workspace_id: p.ws.clone(),
            operation_id: "move".into(),
            action: StudioAction::MoveEntry {
                from: "raw".into(),
                to: "source".into(),
            },
        },
    )
    .unwrap();
    p.a.run();
    p.b.run();
    p.a.run();
    assert_eq!(locks(&p.a), ["source"]);
    assert_eq!(locks(&p.b), ["raw", "source"]);
    // Once it has moved there too, the old path is free.
    fs::rename(p.dir.join("b/paper/raw"), p.dir.join("b/paper/source")).unwrap();
    p.b.run();
    assert_eq!(locks(&p.b), ["source"]);
}

#[test]
fn an_earlier_versions_library_ignores_the_locks_folder() {
    // Pipeline 1.8.4 reads `revisions`, `blobs` and `devices`, and refuses a
    // revision of a kind it doesn't know. Locks must therefore never be one.
    let p = Pair::new();
    agent_locks::set(&p.a.store, &p.ws, "main.tex", true).unwrap();
    p.a.run();
    for entry in fs::read_dir(root(&p.a).join("revisions"))
        .unwrap()
        .flatten()
    {
        let version: Value = serde_json::from_slice(&fs::read(entry.path()).unwrap()).unwrap();
        assert_eq!(version["format"], 3);
        assert!(
            version["kind"] == "layout"
                || records::SPECS.iter().any(|s| version["kind"] == s.kind)
                || transcripts::KINDS
                    .iter()
                    .any(|kind| version["kind"] == **kind),
            "{version}"
        );
    }
}

fn role(d: &Device) {
    d.sql("INSERT INTO sessions(id,workspace_id,title,created_at,updated_at) VALUES('role','project','Research discovery · critic-3','2026-12-01','2026-12-01'); INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','role','claude','thread',1,'2026-12-01'); INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('turn','binding','submission','completed','2026-12-01','2026-12-01','2026-12-01'); INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('question','binding','turn','native-1','userMessage','{\"text\":\"You are the critic.\"}',1,'2026-12-01','2026-12-01');");
}
const GRANT: &str = "INSERT INTO discovery_roles VALUES('role','project','run','rootkey',0,1,0)";

#[test]
fn a_discoverys_internal_conversations_stay_on_their_computer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    seed(&a);
    role(&a);
    a.sql(GRANT);
    a.run();
    b.run();
    assert_eq!(count(&b, "SELECT COUNT(*) FROM sessions"), 1);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM turns"), 0);
    a.store.delete_role_session("role").unwrap();
    a.run();
    assert_eq!(b.run().conflict_count, 0);
}

#[test]
fn an_internal_conversation_an_earlier_version_sent_is_archived_and_never_reviewed() {
    for seen_first in [true, false] {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = (
            Device::new(folder.path(), "A"),
            Device::new(folder.path(), "B"),
        );
        seed(&a);
        role(&a);
        // Sent as an ordinary conversation, as before the role was known here.
        a.run();
        a.sql(GRANT);
        if seen_first {
            b.run();
        }
        a.run();
        b.run();
        assert_eq!(
            count(
                &b,
                "SELECT COUNT(*) FROM sessions WHERE id='role' AND archived_at IS NOT NULL"
            ),
            1
        );
        assert_eq!(
            count(
                &a,
                "SELECT COUNT(*) FROM sessions WHERE id='role' AND archived_at IS NULL"
            ),
            1
        );
        // Renamed there, it neither waits nor comes back here.
        b.sql("UPDATE sessions SET title='Renamed' WHERE id='role'");
        b.run();
        let status = a.run();
        assert_eq!((status.conflict_count, status.pending.len()), (0, 0));
        a.store.delete_role_session("role").unwrap();
        let status = a.run();
        assert_eq!((status.conflict_count, status.pending.len()), (0, 0));
        assert_eq!(count(&a, "SELECT COUNT(*) FROM sessions"), 1);
        let status = b.run();
        assert_eq!((status.conflict_count, status.pending.len()), (0, 0));
        assert_eq!(count(&b, "SELECT COUNT(*) FROM turns"), 1);
    }
}

#[test]
fn an_internal_conversation_deleted_before_the_next_sync_is_no_deletion_to_review() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    seed(&a);
    role(&a);
    a.run();
    b.run();
    a.sql(GRANT);
    a.store.delete_role_session("role").unwrap();
    a.run();
    assert_eq!(b.run().conflict_count, 0);
    assert_eq!(count(&a, "SELECT COUNT(*) FROM sessions"), 1);
}

#[test]
fn the_item_of_a_waiting_edit_stays_on_its_computer() {
    let p = Pair::new();
    let task = |d: &Device| {
        count(
            d,
            "SELECT COUNT(*) FROM project_records WHERE kind='task' AND json_extract(body_json,'$.status')='open'",
        )
    };
    let on_a = p.chat(&p.a, "a", json!({"mode":"edit"}));
    conversation_copy::prepare(&p.a.store, &on_a).unwrap();
    p.a.run();
    p.b.run();
    assert_eq!((task(&p.a), task(&p.b)), (1, 0));

    // One an earlier version sent, and closed on the other computer.
    let (id, body): (String, String) =
        p.a.store
            .connection()
            .unwrap()
            .query_row(
                "SELECT id,body_json FROM project_records WHERE kind='task'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
    let mut closed: Value = serde_json::from_str(&body).unwrap();
    let config = config(&p.b.store.connection().unwrap()).unwrap().unwrap();
    let mut parents = Vec::new();
    for status in ["open", "rejected"] {
        closed["status"] = json!(status);
        let version = protocol::Version::new(
            "project_records",
            &id,
            parents,
            json!({"id":id,"workspace_id":p.ws,"kind":"task","body_json":closed}),
            &config.device_id,
            "B",
        )
        .unwrap();
        history::insert(&p.b.store.connection().unwrap(), &version, false).unwrap();
        parents = vec![version.id];
    }
    p.b.run();
    let status = p.a.run();
    assert_eq!((status.conflict_count, status.pending.len()), (0, 0));
    assert_eq!((task(&p.a), task(&p.b)), (1, 0));
    assert!(p.b.run().pending.is_empty());
}

#[test]
fn conflicts_are_named_by_what_the_researcher_wrote() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    seed(&a);
    a.sql("INSERT INTO project_records VALUES('task_1','project','task',1,'{\"objective\":\"Check Table 2\",\"anchorId\":null,\"expectedOutputs\":[],\"expectedChecks\":[],\"status\":\"open\"}','2026-12-01')");
    a.run();
    b.run();
    a.sql("UPDATE project_records SET body_json=json_set(body_json,'$.status','completed')");
    b.sql("UPDATE project_records SET body_json=json_set(body_json,'$.status','deferred')");
    a.run();
    assert_eq!(b.run().conflicts[0].title, "Check Table 2");
    let home = json!({"kind":"home","workspace_id":"project"});
    let title = records::described(
        &b.store.connection().unwrap(),
        "project_records",
        &home,
        "home_1",
    );
    assert_eq!(title.unwrap(), "Project settings · Study");
}

#[test]
fn a_large_library_is_written_in_batches_outside_the_pass() {
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    seed(&a);
    a.sql("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<300) INSERT INTO research_notes(id,workspace_id,kind,body,state,origin,created_at,updated_at) SELECT 'note'||i,'project','decision','Note '||i,'accepted','user','2026-12-01','2026-12-01' FROM n;");
    let revisions = root(&a).join("revisions");
    let files = || fs::read_dir(&revisions).unwrap().count();
    let status = pass(&a.store, gather(&a.store).unwrap(), Some(json!({})), None).unwrap();
    assert_eq!((files(), status.published), (0, 0));
    assert_eq!(status.unpublished, 303);
    let first = publish(&a.store, false).unwrap();
    assert!(first.remaining > 0 && first.remaining < 303);
    assert_eq!(first.unpublished, first.remaining);
    assert_eq!(files(), 303 - first.remaining);
    assert!(first.last_sync_at.is_none());
    // How many calls it takes depends on the disk; each one gets further.
    let mut last = first;
    while last.remaining > 0 {
        let next = publish(&a.store, false).unwrap();
        assert!(next.remaining < last.remaining);
        last = next;
    }
    assert_eq!((last.unpublished, files()), (0, 303));
    assert!(last.last_sync_at.is_some());
}

#[test]
fn incoming_documents_are_copied_before_the_pass() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    seed(&a);
    let blob = a.store.root_path().join("blobs/document.txt");
    fs::write(&blob, b"document").unwrap();
    a.store.connection().unwrap().execute("INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES('artifact','project','hash','text',8,'import',?1,'2026-12-01')",[blob.to_string_lossy().as_ref()]).unwrap();
    a.run();
    let incoming = receive(&b.store).unwrap().read().unwrap();
    assert!(incoming.copying());
    let incoming = copy_files(&b.store, incoming).unwrap();
    assert!(!incoming.copying());
    let hash = crate::sha256::hex(b"document");
    assert!(b
        .store
        .root_path()
        .join("blobs/synced")
        .join(&hash)
        .exists());
    // The pass needs nothing more from Dropbox.
    fs::remove_file(root(&b).join("blobs").join(&hash)).unwrap();
    let status = pass(&b.store, incoming, None, None).unwrap();
    assert!(status.pending.is_empty(), "{:?}", status.pending);
    assert_eq!(count(&b, "SELECT COUNT(*) FROM artifacts"), 1);
}

/// One record of every kind that syncs, as a library an earlier version filled.
fn fill(d: &Device) {
    seed(d);
    role(d);
    let blob = d.store.root_path().join("blobs/document.txt");
    fs::write(&blob, b"document").unwrap();
    let blob = blob.to_string_lossy().replace('\'', "''");
    let task = |objective: &str| json!({"objective":objective,"anchorId":null,"expectedOutputs":["paper.tex"],"expectedChecks":["Rebuild the accepted file combination"],"status":"completed"});
    let (save, item) = (task("Edit paper.tex"), task("Check Table 2"));
    d.sql(&format!(
        "INSERT INTO workspaces(id,name,parent_id,created_at,updated_at) VALUES('further','code','project','2026-12-01','2026-12-01');
         INSERT INTO papers(id,workspace_id,title,role,current_revision_id,created_at,updated_at) VALUES('paper','project','Paper','manuscript','version','2026-12-01','2026-12-01');
         INSERT INTO artifacts(id,workspace_id,content_hash,media_kind,size_bytes,origin,storage_reference,created_at) VALUES('artifact','project','hash','text',8,'import','{blob}','2026-12-01');
         INSERT INTO paper_revisions(id,paper_id,input_kind,entrypoint,dependency_manifest_json,content_hash,text_reference,compiled_artifact_id,extraction_json,capture_complete,captured_at) VALUES('version','paper','text','paper.txt','[]','hash','{blob}','artifact','{{}}',1,'2026-12-01');
         INSERT INTO research_notes(id,workspace_id,paper_id,kind,body,state,origin,created_at,updated_at) VALUES('note','project','paper','decision','Cluster by state','accepted','user','2026-12-01','2026-12-01');
         INSERT INTO sources(id,workspace_id,title,identifiers_json,created_at,updated_at) VALUES('source','project','A source','{{}}','2026-12-01','2026-12-01');
         INSERT INTO source_versions(id,source_id,access_state,acquired_via,text_reference,created_at) VALUES('read','source','full','import','{blob}','2026-12-01');
         INSERT INTO project_records VALUES('save','project','task',1,'{save}','2026-12-01');
         INSERT INTO project_records VALUES('item','project','task',1,'{item}','2026-12-01');
         INSERT INTO project_records VALUES('waiting','project','task',1,'{item}','2026-12-01');
         INSERT INTO project_records VALUES('anchor','project','anchor',1,'{{\"selection\":{{\"quote\":\"A passage\"}}}}','2026-12-01');
         INSERT INTO project_records VALUES('edit','project','checkpoint',1,'{{\"taskId\":\"save\",\"state\":\"accepted\",\"base\":{{}}}}','2026-12-01');"
    ));
}
/// What each kind holds, by ID.
fn held(d: &Device) -> Vec<(&'static str, i64)> {
    records::SPECS
        .iter()
        .map(|spec| {
            let (kind, filter) = (spec.kind, spec.filter);
            (
                kind,
                count(d, &format!("SELECT COUNT(*) FROM {kind}{filter}")),
            )
        })
        .collect()
}
fn deletions(d: &Device) -> usize {
    fs::read_dir(root(d).join("revisions"))
        .unwrap()
        .flatten()
        .map(|entry| fs::read(entry.path()).unwrap())
        .map(|bytes| serde_json::from_slice::<Value>(&bytes).unwrap())
        .filter(|version| version["value"].is_null())
        .count()
}

#[test]
fn a_library_an_earlier_version_filled_loses_nothing_on_either_computer() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    let settled = |d: &Device| {
        let status = d.run();
        assert_eq!(
            (status.conflict_count, status.pending),
            (0, Vec::<String>::new())
        );
    };
    fill(&a);
    settled(&a);
    settled(&b);
    let all = held(&a);
    assert_eq!(held(&b), all);
    // A updates: its role and its conversation's item are known, and who saved.
    a.sql(GRANT);
    a.sql("UPDATE project_records SET body_json=json_set(body_json,'$.automatic',json('true')) WHERE id='waiting'; DROP INDEX project_open_edits;");
    a.sql(include_str!("../migrations/049_edit_authors.sql"));
    assert_eq!(count(&a, "SELECT COUNT(*) FROM project_records WHERE kind='task' AND json_extract(body_json,'$.origin')='unknown'"), 1);
    for d in [&a, &b, &a, &b] {
        settled(d);
        assert_eq!(held(d), all);
    }
    // Work on either side still reaches the other.
    a.sql("UPDATE research_notes SET body='From A',revision=2; UPDATE project_records SET body_json=json_set(body_json,'$.objective','From A') WHERE id='item'");
    b.sql("UPDATE papers SET title='From B'; UPDATE sources SET title='From B'");
    for d in [&a, &b, &a] {
        settled(d);
    }
    for d in [&a, &b] {
        assert_eq!(count(d, "SELECT (SELECT body FROM research_notes)='From A' AND (SELECT json_extract(body_json,'$.objective') FROM project_records WHERE id='item')='From A' AND (SELECT title FROM papers)='From B' AND (SELECT title FROM sources)='From B'"), 1);
    }
    // A leaves, both work, and A comes back.
    stop(&a.store).unwrap();
    a.sql("UPDATE research_notes SET body='A alone',revision=3; DELETE FROM project_records WHERE id='anchor'");
    b.sql("UPDATE papers SET title='B alone'");
    settled(&b);
    set_up(&a, folder.path(), true).unwrap();
    let status = a.run();
    let mut review: Vec<_> = status.conflicts.iter().map(|c| c.kind.clone()).collect();
    review.sort();
    assert_eq!(review, ["papers", "research_notes"]);
    assert_eq!(status.pending, Vec::<String>::new());
    b.run();
    a.run();
    assert_eq!((held(&a), held(&b)), (all.clone(), all));
    assert_eq!(count(&a, "SELECT body='A alone' FROM research_notes"), 1);
    assert_eq!(count(&b, "SELECT title='B alone' FROM papers"), 1);
    assert_eq!(deletions(&a), 0);
}

/// Every table is either synced or named here with the reason it isn't, so a
/// new kind of record can't be left out unnoticed.
#[test]
fn every_table_syncs_or_is_a_known_exception() {
    /// Research the guide and the settings page say stays on its computer.
    const TOLD: &[&str] = &[
        "claim_versions",
        "claims",
        "desk_records",
        "evidence_links",
        "passage_comments",
        "presets",
        "research_executions",
        "structured_results",
        "workspace_configs",
    ];
    /// This computer's own permissions, settings, runtimes, jobs, indexes,
    /// automations and journals.
    const LOCAL: &[&str] = &[
        "acquisition_settings",
        "change_log",
        "chat_approvals",
        "config_snapshots",
        "context_snapshots",
        "conversation_tool_receipts",
        "data_policies",
        "desk_context",
        "desk_note_versions",
        "discovery_roles",
        "exchange_bases",
        "exchange_conflicts",
        "exchange_imports",
        "execution_authorizations",
        "execution_jobs",
        "execution_plan_state",
        "execution_profiles",
        "experiment_attempts",
        "experiment_runs",
        "performance_samples",
        "preferences",
        "project_copy_updates",
        "project_operations",
        "project_record_history",
        "recipe_definitions",
        "recipe_runs",
        "research_attention",
        "research_evaluations",
        "research_followups",
        "research_index_state",
        "retained_blobs",
        "review_handoffs",
        "scheduled_checks",
        "session_bindings",
        "session_context_items",
        "storage_trash",
        "store_location",
        "task_delivery_files",
        "task_exchanges",
        "tool_receipts",
        "verification_records",
    ];
    let folder = tempfile::tempdir().unwrap();
    let a = Device::new(folder.path(), "A");
    let tables: BTreeSet<String> = a
        .store
        .connection()
        .unwrap()
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' AND name NOT LIKE '%_fts%' AND name NOT LIKE 'sync_%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let decided: BTreeSet<String> = records::SPECS
        .iter()
        .map(|spec| spec.kind)
        .chain(transcripts::KINDS)
        .chain(["agent_file_locks"])
        .chain(TOLD.iter().copied())
        .chain(LOCAL.iter().copied())
        .map(String::from)
        .collect();
    assert_eq!(
        tables, decided,
        "decide whether a new table syncs, and tell the researcher if it doesn't"
    );
}
