//! Project home settings added for the derived overview.
use super::super::store::CreateWorkspaceRequest;
use super::*;
use std::fs;
use std::path::Path;

#[test]
fn home_reads_one_snapshot_and_releases_it_before_filesystem_work() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Snapshot".into(),
            root: None,
            operation_id: "snapshot_workspace".into(),
        })
        .unwrap()
        .record
        .id;
    let conn = store.connection().unwrap();
    conn.execute("INSERT INTO research_notes(id,workspace_id,kind,body,state,origin,pinned,revision,created_at,updated_at) VALUES('note',?1,'question','OLD_SENTINEL','accepted','user',1,1,'t','t')", [&ws]).unwrap();
    let before = crate::workbench::store::connection_opens();
    let prepared = home::prepare_home(&store, &ws).unwrap();
    assert_eq!(crate::workbench::store::connection_opens() - before, 1);
    // The snapshot transaction is over. A concurrent writer can commit before
    // filesystem status is checked, without mixing note text and context.
    conn.execute(
        "UPDATE research_notes SET body='NEW_SENTINEL',revision=2 WHERE id='note'",
        [],
    )
    .unwrap();
    let snapshot = prepared.finish().unwrap();
    assert_eq!(snapshot.notes[0].body, "OLD_SENTINEL");
    assert!(snapshot.context_preview.contains("OLD_SENTINEL"));
    assert!(!snapshot.context_preview.contains("NEW_SENTINEL"));
    let before = crate::workbench::store::connection_opens();
    let current = home(&store, &ws).unwrap();
    assert_eq!(crate::workbench::store::connection_opens() - before, 1);
    assert_eq!(current.notes[0].body, "NEW_SENTINEL");
    let before = crate::workbench::store::connection_opens();
    assert_eq!(
        project_context(&store, &ws).unwrap(),
        current.context_preview
    );
    assert_eq!(crate::workbench::store::connection_opens() - before, 1);
}

fn research_project() -> (tempfile::TempDir, Store, String) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Research".into(),
            root: None,
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    (temp, store, ws)
}

fn save_settings(
    store: &Store,
    ws: &str,
    expected_revision: i64,
    settings: ProjectHomeSettings,
) -> WorkbenchResult<Value> {
    mutate(
        store,
        ProjectMutation {
            workspace_id: ws.to_string(),
            operation_id: id("test").unwrap(),
            action: ProjectAction::SaveHome {
                expected_revision,
                settings,
            },
        },
    )
}

fn writing_examples(store: &Store, ws: &str) -> Option<Value> {
    research::load_config(store, Some(ws))
        .unwrap()
        .body
        .get(research::WRITING_EXAMPLES_KEY)
        .cloned()
}

#[test]
fn retired_publication_fields_are_read_and_never_written() {
    let (_temp, store, ws) = research_project();
    // Settings saved before the fields were retired still decode, and saving
    // them drops the fields.
    let older: ProjectHomeSettings = serde_json::from_value(json!({
        "manuscriptRevisionId": null,
        "baselineExecutionId": null,
        "targetDate": "2026-11-15",
        "targetLabel": "Resubmission",
        "kind": "theory",
        "stage": "revising",
        "venue": "Econometrica"
    }))
    .unwrap();
    let saved = save_settings(&store, &ws, 0, older).unwrap();
    for key in ["targetDate", "targetLabel", "kind", "stage", "venue"] {
        assert!(saved["body"].get(key).is_none(), "{key} was written");
    }
    let empty = serde_json::to_value(ProjectHomeSettings::default()).unwrap();
    assert!(empty.get("kind").is_none() && empty.get("targetDate").is_none());
    // A value the retired form refused no longer blocks other preferences.
    let saved = save_settings(
        &store,
        &ws,
        saved["revision"].as_i64().unwrap(),
        ProjectHomeSettings {
            target_date: Some("next spring".into()),
            stage: Some("published".into()),
            layout: "reading".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(saved["body"]["layout"], "reading");
    // Only a grant kind leaves a setting behind.
    assert_eq!(writing_examples(&store, &ws), None);
    // No paper is chosen, so there is nothing to compare a folder against.
    assert_eq!(home(&store, &ws).unwrap().working_copy_changed, 0);
}

#[test]
fn a_grant_kind_moves_to_the_assistants_setting_when_settings_are_saved() {
    let (_temp, store, ws) = research_project();
    let saved = save_settings(&store, &ws, 0, ProjectHomeSettings::default()).unwrap();
    // A grant proposal saved under the retired kind. The form resends what it
    // read, and an older form may not have read the kind at all.
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE project_records SET body_json = json_set(body_json, '$.kind', 'grant'), revision = revision + 1 WHERE id = 'home_' || ?1",
            [&ws],
        )
        .unwrap();
    let saved = save_settings(
        &store,
        &ws,
        saved["revision"].as_i64().unwrap() + 1,
        ProjectHomeSettings::default(),
    )
    .unwrap();
    assert!(saved["body"].get("kind").is_none());
    assert_eq!(writing_examples(&store, &ws), Some(json!("grant")));
    // Once carried over it stays put: a later save changes nothing there.
    let revision = research::load_config(&store, Some(&ws)).unwrap().revision;
    save_settings(
        &store,
        &ws,
        saved["revision"].as_i64().unwrap(),
        ProjectHomeSettings {
            kind: Some("grant".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        research::load_config(&store, Some(&ws)).unwrap().revision,
        revision
    );
}

#[test]
fn a_choice_made_in_assistants_outlasts_a_retired_grant_kind() {
    let (_temp, store, ws) = research_project();
    research::save_config(
        &store,
        research::SaveWorkspaceConfigRequest {
            workspace_id: Some(ws.clone()),
            expected_revision: None,
            body: json!({ "writingExamples": "paper" }),
            operation_id: "choose-papers".into(),
        },
    )
    .unwrap();
    save_settings(
        &store,
        &ws,
        0,
        ProjectHomeSettings {
            kind: Some("grant".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(writing_examples(&store, &ws), Some(json!("paper")));
}

#[test]
fn put_refuses_a_record_id_owned_by_another_workspace() {
    struct Fixture {
        store: Store,
        ws: String,
    }
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let workspace = |name: &str| {
        store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: name.into(),
                root: None,
                operation_id: format!("create-{name}"),
            })
            .unwrap()
            .record
            .id
    };
    let ws = workspace("Research");
    let other = workspace("Other");
    let f = Fixture { store, ws };
    put(
        &f.store,
        &f.ws,
        "zotero_x",
        "bibliography",
        0,
        &serde_json::json!({"owner":"A"}),
    )
    .unwrap();
    let error = put(
        &f.store,
        &other,
        "zotero_x",
        "bibliography",
        0,
        &serde_json::json!({"owner":"B"}),
    )
    .unwrap_err();
    assert!(
        error.message.contains("another project"),
        "{}",
        error.message
    );
    assert!(put(
        &f.store,
        &f.ws,
        "zotero_x",
        "task",
        0,
        &serde_json::json!({"owner":"A-task"}),
    )
    .is_err());
    let kept = record(&f.store, &f.ws, "zotero_x", "bibliography").unwrap();
    assert_eq!(kept.body["owner"], "A");
    assert_eq!(kept.revision, 1);
    assert!(record(&f.store, &other, "zotero_x", "bibliography").is_err());
}

/// Saves `path` directly, as Files and Editor do, or as an assistant's tool does.
fn save(f: &test_support::Fixture, author: tasks::Author, path: &str, content: &str) -> String {
    let operation = match author {
        tasks::Author::Assistant => "conversation",
        _ => "editor",
    };
    let expected = hash(fs::read(f.root.join(path)).unwrap());
    let saved = studio::studio_mutate_as(
        &f.store,
        author,
        studio::StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: id(operation).unwrap().replacen('_', "-", 1),
            action: studio::StudioAction::SaveText {
                checkpoint_id: None,
                path: path.into(),
                expected_hash: expected,
                content: content.into(),
            },
        },
    )
    .unwrap();
    saved["checkpointId"].as_str().unwrap().to_owned()
}
fn origins(records: &[ProjectRecord]) -> Vec<(&str, Option<&str>)> {
    records
        .iter()
        .map(|record| (record.id.as_str(), record.body["origin"].as_str()))
        .collect()
}

#[test]
fn the_researchers_saves_never_pose_as_an_assistants_edit_or_hide_one() {
    let f = test_support::fixture();
    for name in ["paper.md", "mine.md", "table.md"] {
        fs::write(f.root.join(name), "original").unwrap();
    }
    let waiting = test_support::copy(&f, &["paper.md"]);
    fs::write(
        Path::new(waiting.body["taskRoot"].as_str().unwrap()).join("paper.md"),
        "proposed",
    )
    .unwrap();
    test_support::capture(&f, &waiting);
    let mine = save(&f, tasks::Author::Researcher, "mine.md", "my words");
    let direct = save(&f, tasks::Author::Assistant, "table.md", "its numbers");
    // Many more saves, each newer than the edit that waits.
    let connection = f.store.connection().unwrap();
    connection
        .execute_batch(&format!(
            "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<600) INSERT INTO project_records SELECT r.id||'_'||i,r.workspace_id,r.kind,1,r.body_json,'2999-01-01' FROM project_records r,n WHERE r.id='{mine}' OR json_extract(r.body_json,'$.checkpointId')='{mine}';"
        ))
        .unwrap();

    let home = home(&f.store, &f.ws).unwrap();
    assert_eq!(
        origins(&home.changes),
        [
            (direct.as_str(), Some("assistant")),
            (waiting.id.as_str(), Some("assistant"))
        ]
    );
    let accepted: Vec<_> = origins(&home.applications)
        .into_iter()
        .filter(|(_, origin)| *origin == Some("assistant"))
        .collect();
    assert_eq!(accepted.len(), 1);
    // The researcher's own saves keep their Undo.
    assert_eq!(home.applications.len(), 501);
    let undo = home
        .applications
        .iter()
        .find(|a| a.body["origin"] == "researcher")
        .unwrap();
    tasks::undo(&f.store, &f.ws, &undo.id).unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("mine.md")).unwrap(),
        "original"
    );
    let tasks: Vec<_> = home
        .tasks
        .iter()
        .map(|task| task.body["objective"].as_str().unwrap())
        .collect();
    assert_eq!(tasks, ["Edit table.md", "Check the main result"]);
}

#[test]
fn open_action_items_stay_listed_behind_newer_finished_ones() {
    let f = test_support::fixture();
    let open = test_support::task(&f);
    f.store.connection().unwrap().execute_batch(&format!("WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<600) INSERT INTO project_records SELECT id||'_'||i,workspace_id,kind,1,json_set(body_json,'$.status','completed'),'2999-01-01' FROM project_records,n WHERE id='{}';", open.id)).unwrap();
    let home = home(&f.store, &f.ws).unwrap();
    assert_eq!(home.tasks.len(), 501);
    assert_eq!(home.tasks[500].id, open.id);
}

#[test]
fn saves_from_before_authors_were_recorded_are_told_apart() {
    let f = test_support::fixture();
    for name in ["mine.md", "table.md", "restored.md", "paper.md"] {
        fs::write(f.root.join(name), "original").unwrap();
    }
    let mine = save(&f, tasks::Author::Researcher, "mine.md", "my words");
    let direct = save(&f, tasks::Author::Assistant, "table.md", "its numbers");
    let restored = save(&f, tasks::Author::Researcher, "restored.md", "either");
    let waiting = test_support::copy(&f, &["paper.md"]);
    // The researcher's own action item, worded as Pipeline words a save's.
    let item = test_support::mutation(
        &f,
        ProjectAction::CreateTask {
            objective: "Edit paper.md".into(),
            anchor_id: None,
            expected_outputs: vec!["paper.md".into()],
            expected_checks: Vec::new(),
        },
    );
    let edit = test_support::mutation(
        &f,
        ProjectAction::Checkpoint {
            task_id: item.id.clone(),
            paths: vec!["paper.md".into()],
            backend: "copy".into(),
        },
    );
    let connection = f.store.connection().unwrap();
    connection
        .execute(
            "UPDATE project_records SET body_json=json_set(body_json,'$.state','accepted') WHERE id=?1",
            [&edit.id],
        )
        .unwrap();
    // As an earlier version left them; a restored backup has no journal.
    connection
        .execute_batch(&format!(
            "DROP INDEX project_open_edits; UPDATE project_records SET body_json=json_remove(body_json,'$.origin'); DELETE FROM project_operations WHERE json_extract(response_json,'$.checkpointId')='{restored}'; DELETE FROM project_record_history; INSERT INTO project_records VALUES('damaged','{}','checkpoint',1,'{{','2026-12-01');",
            f.ws
        ))
        .unwrap();
    connection
        .execute_batch(include_str!("../migrations/049_edit_authors.sql"))
        .unwrap();
    let origin = |id: &str| -> Option<String> {
        connection
            .query_row(
                "SELECT json_extract(body_json,'$.origin') FROM project_records WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .unwrap()
    };
    assert_eq!(origin(&mine).as_deref(), Some("researcher"));
    assert_eq!(origin(&direct).as_deref(), Some("assistant"));
    assert_eq!(origin(&restored).as_deref(), Some("unknown"));
    assert_eq!(origin(&waiting.id), None);
    assert_eq!((origin(&edit.id), origin(&item.id)), (None, None));
    let home = home(&f.store, &f.ws).unwrap();
    let mut listed: Vec<_> = home.changes.iter().map(|c| c.id.clone()).collect();
    listed.sort();
    let mut expected = [direct, waiting.id, edit.id];
    expected.sort();
    assert_eq!(listed, expected);
    assert_eq!(home.tasks.len(), 3);
    let kept: i64 = connection
        .query_row("SELECT COUNT(*) FROM project_record_history", [], |row| {
            row.get(0)
        })
        .unwrap();
    assert_eq!(kept, 0);
}
