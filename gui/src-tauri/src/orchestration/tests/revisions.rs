//! Automations that revise a paper in its own files, on a real project.
use super::*;
use crate::workbench::store as workspace;

fn revision() -> Chain {
    chain(vec![
        step(
            "revise",
            Action::Workspace {
                prompt: "Revise main.tex".into(),
                model: None,
                effort: None,
            },
        ),
        step(
            "revised",
            Action::Snapshot {
                input: Binding::Literal {
                    value: json!({"path":"main.tex"}),
                },
                filename: "main.tex".into(),
                require_change: true,
            },
        ),
    ])
}

/// A project conversation with these settings, and its folder.
fn conversation(w: &workspace::Store, overrides: Value) -> (tempfile::TempDir, String) {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("main.tex"), "\\documentclass{article}").unwrap();
    let project = w
        .create_workspace(workspace::CreateWorkspaceRequest {
            name: "Paper".into(),
            root: Some(folder.path().to_string_lossy().into_owned()),
            operation_id: store::id(),
        })
        .unwrap()
        .record;
    let session = w
        .create_session(workspace::CreateSessionRequest {
            workspace_id: Some(project.id),
            title: "Paper".into(),
            operation_id: store::id(),
        })
        .unwrap()
        .record
        .id;
    super::schedules::select_overrides(w, &session, overrides);
    (folder, session)
}

async fn prepare(session: &str, plan: &Chain) -> Result<Scope> {
    adapters::prepare(plan, Some(session.into()), &json!({})).await
}

#[tokio::test]
async fn a_revision_needs_a_conversation_that_may_edit() {
    let w = disposable_workspace();
    let (_folder, session) = conversation(&w, json!({"mode":"inspect"}));
    let refused = prepare(&session, &revision()).await.unwrap_err();
    assert!(refused.contains("Turn on Allow edits"), "{refused}");
    // Work that changes no file still runs in the same conversation.
    let reply = chain(vec![revision().steps.remove(0)]);
    prepare(&session, &reply).await.unwrap();
}

#[tokio::test]
async fn a_revision_gets_a_working_copy_and_cannot_repeat_in_it() {
    let w = disposable_workspace();
    let (folder, session) = conversation(&w, json!({"mode":"edit"}));
    let scope = prepare(&session, &revision()).await.unwrap();
    let copy = std::path::PathBuf::from(scope.runtime_root.as_ref().unwrap());
    assert_ne!(
        copy.canonicalize().unwrap(),
        folder.path().canonicalize().unwrap()
    );
    assert!(copy.join("main.tex").is_file());
    let refused = adapters::refuse_repeated_edits(&revision(), &scope)
        .await
        .unwrap_err();
    assert!(refused.contains("can't repeat"), "{refused}");
    // Preparing it again keeps the copy, with whatever is waiting in it.
    let again = prepare(&session, &revision()).await.unwrap();
    assert_eq!(again.runtime_root, scope.runtime_root);
}

#[tokio::test]
async fn direct_edits_stay_in_the_project_folder_and_may_repeat() {
    let w = disposable_workspace();
    let (folder, session) = conversation(&w, json!({"mode":"edit","fileMode":"direct"}));
    let scope = prepare(&session, &revision()).await.unwrap();
    assert_eq!(
        std::path::Path::new(scope.runtime_root.as_ref().unwrap())
            .canonicalize()
            .unwrap(),
        folder.path().canonicalize().unwrap()
    );
    adapters::refuse_repeated_edits(&revision(), &scope)
        .await
        .unwrap();
}
