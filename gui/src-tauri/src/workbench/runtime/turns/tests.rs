//! The registry's guarantees: one turn per conversation, none across them, and
//! holds that wait only for the turns in their scope.

use super::super::admission::{
    begin_turn_setup, close_active_connection, complete_active_turn, TurnOrigin,
};
use super::*;
use crate::orchestration::tests::exclusive_turn_state;

fn running(session: &str, epoch: u64, project: Option<&str>) {
    let admission = admit_turn(session).unwrap();
    bind_turn_project(session, project).unwrap();
    begin_turn_setup(session.into(), TurnOrigin::Composer, admission);
    with_turn(session, |state| {
        state.epoch = Some(epoch);
        state.thread_id = Some(format!("{session}-thread"));
        state.turn_id = Some(format!("{session}-turn"));
    });
    turns().finish_setup(session, false);
}

#[tokio::test]
async fn each_conversation_takes_its_own_slot() {
    let _gate = exclusive_turn_state().await;
    let first = admit_turn("slot-a").unwrap();
    let second = admit_turn("slot-b").expect("another conversation is never refused");
    assert_eq!(admit_turn("slot-a").err(), Some(Busy::Turn));
    assert!(!conversation_available("slot-a"));
    assert!(conversation_available("slot-c"));
    // An admission dropped before setup frees its conversation and no other.
    drop(first);
    assert!(conversation_available("slot-a"));
    assert!(!conversation_available("slot-b"));
    let begun = second.begin();
    assert!(!conversation_available("slot-b"), "setup owns the slot now");
    assert_eq!(turns().running().len(), 1);
    assert_eq!(turns().get("slot-b").unwrap().admitted, begun);
    turns().release("slot-b");
}

#[tokio::test]
async fn running_turns_are_listed_in_the_order_they_started() {
    let _gate = exclusive_turn_state().await;
    for session in ["order-c", "order-a", "order-b"] {
        running(session, 1, None);
    }
    let order: Vec<String> = turns()
        .running()
        .into_iter()
        .map(|(session, _)| session.to_owned())
        .collect();
    assert_eq!(order, ["order-c", "order-a", "order-b"]);
    for session in order {
        turns().release(&session);
    }
}

#[tokio::test]
async fn a_project_hold_waits_only_for_that_projects_turns() {
    let _gate = exclusive_turn_state().await;
    running("project-turn", 2, Some("project-one"));
    assert!(hold_turns(TurnScope::Project("project-one".into())).is_none());
    let other = hold_turns(TurnScope::Project("project-two".into()))
        .expect("another project's response does not hold this one up");
    // The hold keeps that project's turns out, and no other.
    let admission = admit_turn("joining-project-two").unwrap();
    assert_eq!(
        bind_turn_project("joining-project-two", Some("project-two")),
        Err(Busy::Hold)
    );
    drop(admission);
    let admission = admit_turn("joining-project-three").unwrap();
    assert_eq!(
        bind_turn_project("joining-project-three", Some("project-three")),
        Ok(())
    );
    drop(admission);
    drop(other);
    turns().release("project-turn");
}

#[tokio::test]
async fn a_turn_whose_project_is_not_read_yet_counts_in_every_project() {
    let _gate = exclusive_turn_state().await;
    let admission = admit_turn("unresolved").unwrap();
    assert!(hold_turns(TurnScope::Project("any-project".into())).is_none());
    bind_turn_project("unresolved", None).unwrap();
    assert!(hold_turns(TurnScope::Project("any-project".into())).is_some());
    drop(admission);
}

#[tokio::test]
async fn a_conversation_hold_and_its_turn_exclude_each_other() {
    let _gate = exclusive_turn_state().await;
    running("held-elsewhere", 3, None);
    let hold = hold_turns(TurnScope::Conversation("held".into())).unwrap();
    assert!(hold_turns(TurnScope::Conversation("held".into())).is_none());
    assert_eq!(admit_turn("held").err(), Some(Busy::Hold));
    assert!(!conversation_available("held"));
    assert!(hold_turns(TurnScope::Conversation("held-elsewhere".into())).is_none());
    drop(hold);
    assert!(admit_turn("held").is_ok());
    turns().release("held-elsewhere");
}

#[tokio::test]
async fn an_app_hold_waits_for_every_turn_and_keeps_every_turn_out() {
    let _gate = exclusive_turn_state().await;
    running("app-turn", 4, Some("app-project"));
    assert!(hold_turns(TurnScope::App).is_none());
    turns().release("app-turn");
    let project = hold_turns(TurnScope::Project("app-project".into())).unwrap();
    assert!(
        hold_turns(TurnScope::App).is_none(),
        "another hold is still in progress"
    );
    drop(project);
    let app = hold_turns(TurnScope::App).unwrap();
    assert_eq!(admit_turn("app-turn").err(), Some(Busy::Maintenance));
    assert!(hold_turns(TurnScope::Project("app-project".into())).is_none());
    assert!(hold_turns(TurnScope::Conversation("app-turn".into())).is_none());
    drop(app);
    assert!(admit_turn("app-turn").is_ok());
}

#[tokio::test]
async fn a_terminal_event_releases_only_its_own_conversation() {
    let _gate = exclusive_turn_state().await;
    running("terminal-a", 5, None);
    running("terminal-b", 5, None);
    // Another connection's event, or another turn's, changes nothing.
    complete_active_turn(6, "terminal-a-thread", "terminal-a-turn");
    complete_active_turn(5, "terminal-a-thread", "terminal-b-turn");
    assert!(!conversation_available("terminal-a"));
    complete_active_turn(5, "terminal-a-thread", "terminal-a-turn");
    assert!(conversation_available("terminal-a"));
    assert!(!conversation_available("terminal-b"));
    turns().release("terminal-b");
}

#[tokio::test]
async fn a_closed_connection_ends_only_the_turns_it_carried() {
    let _gate = exclusive_turn_state().await;
    running("closed-a", 7, None);
    running("closed-b", 9, None);
    let admission = admit_turn("closed-setup").unwrap();
    begin_turn_setup("closed-setup".into(), TurnOrigin::Composer, admission);
    with_turn("closed-setup", |state| state.epoch = Some(7));
    close_active_connection(7);
    assert!(conversation_available("closed-a"));
    assert!(!conversation_available("closed-b"));
    // A turn still being set up on that connection is freed by its setup.
    assert!(turn_in_setup("closed-setup"));
    turns().finish_setup("closed-setup", false);
    assert!(conversation_available("closed-setup"));
    turns().release("closed-b");
}

#[tokio::test]
async fn setup_is_tracked_for_each_conversation() {
    let _gate = exclusive_turn_state().await;
    let admission = admit_turn("setup-a").unwrap();
    begin_turn_setup("setup-a".into(), TurnOrigin::Composer, admission);
    with_turn("setup-a", |state| {
        state.thread_id = Some("setup-a-thread".into())
    });
    running("setup-b", 10, None);
    assert!(turn_in_setup("setup-a") && thread_in_setup("setup-a-thread"));
    assert!(!turn_in_setup("setup-b") && !thread_in_setup("setup-b-thread"));
    // A send that fails before acknowledgement frees only its conversation.
    turns().finish_setup("setup-a", true);
    assert!(conversation_available("setup-a"));
    assert!(!conversation_available("setup-b"));
    turns().release("setup-b");
}

#[tokio::test(start_paused = true)]
async fn a_tool_waits_for_its_own_turn_setup_and_gives_up_after_the_limit() {
    let _gate = exclusive_turn_state().await;
    // Nothing in setup on this thread: no wait.
    wait_for_thread_setup("wait-free-thread").await.unwrap();
    let admission = admit_turn("wait-a").unwrap();
    begin_turn_setup("wait-a".into(), TurnOrigin::Composer, admission);
    with_turn("wait-a", |state| {
        state.thread_id = Some("wait-a-thread".into())
    });
    // Setup that finishes while the tool waits lets the tool run.
    let waiting = tokio::spawn(wait_for_thread_setup("wait-a-thread"));
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert!(!waiting.is_finished());
    with_turn("wait-a", |state| state.turn_id = Some("wait-a-turn".into()));
    turns().finish_setup("wait-a", false);
    waiting.await.unwrap().unwrap();
    turns().release("wait-a");
    // Setup that never finishes refuses the tool after the limit.
    let admission = admit_turn("wait-b").unwrap();
    begin_turn_setup("wait-b".into(), TurnOrigin::Composer, admission);
    with_turn("wait-b", |state| {
        state.thread_id = Some("wait-b-thread".into())
    });
    let error = wait_for_thread_setup("wait-b-thread").await.unwrap_err();
    assert_eq!(
        error.message,
        "Conversation setup has not finished; this tool did not run"
    );
    turns().finish_setup("wait-b", true);
}
