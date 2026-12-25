use super::*;
use crate::workbench::{
    data, project, research, search,
    store::{CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest},
};
use std::fs;
struct Fixture {
    _temp: tempfile::TempDir,
    store: Store,
    root: std::path::PathBuf,
    ws: String,
    session: String,
}
fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Desk".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.clone()),
            title: "Conversation".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    Fixture {
        _temp: temp,
        store,
        root,
        ws,
        session,
    }
}
fn finish_index(f: &Fixture) {
    for _ in 0..500 {
        if search::advance(&f.store, &f.ws).unwrap().complete {
            return;
        }
    }
    panic!("Index did not finish");
}
fn find(f: &Fixture, q: &str) -> search::SearchPage {
    search::search(
        &f.store,
        search::SearchRequest {
            workspace_id: f.ws.clone(),
            query: q.into(),
            kind: None,
            cursor: None,
            limit: Some(50),
        },
    )
    .unwrap()
}
fn provenance(v: &str) -> data::DataAcquisition {
    data::DataAcquisition {
        provider: "fixture".into(),
        source: "declared local fixture".into(),
        retrieved_at: now(),
        requested_vintage: Some(v.into()),
        returned_vintage: None,
        series_ids: vec![],
        units: Some("index".into()),
        frequency: None,
        transformation: None,
    }
}
#[test]
fn migration_fts_two_hundred_documents_and_exact_unicode_links() {
    let f = fixture();
    let path = f.root.join("note.md");
    let mut first = None;
    for i in 0..200 {
        fs::write(
            &path,
            format!("# Repeated title\nMarkup αβγ equation {i}; unique_number_{i}\n"),
        )
        .unwrap();
        let p = research::import_paper(
            &f.store,
            research::ImportPaperRequest {
                workspace_id: f.ws.clone(),
                paper_id: None,
                title: "Repeated title".into(),
                role: "other".into(),
                document_type: None,
                path: path.to_string_lossy().into_owned(),
                operation_id: format!("paper-{i}"),
            },
        )
        .unwrap();
        if i == 0 {
            first = Some(p);
        }
    }
    finish_index(&f);
    let page = find(&f, "αβγ");
    assert_eq!(page.hits.len(), 50);
    assert!(page.next_cursor.is_some());
    let link = page.hits[0].object.clone();
    assert!(search::read_object(&f.store, &f.ws, &link, 1000)
        .unwrap()
        .text
        .contains("αβγ"));
    let paper = first.unwrap();
    let revision = paper.revision.as_ref().unwrap();
    let exact = search::read_object(
        &f.store,
        &f.ws,
        &ResearchObjectRef {
            kind: "paper".into(),
            id: revision.id.clone(),
            revision: revision.content_hash.clone(),
            start: None,
            end: None,
        },
        1000,
    )
    .unwrap();
    assert_eq!(
        exact.captured_at.as_deref(),
        Some(revision.captured_at.as_str())
    );
    fs::write(&path, "A revised paper without that equation").unwrap();
    research::import_paper(
        &f.store,
        research::ImportPaperRequest {
            workspace_id: f.ws.clone(),
            paper_id: Some(paper.paper.id),
            title: "Repeated title".into(),
            role: "other".into(),
            document_type: None,
            path: path.to_string_lossy().into_owned(),
            operation_id: "later".into(),
        },
    )
    .unwrap();
    assert!(!find(&f, "αβγ").index.complete);
    assert!(find(&f, "αβγ").hits.is_empty());
    finish_index(&f);
    assert_eq!(find(&f, "αβγ").hits.len(), 50);
    search::read_object(&f.store, &f.ws, &link, 1000).unwrap();
    search::rebuild(&f.store, &f.ws).unwrap();
    finish_index(&f);
    assert_eq!(find(&f, "αβγ").hits.len(), 50);
}
#[test]
fn context_is_exact_scoped_and_changes_harness_fingerprint() {
    let f = fixture();
    let d = insert(
        &f.store,
        &f.ws,
        "collection",
        "Explicit source",
        json!({"objects":[],"rationale":"Exact choice"}),
        None,
        "collection",
    )
    .unwrap();
    let snapshot = f.store.session_snapshot(&f.session).unwrap().session;
    f.store
        .update_session(UpdateSessionRequest {
            session_id: f.session.clone(),
            expected_revision: snapshot.revision,
            operation_id: "preset".into(),
            title: None,
            draft: None,
            overrides: None,
            archived: None,
            preset_id: Some("research".into()),
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    let before = research::resolve_harness(&f.store, &f.session)
        .unwrap()
        .fingerprint;
    let selected = ContextItem {
        role: "main".into(),
        object: d.reference(),
    };
    save_context(&f.store, &f.session, 0, vec![selected.clone()]).unwrap();
    let after = research::resolve_harness(&f.store, &f.session).unwrap();
    assert_ne!(before, after.fingerprint);
    data::save_policy(
        &f.store,
        &f.ws,
        data::DataPolicy {
            assistant_rows: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_ne!(
        after.fingerprint,
        research::resolve_harness(&f.store, &f.session)
            .unwrap()
            .fingerprint
    );
    assert!(after.context_preview.contains(&d.content_hash));
    assert!(save_context(&f.store, &f.session, 0, vec![]).is_err());
    let other = f
        .store
        .create_legacy_workspace(CreateWorkspaceRequest {
            name: "Other".into(),
            root: None,
            operation_id: "other".into(),
        })
        .unwrap()
        .record;
    assert!(search::read_object(&f.store, &other.id, &d.reference(), 10).is_err());
    let mut fake = selected;
    fake.object.revision = "latest".into();
    assert!(save_context(&f.store, &f.session, 1, vec![fake]).is_err());
}
#[test]
fn dataset_vintages_keep_their_identity_and_the_project_policy() {
    let f = fixture();
    let a = data::import_bytes(
        &f.store,
        &f.ws,
        "Vintage one",
        b"unit,x\na,\nb,0\n",
        "csv",
        provenance("2020-01-01"),
        None,
        "data-a",
    )
    .unwrap();
    let b = data::import_bytes(
        &f.store,
        &f.ws,
        "Vintage two",
        b"unit,x\na,1\nb,0\n",
        "csv",
        provenance("2021-01-01"),
        Some(&a.id),
        "data-b",
    )
    .unwrap();
    assert_ne!(a.content_hash, b.content_hash);
    assert_eq!(a.body["columns"][1]["missing"], 1);
    let read = search::read_object(&f.store, &f.ws, &a.reference(), 64000).unwrap();
    assert!(!read.text.contains("\"missing\""));
    assert!(!read.text.contains("\"a\""));
    data::save_policy(
        &f.store,
        &f.ws,
        data::DataPolicy {
            dictionary: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(search::read_object(&f.store, &f.ws, &a.reference(), 10).is_err());
    finish_index(&f);
    assert!(find(&f, "Vintage").hits.is_empty());
}
#[test]
fn excluded_note_disappears_and_rejected_history_remains_exact() {
    let f = fixture();
    let n = research::create_note(
        &f.store,
        research::CreateNoteRequest {
            workspace_id: f.ws.clone(),
            paper_id: None,
            kind: "decision".into(),
            body: "Rejected approach because assumptions contradict measurement".into(),
            state: Some("rejected".into()),
            origin: "user".into(),
            pinned: false,
            operation_id: "note".into(),
        },
        false,
    )
    .unwrap();
    finish_index(&f);
    let old = find(&f, "measurement").hits[0].object.clone();
    research::update_note(
        &f.store,
        research::UpdateNoteRequest {
            note_id: n.id.clone(),
            expected_revision: 1,
            body: Some("New rationale".into()),
            state: None,
            pinned: None,
            operation_id: "update".into(),
        },
    )
    .unwrap();
    assert!(search::read_object(&f.store, &f.ws, &old, 1000)
        .unwrap()
        .text
        .contains("measurement"));
    let home = project::home(&f.store, &f.ws).unwrap();
    let mut settings: project::ProjectHomeSettings =
        serde_json::from_value(home.settings.body).unwrap();
    settings.excluded_note_ids.push(n.id);
    project::mutate(
        &f.store,
        project::ProjectMutation {
            workspace_id: f.ws.clone(),
            operation_id: "exclude".into(),
            action: project::ProjectAction::SaveHome {
                expected_revision: home.settings.revision,
                settings,
            },
        },
    )
    .unwrap();
    finish_index(&f);
    assert!(find(&f, "measurement").hits.is_empty());
    assert!(search::read_object(&f.store, &f.ws, &old, 10).is_err());
}
#[cfg(unix)]
#[test]
fn captured_python_plan_ignores_live_edits_and_replays() {
    let f = fixture();
    let script = f.root.join("analysis.py");
    fs::write(
        &script,
        "import json\nopen('result.json','w').write(json.dumps({'mean':sum([1,2,3])/3}))\n",
    )
    .unwrap();
    let p = research::save_execution_profile(
        &f.store,
        research::SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: f.ws.clone(),
            name: "Python capture".into(),
            adapter: "command".into(),
            argv: vec!["/usr/bin/python3".into(), "analysis.py".into()],
            cwd: f.root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec!["analysis.py".into()],
            timeout_seconds: 30,
            outputs: vec!["result.json".into()],
            expected_revision: None,
            operation_id: "profile".into(),
        },
    )
    .unwrap();
    let plan = research::execution_plan::capture(&f.store, &p.id, json!({}), "plan").unwrap();
    research::execution_plan::authorize(&f.store, &f.ws, &plan.id, &plan.content_hash).unwrap();
    fs::write(
        &script,
        "raise RuntimeError('Live edited script must not run')",
    )
    .unwrap();
    let run = |op: &str, test_only| {
        research::run_execution(
            &f.store,
            research::RunExecutionRequest {
                plan_id: Some(plan.id.clone()),
                profile_id: p.id.clone(),
                session_id: None,
                test_only,
                operation_id: op.into(),
            },
        )
        .unwrap()
    };
    let a = run("test-plan", true);
    assert_eq!(a.outcome, "completed", "{:?}", a);
    let b = run("replay-plan", false);
    assert_eq!(b.outcome, "completed");
    assert_ne!(a.id, b.id);
    assert_ne!(a.cwd, b.cwd);
    assert_eq!(
        a.input_manifest["snapshotConsistency"],
        "captured_inputs_verified"
    );
    let value: Value = serde_json::from_slice(
        &fs::read(std::path::Path::new(&b.cwd).join("result.json")).unwrap(),
    )
    .unwrap();
    assert!((value["mean"].as_f64().unwrap() - 2.).abs() < 1e-12);
    assert!(a.validation["executionContainment"] == "host_access");
}
#[test]
fn row_preview_requires_its_own_model_policy() {
    let f = fixture();
    let d = data::import_bytes(
        &f.store,
        &f.ws,
        "Private rows",
        b"x,y\n,0\n2,3\n",
        "csv",
        provenance("2020"),
        None,
        "rows",
    )
    .unwrap();
    assert!(data::preview_rows(&f.store, &f.ws, &d.id, 0, true).is_err());
    save_context(
        &f.store,
        &f.session,
        0,
        vec![ContextItem {
            role: "data_dictionary".into(),
            object: d.reference(),
        }],
    )
    .unwrap();
    data::save_policy(
        &f.store,
        &f.ws,
        data::DataPolicy {
            dictionary: false,
            ..Default::default()
        },
    )
    .unwrap();
    assert!(context_preview(&f.store, &f.session)
        .unwrap()
        .contains("omitted"));
    let local = data::preview_rows(&f.store, &f.ws, &d.id, 0, false).unwrap();
    assert_eq!(local.rows[0], vec![None, Some("0".into())]);
    data::save_policy(
        &f.store,
        &f.ws,
        data::DataPolicy {
            assistant_rows: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        data::preview_rows(&f.store, &f.ws, &d.id, 0, true)
            .unwrap()
            .rows
            .len(),
        2
    );
}

#[test]
fn lexical_abbreviations_reopen_the_original_phrase() {
    let f = fixture();
    let note = research::create_note(
        &f.store,
        research::CreateNoteRequest {
            workspace_id: f.ws.clone(),
            paper_id: None,
            kind: "decision".into(),
            body: "Plot the impulse response in units of percent.".into(),
            state: Some("accepted".into()),
            origin: "user".into(),
            pinned: false,
            operation_id: "irf-note".into(),
        },
        false,
    )
    .unwrap();
    finish_index(&f);
    let page = find(&f, "IRF");
    assert_eq!(page.hits[0].object.id, note.id);
    assert!(
        search::read_object(&f.store, &f.ws, &page.hits[0].object, 1000)
            .unwrap()
            .text
            .contains("impulse response")
    );
}

#[test]
fn punctuation_only_query_tokens_do_not_empty_the_search() {
    let f = fixture();
    research::create_note(
        &f.store,
        research::CreateNoteRequest {
            workspace_id: f.ws.clone(),
            paper_id: None,
            kind: "decision".into(),
            body: "Tariffs and welfare move together in the baseline".into(),
            state: None,
            origin: "user".into(),
            pinned: false,
            operation_id: "note-tariffs".into(),
        },
        false,
    )
    .unwrap();
    finish_index(&f);
    assert_eq!(find(&f, "tariffs & welfare").hits.len(), 1);
    assert_eq!(find(&f, "tariffs - welfare").hits.len(), 1);
    assert_eq!(find(&f, "tariffs = welfare").hits.len(), 1);
    let empty = find(&f, "&");
    assert!(empty.hits.is_empty() && empty.next_cursor.is_none());
}

#[test]
fn blob_writer_keeps_good_files_repairs_bad_ones_and_refuses_wrong_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let bytes = b"Exact immutable text.";
    let digest = crate::sha256::hex(bytes);
    let path = temp.path().join(format!("{digest}.txt"));
    write_blob_atomic(&path, bytes, &digest).unwrap();
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let stored = fs::metadata(&path).unwrap().modified().unwrap();
    write_blob_atomic(&path, bytes, &digest).unwrap();
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stored);
    for damaged in [&bytes[..5], b"Exact immutable text! And more bytes."] {
        fs::write(&path, damaged).unwrap();
        write_blob_atomic(&path, bytes, &digest).unwrap();
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    assert!(write_blob_atomic(&path, b"Other bytes", &digest).is_err());
    assert_eq!(fs::read(&path).unwrap(), bytes);
    let names: Vec<_> = fs::read_dir(temp.path()).unwrap().flatten().collect();
    assert_eq!(names.len(), 1, "no temporary file is left behind");
}

#[test]
fn a_search_reaches_papers_before_other_project_records() {
    let f = fixture();
    let path = f.root.join("paper.md");
    fs::write(&path, "# Supply\nThe elasticity of quinoa supply\n").unwrap();
    research::import_paper(
        &f.store,
        research::ImportPaperRequest {
            workspace_id: f.ws.clone(),
            paper_id: None,
            title: "Supply".into(),
            role: "other".into(),
            document_type: None,
            path: path.to_string_lossy().into_owned(),
            operation_id: "paper".into(),
        },
    )
    .unwrap();
    // Desk records sort before papers by key and fill many first batches.
    for n in 0..40 {
        insert(
            &f.store,
            &f.ws,
            "collection",
            &format!("Reading list {n}"),
            serde_json::json!({ "objects": [] }),
            None,
            &format!("list-{n}"),
        )
        .unwrap();
    }
    search::advance(&f.store, &f.ws).unwrap();
    assert!(find(&f, "quinoa")
        .hits
        .iter()
        .any(|hit| hit.object.kind == "paper"));

    // A cursor saved by an earlier build restarts the index instead of
    // comparing a bare key with the ranked order.
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE research_index_state SET cursor='message:legacy',byte_offset=0,complete=0 WHERE workspace_id=?1",
            [&f.ws],
        )
        .unwrap();
    let before = search::status(&f.store, &f.ws).unwrap().generation;
    let restarted = search::advance(&f.store, &f.ws).unwrap();
    assert!(restarted.generation > before);
    // The search tool keeps going within its budget until the index is whole.
    let done = search::advance_within(&f.store, &f.ws, std::time::Duration::from_secs(60)).unwrap();
    assert!(done.complete);
    assert!(find(&f, "quinoa")
        .hits
        .iter()
        .any(|hit| hit.object.kind == "paper"));
}
