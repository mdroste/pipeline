//! No app runs here, so a send gets as far as a runtime would start and comes
//! back as "not sent": proof that the host tried, and that it tried once.
use super::*;
use crate::orchestration::tests::{disposable_workspace, exclusive_turn_state};
use crate::workbench::runtime::codex::codex_interrupt_turn;
use crate::workbench::runtime::turns::run_test_turn;
use crate::workbench::runtime::{
    admit_turn, begin_turn_setup, complete_active_turn, finish_turn_setup, record_ending,
    research_team_permit, with_turn, TurnOrigin,
};
use crate::workbench::store::{CreateSessionRequest, Store};

fn conversation(store: &Store, label: &str) -> String {
    store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: label.into(),
            operation_id: format!("queued-{label}"),
        })
        .unwrap()
        .record
        .id
}

fn queue(store: &Store, session: &str, text: &str) -> String {
    followups::enqueue(store, session, text, None, None, text).unwrap();
    let id = followups::row_id(session, text);
    send_when_done(None, session, &id);
    id
}

fn row(store: &Store, session: &str, id: &str) -> Value {
    let rows = followups::list(store, session).unwrap();
    let rows = rows.as_array().unwrap();
    rows.iter().find(|row| row["id"] == id).unwrap().clone()
}

/// The row once the host has tried to send it and stopped.
async fn tried(store: &Store, session: &str, id: &str) -> Value {
    for _ in 0..500 {
        let found = row(store, session, id);
        let sending = waiting().get(session).is_some_and(|entry| entry.sending);
        if !found["result"].is_null() && !sending {
            return found;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("The host never tried to send the message");
}

fn end(session: &str, status: &str) {
    let (thread, turn) = (format!("{session}-thread"), format!("{session}-turn"));
    record_ending(&thread, &turn, status);
    complete_active_turn(91, &thread, &turn);
}

fn run(session: &str) {
    run_test_turn(
        session,
        91,
        &format!("{session}-thread"),
        &format!("{session}-turn"),
    );
}

#[tokio::test]
async fn a_completed_response_sends_the_next_message_with_no_page_open() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-completes");
    run(&session);
    let first = queue(&store, &session, "Then cluster by state");
    let second = queue(&store, &session, "And by year");
    assert_eq!(row(&store, &session, &first)["automatic"], true);
    end(&session, "completed");
    let sent = tried(&store, &session, &first).await;
    assert!(
        sent["result"]["lastAttempt"]["error"]["message"]
            .as_str()
            .unwrap()
            .contains("desktop runtime"),
        "{sent}"
    );
    // A refused message waits for the researcher, and so does what follows it.
    assert_eq!(sent["state"], "queued");
    assert_eq!(
        (&sent["automatic"], &sent["held"]),
        (&json!(false), &json!(true))
    );
    let after = row(&store, &session, &second);
    assert!(after["result"].is_null(), "only one message goes at a time");
    assert_eq!(after["held"], true);
}

#[tokio::test]
async fn a_stopped_failed_or_disconnected_response_holds_its_messages() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    for ending in ["interrupted", "failed", "disconnected"] {
        let session = conversation(&store, &format!("queued-{ending}"));
        run(&session);
        let id = queue(&store, &session, "Next");
        if ending == "disconnected" {
            crate::workbench::runtime::close_active_connection(91);
        } else {
            end(&session, ending);
        }
        tokio::time::sleep(Duration::from_millis(30)).await;
        let held = row(&store, &session, &id);
        assert!(held["result"].is_null(), "{ending}: {held}");
        assert_eq!(held["held"], true, "{ending}");

        // Send now is the researcher's decision to go on with the queue.
        resume(&session);
        assert_eq!(state(&session, &id), (false, true), "{ending}");
        run(&session);
        resume(&session);
        assert_eq!(state(&session, &id), (true, false), "{ending}");
        end(&session, "completed");
        tried(&store, &session, &id).await;
    }
}

#[tokio::test]
async fn a_message_saved_as_its_response_ends_still_goes_out() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-late");
    run(&session);
    end(&session, "completed");
    let id = queue(&store, &session, "Just in time");
    settle(&session);
    tried(&store, &session, &id).await;
}

#[tokio::test]
async fn a_relaunch_and_an_unmarked_message_send_nothing() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-unmarked");
    run(&session);
    followups::enqueue(&store, &session, "On demand", None, None, "on-demand").unwrap();
    let id = followups::row_id(&session, "on-demand");
    end(&session, "completed");
    tokio::time::sleep(Duration::from_millis(30)).await;
    let left = row(&store, &session, &id);
    assert_eq!(
        (&left["automatic"], &left["held"]),
        (&json!(false), &json!(false))
    );
    assert!(left["result"].is_null());
}

/// The page sends the second half of a message to both models itself, so the
/// queue leaves the conversation free for it.
#[tokio::test]
async fn the_first_half_of_a_message_to_both_models_sends_nothing_at_once() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-both");
    run(&session);
    with_turn(&session, |state| state.ending.first_half = true);
    let id = queue(&store, &session, "After both");
    end(&session, "completed");
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(row(&store, &session, &id)["result"].is_null());
    // The second half's own end moves the queue on.
    run(&session);
    end(&session, "completed");
    tried(&store, &session, &id).await;
}

/// A runtime can report a completed response a moment before it is saved.
#[tokio::test]
async fn the_next_message_waits_until_the_response_is_saved() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-saving");
    let binding = store
        .bind_session(&session, "codex", "saving-thread")
        .unwrap();
    store
        .record_turn_submission(&binding.id, "submission-saving", "saving-turn")
        .unwrap();
    run(&session);
    let id = queue(&store, &session, "After it is saved");
    end(&session, "completed");
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert!(row(&store, &session, &id)["result"].is_null());
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE turns SET state='completed',terminal_at='t' WHERE binding_id=?1",
            [&binding.id],
        )
        .unwrap();
    tried(&store, &session, &id).await;
}

/// A response can finish while Stop is on its way, and then ends as completed.
#[tokio::test]
async fn nothing_follows_a_response_the_researcher_stopped() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-stop");
    run(&session);
    let id = queue(&store, &session, "Next");
    let (thread, turn) = (format!("{session}-thread"), format!("{session}-turn"));
    let _ = codex_interrupt_turn(thread, turn).await;
    end(&session, "completed");
    tokio::time::sleep(Duration::from_millis(50)).await;
    let held = row(&store, &session, &id);
    assert!(held["result"].is_null(), "{held}");
    assert_eq!(held["held"], true);
}

/// An automation's idea team, or a send refused before its turn began, can hold
/// the conversation at the moment the next message would go.
#[tokio::test]
async fn a_message_that_found_the_conversation_briefly_busy_still_goes_out() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    for team in [true, false] {
        let session = conversation(&store, &format!("queued-brief-{team}"));
        run(&session);
        let id = queue(&store, &session, "Next");
        end(&session, "completed");
        // Nothing else runs until this test waits, so the slot is taken first.
        if team {
            let permit = research_team_permit(session.clone(), None, None).unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(row(&store, &session, &id)["result"].is_null());
            drop(permit);
        } else {
            let permit = admit_turn(&session).unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(row(&store, &session, &id)["result"].is_null());
            drop(permit);
        }
        tried(&store, &session, &id).await;
    }
}

/// The turn before can report its ending twice, the second time while the next
/// one is being set up on the same thread.
#[tokio::test]
async fn a_repeated_ending_says_nothing_about_the_next_turn() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-repeated");
    let permit = admit_turn(&session).unwrap();
    begin_turn_setup(session.clone(), TurnOrigin::FollowUp, permit);
    with_turn(&session, |state| {
        state.epoch = Some(91);
        state.thread_id = Some("repeated".into());
    });
    record_ending("repeated", "turn-before", "completed");
    complete_active_turn(91, "repeated", "turn-before");
    with_turn(&session, |state| state.turn_id = Some("turn-now".into()));
    finish_turn_setup(&session, false);
    let id = queue(&store, &session, "Next");
    crate::workbench::runtime::close_active_connection(91);
    tokio::time::sleep(Duration::from_millis(30)).await;
    let held = row(&store, &session, &id);
    assert!(held["result"].is_null(), "{held}");
    assert_eq!(held["held"], true);
}

#[tokio::test]
async fn a_message_whose_connection_changed_says_why_it_stays() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-moved");
    run(&session);
    let id = queue(&store, &session, "For ChatGPT");
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE sessions SET overrides_json=json_set(overrides_json,'$.runtime','local') WHERE id=?1",
            [&session],
        )
        .unwrap();
    end(&session, "completed");
    let kept = tried(&store, &session, &id).await;
    assert_eq!(
        (&kept["state"], &kept["held"]),
        (&json!("queued"), &json!(true))
    );
    let why = &kept["result"]["lastAttempt"];
    assert_eq!(why["notSent"], true);
    assert_eq!(why["error"]["message"], super::super::QUEUED_FOR_ANOTHER);
}

/// The conversation can move between the claim and the turn.
#[tokio::test]
async fn a_claimed_message_does_not_follow_its_conversation_to_another_project() {
    let _turn = exclusive_turn_state().await;
    let store = disposable_workspace();
    let session = conversation(&store, "queued-project");
    let rows = followups::enqueue(&store, &session, "Here only", None, None, "here").unwrap();
    let (id, fingerprint) = (&rows[0]["id"], &rows[0]["fingerprint"]);
    let request = followups::prepare_dispatch(
        &store,
        &session,
        id.as_str().unwrap(),
        fingerprint.as_str().unwrap(),
    )
    .unwrap();
    let folder = tempfile::tempdir().unwrap();
    let project = store
        .create_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Elsewhere".into(),
            root: Some(folder.path().to_string_lossy().into_owned()),
            operation_id: "queued-elsewhere".into(),
        })
        .unwrap()
        .record
        .id;
    store
        .connection()
        .unwrap()
        .execute(
            "UPDATE sessions SET workspace_id=?2 WHERE id=?1",
            [&session, &project],
        )
        .unwrap();
    let refused = Box::pin(submit_turn(None, request, None, Default::default()))
        .await
        .unwrap_err();
    assert_eq!(refused.message, super::super::QUEUED_FOR_ANOTHER);
    assert!(super::super::definitely_not_sent(&refused));
}
