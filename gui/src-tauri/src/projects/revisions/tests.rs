use super::super::{
    create_project_in, delete_project_in, load_project_from, set_project_run_in, ProjectIssueLedger,
};
use super::*;

fn key(document: &str) -> RevisionListKey {
    RevisionListKey {
        workspace_id: "ws".into(),
        document_id: document.into(),
    }
}

fn track(
    dir: &Path,
    document: &str,
    group: &[&str],
    gone: &[&str],
) -> Result<Option<Project>, String> {
    let live = |id: &str| !gone.contains(&id);
    let group = group.iter().map(|id| id.to_string()).collect::<Vec<_>>();
    let scope = Scope {
        project: group.iter().cloned().collect(),
        group,
        live: &live,
    };
    track_in(dir, &key(document), "Draft findings", scope)
}

fn collections(dir: &Path) -> Vec<Project> {
    list_projects_from(dir).unwrap().projects
}

fn write_ledger(dir: &Path, id: &str, issues: serde_json::Value) {
    fs::create_dir_all(dir.join("ledgers")).unwrap();
    let ledger = serde_json::json!({
        "schema_version": 2, "project_id": id, "updated": "2026-08-01T00:00:00Z",
        "issues": issues,
    });
    fs::write(
        ledger::ledger_path(dir, id).unwrap(),
        serde_json::to_vec(&ledger).unwrap(),
    )
    .unwrap();
}

fn read_ledger(dir: &Path, id: &str) -> ProjectIssueLedger {
    serde_json::from_slice(&fs::read(ledger::ledger_path(dir, id).unwrap()).unwrap()).unwrap()
}

fn decided(id: &str, key: &str, run: &str, status: &str, note: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "title": "Missing proof", "severity": "high", "section": "Theory",
        "status": status, "note": note, "created": "2026-08-01T00:00:00Z",
        "updated": "2026-08-02T00:00:00Z", "decision_updated": "2026-08-02T00:00:00Z",
        "occurrences": [{
            "key": key, "run_id": run, "issue_id": "f1", "observed_at": "2026-08-01T00:00:00Z",
            "profile_id": "p", "profile_name": "P", "input_name": "paper.pdf",
            "input_mode": "document", "input_interpretation": "document",
            "step_id": "s", "step_label": "S", "title": "Missing proof", "severity": "high",
            "section": "Theory", "body": "Details"
        }],
    })
}

#[test]
fn trashed_reports_keep_the_same_list_and_its_decisions() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let list = track(dir, "paper", &["a", "b"], &[]).unwrap().unwrap();
    assert_eq!(list.revision_list, Some(key("paper")));
    write_ledger(
        dir,
        &list.id,
        serde_json::json!([decided("issue-1", "occ-1", "a", "addressed", "Done")]),
    );
    let before = read_ledger(dir, &list.id);
    // Report a moved to Trash, then a new review c finished.
    let next = track(dir, "paper", &["b", "c"], &["a"]).unwrap().unwrap();
    assert_eq!(next.id, list.id);
    assert_eq!(next.run_ids, ["a", "b", "c"]);
    assert_eq!(collections(dir).len(), 1);
    assert_eq!(read_ledger(dir, &list.id), before);
    // Restoring a changes nothing and creates no second list.
    let restored = track(dir, "paper", &["a", "b", "c"], &[]).unwrap().unwrap();
    assert_eq!(restored, next);
    assert_eq!(collections(dir).len(), 1);
}

#[test]
fn retention_after_a_finished_review_leaves_the_list_unchanged() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let list = track(dir, "", &["a", "b", "c"], &[]).unwrap().unwrap();
    // Review d finishes; history limits then move a and b to Trash.
    let next = track(dir, "", &["c", "d"], &["a", "b"]).unwrap().unwrap();
    assert_eq!(next.id, list.id);
    assert_eq!(next.run_ids, ["a", "b", "c", "d"]);
    assert_eq!(collections(dir).len(), 1);
}

#[test]
fn collections_the_researcher_made_are_never_adopted_or_extended() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let curated = create_project_in(dir, "Submitted version", "").unwrap();
    set_project_run_in(dir, &curated.id, "a", true, false).unwrap();
    let described = create_project_in(dir, "Referee findings", "For the editor").unwrap();
    set_project_run_in(dir, &described.id, "a", true, false).unwrap();
    let mixed = create_project_in(dir, "Paper findings", "").unwrap();
    for id in ["a", "deck"] {
        set_project_run_in(dir, &mixed.id, id, true, false).unwrap();
    }
    let before = collections(dir);
    let list = track(dir, "paper", &["a", "b"], &[]).unwrap().unwrap();
    assert_eq!(list.run_ids, ["a", "b"]);
    for collection in before {
        assert_eq!(load_project_from(dir, &collection.id).unwrap(), collection);
    }
    // Another project's list is never used either.
    let other = RevisionListKey {
        workspace_id: "other".into(),
        document_id: "paper".into(),
    };
    let live = |_: &str| true;
    let scope = Scope {
        group: vec!["a".into()],
        project: HashSet::from(["a".to_string()]),
        live: &live,
    };
    let separate = track_in(dir, &other, "Draft findings", scope)
        .unwrap()
        .unwrap();
    assert_ne!(separate.id, list.id);
}

#[test]
fn earlier_lists_are_adopted_once_and_duplicates_merged() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    // Track findings made the first list; a reset after a report went to
    // Trash made the second, where the researcher kept working.
    let first = create_project_in(dir, "Paper findings", "").unwrap();
    let second = create_project_in(dir, "Paper findings", "").unwrap();
    for (id, run) in [(&first.id, "a"), (&first.id, "b"), (&second.id, "b")] {
        set_project_run_in(dir, id, run, true, false).unwrap();
    }
    set_project_run_in(dir, &second.id, "c", true, false).unwrap();
    write_ledger(
        dir,
        &first.id,
        serde_json::json!([decided("issue-1", "occ-1", "b", "dismissed", "Earlier")]),
    );
    let mut newer = decided("issue-2", "occ-1", "b", "addressed", "Later");
    newer["decision_updated"] = "2026-08-09T00:00:00Z".into();
    write_ledger(dir, &second.id, serde_json::json!([newer]));
    let untouched = load_project_from(dir, &second.id).unwrap();
    let second_ledger = read_ledger(dir, &second.id);

    let list = track(dir, "paper", &["b", "c", "d"], &["a"])
        .unwrap()
        .unwrap();
    assert_eq!(list.id, first.id);
    assert_eq!(list.revision_list, Some(key("paper")));
    assert_eq!(list.name, "Paper findings");
    assert_eq!(list.run_ids, ["a", "b", "c", "d"]);
    let issue = &read_ledger(dir, &first.id).issues[0];
    assert_eq!(issue.status, "addressed");
    assert_eq!(issue.note, "Earlier\n\nLater");
    assert_eq!(load_project_from(dir, &second.id).unwrap(), untouched);
    assert_eq!(read_ledger(dir, &second.id), second_ledger);
    // Later tracking finds the list by its key; nothing is adopted again.
    let again = track(dir, "paper", &["b", "c", "d", "e"], &["a"])
        .unwrap()
        .unwrap();
    assert_eq!(again.id, first.id);
    assert_eq!(collections(dir).len(), 2);
}

#[test]
fn a_folder_list_is_named_after_the_project_and_keeps_a_later_linked_review() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let legacy = create_project_in(dir, "main.pdf findings", "").unwrap();
    set_project_run_in(dir, &legacy.id, "a", true, false).unwrap();
    let live = |_: &str| true;
    let scope = Scope {
        group: vec!["a".into()],
        project: HashSet::from(["a".to_string()]),
        live: &live,
    };
    let folder = track_in(dir, &key(""), "Minimum wage findings", scope)
        .unwrap()
        .unwrap();
    assert_eq!(folder.id, legacy.id);
    assert_eq!(folder.name, "Minimum wage findings");
    // Review a is later linked to a saved paper: it stays in the folder
    // list, and the paper's list starts with its own reviews only.
    assert_eq!(track(dir, "paper", &["a"], &[]).unwrap(), None);
    let paper = track(dir, "paper", &["a", "e"], &[]).unwrap().unwrap();
    assert_eq!(paper.run_ids, ["e"]);
    assert_eq!(load_project_from(dir, &folder.id).unwrap().run_ids, ["a"]);
}

#[test]
fn an_unreadable_collection_blocks_only_a_new_list() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let list = track(dir, "paper", &["a"], &[]).unwrap().unwrap();
    fs::write(dir.join("broken.json"), b"not-json").unwrap();
    let next = track(dir, "paper", &["a", "b"], &[]).unwrap().unwrap();
    assert_eq!(
        (next.id, next.run_ids),
        (list.id, vec!["a".into(), "b".into()])
    );
    assert_eq!(track(dir, "deck", &["c"], &[]).unwrap_err(), UNREADABLE);
}

#[test]
fn a_revision_list_cannot_be_trashed_or_edited_by_hand() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let list = track(dir, "paper", &["a"], &[]).unwrap().unwrap();
    assert!(delete_project_in(dir, &list.id).is_err());
    assert!(set_project_run_in(dir, &list.id, "b", true, false).is_err());
    assert!(set_project_run_in(dir, &list.id, "a", false, false).is_err());
    assert_eq!(load_project_from(dir, &list.id).unwrap(), list);
}
