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
    assert!(
        refused.contains("Set File changes allowed to Yes"),
        "{refused}"
    );
    // Work that changes no file still runs in the same conversation.
    let reply = chain(vec![revision().steps.remove(0)]);
    prepare(&session, &reply).await.unwrap();
}

fn same(left: impl AsRef<std::path::Path>, right: impl AsRef<std::path::Path>) -> bool {
    left.as_ref().canonicalize().unwrap() == right.as_ref().canonicalize().unwrap()
}

#[tokio::test]
async fn a_revision_remembers_the_project_and_may_repeat() {
    let w = disposable_workspace();
    let (folder, session) = conversation(&w, json!({"mode":"edit"}));
    let scope = prepare(&session, &revision()).await.unwrap();
    assert!(same(scope.runtime_root.as_ref().unwrap(), folder.path()));
    adapters::refuse_repeated_edits(&revision(), &scope)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_full_path_is_read_from_the_working_copy_once_there_is_one() {
    let w = disposable_workspace();
    let (folder, session) = conversation(&w, json!({"mode":"edit"}));
    let scope = prepare(&session, &revision()).await.unwrap();
    // As an earlier version saved a paper chosen with Browse.
    let chosen = folder.path().canonicalize().unwrap().join("main.tex");
    let input = json!({"path": chosen});
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(temp.path()).unwrap();
    let saved = |scope: &Scope, input: Value| {
        adapters::snapshot(&store, scope, input, "main.tex").unwrap()["hash"].clone()
    };
    let (at, file) = adapters::working_folder(&scope, input.clone(), true)
        .await
        .unwrap();
    assert!(same(at.runtime_root.as_ref().unwrap(), folder.path()));
    assert_eq!(file["path"], "main.tex");
    let original = saved(&at, file);

    // The step's own turn makes the copy and revises the paper there.
    let copies = crate::workbench::project::conversation_copy::prepare;
    copies(&w, &session).unwrap();
    let copy = w.runtime_root(&session).unwrap();
    std::fs::write(copy.join("main.tex"), "Revised").unwrap();
    let (at, file) = adapters::working_folder(&scope, input.clone(), false)
        .await
        .unwrap();
    assert!(same(at.runtime_root.as_ref().unwrap(), &copy));
    assert_ne!(saved(&at, file), original);

    // A run that starts beside waiting edits first sees the folder as it is now.
    std::fs::write(folder.path().join("refs.bib"), "New").unwrap();
    let refs = json!({"path":"refs.bib"});
    assert!(!copy.join("refs.bib").exists());
    adapters::working_folder(&scope, refs, true).await.unwrap();
    assert!(copy.join("refs.bib").exists());
    assert_eq!(
        std::fs::read_to_string(folder.path().join("main.tex")).unwrap(),
        "\\documentclass{article}"
    );
}

#[tokio::test]
async fn an_assistant_step_in_a_review_copy_cannot_share_an_automation_with_a_check() {
    let w = disposable_workspace();
    let mut plan = chain(vec![revision().steps.remove(0)]);
    plan.steps.push(step(
        "check",
        Action::Check {
            profile_id: "missing".into(),
        },
    ));
    let (_folder, session) = conversation(&w, json!({"mode":"edit"}));
    let refused = prepare(&session, &plan).await.unwrap_err();
    assert!(
        refused.contains("an assistant step and a check"),
        "{refused}"
    );
    // Neither direct edits nor a conversation that only reads is in the way.
    for overrides in [
        json!({"mode":"edit","fileMode":"direct"}),
        json!({"mode":"inspect"}),
    ] {
        let (_folder, session) = conversation(&w, overrides);
        let refused = prepare(&session, &plan).await.unwrap_err();
        assert!(refused.contains("Choose a check"), "{refused}");
    }
}

#[tokio::test]
async fn a_saved_automation_whose_check_would_miss_its_edits_stops_before_its_first_step() {
    let w = disposable_workspace();
    let mut plan = chain(vec![revision().steps.remove(0)]);
    let (_folder, session) = conversation(&w, json!({"mode":"edit"}));
    let scope = prepare(&session, &plan).await.unwrap();
    plan.steps.push(step(
        "check",
        Action::Check {
            profile_id: "saved".into(),
        },
    ));
    let (_temp, m) = super::coordinator::coordinator_fixture();
    let run = m
        .store
        .create("saved", plan, scope, json!({}), now(), true)
        .unwrap();
    m.tick().await.unwrap();
    let stopped = m.store.get(&run.id).unwrap();
    assert_eq!(stopped.state, "attention");
    assert_eq!(
        stopped.reason.as_deref(),
        Some(adapters::CHECK_MISSES_EDITS)
    );
    assert!(stopped.progress.receipts.is_empty(), "nothing was started");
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

#[tokio::test]
async fn an_assistant_step_gets_its_review_copy_when_its_turn_starts() {
    let _turns = exclusive_turn_state().await;
    let w = disposable_workspace();
    let plan = chain(vec![revision().steps.remove(0)]);
    for (overrides, copied) in [
        (json!({"mode":"edit"}), true),
        (json!({"mode":"edit","fileMode":"direct"}), false),
        (json!({"mode":"inspect"}), false),
    ] {
        let (folder, session) = conversation(&w, overrides);
        let scope = prepare(&session, &plan).await.unwrap();
        for step in ["one", "two"] {
            let request = serde_json::from_value(json!({
                "sessionId":session,"text":"Revise main.tex","clientSubmissionId":format!("task-{step}"),
            }))
            .unwrap();
            let (_stop, stopped) = tokio::sync::watch::channel(false);
            let unsent = Box::pin(crate::workbench::runtime::submit_turn(
                None,
                request,
                Some(adapters::task_binding(&scope).unwrap()),
                crate::workbench::runtime::control::Control(Some(stopped)),
            ))
            .await
            .unwrap_err();
            // Everything up to the connection itself ran.
            assert!(unsent.message.contains("desktop runtime"), "{unsent:?}");
            let works_in = w.runtime_root(&session).unwrap();
            assert_eq!(!same(&works_in, folder.path()), copied);
            assert!(works_in.join("main.tex").is_file());
        }
    }
}
