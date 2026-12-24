use super::*;
use serde_json::json;

fn insert(s: &Store, kind: &str, id: &str, state: &str, time: i64) {
    let body =
        json!({"name":id,"definition":{"name":id,"prompt":id},"reason":"Saved result"}).to_string();
    let sql = match kind {
        "task" => "INSERT INTO runs(id,operation,fingerprint,revision,state,updated_at,body,due_at) VALUES(?1,?1,'test',0,?2,?3,?4,123)",
        "research" => "INSERT INTO missions(id,operation,fingerprint,revision,state,workspace_id,updated_at,body) VALUES(?1,?1,'test',0,?2,'project',?3,?4)",
        _ => "INSERT INTO discovery_runs(id,operation,fingerprint,revision,state,workspace_id,deadline_at,updated_at,body) VALUES(?1,?1,'test',0,?2,'project',1000,?3,?4)",
    };
    s.connection()
        .unwrap()
        .execute(sql, params![id, state, time, body])
        .unwrap();
}

#[test]
fn combines_owners_without_listing_their_child_tasks() {
    let root = tempfile::tempdir().unwrap();
    let s = Store::open(root.path()).unwrap();
    insert(&s, "task", "same-id", "running", 10);
    insert(&s, "research", "same-id", "waiting", 20);
    insert(&s, "discovery", "portfolio", "awaitingSelection", 30);
    insert(&s, "task", "research-child", "running", 40);
    insert(&s, "task", "discovery-child", "running", 50);
    let c = s.connection().unwrap();
    c.execute("INSERT INTO mission_children(task_id,mission_id,phase,round) VALUES('research-child','same-id','plan',1)", []).unwrap();
    c.execute("INSERT INTO discovery_children(task_id,run_id,phase) VALUES('discovery-child','portfolio','draft')", []).unwrap();
    let rows = s.automations("active", 0).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.kind.as_str(), r.id.as_str()))
            .collect::<Vec<_>>(),
        vec![
            ("discovery", "portfolio"),
            ("research", "same-id"),
            ("task", "same-id")
        ]
    );
    assert_eq!(rows[0].reason.as_deref(), Some("Saved result"));
    assert_eq!(rows[2].due_at, Some(123));
    assert_eq!(rows[1].due_at, None);
}

#[test]
fn dashboard_scope_is_exact_and_applied_before_pagination() {
    let root = tempfile::tempdir().unwrap();
    let s = Store::open(root.path()).unwrap();
    for n in 0..55 {
        insert(&s, "task", &format!("new-{n}"), "attention", 30 + n);
    }
    insert(&s, "discovery", "choice", "awaitingSelection", 20);
    insert(&s, "research", "study", "running", 10);
    insert(&s, "task", "waiting", "attention", 1);
    let db = s.connection().unwrap();
    db.execute("UPDATE runs SET body=json_set(body,'$.scope.workspaceId',CASE WHEN id='waiting' THEN 'project' ELSE 'project-2' END,'$.scope.projectName','Same title')", []).unwrap();
    db.execute(
        "UPDATE discovery_runs SET body=json_set(body,'$.selection.shortlist',json_array(1,2,3))",
        [],
    )
    .unwrap();
    let filters = AutomationFilters {
        workspace_id: "project".into(),
        attention_only: true,
        ..Default::default()
    };
    let rows = s.filtered_automations("active", 0, &filters).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].shortlist_count, Some(3));
    assert_eq!(rows[1].id, "waiting");
    assert_eq!(rows[1].workspace_id.as_deref(), Some("project"));
}

#[test]
fn terminal_states_go_to_history_and_attention_stays_active() {
    let root = tempfile::tempdir().unwrap();
    let s = Store::open(root.path()).unwrap();
    for (kind, states) in [
        ("task", vec!["finished", "cancelled", "failed"]),
        ("research", vec!["completed", "exhausted", "stopped"]),
        (
            "discovery",
            vec![
                "completed",
                "partial",
                "exhausted",
                "blocked",
                "failed",
                "cancelled",
            ],
        ),
    ] {
        for state in states {
            insert(&s, kind, &format!("{kind}-{state}"), state, 20);
        }
        for state in ["attention", "paused", "running"] {
            insert(&s, kind, &format!("{kind}-{state}"), state, 10);
        }
    }
    assert_eq!(s.automations("history", 0).unwrap().len(), 12);
    assert_eq!(s.automations("active", 0).unwrap().len(), 9);
    assert!(s.automations("scheduled", 0).is_err());
}

#[test]
fn filters_before_pagination_and_pages_all_types_in_one_order() {
    let root = tempfile::tempdir().unwrap();
    let s = Store::open(root.path()).unwrap();
    for n in 0..70 {
        let kind = ["task", "research", "discovery"][n % 3];
        insert(&s, kind, &format!("active-{n:02}"), "running", n as i64);
        insert(
            &s,
            "research",
            &format!("finished-{n:02}"),
            "completed",
            100 + n as i64,
        );
    }
    let first = s.automations("active", 0).unwrap();
    let second = s.automations("active", 50).unwrap();
    assert_eq!(first.len(), 50);
    assert_eq!(second.len(), 20);
    let names: Vec<_> = first.into_iter().chain(second).map(|r| r.name).collect();
    assert_eq!(
        names,
        (0..70)
            .rev()
            .map(|n| format!("active-{n:02}"))
            .collect::<Vec<_>>()
    );
    assert!(s.automations("active", 100).unwrap().is_empty());
}

#[test]
fn unreadable_records_do_not_poison_the_combined_automation_index() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    insert(&store, "task", "healthy", "running", 1);
    insert(&store, "task", "quarantined", "unreadable", 2);
    for kind in ["task", "research", "discovery"] {
        insert(&store, kind, kind, "running", 3);
        let table = match kind {
            "task" => "runs",
            "research" => "missions",
            _ => "discovery_runs",
        };
        store
            .connection()
            .unwrap()
            .execute(
                &format!("UPDATE {table} SET body='not JSON' WHERE id=?1"),
                [kind],
            )
            .unwrap();
    }
    let rows = store.automations("active", 0).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, "healthy");
    assert!(store.automations("history", 0).unwrap().is_empty());
}

fn query_plan(c: &rusqlite::Connection, sql: &str) -> String {
    let mut q = c.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let unbound = vec![rusqlite::types::Null; q.parameter_count()];
    let rows = q
        .query_map(rusqlite::params_from_iter(unbound), |r| {
            r.get::<_, String>(3)
        })
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    rows.join("\n")
}

#[test]
fn list_pages_read_newest_first_without_sorting_all_history() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    // Reopening an indexed store is a no-op.
    let store = Store::open(&store.root).unwrap();
    let c = store.connection().unwrap();

    let automations = query_plan(&c, PAGE);
    for index in [
        "SCAN runs USING INDEX run_updated",
        "SCAN missions USING INDEX mission_updated",
        "SCAN discovery_runs USING INDEX discovery_updated",
    ] {
        assert!(automations.contains(index), "{automations}");
    }
    assert!(
        !automations.contains("USE TEMP B-TREE FOR ORDER BY"),
        "{automations}"
    );

    // Finished runs accumulate, so History reads the newest-first index.
    let history = query_plan(&c, &super::super::runs::summaries_sql("history", false));
    assert!(
        history.contains("SCAN runs USING INDEX run_updated"),
        "{history}"
    );
    assert!(!history.contains("run_ready"), "{history}");
    let session = query_plan(&c, &super::super::runs::summaries_sql("history", true));
    assert!(session.contains("USING INDEX run_session"), "{session}");
    // The few ready runs still come from the state index.
    let ready = query_plan(&c, &super::super::runs::summaries_sql("ready", false));
    assert!(ready.contains("USING INDEX run_ready"), "{ready}");
    let signals = query_plan(&c, "DELETE FROM signals WHERE run_id='run'");
    assert!(signals.contains("INDEX signal_run"), "{signals}");
}

#[test]
fn user_filters_find_older_rows_before_paging_and_match_project_literally() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    for n in 0..75 {
        insert(&store, "task", &format!("newer-{n}"), "running", 100 + n);
    }
    insert(&store, "research", "Older match", "paused", 1);
    store.connection().unwrap().execute("UPDATE missions SET body=json_set(body,'$.scope.projectName','Project %_A') WHERE id='Older match'", []).unwrap();
    let filters = AutomationFilters {
        query: "older".into(),
        project: "%_a".into(),
        kind: "research".into(),
        state: "paused".into(),
        ..Default::default()
    };
    let rows = store.filtered_automations("active", 0, &filters).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "Older match");
    assert_eq!(rows[0].project_name.as_deref(), Some("Project %_A"));
    assert!(store
        .filtered_automations("active", 50, &filters)
        .unwrap()
        .is_empty());
    assert!(store
        .filtered_automations(
            "active",
            0,
            &AutomationFilters {
                kind: "task".into(),
                ..filters
            }
        )
        .unwrap()
        .is_empty());
}

#[test]
fn status_groups_match_any_listed_state_across_kinds() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    insert(&store, "task", "task-finished", "finished", 4);
    insert(&store, "research", "mission-completed", "completed", 3);
    insert(&store, "discovery", "discovery-partial", "partial", 2);
    insert(&store, "task", "task-failed", "failed", 1);
    let finished = AutomationFilters {
        states: vec!["finished".into(), "completed".into(), "partial".into()],
        ..Default::default()
    };
    let rows = store.filtered_automations("history", 0, &finished).unwrap();
    assert_eq!(
        rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["task-finished", "mission-completed", "discovery-partial"]
    );
    // An empty group list leaves the status unfiltered.
    let all = store
        .filtered_automations("history", 0, &AutomationFilters::default())
        .unwrap();
    assert_eq!(all.len(), 4);
}

#[test]
fn recognizes_the_starting_point_of_step_automations() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::open(root.path()).unwrap();
    let steps = [
        (
            "review",
            json!([{"id":"draft","kind":"workspace"},{"id":"reviewCycle","kind":"repeat"},{"id":"result","kind":"deliver"}]),
        ),
        ("followUp", json!([{"id":"followup","kind":"workspace"}])),
        (
            "input",
            json!([{"id":"answer","kind":"input"},{"id":"followup","kind":"workspace"}]),
        ),
        (
            "custom",
            json!([{"id":"first","kind":"workspace"},{"id":"followup","kind":"workspace"}]),
        ),
    ];
    for (n, (id, outline)) in steps.iter().enumerate() {
        insert(&store, "task", id, "running", 10 - n as i64);
        store
            .connection()
            .unwrap()
            .execute(
                "UPDATE runs SET body=json_set(body,'$.chain.steps',json(?2)) WHERE id=?1",
                params![id, outline.to_string()],
            )
            .unwrap();
    }
    insert(&store, "research", "study", "running", 1);
    let rows = store.automations("active", 0).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.id.as_str(), r.template.as_deref()))
            .collect::<Vec<_>>(),
        vec![
            ("review", Some("review")),
            ("followUp", Some("followUp")),
            ("input", Some("input")),
            ("custom", Some("custom")),
            ("study", None),
        ]
    );
    let inputs = store
        .filtered_automations(
            "active",
            0,
            &AutomationFilters {
                template: "input".into(),
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        inputs.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
        vec!["input"]
    );
}

#[test]
fn a_run_waiting_for_an_answer_is_listed_as_needing_you() {
    let root = tempfile::tempdir().unwrap();
    let s = Store::open(root.path()).unwrap();
    let c = s.connection().unwrap();
    let set = |table: &str, id: &str, path: &str, value: serde_json::Value| {
        c.execute(
            &format!("UPDATE {table} SET body=json_set(body,'{path}',json(?2)) WHERE id=?1"),
            params![id, value.to_string()],
        )
        .unwrap();
    };
    let receipts = |state: &str| json!({"ask":{"state":state}});
    for (id, state, receipt) in [
        ("question", "waiting", "input"),
        // Another branch is still at work.
        ("branches", "running", "input"),
        ("clock", "waiting", "timer"),
        ("held", "paused", "input"),
    ] {
        insert(&s, "task", id, state, 10);
        set(
            "runs",
            id,
            "$.progress",
            json!({"receipts": receipts(receipt)}),
        );
    }
    for (id, disposition) in [("asks", "waitForInput"), ("watches", "waitForChange")] {
        insert(&s, "research", id, "waiting", 10);
        set(
            "missions",
            id,
            "$.rounds",
            json!([{"plan":{"disposition":"investigate"}},{"plan":{"disposition":disposition}}]),
        );
    }
    insert(&s, "discovery", "limited", "running", 10);
    set("discovery_runs", "limited", "$.retryAt", json!(500));

    let rows = s.automations("active", 0).unwrap();
    let state = |id: &str| rows.iter().find(|r| r.id == id).unwrap().state.clone();
    for id in ["question", "branches", "asks"] {
        assert_eq!(state(id), "awaitingInput", "{id}");
    }
    assert_eq!(state("clock"), "waiting");
    assert_eq!(state("held"), "paused");
    assert_eq!(state("watches"), "waiting");
    assert_eq!(state("limited"), "retrying");

    let ids = |filters: AutomationFilters| {
        let mut ids: Vec<_> = s
            .filtered_automations("active", 0, &filters)
            .unwrap()
            .into_iter()
            .map(|r| r.id)
            .collect();
        ids.sort();
        ids
    };
    let asking = ["asks", "branches", "question"];
    assert_eq!(
        ids(AutomationFilters {
            attention_only: true,
            ..Default::default()
        }),
        asking
    );
    assert_eq!(
        ids(AutomationFilters {
            states: vec!["attention".into(), "awaitingInput".into()],
            ..Default::default()
        }),
        asking
    );
    assert_eq!(
        ids(AutomationFilters {
            state: "waiting".into(),
            ..Default::default()
        }),
        ["clock", "watches"]
    );
}
