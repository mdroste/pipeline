use super::*;
use crate::workbench::research;
use crate::workbench::store::CreateWorkspaceRequest;
use std::fs;

fn find(store: &Store, ws: &str, query: &str) -> SearchPage {
    search(
        store,
        SearchRequest {
            workspace_id: ws.into(),
            query: query.into(),
            kind: None,
            cursor: None,
            limit: Some(50),
        },
    )
    .unwrap()
}

#[test]
fn one_budgeted_pass_indexes_every_batch_and_long_sources() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Search".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    // More text than one batch indexes, so the paper resumes across batches.
    let mut text = String::from("# Long paper\n");
    while text.len() < 3 * SOURCE_BATCH {
        text.push_str("Background paragraph about measurement and identification.\n");
    }
    text.push_str("The closing remark mentions zanzibar.\n");
    let path = root.join("long.md");
    fs::write(&path, &text).unwrap();
    research::import_paper(
        &store,
        research::ImportPaperRequest {
            workspace_id: ws.clone(),
            paper_id: None,
            title: "Long".into(),
            role: "other".into(),
            document_type: None,
            path: path.to_string_lossy().into_owned(),
            operation_id: "paper".into(),
        },
    )
    .unwrap();
    for n in 0..(3 * BATCH) {
        research::create_note(
            &store,
            research::CreateNoteRequest {
                workspace_id: ws.clone(),
                paper_id: None,
                kind: "decision".into(),
                body: format!("Note number{n} about tariffs"),
                state: None,
                origin: "user".into(),
                pinned: false,
                operation_id: format!("note-{n}"),
            },
            false,
        )
        .unwrap();
    }
    let db = store.connection().unwrap();
    db.execute("INSERT INTO sessions(id,workspace_id,title,created_at,updated_at) VALUES('session',?1,'Conversation','0','0')",[&ws]).unwrap();
    db.execute_batch("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','session','test','provider',1,'0');
        INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES ('message','binding','m','agentMessage',json_object('text','parametric'),1,'0','1'),('draft','binding','d','agentMessage',json_object('text','unfinished'),0,'0','1');").unwrap();
    // A single batch stops after twelve sources or one long source.
    assert!(!advance(&store, &ws).unwrap().complete);
    let done = advance_within(&store, &ws, std::time::Duration::from_secs(60)).unwrap();
    assert!(done.complete);
    assert_eq!(find(&store, &ws, "parametric").hits.len(), 1);
    assert!(find(&store, &ws, "unfinished").hits.is_empty());
    assert_eq!(find(&store, &ws, "zanzibar").hits.len(), 1);
    assert_eq!(find(&store, &ws, "tariffs").hits.len(), 3 * BATCH);
    for n in [0, BATCH, 3 * BATCH - 1] {
        assert_eq!(find(&store, &ws, &format!("number{n}")).hits.len(), 1);
    }
    // Every paper chunk is indexed exactly once.
    let (chunks, distinct): (i64, i64) = store
        .connection()
        .unwrap()
        .query_row(
            "SELECT count(*),count(DISTINCT json_extract(object_json,'$.start')) FROM research_fts WHERE json_extract(object_json,'$.kind')='paper'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(chunks, distinct);
    assert!(chunks as usize > 2 * SOURCE_BATCH / CHUNK);
}

#[test]
fn record_history_is_read_by_project_through_an_index() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let plan: String = store
        .connection()
        .unwrap()
        .query_row(
            "EXPLAIN QUERY PLAN SELECT body_json FROM project_record_history WHERE workspace_id='w'",
            [],
            |r| r.get(3),
        )
        .unwrap();
    assert!(plan.contains("project_record_history_workspace"), "{plan}");
}

#[test]
fn a_blob_ending_inside_a_character_ends_its_text() {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    let path = store.root_path().join("blobs").join("cut.txt");
    // "abc" and the first two bytes of a three-byte character.
    fs::write(&path, b"abc\xe4\xb8").unwrap();
    let source = Source {
        key: "paper:cut".into(),
        object: ResearchObjectRef {
            kind: "paper".into(),
            id: "cut".into(),
            revision: "1".into(),
            start: None,
            end: None,
        },
        title: "Cut".into(),
        body: String::new(),
        path: Some(path.to_string_lossy().into_owned()),
        provenance: String::new(),
        access: String::new(),
        completeness: String::new(),
    };
    assert_eq!(
        source_text(&store, &source, 0, SOURCE_BATCH).unwrap(),
        ("abc".to_string(), false)
    );
    assert_eq!(
        source_text(&store, &source, 3, SOURCE_BATCH).unwrap(),
        (String::new(), false)
    );
    // A batch boundary inside the text still reports more to read.
    assert_eq!(
        source_text(&store, &source, 0, 2).unwrap(),
        ("ab".to_string(), true)
    );
}

#[test]
fn a_damaged_index_row_is_left_out_of_search_results() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Search".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record
        .id;
    for n in 0..2 {
        research::create_note(
            &store,
            research::CreateNoteRequest {
                workspace_id: ws.clone(),
                paper_id: None,
                kind: "decision".into(),
                body: format!("Note number{n} about tariffs"),
                state: None,
                origin: "user".into(),
                pinned: false,
                operation_id: format!("note-{n}"),
            },
            false,
        )
        .unwrap();
    }
    assert!(
        advance_within(&store, &ws, std::time::Duration::from_secs(60))
            .unwrap()
            .complete
    );
    assert_eq!(find(&store, &ws, "tariffs").hits.len(), 2);
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE research_fts SET object_json='{not json' WHERE rowid=(SELECT min(rowid) FROM research_fts WHERE research_fts MATCH 'number0')",
            [],
        )
        .unwrap();
    let page = find(&store, &ws, "tariffs");
    assert_eq!(page.hits.len(), 1);
    assert!(page.hits[0].text.contains("number1"), "{:?}", page.hits[0]);
    assert!(find(&store, &ws, "number0").hits.is_empty());
}
