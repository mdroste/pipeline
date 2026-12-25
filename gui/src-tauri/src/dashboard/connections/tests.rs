use super::*;

const LINK: &str = "https://calendar.google.com/calendar/ical/a/private-12345/basic.ics";
const REPO: &str = "https://github.com/example/paper";

fn store(dir: &Path) -> Store {
    Store {
        path: location(dir, b"/research"),
        key: || Ok([2; 32]),
    }
}

fn save(id: Option<&str>, address: Option<&str>, remember: bool) -> Change {
    Change::Save {
        id: id.map(str::to_owned),
        address: address.map(str::to_owned),
        selection: None,
        label: String::new(),
        busy: true,
        minutes: 30,
        project_id: "p1".into(),
        remember,
    }
}

#[cfg(unix)]
#[test]
fn writer_excludes_other_edits_only_until_the_transaction_ends() {
    let dir = tempfile::tempdir().unwrap();
    let db = store(dir.path());
    let writer = db.writer().unwrap();
    let inherited = writer.0.try_clone().unwrap();
    assert!(db.writer().is_err());
    drop(writer);
    let _next = db.writer().unwrap();
    drop(inherited);
}

#[test]
fn restart_restores_only_remembered_sources_and_series_without_exposing_links() {
    let dir = tempfile::tempdir().unwrap();
    let db = store(dir.path());
    let mut session = Vec::new();
    let saved = db
        .apply(&mut session, save(None, Some(LINK), true))
        .unwrap();
    let id = saved[0].id.clone();
    db.apply(
        &mut session,
        Change::Assign {
            id: id.clone(),
            series: "seminar".into(),
            project_id: "p2".into(),
        },
    )
    .unwrap();
    let both = db
        .apply(&mut session, save(None, Some(REPO), false))
        .unwrap();
    assert_eq!(both[1].label, "example/paper");
    assert!(!both[1].busy);
    assert!(!serde_json::to_string(&both)
        .unwrap()
        .contains("private-12345"));
    let text = fs::read_to_string(&db.path).unwrap();
    assert!(text.starts_with("enc:"));
    assert!(!text.contains("private-12345") && !text.contains("seminar"));
    let db = store(dir.path());
    let mut session = Vec::new();
    let restored = db.apply(&mut session, Change::List).unwrap();
    assert_eq!(restored.len(), 1);
    assert_eq!(restored[0].projects["seminar"], "p2");
    assert_eq!(restored[0].project_id, "p1");
    assert_eq!(restored[0].minutes, 30);
    assert!(restored[0].busy);
    assert_eq!(db.read().unwrap()[0].address, LINK);
    db.apply(&mut session, Change::Remove { id }).unwrap();
    assert!(db.read().unwrap().is_empty());
}

#[test]
fn session_only_avoids_disk_and_can_switch_to_saved_and_back() {
    let dir = tempfile::tempdir().unwrap();
    let db = store(dir.path());
    let mut session = Vec::new();
    let id = db
        .apply(&mut session, save(None, Some(REPO), false))
        .unwrap()[0]
        .id
        .clone();
    assert!(!db.path.exists());
    assert!(db
        .apply(&mut session, save(None, Some(REPO), true))
        .is_err());
    db.apply(&mut session, save(Some(&id), None, true)).unwrap();
    assert!(session.is_empty());
    assert_eq!(db.read().unwrap()[0].address, REPO);
    db.apply(&mut session, save(Some(&id), None, false))
        .unwrap();
    assert_eq!(session[0].address, REPO);
    assert!(db.read().unwrap().is_empty());
}

#[test]
fn invalid_inputs_bad_keys_and_failed_writes_leave_originals_intact() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = store(dir.path());
    let mut session = Vec::new();
    assert!(db
        .apply(
            &mut session,
            save(None, Some("https://example.com/private"), true)
        )
        .is_err());
    let id = db
        .apply(&mut session, save(None, Some(LINK), false))
        .unwrap()[0]
        .id
        .clone();
    db.key = || Err("unavailable".into());
    assert!(db.apply(&mut session, save(Some(&id), None, true)).is_err());
    assert_eq!(session[0].address, LINK);
    let mut db = store(dir.path());
    db.apply(&mut session, save(Some(&id), None, true)).unwrap();
    let initial = fs::read(&db.path).unwrap();
    let other = Store {
        path: location(dir.path(), b"/other"),
        key: db.key,
    };
    assert!(other.read().unwrap().is_empty());
    fs::copy(&db.path, &other.path).unwrap();
    assert!(other.read().is_err());
    db.key = || Ok([1; 32]);
    assert!(db
        .apply(&mut session, save(None, Some(REPO), true))
        .is_err());
    assert_eq!(fs::read(&db.path).unwrap(), initial);
    fs::write(&db.path, "[]").unwrap();
    assert!(db.read().is_err());
}

// A fresh process is important here. Both the storage location and the
// encryption key are cached for the lifetime of the native app.
#[cfg(unix)]
#[test]
fn saved_links_survive_a_process_restart() {
    const PHASE: &str = "PIPELINE_TEST_CONNECTION_RESTART";
    if let Ok(phase) = std::env::var(PHASE) {
        let home = std::env::var_os("HOME").unwrap();
        assert_eq!(
            crate::storage::local_root().unwrap(),
            PathBuf::from(home).join(".pipeline")
        );
        let db = Store::current().unwrap();
        let mut session = SESSION.lock().unwrap();
        if phase == "save" {
            let change: Change = serde_json::from_value(serde_json::json!({
                "action":"save", "address":LINK, "projectId":"p1", "label":"Office hours",
                "busy":true, "remember":true, "minutes":15
            }))
            .unwrap();
            db.apply(&mut session, change).unwrap();
            db.apply(&mut session, save(None, Some(REPO), false))
                .unwrap();
            return;
        }
        let list = db.apply(&mut session, Change::List).unwrap();
        drop(session);
        if phase == "restore" {
            assert_eq!(list.len(), 1);
            assert_eq!(list[0].label, "Office hours");
            assert_eq!(resolve(&list[0].id).unwrap().address, LINK);
            let id = list[0].id.clone();
            db.apply(
                &mut SESSION.lock().unwrap(),
                Change::Remove { id: id.clone() },
            )
            .unwrap();
            assert!(resolve(&id).is_err());
        } else {
            assert!(list.is_empty());
        }
        return;
    }
    let home = tempfile::tempdir().unwrap();
    for phase in ["save", "restore", "removed"] {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "saved_links_survive_a_process_restart",
                ),
            ])
            .env("HOME", home.path())
            // Another test may point this process at a store of its own.
            .env_remove("PIPELINE_WORKBENCH_DEV_ROOT")
            .env(PHASE, phase)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(home.path().join(".pipeline/keyfile").is_file());
    }
}

#[test]
fn private_issue_source_survives_edits_and_never_returns_tokens() {
    let dir = tempfile::tempdir().unwrap();
    let db = store(dir.path());
    let mut session = vec![];
    let mut edit = save(None, None, true);
    let pick = auth::test_catalog();
    let login = pick.login.clone();
    if let Change::Save { selection, .. } = &mut edit {
        *selection = Some(pick);
    }
    let list = db.apply(&mut session, edit).unwrap();
    auth::dashboard_cancel_sign_in(login);
    let id = &list[0].id;
    assert!(list[0].private);
    assert_eq!(list[0].account.as_deref(), Some("@researcher"));
    assert_eq!(list[0].label, "team/private");
    let updated = db.apply(&mut session, save(Some(id), None, true)).unwrap();
    assert!(!serde_json::to_string(&updated).unwrap().contains("opaque-"));
    assert!(!fs::read_to_string(&db.path).unwrap().contains("opaque-"));
    assert_eq!(
        db.read().unwrap()[0].grant.as_ref().unwrap().access,
        "opaque-access"
    );
    assert!(db
        .apply(&mut session, save(Some(id), Some(REPO), true))
        .is_err());
    db.apply(&mut session, Change::Remove { id: id.clone() })
        .unwrap();
    assert!(db.read().unwrap().is_empty());
}

#[test]
fn token_sources_keep_their_service_name_and_take_no_calendar_options() {
    let dir = tempfile::tempdir().unwrap();
    let db = store(dir.path());
    let source = Source {
        address: "all".into(),
        grant: Some(Grant::for_test(Provider::Todoist, "secret-token")),
        connection: Connection {
            id: "todo".into(),
            provider: "Todoist".into(),
            label: "Tasks".into(),
            project_id: "all".into(),
            busy: false,
            minutes: 30,
            remember: true,
            projects: Default::default(),
            account: Some("Todoist".into()),
            resource: Some("All tasks".into()),
            private: false,
        },
    };
    {
        let _writer = db.writer().unwrap();
        db.write(&[source]).unwrap();
    }
    let mut session = Vec::new();
    // Editing keeps the service; busy-only applies to calendars alone.
    let saved = db
        .apply(&mut session, save(Some("todo"), None, true))
        .unwrap();
    assert_eq!(saved[0].provider, "Todoist");
    assert!(!saved[0].busy);
    assert!(db
        .apply(
            &mut session,
            Change::Assign {
                id: "todo".into(),
                series: "s".into(),
                project_id: "p1".into(),
            },
        )
        .is_err());
    let listed = serde_json::to_string(&db.apply(&mut session, Change::List).unwrap()).unwrap();
    assert!(!listed.contains("secret-token"));
}

#[test]
fn a_moved_library_keeps_the_connections_saved_under_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let earlier = store(dir.path());
    let library = Store {
        path: location(dir.path(), b"library:1"),
        key: || Ok([2; 32]),
    };
    library.adopt(&earlier).unwrap();
    assert!(!library.path.exists());
    let mut session = Vec::new();
    let saved = earlier
        .apply(&mut session, save(None, Some(LINK), true))
        .unwrap();
    library.adopt(&earlier).unwrap();
    let id = saved[0].id.clone();
    assert_eq!(library.read().unwrap()[0].connection.id, id);
    // Adopted once: a connection removed since doesn't come back.
    library.apply(&mut session, Change::Remove { id }).unwrap();
    library.adopt(&earlier).unwrap();
    assert!(library.read().unwrap().is_empty());
    assert_eq!(earlier.read().unwrap().len(), 1);
    // Another library opened later in the same folder has its own.
    let another = Store {
        path: location(dir.path(), b"library:2"),
        key: || Ok([2; 32]),
    };
    another.adopt(&earlier).unwrap();
    assert!(another.read().unwrap().is_empty());
}
