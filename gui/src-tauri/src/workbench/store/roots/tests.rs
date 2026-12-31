use super::super::{CreateSessionRequest, CreateWorkspaceRequest, RegisterWorkspaceRootRequest};
use super::*;
fn fixture() -> (tempfile::TempDir, Store, Workspace, String) {
    let t = tempfile::tempdir().unwrap();
    let root = t.path().join("project");
    std::fs::create_dir(&root).unwrap();
    let store = Store::open_at(&t.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "test".into(),
            root: Some(root.to_string_lossy().into()),
            operation_id: "workspace".into(),
        })
        .unwrap()
        .record;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(ws.id.clone()),
            title: "test".into(),
            operation_id: "session".into(),
        })
        .unwrap()
        .record
        .id;
    (t, store, ws, session)
}
#[test]
fn runtime_rejects_missing_or_replaced_root_until_explicit_registration() {
    let (t, s, ws, session) = fixture();
    let root = PathBuf::from(ws.root.as_ref().unwrap());
    assert_eq!(s.runtime_root(&session).unwrap(), root);
    std::fs::rename(&root, t.path().join("original")).unwrap();
    assert!(s.runtime_root(&session).is_err());
    std::fs::create_dir(&root).unwrap();
    assert!(s
        .runtime_root(&session)
        .unwrap_err()
        .message
        .contains("changed"));
    s.register_workspace_root(RegisterWorkspaceRootRequest {
        workspace_id: ws.id,
        root: root.to_string_lossy().into(),
        operation_id: "register".into(),
        expected_revision: ws.revision,
    })
    .unwrap();
    assert_eq!(s.runtime_root(&session).unwrap(), root);
}
#[cfg(unix)]
#[test]
fn runtime_rejects_symlink_substitution_including_private_storage() {
    for private in [false, true] {
        let (t, s, ws, session) = fixture();
        let root = PathBuf::from(ws.root.unwrap());
        std::fs::rename(&root, t.path().join("original")).unwrap();
        let target = if private {
            s.root.clone()
        } else {
            let p = t.path().join("other");
            std::fs::create_dir(&p).unwrap();
            p
        };
        std::os::unix::fs::symlink(target, &root).unwrap();
        assert!(s.runtime_root(&session).is_err());
    }
}
#[test]
fn rootless_conversations_keep_their_private_owned_root() {
    let (_t, s, _ws, _session) = fixture();
    let id = s
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "unfiled".into(),
            operation_id: "unfiled".into(),
        })
        .unwrap()
        .record
        .id;
    assert_eq!(
        s.runtime_root(&id).unwrap(),
        s.root.join("jobs/conversations").join(id)
    );
}

#[test]
fn a_new_device_number_is_accepted_only_for_the_same_inode_on_the_same_volume() {
    let (a, b) = (Some("uuid:a"), Some("uuid:b"));
    let same = |current, known, now| still_same("unix:5:77", current, known, now);
    assert!(same("unix:5:77", a, a));
    assert!(same("unix:9:77", a, a));
    // Another folder on the volume.
    assert!(!same("unix:5:78", a, a));
    assert!(!same("unix:9:78", a, a));
    // Another drive, with or without the number this one had.
    assert!(!same("unix:9:77", a, b));
    assert!(!same("unix:5:77", a, b));
    // A volume that can't be told apart from others.
    for (known, now) in [(None, None), (None, a), (a, None)] {
        assert!(same("unix:5:77", known, now));
        assert!(!same("unix:9:77", known, now));
    }
    // One share reached under two addresses.
    let (x, y) = (Some("share://x/data"), Some("share://y/data"));
    assert!(same("unix:9:77", x, x));
    assert!(same("unix:5:77", x, y));
    assert!(!same("unix:9:77", x, y));
    // Only Unix gives out device numbers again.
    assert!(!still_same("windows:5:0:77", "windows:9:0:77", a, a));
    assert!(!still_same("", "unix:9:77", a, a));
}

#[cfg(unix)]
mod drives {
    use super::super::test_drive::TestDrive;
    use super::*;
    use crate::workbench::store::folders::AddFolderRequest;

    fn choose_again(store: &Store, workspace: &Workspace) -> Workspace {
        store
            .register_workspace_root(RegisterWorkspaceRootRequest {
                workspace_id: workspace.id.clone(),
                root: workspace.root.clone().unwrap(),
                operation_id: "choose-again".into(),
                expected_revision: workspace.revision,
            })
            .unwrap()
            .record
    }

    /// A project whose folder has been used, which records its volume.
    fn used_fixture() -> (tempfile::TempDir, Store, Workspace, String) {
        let used = fixture();
        used.1.runtime_root(&used.3).unwrap();
        used
    }

    #[test]
    fn a_project_stays_usable_when_its_drive_is_connected_again() {
        let drive = TestDrive::new("uuid:a");
        let (_t, s, ws, session) = used_fixture();
        let root = PathBuf::from(ws.root.as_ref().unwrap());
        for _ in 0..2 {
            drive.connect_again();
            assert_ne!(Some(root_identity(&root).unwrap()), ws.root_identity);
            assert_eq!(s.runtime_root(&session).unwrap(), root);
            assert_eq!(
                s.folder_identity(&ws, &root).unwrap(),
                ws.root_identity.clone().unwrap()
            );
        }
    }

    #[test]
    fn another_drive_at_the_same_place_is_refused_whatever_number_it_has() {
        for same_number in [false, true] {
            refuses_another_drive(same_number);
        }
    }

    fn refuses_another_drive(same_number: bool) {
        let drive = TestDrive::new("uuid:a");
        let (_t, s, ws, session) = used_fixture();
        drive.swap(Some("uuid:b"));
        assert!(s.runtime_root(&session).is_err());
        if !same_number {
            drive.connect_again();
            assert!(s.runtime_root(&session).is_err());
        }
        // Choosing it is the researcher's decision, and starts a new identity.
        let chosen = choose_again(&s, &ws);
        assert_ne!(chosen.root_identity, ws.root_identity);
        assert!(s.runtime_root(&session).is_ok());
        let root = PathBuf::from(ws.root.unwrap());
        let before = ws.root_identity.unwrap();
        assert!(!s.is_folder(&ws.id, &before, &root).unwrap());
        let chosen = chosen.root_identity.unwrap();
        assert!(s.is_folder(&ws.id, &chosen, &root).unwrap());
        drive.connect_again();
        assert!(s.runtime_root(&session).is_ok());
        // The first drive's records are its own when it comes back.
        drive.swap(Some("uuid:a"));
        assert!(s.runtime_root(&session).is_err());
        assert!(s.is_folder(&ws.id, &before, &root).unwrap());
        assert!(!s.is_folder(&ws.id, &chosen, &root).unwrap());
    }

    #[test]
    fn a_folder_chosen_again_after_another_one_keeps_its_identity() {
        let drive = TestDrive::new("uuid:a");
        let (t, s, ws, _session) = used_fixture();
        let other = t.path().join("other");
        std::fs::create_dir(&other).unwrap();
        let choose = |workspace: &Workspace, root: &str, operation: &str| {
            s.register_workspace_root(RegisterWorkspaceRootRequest {
                workspace_id: workspace.id.clone(),
                root: root.into(),
                operation_id: operation.into(),
                expected_revision: workspace.revision,
            })
            .unwrap()
            .record
        };
        let away = choose(&ws, other.to_str().unwrap(), "away");
        assert_ne!(away.root_identity, ws.root_identity);
        drive.connect_again();
        let back = choose(&away, ws.root.as_deref().unwrap(), "back");
        assert_eq!(back.root_identity, ws.root_identity);
    }

    #[test]
    fn a_folder_on_another_drive_with_the_same_numbers_belongs_to_no_project() {
        let drive = TestDrive::new("uuid:a");
        let (t, s, _ws, _session) = used_fixture();
        // The project's drive is away, and another one was handed its number.
        let other = t.path().join("other");
        std::fs::rename(t.path().join("project"), &other).unwrap();
        drive.swap(Some("uuid:b"));
        let other = other.to_str().unwrap();
        assert!(s.workspace_for_folder(other).unwrap().is_none());
        let paper = t.path().join("paper");
        std::fs::create_dir(&paper).unwrap();
        let study = s
            .create_workspace(CreateWorkspaceRequest {
                name: "Study".into(),
                root: Some(paper.to_string_lossy().into()),
                operation_id: "study".into(),
            })
            .unwrap()
            .record;
        s.add_project_folder(AddFolderRequest {
            workspace_id: study.id,
            root: other.into(),
            name: None,
            operation_id: "add".into(),
        })
        .unwrap();
    }

    #[test]
    fn a_replaced_or_linked_folder_is_refused_after_the_drive_is_connected_again() {
        for linked in [false, true] {
            let drive = TestDrive::new("uuid:a");
            let (t, s, ws, session) = used_fixture();
            let root = PathBuf::from(ws.root.unwrap());
            std::fs::rename(&root, t.path().join("original")).unwrap();
            let other = t.path().join("other");
            std::fs::create_dir(&other).unwrap();
            if linked {
                std::os::unix::fs::symlink(&other, &root).unwrap();
            } else {
                std::fs::rename(&other, &root).unwrap();
            }
            drive.connect_again();
            assert!(s.runtime_root(&session).is_err());
        }
    }

    #[test]
    fn a_drive_that_names_no_volume_is_recognized_only_by_its_number() {
        let drive = TestDrive::new("uuid:a");
        drive.swap(None);
        let (_t, s, _ws, session) = used_fixture();
        assert!(s.runtime_root(&session).is_ok());
        drive.connect_again();
        assert!(s.runtime_root(&session).is_err());
    }

    #[test]
    fn a_folder_saved_without_its_volume_keeps_its_identity_when_chosen_again() {
        let drive = TestDrive::new("uuid:a");
        let (_t, s, ws, session) = used_fixture();
        s.connection()
            .unwrap()
            .execute("DELETE FROM folder_volumes", [])
            .unwrap();
        drive.connect_again();
        assert!(s.runtime_root(&session).is_err());
        let chosen = choose_again(&s, &ws);
        assert_eq!(chosen.root_identity, ws.root_identity);
        assert!(s.runtime_root(&session).is_ok());
        drive.connect_again();
        assert!(s.runtime_root(&session).is_ok());
    }

    #[test]
    fn using_a_folder_saved_without_its_volume_saves_it() {
        let drive = TestDrive::new("uuid:a");
        let (_t, s, _ws, session) = used_fixture();
        s.connection()
            .unwrap()
            .execute("DELETE FROM folder_volumes", [])
            .unwrap();
        assert!(s.runtime_root(&session).is_ok());
        drive.connect_again();
        assert!(s.runtime_root(&session).is_ok());
    }

    #[test]
    fn a_copy_must_be_on_the_volume_of_what_holds_it() {
        let drive = TestDrive::new("uuid:a");
        let t = tempfile::tempdir().unwrap();
        let [copy, other] = ["copy", "other"].map(|name| {
            let path = t.path().join(name);
            std::fs::create_dir(&path).unwrap();
            path
        });
        let saved = root_identity(&copy).unwrap();
        drive.connect_again();
        assert!(is_copy(t.path(), &saved, &copy).unwrap());
        assert!(!is_copy(t.path(), &saved, &other).unwrap());
        assert!(!is_copy(Path::new("/dev"), &saved, &copy).unwrap());
        drive.swap(None);
        assert!(!is_copy(t.path(), &saved, &copy).unwrap());
    }
}
