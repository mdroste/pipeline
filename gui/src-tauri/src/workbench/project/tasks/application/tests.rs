use super::*;
use crate::workbench::project::test_support::{capture, copy, fixture};
use std::fs;
use std::path::PathBuf;

#[test]
fn a_failed_acceptance_rolls_back_and_reports_its_cause() {
    let f = fixture();
    for name in ["a.md", "b.md"] {
        fs::write(f.root.join(name), "original").unwrap();
    }
    let c = copy(&f, &["a.md", "b.md"]);
    let body: Checkpoint = decode(&c).unwrap();
    let after = blob(&f.store, &f.ws, b"proposal", "test").unwrap();
    let file = |path: &str, claim: &str| AppliedFile {
        path: path.into(),
        before: body.base[path].hash.clone(),
        after: Some(after.clone()),
        before_executable: false,
        after_executable: false,
        claim: claim.into(),
        state: "pending".into(),
    };
    // A leftover claim makes the second replacement fail after the first
    // file has already changed.
    fs::write(f.root.join(".pipeline-apply-failed-1"), "leftover").unwrap();
    let application = Application {
        checkpoint_id: c.id.clone(),
        root_identity: body.root_identity.clone(),
        state: "applying".into(),
        files: vec![file("a.md", "failed-0"), file("b.md", "failed-1")],
        direction: "accept".into(),
        error: None,
        checks_valid: false,
    };
    let error = run_application(&f.store, &f.ws, "failed", application, (&c, &body)).unwrap_err();
    assert!(error.message.contains("b.md"), "{error:?}");
    assert!(!error.message.contains("needs recovery"), "{error:?}");
    for name in ["a.md", "b.md"] {
        assert_eq!(fs::read_to_string(f.root.join(name)).unwrap(), "original");
    }
    assert!(!f.root.join(".pipeline-apply-failed-0").exists());
    let saved: Application =
        decode(&record(&f.store, &f.ws, "failed", "application").unwrap()).unwrap();
    assert_eq!(saved.state, "rolled_back");
    // Nothing blocks accepting the edit again.
    ensure_no_application(&f.store, &f.ws, &c.id).unwrap();
    let checkpoint: Checkpoint =
        decode(&record(&f.store, &f.ws, &c.id, "checkpoint").unwrap()).unwrap();
    assert_eq!(checkpoint.state, body.state);
}

fn hidden_claims(folder: &std::path::Path) -> Vec<String> {
    fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(".pipeline-apply-"))
        .collect()
}

#[cfg(unix)]
#[test]
fn a_failed_save_to_a_copy_puts_the_original_back() {
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "original").unwrap();
    let c = copy(&f, &["paper.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    let task_root = std::path::Path::new(&body.task_root);
    // The new bytes cannot be flushed, after the original was claimed.
    crate::safety::simulate_sync_failure(Some((libc::EIO, true)));
    let saved = stage_file(
        &f.store,
        &f.ws,
        &c.id,
        "paper.tex",
        Some(&hash(b"original")),
        b"edited",
    );
    crate::safety::simulate_sync_failure(None);
    assert!(saved.is_err());
    assert_eq!(
        fs::read_to_string(task_root.join("paper.tex")).unwrap(),
        "original"
    );
    assert!(hidden_claims(task_root).is_empty());
    // Capture sees no change, so the edit proposes no deletion.
    let captured: Checkpoint =
        decode(&crate::workbench::project::test_support::capture(&f, &c)).unwrap();
    assert!(changed(&captured).is_empty(), "{:?}", changed(&captured));
}

#[test]
fn a_claim_left_after_an_acceptance_does_not_undo_it() {
    use crate::workbench::project::test_support::capture;
    let f = fixture();
    fs::write(f.root.join("paper.tex"), "original").unwrap();
    let c = copy(&f, &["paper.tex"]);
    let body: Checkpoint = decode(&c).unwrap();
    fs::write(
        std::path::Path::new(&body.task_root).join("paper.tex"),
        "proposal",
    )
    .unwrap();
    let c = capture(&f, &c);
    KEEP_CLAIMS.with(|keep| keep.set(true));
    let applied = apply(&f.store, &f.ws, &c.id, vec!["paper.tex".into()], c.revision);
    KEEP_CLAIMS.with(|keep| keep.set(false));
    let applied = applied.unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.tex")).unwrap(),
        "proposal"
    );
    assert_eq!(hidden_claims(&f.root).len(), 1);
    let checkpoint: Checkpoint =
        decode(&record(&f.store, &f.ws, &c.id, "checkpoint").unwrap()).unwrap();
    assert_eq!(checkpoint.state, "accepted");
    // Undo still works and removes the leftover claim.
    undo(&f.store, &f.ws, &applied.id).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.tex")).unwrap(),
        "original"
    );
    assert!(hidden_claims(&f.root).is_empty());
}

#[cfg(windows)]
#[test]
fn a_file_open_in_another_program_is_named_and_journals_nothing() {
    use crate::workbench::project::test_support::capture;
    let f = fixture();
    fs::write(f.root.join("results.csv"), "original").unwrap();
    let c = copy(&f, &["results.csv"]);
    let body: Checkpoint = decode(&c).unwrap();
    fs::write(
        std::path::Path::new(&body.task_root).join("results.csv"),
        "proposal",
    )
    .unwrap();
    let c = capture(&f, &c);
    let writer = fs::OpenOptions::new()
        .write(true)
        .open(f.root.join("results.csv"))
        .unwrap();
    let error = apply(
        &f.store,
        &f.ws,
        &c.id,
        vec!["results.csv".into()],
        c.revision,
    )
    .unwrap_err();
    assert!(
        error
            .message
            .contains("results.csv is open in another program"),
        "{error:?}"
    );
    assert!(
        crate::workbench::project::records(&f.store, &f.ws, "application")
            .unwrap()
            .is_empty()
    );
    drop(writer);
    apply(
        &f.store,
        &f.ws,
        &c.id,
        vec!["results.csv".into()],
        c.revision,
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("results.csv")).unwrap(),
        "proposal"
    );
}

#[test]
fn accepted_files_and_what_is_left_to_accept_are_saved_together() {
    let f = fixture();
    for name in ["a.md", "b.md"] {
        fs::write(f.root.join(name), "original").unwrap();
    }
    let c = copy(&f, &["a.md", "b.md"]);
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    for name in ["a.md", "b.md"] {
        fs::write(task.join(name), "proposal").unwrap();
    }
    let c = capture(&f, &c);
    // The app stops where the edit would be saved.
    f.store.connection().unwrap().execute_batch("CREATE TRIGGER stop_at_edit BEFORE UPDATE ON project_records WHEN old.kind='checkpoint' BEGIN SELECT RAISE(ABORT,'stopped'); END;").unwrap();
    assert!(apply(&f.store, &f.ws, &c.id, vec!["a.md".into()], c.revision).is_err());
    f.store
        .connection()
        .unwrap()
        .execute_batch("DROP TRIGGER stop_at_edit")
        .unwrap();
    // The journal must not say the file was accepted while the edit lists it.
    let applied = records_with_values(&f.store, &f.ws, "application", "$.checkpointId", &[&c.id])
        .unwrap()
        .remove(0);
    assert_eq!(decode::<Application>(&applied).unwrap().state, "applying");
    recover(&f.store, &f.ws, &applied.id).unwrap();
    assert_eq!(fs::read_to_string(f.root.join("a.md")).unwrap(), "original");
    let c = record(&f.store, &f.ws, &c.id, "checkpoint").unwrap();
    apply(&f.store, &f.ws, &c.id, vec!["a.md".into()], c.revision).unwrap();
    let left = record(&f.store, &f.ws, &c.id, "checkpoint").unwrap();
    assert_eq!(left.revision, c.revision + 1);
    let left: Checkpoint = decode(&left).unwrap();
    assert_eq!(changed(&left), BTreeSet::from(["b.md".into()]));
}
