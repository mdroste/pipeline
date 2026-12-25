//! A run that ended and can't be read, as each runtime meets it. The API and
//! Claude Code cases are in `api/loop_tests.rs` and `claude/tools/tests.rs`.

use super::*;
use crate::orchestration::tests::disposable_workspace;
use crate::workbench::research::prepare_turn;
use crate::workbench::runtime::codex::turn_events::answer_tool_call;
use crate::workbench::store::{CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest};
use crate::workbench::turn_loop::RecordedEvents;

/// A running turn whose research command has a receipt for a run that is no
/// longer among the project's records.
pub(in crate::workbench) struct UnreadableRun {
    _folder: tempfile::TempDir,
    pub(in crate::workbench) binding: String,
    pub(in crate::workbench) specs: Vec<Value>,
    pub(in crate::workbench) execution: String,
}

pub(in crate::workbench) fn unreadable_run(
    label: &str,
    namespace: &str,
    thread: &str,
    turn: &str,
    call: &str,
) -> UnreadableRun {
    let folder = tempfile::tempdir().unwrap();
    let store = disposable_workspace();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: label.into(),
            root: Some(folder.path().to_string_lossy().into_owned()),
            operation_id: format!("unreadable-run-project-{label}"),
        })
        .unwrap()
        .record
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace.clone()),
            title: label.into(),
            operation_id: format!("unreadable-run-session-{label}"),
        })
        .unwrap()
        .record;
    store
        .update_session(UpdateSessionRequest {
            session_id: session.id.clone(),
            expected_revision: session.revision,
            operation_id: format!("unreadable-run-settings-{label}"),
            title: None,
            draft: None,
            overrides: Some(json!({"mode":"edit","fileMode":"direct"})),
            archived: None,
            preset_id: Some("data_code".into()),
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    let database = store.connection().unwrap();
    database
        .execute(
            "INSERT INTO execution_profiles(id,workspace_id,name,adapter,argv_json,cwd,environment_json,inputs_json,timeout_seconds,outputs_json,test_status,created_at,updated_at) VALUES(?1,?1,'Analysis','command','[]','.','{}','[]',30,'[]','passed','t','t')",
            [&workspace],
        )
        .unwrap();
    let prepared = prepare_turn(&store, &session.id).unwrap();
    let binding = store
        .bind_session(&session.id, namespace, thread)
        .unwrap()
        .id;
    let submission = format!("unreadable-run-submission-{label}");
    store
        .record_turn_submission(&binding, &submission, turn)
        .unwrap();
    store
        .attach_turn_snapshots(
            &binding,
            &submission,
            &prepared.config_snapshot_id,
            &prepared.context_snapshot_id,
        )
        .unwrap();
    let execution = format!("lost-run-{label}");
    let receipt = json!({"success":true,"contentItems":[{"type":"inputText","text":json!({"id":execution,"state":"queued"}).to_string()}]});
    database
        .execute(
            "INSERT INTO tool_receipts(id,workspace_id,session_id,binding_id,provider_turn_id,call_id,tool_name,catalog_version,arguments_json,state,result_json,started_at) VALUES(?1,?2,?3,?4,?5,?6,?7,1,'{}','completed',?8,'t')",
            rusqlite::params![format!("receipt-{label}"), workspace, session.id, binding, turn, call, RUN, receipt.to_string()],
        )
        .unwrap();
    UnreadableRun {
        _folder: folder,
        binding,
        specs: prepared.effective.dynamic_tools,
        execution,
    }
}

/// What every model is told about it.
pub(in crate::workbench) fn assert_told(answer: &str, run: &UnreadableRun) {
    for said in [
        &run.execution,
        "Do not run the command again",
        "workbench_run_lookup",
    ] {
        assert!(answer.contains(said), "{said}: {answer}");
    }
}

#[tokio::test]
async fn chatgpt_is_told_that_a_finished_run_cannot_be_read() {
    let namespace = crate::workbench::runtime::kind::codex_namespace(1);
    let run = unreadable_run("chatgpt", &namespace, "lost-run-thread", "turn", "call");
    let params = json!({"threadId":"lost-run-thread","turnId":"turn","callId":"call","tool":RUN,"arguments":{"command":"Analysis"}});
    let answer = answer_tool_call(params, &RecordedEvents::default()).await;
    assert_eq!(answer["success"], false);
    let said: Value =
        serde_json::from_str(answer["contentItems"][0]["text"].as_str().unwrap()).unwrap();
    assert_told(said["message"].as_str().unwrap(), &run);
    assert_eq!(said["retryable"], false);
}
