//! Project home settings added for the derived overview.
use super::super::store::CreateWorkspaceRequest;
use super::*;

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
