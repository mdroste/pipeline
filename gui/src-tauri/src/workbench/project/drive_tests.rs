//! A project on a drive that is taken out and connected again, or swapped.
use super::test_support::{capture, copy, fixture, mutation, Fixture};
use super::*;
use crate::workbench::store::{
    root_identity, test_drive::TestDrive, CreateSessionRequest, RegisterWorkspaceRootRequest,
};
use crate::workbench::{release, research, tasks as automations};
use std::fs;

const CHECK: version_control::Action = version_control::Action::Initialize;

/// An edit of `a.md` with a change waiting to be accepted.
fn edited(f: &Fixture) -> ProjectRecord {
    fs::write(f.root.join("a.md"), "original").unwrap();
    let c = copy(f, &["a.md"]);
    let task = PathBuf::from(decode::<Checkpoint>(&c).unwrap().task_root);
    fs::write(task.join("a.md"), "proposal").unwrap();
    capture(f, &c)
}

fn text(f: &Fixture) -> String {
    fs::read_to_string(f.root.join("a.md")).unwrap()
}

#[test]
fn an_edit_goes_on_after_the_drive_is_connected_again() {
    let drive = TestDrive::new("uuid:a");
    let f = fixture();
    let c = edited(&f);
    drive.connect_again();
    let c = capture(&f, &c);
    drive.connect_again();
    let accept = |revision| ProjectAction::Apply {
        checkpoint_id: c.id.clone(),
        paths: vec!["a.md".into()],
        expected_revision: revision,
    };
    let applied = mutation(&f, accept(c.revision));
    assert_eq!(text(&f), "proposal");
    drive.connect_again();
    mutation(
        &f,
        ProjectAction::Undo {
            application_id: applied.id,
        },
    );
    assert_eq!(text(&f), "original");
    drive.connect_again();
    release::export_archive(
        &f.store,
        release::ExportArchiveRequest {
            path: f._temp.path().join("backup.pwrx").to_string_lossy().into(),
        },
    )
    .unwrap();
    let discarded = mutation(
        &f,
        ProjectAction::Reject {
            checkpoint_id: c.id.clone(),
        },
    );
    assert_eq!(discarded.body["state"], "rejected");
}

#[test]
fn an_edit_stays_with_its_folder_when_another_drive_takes_its_place() {
    let drive = TestDrive::new("uuid:a");
    let f = fixture();
    let c = edited(&f);
    drive.swap(Some("uuid:b"));
    let ws = f.store.workspace(&f.ws).unwrap();
    f.store
        .register_workspace_root(RegisterWorkspaceRootRequest {
            workspace_id: f.ws.clone(),
            root: f.root.to_string_lossy().into_owned(),
            operation_id: "choose".into(),
            expected_revision: ws.revision,
        })
        .unwrap();
    let refused = tasks::apply(&f.store, &f.ws, &c.id, vec!["a.md".into()], c.revision);
    let error = refused.unwrap_err();
    assert_eq!(error.message, "This edit belongs to another folder.");
    assert!(error.recovery.unwrap().contains("Project settings"));
    assert_eq!(text(&f), "original");
}

#[test]
fn a_connected_folder_and_the_list_of_files_survive_the_drive() {
    let drive = TestDrive::new("uuid:a");
    let f = fixture();
    fs::write(f.root.join("a.md"), "original").unwrap();
    let connect = |revision: i64| {
        connections::save_connection(
            &f.store,
            &f.ws,
            revision,
            serde_json::from_value(json!({
                "provider": "dropbox", "remoteName": null, "webUrl": null, "active": true
            }))
            .unwrap(),
        )
        .unwrap()
    };
    let connected = connect(0);
    let first: inventory::Inventory =
        decode(&inventory::refresh(&f.store, &f.ws).unwrap()).unwrap();
    drive.connect_again();
    connections::check_transport_action(&f.store, &f.ws, &CHECK).unwrap();
    let second: inventory::Inventory =
        decode(&inventory::refresh(&f.store, &f.ws).unwrap()).unwrap();
    let saved = f.store.workspace(&f.ws).unwrap().root_identity.unwrap();
    assert_eq!(first.root_identity, saved);
    assert_eq!(second.root_identity, saved);
    assert_eq!(connect(connected.revision).body["rootIdentity"], saved);
}

#[test]
fn an_approved_command_stays_approved_after_the_drive_is_connected_again() {
    let drive = TestDrive::new("uuid:a");
    let f = fixture();
    let profile = research::save_execution_profile(
        &f.store,
        serde_json::from_value(json!({
            "profileId": null, "workspaceId": f.ws, "name": "Tables", "adapter": "command",
            "argv": ["/bin/sh", "-c", "true"], "cwd": f.root, "environment": {}, "inputs": [],
            "timeoutSeconds": 30, "outputs": [], "expectedRevision": null, "operationId": "save"
        }))
        .unwrap(),
    )
    .unwrap();
    let preview = research::preview_host_execution(&f.store, &profile.id).unwrap();
    research::authorize_host_execution(&f.store, &profile.id, &preview.fingerprint).unwrap();
    drive.connect_again();
    let again = research::preview_host_execution(&f.store, &profile.id).unwrap();
    assert!(again.authorized);
    drive.swap(Some("uuid:b"));
    assert!(research::preview_host_execution(&f.store, &profile.id).map_or(true, |p| !p.authorized));
}

#[test]
fn an_automation_keeps_its_conversation_after_the_drive_is_connected_again() {
    let drive = TestDrive::new("uuid:a");
    let f = fixture();
    let session = |workspace: Option<&str>| {
        f.store
            .create_session(CreateSessionRequest {
                workspace_id: workspace.map(str::to_owned),
                title: "Draft".into(),
                operation_id: format!("session-{}", workspace.is_some()),
            })
            .unwrap()
            .record
            .id
    };
    // One works in the project's folder, the other in the research data folder.
    for id in [session(Some(&f.ws)), session(None)] {
        let prepared = automations::binding(&f.store, &id).unwrap();
        drive.connect_again();
        automations::validate_context(&f.store, &prepared).unwrap();
        let (root, identity, _) = automations::working_folder(
            &f.store,
            &id,
            (&prepared.runtime_root, &prepared.root_identity),
            "a.md",
            true,
        )
        .unwrap();
        // The file is then read under the identity the folder has now.
        let folder = std::path::Path::new(&root);
        assert_eq!(identity, root_identity(folder).unwrap());
    }
}
