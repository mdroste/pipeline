use super::tests::{seed, Device};
use super::*;
use serde_json::json;

fn text(device: &Device, sql: &str) -> String {
    let connection = device.store.connection().unwrap();
    connection.query_row(sql, [], |r| r.get(0)).unwrap()
}

/// Two computers holding the same project, conversation and suggested note.
fn pair(folder: &Path) -> (Device, Device) {
    let (a, b) = (Device::new(folder, "A"), Device::new(folder, "B"));
    seed(&a);
    a.sql("INSERT INTO research_notes(id,workspace_id,kind,body,state,origin,created_at,updated_at) VALUES('note','project','decision','Cluster by county','proposed','model','2026-12-01T00:00:00+00:00','2026-12-01T00:00:00+00:00')");
    a.run();
    b.run();
    (a, b)
}

/// Both computers send their own edit, then each sees the other's.
fn exchange(a: &Device, b: &Device) -> [usize; 2] {
    a.run();
    b.run();
    let first = a.run();
    [first.conflict_count, b.run().conflict_count]
}

#[test]
fn changes_to_different_fields_merge_on_both_computers() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = pair(folder.path());
    a.sql("UPDATE research_notes SET pinned=1; UPDATE sessions SET title='Renamed'; UPDATE workspaces SET name='New name'");
    b.sql("UPDATE research_notes SET body='Cluster by state'; UPDATE sessions SET archived_at='2026-12-05T00:00:00+00:00'; UPDATE workspaces SET archived_at='2026-12-05T00:00:00+00:00'");
    assert_eq!(exchange(&a, &b), [0, 0]);
    for device in [&a, &b] {
        assert_eq!(
            text(device, "SELECT body||pinned FROM research_notes"),
            "Cluster by state1"
        );
        assert_eq!(
            text(
                device,
                "SELECT title||substr(archived_at,1,10) FROM sessions"
            ),
            "Renamed2026-12-05"
        );
        assert_eq!(
            text(
                device,
                "SELECT name||substr(archived_at,1,10) FROM workspaces"
            ),
            "New name2026-12-05"
        );
    }
    // Settled: neither computer has anything more to say about it.
    let quiet = [a.run(), b.run()];
    assert!(quiet.iter().all(|s| s.published == 0 && s.received == 0));
}

#[test]
fn changes_to_the_same_field_or_to_a_judgment_and_its_text_wait_for_review() {
    for (left, right) in [
        ("body='By state'", "body='By firm'"),
        ("state='accepted'", "body='By firm'"),
    ] {
        let folder = tempfile::tempdir().unwrap();
        let (a, b) = pair(folder.path());
        a.sql(&format!("UPDATE research_notes SET {left},pinned=1"));
        b.sql(&format!("UPDATE research_notes SET {right}"));
        assert_eq!(exchange(&a, &b), [1, 1], "{left} / {right}");
        assert_eq!(text(&b, "SELECT body FROM research_notes"), "By firm");
        assert_eq!(text(&b, "SELECT state FROM research_notes"), "proposed");
    }
}

#[test]
fn a_moved_conversation_never_keeps_the_other_projects_paper() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = pair(folder.path());
    a.sql("INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('other','Other','2026-12-01','2026-12-01'); UPDATE sessions SET workspace_id='other'");
    b.sql("INSERT INTO papers(id,workspace_id,title,role,created_at,updated_at) VALUES('paper','project','Draft','manuscript','2026-12-01','2026-12-01'); UPDATE sessions SET paper_id='paper'");
    assert_eq!(exchange(&a, &b), [1, 1]);
}

#[test]
fn an_edit_is_never_merged_with_a_deletion() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = pair(folder.path());
    a.sql("DELETE FROM research_notes");
    b.sql("UPDATE research_notes SET pinned=1");
    assert_eq!(exchange(&a, &b), [1, 1]);
    assert_eq!(
        text(&b, "SELECT body FROM research_notes"),
        "Cluster by county"
    );
}

fn save_home(
    device: &Device,
    change: impl Fn(&mut crate::workbench::project::ProjectHomeSettings),
) {
    let connection = device.store.connection().unwrap();
    let mut home = connection
        .query_row(
            "SELECT body_json FROM project_records WHERE kind='home'",
            [],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .unwrap()
        .map(|body| serde_json::from_str(&body).unwrap())
        .unwrap_or_default();
    change(&mut home);
    connection
        .execute(
            "INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) VALUES('home_project','project','home',1,?1,'2026-12-02T00:00:00+00:00') ON CONFLICT(id) DO UPDATE SET revision=revision+1,body_json=excluded.body_json",
            [serde_json::to_string(&home).unwrap()],
        )
        .unwrap();
}

#[test]
fn separate_project_settings_merge_even_when_both_are_the_first_saved() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = pair(folder.path());
    save_home(&a, |home| home.ignored_paths = vec!["data/raw".into()]);
    save_home(&b, |home| home.brief_note_ids = vec!["note".into()]);
    assert_eq!(exchange(&a, &b), [0, 0]);
    save_home(&a, |home| home.ignored_paths.push("logs".into()));
    save_home(&b, |home| home.excluded_note_ids = vec!["note".into()]);
    assert_eq!(exchange(&a, &b), [0, 0]);
    for device in [&a, &b] {
        let body: Value =
            serde_json::from_str(&text(device, "SELECT body_json FROM project_records")).unwrap();
        assert_eq!(body["ignoredPaths"], json!(["data/raw", "logs"]));
        assert_eq!(body["briefNoteIds"], json!(["note"]));
        assert_eq!(body["excludedNoteIds"], json!(["note"]));
    }
    save_home(&a, |home| home.ignored_paths = vec![]);
    save_home(&b, |home| home.ignored_paths = vec!["tmp".into()]);
    assert_eq!(exchange(&a, &b), [1, 1]);
}

#[test]
fn three_computers_that_merge_in_different_orders_agree() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = pair(folder.path());
    let c = Device::new(folder.path(), "C");
    c.run();
    a.sql("INSERT INTO sources(id,workspace_id,title,identifiers_json,created_at,updated_at) VALUES('source','project','Title','{}','2026-12-01','2026-12-01')");
    for device in [&a, &b, &c] {
        device.run();
    }
    a.sql("UPDATE sources SET title='Better title'");
    b.sql("UPDATE sources SET citation_key='smith2020'");
    c.sql("UPDATE sources SET identifiers_json='{\"doi\":\"10.1/x\"}'");
    a.run();
    b.run(); // Merges A and B.
    c.run(); // Merges that with C.
    for device in [&a, &b, &c, &a, &b, &c] {
        device.run();
    }
    for device in [&a, &b, &c] {
        assert_eq!(device.run().conflict_count, 0);
        assert_eq!(
            text(
                device,
                "SELECT title||citation_key||json_extract(identifiers_json,'$.doi') FROM sources"
            ),
            "Better titlesmith202010.1/x"
        );
    }
}

#[test]
fn records_keep_the_date_they_changed_and_a_date_alone_is_not_a_change() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    a.sql("INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('project','Study','2026-01-05T09:00:00+00:00','2026-03-05T09:00:00+00:00');
        INSERT INTO sessions(id,workspace_id,title,created_at,updated_at) VALUES('chat','project','Old','2026-01-05T09:00:00+00:00','2026-02-05T09:00:00+00:00'),('ahead','project','Clock runs ahead','2026-01-05T09:00:00+00:00','2999-01-01T00:00:00+00:00');");
    a.run();
    b.run();
    let date = "SELECT substr(updated_at,1,19) FROM sessions WHERE id='chat'";
    assert_eq!(text(&b, date), "2026-02-05T09:00:00");
    assert_eq!(
        text(&b, "SELECT substr(updated_at,1,19) FROM workspaces"),
        "2026-03-05T09:00:00"
    );
    assert!(text(&b, "SELECT updated_at FROM sessions WHERE id='ahead'").as_str() < "2100");

    a.sql("UPDATE sessions SET updated_at='2026-02-06T09:00:00+00:00' WHERE id='chat'");
    assert_eq!(a.run().published, 0);

    // A reply moves the conversation to when it ended, not to when it arrived.
    a.sql("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding','chat','codex','thread',1,'2026-02-07T09:00:00+00:00');
        INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at,terminal_at) VALUES('turn','binding','turn','completed','2026-02-07T09:00:00+00:00','2026-02-07T09:05:00+00:00','2026-02-07T09:05:00+00:00');
        INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('item','binding','turn','item','assistant_message','{}',1,'2026-02-07T09:04:00+00:00','2026-02-07T09:04:00+00:00');");
    a.run();
    b.run();
    assert_eq!(text(&b, date), "2026-02-07T09:05:00");

    // An older change never moves a record that was active since back down.
    b.sql("UPDATE sessions SET updated_at='2026-04-01T00:00:00+00:00' WHERE id='chat'");
    a.sql("UPDATE sessions SET title='Renamed',updated_at='2026-03-01T00:00:00+00:00' WHERE id='chat'");
    a.run();
    b.run();
    assert_eq!(text(&b, date), "2026-04-01T00:00:00");
}

#[test]
fn a_record_sent_by_an_earlier_version_is_dated_when_it_was_sent() {
    let folder = tempfile::tempdir().unwrap();
    let (a, b) = (
        Device::new(folder.path(), "A"),
        Device::new(folder.path(), "B"),
    );
    let mut version = protocol::Version::new(
        "workspaces",
        "project",
        vec![],
        json!({"id":"project","name":"Study","archived_at":null,"created_at":"2026-01-05T09:00:00+00:00"}),
        "old",
        "Old",
    )
    .unwrap();
    version.format = 2;
    version.created_at = "2026-06-01T12:00:00+00:00".into();
    let mut body = serde_json::to_value(&version).unwrap();
    body.as_object_mut().unwrap().remove("id");
    version.id = crate::sha256::hex(serde_json::to_vec(&body).unwrap());
    let root = folder.path().join("Pipeline Sync/revisions");
    std::fs::write(
        root.join(format!("{}.json", version.id)),
        serde_json::to_vec(&version).unwrap(),
    )
    .unwrap();
    for device in [&a, &b] {
        let status = device.run();
        assert_eq!(
            (status.received, status.pending.len()),
            (1, 0),
            "{:?}",
            status.pending
        );
        assert_eq!(
            text(device, "SELECT substr(updated_at,1,19) FROM workspaces"),
            "2026-06-01T12:00:00"
        );
        assert_eq!(device.run().published, 0);
    }
}
