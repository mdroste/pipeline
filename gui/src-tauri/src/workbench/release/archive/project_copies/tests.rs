use super::*;
use crate::workbench::{
    project::{self, ProjectAction, ProjectMutation},
    release,
    store::CreateWorkspaceRequest,
};
use std::collections::BTreeMap;

fn copy_directory(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_directory(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), dest).unwrap();
        }
    }
}

#[test]
fn copied_data_folders_explicitly_recover_private_and_git_edits_without_losing_work() {
    for git in [false, true] {
        let f = fixture();
        fs::write(f.copy.join("main.tex"), "uncaptured edit").unwrap();
        fs::write(f.copy.join("new.txt"), "unreviewed work").unwrap();
        if git {
            fs::write(
                f.copy.join(".git"),
                "gitdir: /old/repository/worktrees/edit",
            )
            .unwrap();
            f.store.connection().unwrap().execute("UPDATE project_records SET revision=revision+1,body_json=json_set(body_json,'$.backend','git') WHERE id=?1", [&f.cp]).unwrap();
        }
        let old = f.store.root_path().to_path_buf();
        let identity = root_identity(&f.copy).unwrap();
        drop(f.store);
        let copied = f.temp.path().join("copied");
        copy_directory(&old, &copied);
        let store = Store::open_at(&copied).unwrap();
        let target = copied.join("project-copies").join(&f.ws).join(&f.cp);
        assert_ne!(root_identity(&target).unwrap(), identity);
        assert!(project::session_task_root(&store, &f.ws, &f.cp).is_err());
        let recovered = mutate(
            &store,
            &f.ws,
            ProjectAction::RecoverCopy {
                checkpoint_id: f.cp.clone(),
                expected_revision: if git { 2 } else { 1 },
            },
        );
        assert_eq!(recovered["body"]["backend"], "copy");
        assert!(recovered["body"]["checkedExecutionIds"]
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(
            fs::read_to_string(
                project::session_task_root(&store, &f.ws, &f.cp)
                    .unwrap()
                    .join("new.txt")
            )
            .unwrap(),
            "unreviewed work"
        );
        if git {
            assert!(!target.join(".git").exists());
            assert!(f.copy.join(".git").exists());
        }
        export(&store, &f.temp.path().join("recovered.pwrx")).unwrap();
        apply_and_undo(&store, &f.ws, &f.cp, &f.root);
    }
}

#[test]
fn explicit_discard_of_a_settled_oversized_copy_unblocks_backup_and_preserves_snapshots() {
    let f = fixture();
    let oversized = fs::File::create(f.copy.join("huge.bin")).unwrap();
    oversized.set_len(MAX_ENTRY_BYTES + 1).unwrap();
    drop(oversized);
    let refused = project::mutate(
        &f.store,
        ProjectMutation {
            workspace_id: f.ws.clone(),
            operation_id: "unfinished-discard".into(),
            action: ProjectAction::DiscardCopy {
                checkpoint_id: f.cp.clone(),
                expected_revision: 1,
            },
        },
    );
    assert!(refused.is_err());
    assert!(f.copy.exists());
    let rejected = mutate(
        &f.store,
        &f.ws,
        ProjectAction::Reject {
            checkpoint_id: f.cp.clone(),
        },
    );
    let error = export(&f.store, &f.temp.path().join("blocked.pwrx")).unwrap_err();
    assert!(error.message.contains("“Edit” in “Copy backup”"));
    assert!(error.message.contains("Delete retained copy"));
    let discarded = mutate(
        &f.store,
        &f.ws,
        ProjectAction::DiscardCopy {
            checkpoint_id: f.cp.clone(),
            expected_revision: rejected["revision"].as_i64().unwrap(),
        },
    );
    assert_eq!(discarded["body"]["copyDiscarded"], true);
    assert_eq!(discarded["body"]["base"], rejected["body"]["base"]);
    assert!(!f.copy.exists());
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "original"
    );
    backup(&f);
}

/// Windows can't hold this name, so only other systems can test it.
#[cfg(unix)]
#[test]
fn a_name_that_cannot_travel_stops_an_unfinished_edit_by_name_and_leaves_out_a_finished_copy() {
    let f = fixture();
    let file = "refs/Who Pays the Corporate Tax?.pdf";
    fs::create_dir(f.copy.join("refs")).unwrap();
    fs::write(f.copy.join(file), "%PDF").unwrap();
    let path = f.temp.path().join("backup.pwrx");
    fs::write(&path, "previous backup").unwrap();
    let error = export(&f.store, &path).unwrap_err().message;
    assert!(
        error.contains(&format!("“Edit” in “Copy backup”: {file}.")),
        "{error}"
    );
    assert!(error.contains("accept or discard"), "{error}");
    assert!(!error.contains("Deleted projects"), "{error}");
    assert_eq!(fs::read_to_string(&path).unwrap(), "previous backup");

    mutate(
        &f.store,
        &f.ws,
        ProjectAction::Reject {
            checkpoint_id: f.cp.clone(),
        },
    );
    assert!(f.copy.join(file).exists());
    let report = release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: path.to_string_lossy().into(),
        },
    )
    .unwrap();
    assert_eq!(report.left_out.len(), 1);
    assert_eq!(
        report.left_out[0].items,
        [format!("“Edit” in “Copy backup”: {file}")]
    );
    // The edit comes back settled, and its missing copy blocks nothing there.
    let restored = restore(&f, &path);
    assert_eq!(checkpoint_state(&restored, &f.ws, &f.cp), "rejected");
    assert!(!restored
        .root_path()
        .join("project-copies")
        .join(&f.ws)
        .join(&f.cp)
        .exists());
    export(&restored, &f.temp.path().join("next.pwrx")).unwrap();
}

/// An edit an earlier version closed once part of it was accepted takes no
/// further changes until it is reopened, so it counts as finished: its copy
/// never stops a backup and can be deleted.
#[cfg(unix)]
#[test]
fn an_edit_closed_in_part_is_finished_for_backups_and_its_copy_can_be_deleted() {
    let f = fixture();
    fs::write(f.copy.join("main.tex"), "accepted edit").unwrap();
    fs::write(f.copy.join("other.tex"), "not accepted").unwrap();
    fs::write(f.copy.join("a?.tex"), "x").unwrap();
    let captured = mutate(
        &f.store,
        &f.ws,
        ProjectAction::CaptureChanges {
            checkpoint_id: f.cp.clone(),
        },
    );
    let application = mutate(
        &f.store,
        &f.ws,
        ProjectAction::Apply {
            checkpoint_id: f.cp.clone(),
            paths: vec!["main.tex".into()],
            expected_revision: captured["revision"].as_i64().unwrap(),
        },
    );
    assert_eq!(checkpoint_state(&f.store, &f.ws, &f.cp), "review");
    for (id, field, value) in [
        (f.cp.as_str(), "$.state", "partially_accepted"),
        (application["id"].as_str().unwrap(), "$.direction", "accept"),
    ] {
        f.store
            .connection()
            .unwrap()
            .execute(
                "UPDATE project_records SET revision=revision+1,body_json=json_set(body_json,?2,?3) WHERE id=?1",
                [id, field, value],
            )
            .unwrap();
    }
    let path = f.temp.path().join("part.pwrx");
    let report = release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: path.to_string_lossy().into(),
        },
    )
    .unwrap();
    assert_eq!(
        report.left_out[0].items,
        ["“Edit” in “Copy backup”: a?.tex"]
    );
    // What only the copy held is said to be gone.
    let reason = &report.left_out[0].reason;
    assert!(reason.contains("Changes you didn't accept"), "{reason}");
    assert!(reason.contains("written after the last check"), "{reason}");

    // Undo works without the copy, there and here, and ends the edit.
    let undo = |store: &Store| {
        mutate(
            store,
            &f.ws,
            ProjectAction::Undo {
                application_id: application["id"].as_str().unwrap().into(),
            },
        );
        assert_eq!(checkpoint_state(store, &f.ws, &f.cp), "undone");
        assert_eq!(
            fs::read_to_string(f.root.join("main.tex")).unwrap(),
            "original"
        );
        export(store, &f.temp.path().join("next.pwrx")).unwrap();
    };
    let restored = restore(&f, &path);
    undo(&restored);
    fs::write(f.root.join("main.tex"), "accepted edit").unwrap();
    let revision = f
        .store
        .connection()
        .unwrap()
        .query_row(
            "SELECT revision FROM project_records WHERE id=?1",
            [&f.cp],
            |row| row.get(0),
        )
        .unwrap();
    mutate(
        &f.store,
        &f.ws,
        ProjectAction::DiscardCopy {
            checkpoint_id: f.cp.clone(),
            expected_revision: revision,
        },
    );
    assert!(!f.copy.exists());
    undo(&f.store);
}

#[cfg(unix)]
#[test]
fn an_unfinished_edit_in_a_deleted_project_says_to_restore_the_project_first() {
    let f = fixture();
    fs::write(f.copy.join("a?.tex"), "x").unwrap();
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE workspaces SET archived_at='2026-12-01T00:00:00Z'",
            [],
        )
        .unwrap();
    let error = export(&f.store, &f.temp.path().join("deleted.pwrx"))
        .unwrap_err()
        .message;
    assert!(
        error.contains("First restore “Copy backup” under Deleted projects."),
        "{error}"
    );
}

#[test]
fn explicitly_removing_an_accepted_copy_preserves_undo_after_backup_restore() {
    let f = fixture();
    fs::write(f.copy.join("main.tex"), "accepted edit").unwrap();
    let captured = mutate(
        &f.store,
        &f.ws,
        ProjectAction::CaptureChanges {
            checkpoint_id: f.cp.clone(),
        },
    );
    let application = mutate(
        &f.store,
        &f.ws,
        ProjectAction::Apply {
            checkpoint_id: f.cp.clone(),
            paths: vec!["main.tex".into()],
            expected_revision: captured["revision"].as_i64().unwrap(),
        },
    );
    let revision = f
        .store
        .connection()
        .unwrap()
        .query_row(
            "SELECT revision FROM project_records WHERE workspace_id=?1 AND id=?2",
            [&f.ws, &f.cp],
            |row| row.get(0),
        )
        .unwrap();
    mutate(
        &f.store,
        &f.ws,
        ProjectAction::DiscardCopy {
            checkpoint_id: f.cp.clone(),
            expected_revision: revision,
        },
    );
    assert!(!f.copy.exists());
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "accepted edit"
    );
    let restored = restore(&f, &backup(&f));
    mutate(
        &restored,
        &f.ws,
        ProjectAction::Undo {
            application_id: application["id"].as_str().unwrap().into(),
        },
    );
    assert_eq!(
        fs::read_to_string(f.root.join("main.tex")).unwrap(),
        "original"
    );
    export(
        &restored,
        &f.temp.path().join("after-explicit-removal-undo.pwrx"),
    )
    .unwrap();
}

#[test]
fn recovery_and_discard_refuse_a_replacement_at_the_original_path() {
    let f = fixture();
    let rejected = mutate(
        &f.store,
        &f.ws,
        ProjectAction::Reject {
            checkpoint_id: f.cp.clone(),
        },
    );
    fs::rename(&f.copy, f.copy.with_extension("original")).unwrap();
    fs::create_dir(&f.copy).unwrap();
    fs::write(f.copy.join("unrelated.txt"), "keep").unwrap();
    for action in [
        ProjectAction::RecoverCopy {
            checkpoint_id: f.cp.clone(),
            expected_revision: rejected["revision"].as_i64().unwrap(),
        },
        ProjectAction::DiscardCopy {
            checkpoint_id: f.cp.clone(),
            expected_revision: rejected["revision"].as_i64().unwrap(),
        },
    ] {
        assert!(project::mutate(
            &f.store,
            ProjectMutation {
                workspace_id: f.ws.clone(),
                operation_id: release::new_id("test").unwrap(),
                action
            }
        )
        .is_err());
    }
    assert_eq!(
        fs::read_to_string(f.copy.join("unrelated.txt")).unwrap(),
        "keep"
    );
}

struct Fixture {
    temp: tempfile::TempDir,
    store: Store,
    ws: String,
    cp: String,
    root: PathBuf,
    copy: PathBuf,
}
fn mutate(store: &Store, ws: &str, action: ProjectAction) -> Value {
    project::mutate(
        store,
        ProjectMutation {
            workspace_id: ws.into(),
            operation_id: release::new_id("test").unwrap(),
            action,
        },
    )
    .unwrap()
}
fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("research");
    fs::create_dir(&root).unwrap();
    fs::write(root.join("main.tex"), "original").unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Copy backup".into(),
            root: Some(root.to_string_lossy().into()),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    let task = mutate(
        &store,
        &ws,
        ProjectAction::CreateTask {
            objective: "Edit".into(),
            anchor_id: None,
            expected_outputs: vec![],
            expected_checks: vec![],
        },
    );
    let cp = mutate(
        &store,
        &ws,
        ProjectAction::Checkpoint {
            task_id: task["id"].as_str().unwrap().into(),
            paths: vec!["main.tex".into()],
            backend: "copy".into(),
        },
    )["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let copy = project::session_task_root(&store, &ws, &cp).unwrap();
    project::task_session(&store, &ws, &cp).unwrap();
    Fixture {
        temp,
        store,
        ws,
        cp,
        root,
        copy,
    }
}
fn backup(f: &Fixture) -> PathBuf {
    let path = f.temp.path().join("backup.pwrx");
    release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: path.to_string_lossy().into(),
        },
    )
    .unwrap();
    path
}
fn restore(f: &Fixture, archive: &Path) -> Store {
    let target = Store::open_at(&f.temp.path().join("restored")).unwrap();
    let root = f.store.workspace(&f.ws).unwrap().root.unwrap();
    release::import_archive(
        &target,
        release::ImportArchiveRequest {
            path: archive.to_string_lossy().into(),
            root_mappings: BTreeMap::from([(root.clone(), Some(root))]),
        },
    )
    .unwrap();
    target
}
fn apply_and_undo(store: &Store, ws: &str, cp: &str, root: &Path) {
    let captured = mutate(
        store,
        ws,
        ProjectAction::CaptureChanges {
            checkpoint_id: cp.into(),
        },
    );
    let application = mutate(
        store,
        ws,
        ProjectAction::Apply {
            checkpoint_id: cp.into(),
            paths: vec!["main.tex".into()],
            expected_revision: captured["revision"].as_i64().unwrap(),
        },
    );
    assert_eq!(
        fs::read_to_string(root.join("main.tex")).unwrap(),
        "uncaptured edit"
    );
    mutate(
        store,
        ws,
        ProjectAction::Undo {
            application_id: application["id"].as_str().unwrap().into(),
        },
    );
    assert_eq!(
        fs::read_to_string(root.join("main.tex")).unwrap(),
        "original"
    );
}

#[test]
fn uncaptured_private_files_round_trip_and_the_restored_edit_still_applies_and_undoes() {
    let f = fixture();
    fs::write(f.copy.join("main.tex"), "uncaptured edit").unwrap();
    fs::create_dir_all(f.copy.join("generated/empty")).unwrap();
    fs::write(f.copy.join("generated/new.txt"), "new working file").unwrap();
    let archive = backup(&f);
    let restored = restore(&f, &archive);
    let copy = project::session_task_root(&restored, &f.ws, &f.cp).unwrap();
    assert_eq!(
        project::editor_file(&restored, &f.ws, Some(&f.cp), "main.tex")
            .unwrap()
            .content,
        "uncaptured edit"
    );
    assert_eq!(
        fs::read_to_string(copy.join("generated/new.txt")).unwrap(),
        "new working file"
    );
    assert!(copy.join("generated/empty").is_dir());
    // A fresh conversation can bind to the restored checkpoint. Native runtime
    // bindings are deliberately retired by the existing archive restore policy.
    project::task_session(&restored, &f.ws, &f.cp).unwrap();
    apply_and_undo(&restored, &f.ws, &f.cp, &f.root);
}

#[test]
fn legacy_checkpoints_without_private_directory_identity_do_not_block_store_open() {
    let f = fixture();
    f.store.connection().unwrap().execute(
        "UPDATE project_records SET body_json=json_remove(body_json,'$.taskRootIdentity') WHERE id=?1",
        [&f.cp],
    ).unwrap();
    let path = f.store.root_path().to_path_buf();
    drop(f.store);
    Store::open_at(&path).unwrap();
}

#[test]
fn private_copies_remain_usable_after_two_store_moves_but_replacement_is_refused() {
    let f = fixture();
    fs::write(f.copy.join("main.tex"), "uncaptured edit").unwrap();
    let old = f.store.root_path().to_path_buf();
    drop(f.store);
    let first = f.temp.path().join("moved");
    fs::rename(old, &first).unwrap();
    let store = Store::open_at(&first).unwrap();
    assert_eq!(
        project::editor_file(&store, &f.ws, Some(&f.cp), "main.tex")
            .unwrap()
            .content,
        "uncaptured edit"
    );
    drop(store);
    let second = f.temp.path().join("moved-again");
    fs::rename(first, &second).unwrap();
    let store = Store::open_at(&second).unwrap();
    apply_and_undo(&store, &f.ws, &f.cp, &f.root);
    let copy = project::session_task_root(&store, &f.ws, &f.cp).unwrap();
    fs::rename(&copy, copy.with_extension("original")).unwrap();
    fs::create_dir(&copy).unwrap();
    assert!(project::session_task_root(&store, &f.ws, &f.cp).is_err());
}

#[test]
fn invalid_copy_payloads_fail_validation_before_installing_files() {
    let f = fixture();
    let staging = tempfile::tempdir().unwrap();
    let copies = stage(&f.store, &f.store.connection().unwrap(), staging.path())
        .unwrap()
        .copies;
    let db = f.store.connection().unwrap();
    let mut invalid = copies.clone();
    invalid[0].files[0].path = "../outside".into();
    assert!(validate(&invalid, &db, staging.path(), &mut HashSet::new()).is_err());
    invalid = copies.clone();
    invalid[0].checkpoint_id = "unowned".into();
    assert!(validate(&invalid, &db, staging.path(), &mut HashSet::new()).is_err());
    invalid = copies.clone();
    invalid[0].files[0].sha256 = "wrong".into();
    assert!(validate(&invalid, &db, staging.path(), &mut HashSet::new()).is_err());
    invalid = copies.clone();
    invalid.push(copies[0].clone());
    assert!(validate(&invalid, &db, staging.path(), &mut HashSet::new()).is_err());
}

#[test]
fn missing_unsettled_copy_does_not_replace_an_existing_backup() {
    let f = fixture();
    let archive = backup(&f);
    let original = fs::read(&archive).unwrap();
    fs::rename(&f.copy, f.copy.with_extension("missing")).unwrap();
    assert!(release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: archive.to_string_lossy().into()
        }
    )
    .is_err());
    assert_eq!(fs::read(archive).unwrap(), original);
}

#[test]
fn a_copy_changed_during_staging_keeps_the_previous_backup() {
    let f = fixture();
    let archive = backup(&f);
    let before = fs::read(&archive).unwrap();
    let path = f.copy.join("main.tex");
    AFTER_STAGE.with(|hook| {
        *hook.borrow_mut() = Some(Box::new(move || fs::write(path, "external edit").unwrap()))
    });
    assert!(release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: archive.to_string_lossy().into()
        }
    )
    .is_err());
    assert_eq!(fs::read(archive).unwrap(), before);
}

#[test]
fn git_copy_content_restores_without_the_original_hosts_git_link() {
    let f = fixture();
    f.store.connection().unwrap().execute("UPDATE project_records SET body_json=json_set(body_json,'$.backend','git') WHERE id=?1", [&f.cp]).unwrap();
    fs::write(f.copy.join(".git"), "gitdir: /another/hosts/repository").unwrap();
    fs::write(f.copy.join("main.tex"), "uncaptured edit").unwrap();
    let restored = restore(&f, &backup(&f));
    let copy = project::session_task_root(&restored, &f.ws, &f.cp).unwrap();
    assert!(!copy.join(".git").exists());
    assert_eq!(
        fs::read_to_string(copy.join("main.tex")).unwrap(),
        "uncaptured edit"
    );
    apply_and_undo(&restored, &f.ws, &f.cp, &f.root);
}

#[test]
fn an_uncommitted_restore_removes_only_its_new_copy_tree() {
    let f = fixture();
    let target = Store::open_at(&f.temp.path().join("destination")).unwrap();
    let staging = tempfile::tempdir().unwrap();
    let db = f.store.connection().unwrap();
    let copies = stage(&f.store, &db, staging.path()).unwrap().copies;
    // Installation changes only this disposable database and destination tree.
    let mut installed = super::super::recovery::Attempt::new(&target).unwrap();
    install(&target, &copies, staging.path(), &db, &mut installed).unwrap();
    assert!(target.root_path().join("project-copies").exists());
    drop(installed);
    assert!(!target.root_path().join("project-copies").exists());
    assert!(f.copy.join("main.tex").exists());
}

#[test]
fn restore_never_overwrites_existing_private_working_files() {
    let f = fixture();
    let staging = tempfile::tempdir().unwrap();
    let db = f.store.connection().unwrap();
    let copies = stage(&f.store, &db, staging.path()).unwrap().copies;
    let mut attempt = super::super::recovery::Attempt::new(&f.store).unwrap();
    assert!(install(&f.store, &copies, staging.path(), &db, &mut attempt).is_err());
    assert_eq!(
        fs::read_to_string(f.copy.join("main.tex")).unwrap(),
        "original"
    );
}

#[cfg(unix)]
#[test]
fn links_are_refused_and_executable_files_keep_their_mode() {
    use std::os::unix::fs::{symlink, PermissionsExt};
    let f = fixture();
    symlink(&f.root, f.copy.join("outside")).unwrap();
    assert!(stage(&f.store, &f.store.connection().unwrap(), f.temp.path()).is_err());
    fs::remove_file(f.copy.join("outside")).unwrap();
    fs::set_permissions(f.copy.join("main.tex"), fs::Permissions::from_mode(0o700)).unwrap();
    let restored = restore(&f, &backup(&f));
    let copy = project::session_task_root(&restored, &f.ws, &f.cp).unwrap();
    assert_ne!(
        fs::metadata(copy.join("main.tex"))
            .unwrap()
            .permissions()
            .mode()
            & 0o111,
        0
    );
}

/// Apply the fixture edit, then remove its copy as an editor save's reclaim does.
fn apply_and_reclaim(f: &Fixture) -> String {
    fs::write(f.copy.join("main.tex"), "uncaptured edit").unwrap();
    let captured = mutate(
        &f.store,
        &f.ws,
        ProjectAction::CaptureChanges {
            checkpoint_id: f.cp.clone(),
        },
    );
    let application = mutate(
        &f.store,
        &f.ws,
        ProjectAction::Apply {
            checkpoint_id: f.cp.clone(),
            paths: vec!["main.tex".into()],
            expected_revision: captured["revision"].as_i64().unwrap(),
        },
    );
    fs::remove_dir_all(&f.copy).unwrap();
    application["id"].as_str().unwrap().to_owned()
}

fn checkpoint_state(store: &Store, ws: &str, cp: &str) -> String {
    let body: String = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT body_json FROM project_records WHERE workspace_id=?1 AND id=?2",
            [ws, cp],
            |row| row.get(0),
        )
        .unwrap();
    serde_json::from_str::<Value>(&body).unwrap()["state"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn export(store: &Store, path: &Path) -> WorkbenchResult<()> {
    release::export_archive(
        store,
        release::ExportArchiveRequest {
            path: path.to_string_lossy().into(),
        },
    )
    .map(|_| ())
}

#[test]
fn undoing_an_edit_whose_copy_was_reclaimed_keeps_backups_working() {
    let f = fixture();
    let application = apply_and_reclaim(&f);
    mutate(
        &f.store,
        &f.ws,
        ProjectAction::Undo {
            application_id: application,
        },
    );
    assert_eq!(checkpoint_state(&f.store, &f.ws, &f.cp), "undone");
    export(&f.store, &f.temp.path().join("after-undo.pwrx")).unwrap();
}

#[test]
fn a_reclaimed_copy_does_not_block_backups_after_a_store_move() {
    let f = fixture();
    apply_and_reclaim(&f);
    let old = f.store.root_path().to_path_buf();
    drop(f.store);
    let moved = f.temp.path().join("moved");
    fs::rename(old, &moved).unwrap();
    let store = Store::open_at(&moved).unwrap();
    assert_eq!(checkpoint_state(&store, &f.ws, &f.cp), "accepted");
    export(&store, &f.temp.path().join("after-move.pwrx")).unwrap();
}

#[test]
fn a_reclaimed_copy_does_not_block_backups_after_a_restore_elsewhere() {
    let f = fixture();
    apply_and_reclaim(&f);
    let restored = restore(&f, &backup(&f));
    export(&restored, &f.temp.path().join("after-restore.pwrx")).unwrap();
}

#[test]
fn interrupted_restore_reopens_before_or_after_the_database_commit() {
    const ROOT: &str = "PIPELINE_TEST_RESTORE_ROOT";
    const STEP: &str = "PIPELINE_TEST_RESTORE_INTERRUPT";
    if let Some(root) = std::env::var_os(ROOT) {
        let root = Path::new(&root);
        let target = Store::open_at(&root.join("target")).unwrap();
        let project = root
            .join("research")
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        release::import_archive(
            &target,
            release::ImportArchiveRequest {
                path: root.join("backup.pwrx").to_string_lossy().into_owned(),
                root_mappings: BTreeMap::from([(project.clone(), Some(project))]),
            },
        )
        .unwrap();
        panic!("Restore missed the requested interruption");
    }

    for step in [
        "project-copies",
        "conversations",
        "before-copy",
        "committed",
    ] {
        let f = fixture();
        let session = f
            .store
            .create_session(crate::workbench::store::CreateSessionRequest {
                workspace_id: Some(f.ws.clone()),
                title: "With files".into(),
                operation_id: "make-session".into(),
            })
            .unwrap()
            .record
            .id;
        let relative = Path::new("jobs/conversations")
            .join(&session)
            .join("note.txt");
        let original = f.store.root_path().join(&relative);
        fs::create_dir_all(original.parent().unwrap()).unwrap();
        fs::write(original, "saved").unwrap();
        let archive = backup(&f);
        let target = f.temp.path().join("target");
        let test_name = crate::test_home::test_name(
            module_path!(),
            "interrupted_restore_reopens_before_or_after_the_database_commit",
        );
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &test_name, "--nocapture"])
            .env(ROOT, f.temp.path())
            .env(STEP, step)
            .env("TMPDIR", f.temp.path())
            .env("TEMP", f.temp.path())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(92), "{step}");
        assert!(target.join("project-copies").exists());
        assert_eq!(target.join(&relative).exists(), step != "project-copies");
        fs::write(target.join("untouched"), "my file").unwrap();
        if step == "before-copy" {
            fs::write(target.join("project-copies/extra"), "keep").unwrap();
        }
        let reopened = Store::open_at(&target).unwrap();
        let project = f.store.workspace(&f.ws).unwrap().root.unwrap();
        let request = release::ImportArchiveRequest {
            path: archive.to_string_lossy().into_owned(),
            root_mappings: BTreeMap::from([(project.clone(), Some(project))]),
        };
        if step == "committed" {
            assert!(release::import_archive(&reopened, request).is_err());
        } else {
            assert!(!target.join("project-copies").exists());
            assert!(!target.join("jobs/conversations").exists());
            release::import_archive(&reopened, request).unwrap();
        }
        if step == "before-copy" {
            let held = fs::read_dir(&target)
                .unwrap()
                .flatten()
                .find(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .starts_with(".interrupted-restore-")
                })
                .unwrap();
            assert_eq!(
                fs::read_to_string(held.path().join("files/extra")).unwrap(),
                "keep"
            );
        }
        assert_eq!(
            fs::read_to_string(target.join("untouched")).unwrap(),
            "my file"
        );
        assert_eq!(fs::read_to_string(target.join(relative)).unwrap(), "saved");
        assert!(reopened.session_snapshot(&session).is_ok());
        assert!(project::session_task_root(&reopened, &f.ws, &f.cp)
            .unwrap()
            .join("main.tex")
            .is_file());
    }
}

#[test]
fn remapped_history_requires_confirmation_and_matching_files_before_undo() {
    for interrupted in [false, true] {
        let f = fixture();
        let id = apply_and_reclaim(&f);
        if interrupted {
            f.store.connection().unwrap().execute("UPDATE project_records SET revision=revision+1,body_json=json_set(body_json,'$.state','recovery_required') WHERE id=?1",[&id]).unwrap();
        }
        let archive = backup(&f);
        let new_root = f.temp.path().join("research-clone");
        copy_directory(&f.root, &new_root);
        let store = Store::open_at(&f.temp.path().join("elsewhere")).unwrap();
        let old = f.store.workspace(&f.ws).unwrap().root.unwrap();
        let new = new_root
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        release::import_archive(
            &store,
            release::ImportArchiveRequest {
                path: archive.to_string_lossy().into(),
                root_mappings: BTreeMap::from([(old, Some(new.clone()))]),
            },
        )
        .unwrap();
        let preview = project::home(&store, &f.ws).unwrap().applications.remove(0);
        assert_eq!(preview.body["revalidateIn"]["path"], new);
        let identity = root_identity(&new_root).unwrap();
        assert_eq!(preview.body["revalidateIn"]["identity"], identity);
        let verify = ProjectAction::RevalidateApplication {
            application_id: id.clone(),
            expected_revision: preview.revision,
            expected_root: new.clone(),
            expected_identity: identity,
        };
        let restore = if interrupted {
            ProjectAction::Recover {
                application_id: id.clone(),
            }
        } else {
            ProjectAction::Undo {
                application_id: id.clone(),
            }
        };
        let refuse = |action| {
            let result = project::mutate(
                &store,
                ProjectMutation {
                    workspace_id: f.ws.clone(),
                    operation_id: release::new_id("test").unwrap(),
                    action,
                },
            );
            assert!(result.is_err(), "{result:?}");
        };
        refuse(restore.clone());
        let path = new_root.join("main.tex");
        assert_eq!(fs::read(&path).unwrap(), b"uncaptured edit");
        fs::remove_file(&path).unwrap();
        refuse(verify.clone());
        fs::write(&path, "unrelated work").unwrap();
        refuse(verify.clone());
        assert_eq!(fs::read(&path).unwrap(), b"unrelated work");
        fs::write(&path, "uncaptured edit").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            refuse(verify.clone());
            fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
        }
        let mut stale = verify.clone();
        if let ProjectAction::RevalidateApplication {
            expected_identity, ..
        } = &mut stale
        {
            *expected_identity = "wrong folder".into();
        }
        refuse(stale);
        mutate(&store, &f.ws, verify);
        assert!(project::home(&store, &f.ws).unwrap().applications[0]
            .body
            .get("revalidateIn")
            .is_none());
        assert_eq!(fs::read(&path).unwrap(), b"uncaptured edit");
        mutate(&store, &f.ws, restore);
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert_eq!(
            fs::read(f.root.join("main.tex")).unwrap(),
            b"uncaptured edit"
        );
    }
}
