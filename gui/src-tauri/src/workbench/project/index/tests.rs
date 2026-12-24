use super::*;
use crate::workbench::store::CreateWorkspaceRequest;

fn workspace(store: &Store, name: &str) -> String {
    store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: name.into(),
            root: None,
            operation_id: name.into(),
        })
        .unwrap()
        .record
        .id
}

fn note(store: &Store, ws: &str, id: &str, kind: &str, state: &str, text: &str) {
    store.connection().unwrap().execute(
        "INSERT INTO research_notes (id,workspace_id,kind,state,body,origin,pinned,revision,created_at,updated_at)
         VALUES (?1,?2,?3,?4,?5,'user',0,1,'2026-09-01T00:00:00+00:00','2026-09-01T00:00:00+00:00')",
        params![id,ws,kind,state,text],
    ).unwrap();
}

#[test]
fn brief_is_accepted_scoped_curated_and_bounded() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let first = workspace(&store, "first");
    let second = workspace(&store, "second");
    note(
        &store,
        &first,
        "question",
        "question",
        "accepted",
        "Accepted research question",
    );
    note(
        &store,
        &first,
        "proposed",
        "question",
        "proposed",
        "Unaccepted assertion",
    );
    note(
        &store,
        &second,
        "private",
        "question",
        "accepted",
        "Other project question",
    );
    let initial = project_index(&store).unwrap();
    let item = initial.iter().find(|p| p.id == first).unwrap();
    assert_eq!(
        item.brief.as_ref().unwrap().title,
        "Accepted research question"
    );
    assert_eq!(item.proposed_notes, 1);
    assert!(item.conversation.is_none());
    note(
        &store,
        &first,
        "curated",
        "decision",
        "accepted",
        &"界".repeat(1000),
    );
    store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO project_records VALUES (?1,?2,'home',1,?3,'2026-09-01T00:00:00+00:00')",
            params![
                format!("home_{first}"),
                first,
                json!({"briefNoteIds":["curated","private","proposed"]}).to_string()
            ],
        )
        .unwrap();
    let result = project_index(&store).unwrap();
    let item = result.iter().find(|p| p.id == first).unwrap();
    assert_eq!(item.brief.as_ref().unwrap().id, "curated");
    assert_eq!(item.brief.as_ref().unwrap().title.chars().count(), 600);
}

#[test]
fn active_conversation_is_exact_and_archive_and_draft_stay_out_of_index() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let first = workspace(&store, "first");
    let second = workspace(&store, "second");
    let connection = store.connection().unwrap();
    connection
        .execute(
            "UPDATE workspaces SET updated_at='2026-01-01T00:00:00+00:00'",
            [],
        )
        .unwrap();
    for (id, ws, at, archived) in [
        ("hidden", &first, "2026-10-01", None),
        ("older", &first, "2026-09-01T00:00:00+00:00", None),
        ("latest", &first, "2026-09-03T00:00:00+00:00", None),
        (
            "archived",
            &first,
            "2026-09-05T00:00:00+00:00",
            Some("archived"),
        ),
        ("second", &second, "2026-09-02T00:00:00+00:00", None),
    ] {
        connection.execute("INSERT INTO sessions (id,workspace_id,title,draft,archived_at,created_at,updated_at) VALUES (?1,?2,?1,'private draft',?3,?4,?4)", params![id,ws,archived,at]).unwrap();
    }
    connection
        .execute(
            "INSERT INTO discovery_roles VALUES ('hidden',?1,'run','role',0,0,0)",
            [&first],
        )
        .unwrap();
    let result = project_index(&store).unwrap();
    assert_eq!(result[0].id, first);
    assert_eq!(result[0].conversation.as_ref().unwrap().id, "latest");
    assert_eq!(result[0].activity.as_ref().unwrap().id, "latest");
    assert!(!serde_json::to_string(&result)
        .unwrap()
        .contains("private draft"));
    connection
        .execute(
            "UPDATE workspaces SET archived_at='archived' WHERE id=?1",
            [&first],
        )
        .unwrap();
    assert_eq!(project_index(&store).unwrap().len(), 1);
}

#[test]
fn attention_and_next_steps_exclude_completed_tasks_and_prefer_work_over_deferred() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let ws = workspace(&store, "research");
    let connection = store.connection().unwrap();
    for (id, status) in [
        ("done", "completed"),
        ("later", "deferred"),
        ("work", "investigating"),
    ] {
        connection.execute("INSERT INTO project_records VALUES (?1,?2,'task',1,?3,'2026-09-01T00:00:00+00:00')", params![id,ws,json!({"objective":id,"status":status}).to_string()]).unwrap();
    }
    connection.execute("INSERT INTO project_records VALUES ('recovery',?1,'application',1,'{\"state\":\"recovery_required\"}','2026-09-01T00:00:00+00:00')", [&ws]).unwrap();
    let result = project_index(&store).unwrap();
    assert_eq!(result[0].next_task.as_ref().unwrap().id, "work");
    assert_eq!(result[0].interrupted_edits, 1);
    assert_eq!(result[0].interrupted_folder.as_ref(), Some(&ws));

    // An edit cut off in the project's other folder needs the same attention.
    let code = workspace(&store, "code");
    connection
        .execute(
            "UPDATE workspaces SET parent_id=?1 WHERE id=?2",
            [&ws, &code],
        )
        .unwrap();
    connection
        .execute(
            "UPDATE project_records SET workspace_id=?1, body_json='{\"state\":\"applying\"}' WHERE id='recovery'",
            [&code],
        )
        .unwrap();
    let result = project_index(&store).unwrap();
    assert_eq!(result.len(), 1);
    assert_eq!(result[0].interrupted_edits, 1);
    assert_eq!(result[0].interrupted_folder, Some(code));
}

#[test]
fn project_and_workspace_pages_reach_every_active_project() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let conn = store.connection().unwrap();
    for i in 0..502 {
        conn.execute("INSERT INTO workspaces(id,name,archived_at,created_at,updated_at) VALUES (?1,?1,?2,'t','t')",params![format!("ws{i:03}"),(i==500).then_some("archived")]).unwrap();
    }
    let first = project_index(&store).unwrap();
    assert_eq!(first.len(), 500);
    let after = first.iter().map(|p| p.id.as_str()).max().unwrap();
    assert_eq!(
        project_index_page(&store, Some(after)).unwrap()[0].id,
        "ws501"
    );
    assert_eq!(store.list_workspaces(false).unwrap().workspaces.len(), 500);
    assert_eq!(
        store
            .list_workspaces_page(false, Some(after))
            .unwrap()
            .workspaces[0]
            .id,
        "ws501"
    );
    assert_eq!(
        store
            .list_workspaces_page(true, Some(after))
            .unwrap()
            .workspaces
            .len(),
        2
    );
}
#[test]
fn settings_accept_an_older_accepted_note_after_500_newer_ones() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open_at(temp.path()).unwrap();
    let ws = workspace(&s, "notes");
    note(&s, &ws, "old", "decision", "accepted", "Selected note");
    s.connection().unwrap().execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<500) INSERT INTO research_notes(id,workspace_id,kind,state,body,origin,pinned,revision,created_at,updated_at) SELECT 'new'||i,?1,'decision','accepted','test','user',0,1,'2026-10-01','2026-10-01' FROM n",[&ws]).unwrap();
    s.connection().unwrap().execute("WITH RECURSIVE n(i) AS (VALUES(0) UNION ALL SELECT i+1 FROM n WHERE i<200)
        INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at)
        SELECT 'run'||i,?1,'command','[]','root','[]','hash','completed','[]','{}','complete',CASE WHEN i=0 THEN 'older' ELSE 'recent' END FROM n",[&ws]).unwrap();
    let settings = ProjectHomeSettings {
        brief_note_ids: vec!["old".into()],
        baseline_execution_id: Some("run0".into()),
        ..Default::default()
    };
    super::super::save_home(&s, &ws, 0, settings.clone()).unwrap();
    assert_eq!(
        super::super::chat_brief(&s, &ws).unwrap().as_deref(),
        Some("Selected note")
    );
    assert_eq!(
        research::list_executions_with_baseline(&s, &ws, Some("run0")).unwrap()[0].id,
        "run0"
    );
    let mut invalid = settings;
    invalid.brief_note_ids = vec!["missing".into()];
    assert!(super::super::save_home(&s, &ws, 1, invalid).is_err());
}

#[test]
fn submission_details_reach_the_index_and_keep_their_stage_date() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open_at(temp.path()).unwrap();
    let ws = workspace(&s, "paper");
    let submission = super::super::home::Submission {
        stage: "under_review".into(),
        journal: "  Journal of Labor Economics ".into(),
        submitted_on: Some("2026-09-02".into()),
        due_on: None,
        stage_since: Some("2026-09-02".into()),
    };
    let settings = ProjectHomeSettings {
        submission: Some(Box::new(submission.clone())),
        ..Default::default()
    };
    let saved = super::super::save_home(&s, &ws, 0, settings.clone()).unwrap();
    // The retired stage and venue stay unwritten; the new record is nested.
    assert!(saved.body.get("stage").is_none() && saved.body.get("venue").is_none());
    let indexed = project_index(&s).unwrap().remove(0).submission.unwrap();
    assert_eq!(indexed.journal, "Journal of Labor Economics");
    assert_eq!(indexed.stage_since.as_deref(), Some("2026-09-02"));

    // A form that resends the same stage without a date keeps the saved date.
    let mut same = settings.clone();
    same.submission.as_mut().unwrap().stage_since = None;
    super::super::save_home(&s, &ws, 1, same).unwrap();
    let kept = project_index(&s).unwrap().remove(0).submission.unwrap();
    assert_eq!(kept.stage_since.as_deref(), Some("2026-09-02"));

    for bad in [
        super::super::home::Submission {
            stage: "idea".into(),
            ..submission.clone()
        },
        super::super::home::Submission {
            due_on: Some("2026-02-30".into()),
            ..submission.clone()
        },
        super::super::home::Submission {
            journal: "x".repeat(201),
            ..submission.clone()
        },
    ] {
        let invalid = ProjectHomeSettings {
            submission: Some(Box::new(bad)),
            ..Default::default()
        };
        assert!(super::super::save_home(&s, &ws, 2, invalid).is_err());
    }
}
