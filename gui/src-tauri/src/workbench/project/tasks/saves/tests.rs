use super::super::application::changed;
#[cfg(unix)]
use super::super::application::stage_file;
use super::*;
use crate::workbench::project::test_support::{capture, copy, fixture, Fixture};
use std::{fs, path::Path};

fn hidden_claims(folder: &Path) -> Vec<String> {
    fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".pipeline-apply-"))
        .collect()
}

fn pending_paths(f: &Fixture, cp: &str) -> Vec<String> {
    pending(&f.store, &f.ws, cp)
        .unwrap()
        .into_iter()
        .map(|(_, _, save)| serde_json::from_str::<CopySave>(&save).unwrap().path)
        .collect()
}

/// A save into the copy that fails after its original moved aside, with
/// the app stopping before it could put the original back.
#[cfg(unix)]
fn stopped_save(f: &Fixture, cp: &str) {
    crate::safety::simulate_sync_failure(Some((libc::EIO, true)));
    STOP_AFTER_FAILED_SAVE.with(|stop| stop.set(true));
    let saved = stage_file(
        &f.store,
        &f.ws,
        cp,
        "paper.tex",
        Some(&hash(b"original")),
        b"edited",
    );
    STOP_AFTER_FAILED_SAVE.with(|stop| stop.set(false));
    crate::safety::simulate_sync_failure(None);
    assert!(saved.is_err());
}

#[cfg(unix)]
#[test]
fn capture_recovers_a_save_stopped_between_the_claim_and_placement() {
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "original").unwrap();
    let c = copy(&f, &["paper.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task_root = Path::new(&body.task_root);
    stopped_save(&f, &c.id);
    // The state a crash leaves: the original under its claim, nothing at
    // the path, and the save's record.
    assert!(!task_root.join("paper.tex").exists());
    assert_eq!(hidden_claims(task_root).len(), 1);
    assert_eq!(pending_paths(&f, &c.id), ["paper.tex"]);
    let captured: Checkpoint = decode(&capture(&f, &c)).unwrap();
    assert!(changed(&captured).is_empty(), "{:?}", changed(&captured));
    assert_eq!(
        fs::read_to_string(task_root.join("paper.tex")).unwrap(),
        "original"
    );
    assert!(hidden_claims(task_root).is_empty());
    assert!(pending_paths(&f, &c.id).is_empty());
}

#[cfg(unix)]
#[test]
fn the_next_save_recovers_a_stopped_one_first() {
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "original").unwrap();
    let c = copy(&f, &["paper.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task_root = Path::new(&body.task_root);
    stopped_save(&f, &c.id);
    stage_file(
        &f.store,
        &f.ws,
        &c.id,
        "paper.tex",
        Some(&hash(b"original")),
        b"second",
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(task_root.join("paper.tex")).unwrap(),
        "second"
    );
    assert!(hidden_claims(task_root).is_empty());
    assert!(pending_paths(&f, &c.id).is_empty());
}

/// What a save leaves if the app stops after setting `path` aside: its
/// record, and the original under its claim with nothing at the path.
fn set_aside(f: &Fixture, cp: &str, task_root: &Path, path: &str) -> String {
    let claim = id("editor").unwrap();
    record_save(f, cp, path, &claim);
    fs::rename(
        task_root.join(path),
        task_root.join(format!(".pipeline-apply-{claim}")),
    )
    .unwrap();
    claim
}

fn record_save(f: &Fixture, cp: &str, path: &str, claim: &str) {
    let save = CopySave {
        workspace_id: f.ws.clone(),
        checkpoint_id: cp.into(),
        path: path.into(),
        claim: claim.into(),
        hash: hash(b"edited"),
        update: None,
    };
    let key = format!("{}{claim}", prefix(&f.ws, cp));
    journal(&f.store, &key, &hash(b"original"), &save).unwrap();
}

#[test]
fn recovery_keeps_both_versions_unless_the_save_landed() {
    let f = fixture();
    let paths = ["landed.tex", "external.tex", "missing.tex", "restored.tex"];
    for path in paths {
        fs::write(f.root.join(path), "original").unwrap();
    }
    let c = copy(&f, &paths);
    let body: Checkpoint = decode(&c).unwrap();
    let task_root = Path::new(&body.task_root);
    // What each path holds after the stop.
    for (path, current) in [
        ("landed.tex", Some("edited")),
        ("external.tex", Some("someone else's")),
        ("missing.tex", None),
    ] {
        set_aside(&f, &c.id, task_root, path);
        if let Some(current) = current {
            fs::write(task_root.join(path), current).unwrap();
        }
    }
    // A save whose original is already back in place.
    record_save(&f, &c.id, "restored.tex", "editor_restored");
    // Another copy's record is not this copy's to settle.
    record_save(&f, "checkpoint_other", "landed.tex", "editor_other");
    recover_saves(&f.store, &f.ws, &c.id).unwrap();
    let read = |path: &str| fs::read_to_string(task_root.join(path)).unwrap();
    assert_eq!(read("landed.tex"), "edited");
    assert_eq!(read("external.tex"), "someone else's");
    assert_eq!(read("missing.tex"), "original");
    assert_eq!(read("restored.tex"), "original");
    // Only the original behind the external edit is still set aside, and
    // its record stays with it.
    let kept = hidden_claims(task_root);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(read(&kept[0]), "original");
    assert_eq!(pending_paths(&f, &c.id), ["external.tex"]);
    assert_eq!(pending_paths(&f, "checkpoint_other"), ["landed.tex"]);
    // Capture reads no file as deleted.
    let captured: Checkpoint = decode(&capture(&f, &c)).unwrap();
    assert_eq!(
        changed(&captured).into_iter().collect::<Vec<_>>(),
        ["external.tex", "landed.tex"]
    );
    assert!(captured.proposed.contains_key("missing.tex"));
}

#[test]
fn a_studio_save_recovers_a_stopped_save_before_reading_the_file() {
    use crate::workbench::project::studio::{studio_mutate, StudioAction, StudioMutation};
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "original").unwrap();
    let c = copy(&f, &["paper.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task_root = Path::new(&body.task_root);
    set_aside(&f, &c.id, task_root, "paper.tex");
    studio_mutate(
        &f.store,
        StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: id("test").unwrap(),
            action: StudioAction::SaveText {
                checkpoint_id: Some(c.id.clone()),
                path: "paper.tex".into(),
                expected_hash: hash(b"original"),
                content: "revised".into(),
            },
        },
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(task_root.join("paper.tex")).unwrap(),
        "revised"
    );
    assert!(hidden_claims(task_root).is_empty());
    assert!(pending_paths(&f, &c.id).is_empty());
}

#[test]
fn the_next_edit_turn_finds_the_file_back_in_its_copy() {
    use crate::workbench::project::conversation_copy::prepare;
    use crate::workbench::store::{CreateSessionRequest, UpdateSessionRequest};
    let f = fixture();
    fs::write(f.root.join("paper.md"), "original").unwrap();
    let session = f
        .store
        .create_session(CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: "Paper chat".into(),
            operation_id: id("session").unwrap(),
        })
        .unwrap()
        .record;
    f.store
        .update_session(UpdateSessionRequest {
            overrides: Some(
                serde_json::json!({"mode":"edit","runtime":"openai-api","model":"fixture"}),
            ),
            ..UpdateSessionRequest::at(session.id.clone(), session.revision, id("edit").unwrap())
        })
        .unwrap();
    prepare(&f.store, &session.id).unwrap();
    let cp = f
        .store
        .session_snapshot(&session.id)
        .unwrap()
        .session
        .overrides["projectCheckpointId"]
        .as_str()
        .unwrap()
        .to_owned();
    let task_root = f.store.runtime_root(&session.id).unwrap();
    set_aside(&f, &cp, &task_root, "paper.md");
    prepare(&f.store, &session.id).unwrap();
    assert_eq!(f.store.runtime_root(&session.id).unwrap(), task_root);
    assert_eq!(
        fs::read_to_string(task_root.join("paper.md")).unwrap(),
        "original"
    );
    assert!(hidden_claims(&task_root).is_empty());
    assert!(pending_paths(&f, &cp).is_empty());
}

#[test]
fn backup_recovers_copy_saves_and_refreshes_before_snapshotting() {
    use crate::workbench::release;
    let mut f = fixture();
    let paths = ["paper.tex", "deleted.tex", "updated.tex"];
    for path in paths {
        fs::write(f.root.join(path), "original").unwrap();
    }
    let c = copy(&f, &paths);
    let body: Checkpoint = decode(&c).unwrap();
    let task_root = Path::new(&body.task_root);
    fs::remove_file(f.root.join("deleted.tex")).unwrap();
    fs::write(f.root.join("updated.tex"), "new version").unwrap();
    fs::write(f.root.join("added.tex"), "added").unwrap();
    super::super::STOP_BEFORE_SAVING.set(true);
    assert!(super::super::refresh_copy(&f.store, &f.ws, &c.id, &[]).is_err());
    assert_eq!(pending_paths(&f, &c.id).len(), 3);
    set_aside(&f, &c.id, task_root, "paper.tex");
    let path = f
        ._temp
        .path()
        .join("copy.pwrx")
        .to_string_lossy()
        .into_owned();
    let root = f.store.workspace(&f.ws).unwrap().root.unwrap();
    release::export_archive(
        &f.store,
        release::ExportArchiveRequest { path: path.clone() },
    )
    .unwrap();
    assert!(pending_paths(&f, &c.id).is_empty());
    f.store = Store::open_at(&f._temp.path().join("restored")).unwrap();
    release::import_archive(
        &f.store,
        release::ImportArchiveRequest {
            path,
            root_mappings: std::collections::BTreeMap::from([(root.clone(), Some(root))]),
        },
    )
    .unwrap();
    let captured: Checkpoint = decode(&capture(&f, &c)).unwrap();
    let folder = Path::new(&captured.task_root);
    for path in paths {
        assert_eq!(fs::read(folder.join(path)).unwrap(), b"original");
    }
    assert!(!folder.join("added.tex").exists());
    assert!(hidden_claims(folder).is_empty());
    assert!(changed(&captured).is_empty());
}

#[test]
fn a_disputed_copy_save_preserves_the_previous_backup_and_both_versions() {
    use crate::workbench::release;
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "original").unwrap();
    let c = copy(&f, &["paper.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    let folder = Path::new(&body.task_root);
    let claim = set_aside(&f, &c.id, folder, "paper.tex");
    fs::write(folder.join("paper.tex"), "another editor").unwrap();
    let path = f._temp.path().join("copy.pwrx");
    fs::write(&path, b"previous").unwrap();
    let error = release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: path.to_string_lossy().into_owned(),
        },
    )
    .unwrap_err();
    assert!(error.message.contains("paper.tex") && error.message.contains(&c.id));
    assert_eq!(fs::read(path).unwrap(), b"previous");
    assert_eq!(
        fs::read(folder.join("paper.tex")).unwrap(),
        b"another editor"
    );
    assert_eq!(
        fs::read(folder.join(format!(".pipeline-apply-{claim}"))).unwrap(),
        b"original"
    );
    assert_eq!(pending_paths(&f, &c.id), ["paper.tex"]);

    // Once the researcher explicitly rejects the edit and removes its copy,
    // its stale save record must not block future backups.
    let rejected = super::super::reject(&f.store, &f.ws, &c.id).unwrap();
    super::super::discard_settled_copy(&f.store, &f.ws, &c.id, rejected.revision).unwrap();
    release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: f
                ._temp
                .path()
                .join("later.pwrx")
                .to_string_lossy()
                .into_owned(),
        },
    )
    .unwrap();
    assert!(pending_paths(&f, &c.id).is_empty());
}
