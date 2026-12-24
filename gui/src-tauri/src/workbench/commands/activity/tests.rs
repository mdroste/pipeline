//! All activity lists unfinished local jobs by name, and a researcher can
//! dismiss an unknown outcome so it stops asking for attention.
use super::*;
use crate::workbench::research;
use crate::workbench::test_fixture::{fixture, profile, Fixture};
use rusqlite::params;

fn insert(f: &Fixture, id: &str, profile: Option<&str>, outcome: &str, validation: &str) {
    f.store.connection().unwrap().execute("INSERT INTO research_executions(id,workspace_id,profile_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES(?1,?2,?3,'command','[\"/usr/local/bin/stata-mp\",\"-b\",\"do\",\"clean.do\",\"extra\"]',?4,'{}','fixture',?5,'{}',?6,'uncertain',?1)",params![id,f.ws,profile,f.root.to_string_lossy(),outcome,validation]).unwrap();
}
fn listed(f: &Fixture) -> Vec<Value> {
    activity_jobs(&f.store.connection().unwrap()).unwrap()
}

#[test]
fn activity_names_jobs_and_drops_dismissed_imported_and_deleted_ones() {
    let f = fixture(true);
    let p = profile(&f, "print(1)", 60);
    insert(&f, "a-unknown", Some(&p.id), "outcome_unknown", "{}");
    insert(&f, "b-running", None, "running", "{}");
    insert(
        &f,
        "c-imported",
        None,
        "outcome_unknown",
        r#"{"importedFrom":"ns"}"#,
    );
    insert(&f, "d-failed", None, "failed", "{}");
    let mut jobs = listed(&f);
    jobs.sort_by_key(|j| j["id"].as_str().unwrap().to_string());
    let summary: Vec<_> = jobs
        .iter()
        .map(|j| (j["id"].as_str().unwrap(), j["title"].as_str().unwrap()))
        .collect();
    assert_eq!(
        summary,
        [
            ("a-unknown", "Fixture calculation"),
            ("b-running", "stata-mp -b do clean.do …"),
        ]
    );

    // A job that is still running can't be dismissed; nor can another
    // project's job.
    assert!(research::jobs::dismiss_job(&f.store, &f.ws, "b-running").is_err());
    assert!(research::jobs::dismiss_job(&f.store, "another", "a-unknown").is_err());
    let dismissed = research::jobs::dismiss_job(&f.store, &f.ws, "a-unknown").unwrap();
    assert_eq!(dismissed.outcome, "outcome_unknown");
    assert!(dismissed.validation["dismissedAt"].is_string());
    // Dismissing twice keeps the first acknowledgement.
    let again = research::jobs::dismiss_job(&f.store, &f.ws, "a-unknown").unwrap();
    assert_eq!(
        again.validation["dismissedAt"],
        dismissed.validation["dismissedAt"]
    );
    let ids: Vec<_> = listed(&f)
        .iter()
        .map(|j| j["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids, ["b-running"]);

    // A deleted project's jobs leave All activity with it.
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE workspaces SET archived_at='2026-12-16' WHERE id=?1",
            [&f.ws],
        )
        .unwrap();
    assert!(listed(&f).is_empty());
}
