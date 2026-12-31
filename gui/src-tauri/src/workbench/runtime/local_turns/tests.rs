use super::*;
use crate::test_support::{disposable_workspace, exclusive_turn_state};
use crate::workbench::runtime::{
    begin_turn_setup, finish_turn_setup, turn_has_live_owner, TurnOrigin,
};
use crate::workbench::runtime_kind::{API_NAMESPACE, API_THREAD};
use crate::workbench::store::{CreateSessionRequest, UpdateSessionRequest};
use crate::workbench::turn_loop::RecordedEvents;

fn turns() -> LocalTurns<()> {
    LocalTurns::new(
        LocalRuntime {
            kind: RuntimeKind::Api,
            namespace: API_NAMESPACE,
            prefix: API_THREAD,
            instructions: "Test",
            failed: "The test could not complete this turn",
            inactive: "This test turn is no longer active",
            abandoned: "The test ended; this turn was not replayed.",
        },
        9_000,
    )
}

fn conversation(label: &str) -> (Store, String) {
    let store = disposable_workspace();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: label.into(),
            operation_id: format!("local-turn-{label}"),
        })
        .unwrap()
        .record
        .id;
    (store, session)
}

/// A turn sent as `submit` sends one, whose worker hasn't started.
async fn running(turns: &LocalTurns<()>, label: &str) -> (Store, String, LocalTurn) {
    let (store, session) = conversation(label);
    let turn = send(turns, &store, &session, label).await;
    (store, session, turn)
}

async fn send(turns: &LocalTurns<()>, store: &Store, session: &str, label: &str) -> LocalTurn {
    let permit = super::super::admit_turn(session).ok().unwrap();
    begin_turn_setup(session.into(), TurnOrigin::Composer, permit);
    let prepared = research::prepare_turn(store, session).unwrap();
    let binding = store.active_binding(session).unwrap();
    let turn = turns
        .name(binding, &prepared, "openai-api", None, None)
        .unwrap();
    let request = SendTurnRequest {
        session_id: session.into(),
        text: "Which table is wrong?".into(),
        client_submission_id: format!("submission-{label}"),
        model: None,
        effort: None,
        expected_primary: None,
        second: None,
        queued: None,
    };
    let events = RecordedEvents::default();
    let started = turns
        .start(&events, &request, prepared, turn, ())
        .await
        .ok()
        .unwrap();
    finish_turn_setup(session, false);
    started.turn
}

fn messages(store: &Store, session: &str) -> usize {
    let items = store.conversation_snapshot(session).unwrap().items;
    items
        .iter()
        .filter(|i| i.item_kind == "userMessage")
        .count()
}

fn saved(turns: &LocalTurns<()>, store: &Store, session: &str, label: &str) -> LocalTurn {
    let turn = LocalTurn {
        kind: RuntimeKind::Api,
        epoch: turns.next_epoch(),
        thread: format!("api-local-turn-{session}"),
        id: format!("api-turn-local-{label}"),
        binding: String::new(),
        runtime: "openai-api",
        model: None,
        asks: None,
        unsaved: UnsavedText::default(),
    };
    let binding = store
        .bind_session(session, API_NAMESPACE, &turn.thread)
        .unwrap()
        .id;
    store
        .record_turn_submission(&binding, &format!("submission-{label}"), &turn.id)
        .unwrap();
    LocalTurn { binding, ..turn }
}

#[test]
fn only_the_owned_interruption_is_cancellation() {
    assert_eq!(outcome(Ok(())), ("completed", None));
    assert_eq!(outcome(Err("interrupted".into())), ("interrupted", None));
    assert_eq!(
        outcome(Err("subscription interrupted".into())),
        ("failed", Some("subscription interrupted".into()))
    );
}

#[tokio::test]
async fn a_failed_turn_saves_its_text_and_its_ending_before_it_frees_the_conversation() {
    let _turn = exclusive_turn_state().await;
    let turns = turns();
    let (store, session, turn) = running(&turns, "failed").await;
    turn.unsaved
        .append("api-turn-local-failed-assistant-0", "Half an");
    turn.unsaved
        .append("api-turn-local-failed-assistant-0", " answer");
    let events = RecordedEvents::default();
    let completed = turns
        .settle(
            &events,
            &turn,
            Err("the server went away".into()),
            Some(json!({"apiCalls":[]})),
        )
        .await;
    assert!(!completed);
    let kinds: Vec<_> = events
        .events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|event| match event {
            NormalizedEvent::ItemCompleted { item, .. } => {
                Some(item["text"].as_str().unwrap().to_owned())
            }
            NormalizedEvent::TurnCompleted { turn, .. } => Some(turn.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(kinds.len(), 3);
    assert_eq!(kinds[0], "Half an answer");
    assert_eq!(
        kinds[1],
        "The test could not complete this turn: the server went away"
    );
    assert!(kinds[2].contains("apiCalls"));
    let snapshot = store.conversation_snapshot(&session).unwrap();
    assert_eq!(snapshot.turns[0].state, "failed");
    assert!(!turn_has_live_owner(&turn.thread, &turn.id));
    assert!(turns.find(&turn.thread, &turn.id).is_err());
}

#[tokio::test]
async fn a_sent_message_is_saved_before_anything_can_end_its_turn() {
    let _turn = exclusive_turn_state().await;
    let turns = turns();
    let (store, session, turn) = running(&turns, "saved-first").await;
    assert_eq!(messages(&store, &session), 1);
    assert!(turn_has_live_owner(&turn.thread, &turn.id));
    // Stop can end the worker before its first step.
    turns.interrupt(&turn.thread, &turn.id).unwrap();
    let stopped = Err("interrupted".into());
    let events = RecordedEvents::default();
    turns.settle(&events, &turn, stopped, None).await;
    assert_eq!(messages(&store, &session), 1);
    let ended = store.conversation_snapshot(&session).unwrap().turns;
    assert_eq!(ended[0].state, "interrupted");
}

#[tokio::test]
async fn a_thread_continues_until_the_conversations_setup_changes() {
    let _turn = exclusive_turn_state().await;
    let turns = turns();
    let events = RecordedEvents::default();
    let (store, session, first) = running(&turns, "thread").await;
    turns.settle(&events, &first, Ok(()), None).await;
    let second = send(&turns, &store, &session, "thread-second").await;
    turns.settle(&events, &second, Ok(()), None).await;
    assert_eq!(second.thread, first.thread);
    assert_ne!(second.id, first.id);
    let saved = store.session_snapshot(&session).unwrap().session;
    store
        .update_session(UpdateSessionRequest {
            overrides: Some(json!({"mode":"inspect"})),
            ..UpdateSessionRequest::at(
                session.clone(),
                saved.revision,
                "local-turn-thread-settings",
            )
        })
        .unwrap();
    let third = send(&turns, &store, &session, "thread-third").await;
    turns.settle(&events, &third, Ok(()), None).await;
    assert_ne!(third.thread, first.thread);
}

#[tokio::test]
async fn an_ending_frees_only_the_slot_of_its_own_connection_and_turn() {
    let _turn = exclusive_turn_state().await;
    let turns = turns();
    let (_store, session, turn) = running(&turns, "matching").await;
    let events = RecordedEvents::default();
    // The same thread, but another turn or another run of the connection.
    for other in [
        LocalTurn {
            id: "api-turn-local-earlier".into(),
            ..turn.clone()
        },
        LocalTurn {
            epoch: turn.epoch + 1,
            ..turn.clone()
        },
    ] {
        finish_local_turn(other.epoch, &other.thread, &other.id);
        assert!(turn_has_live_owner(&turn.thread, &turn.id));
    }
    assert!(turns.settle(&events, &turn, Ok(()), None).await);
    assert!(!turn_has_live_owner(&turn.thread, &turn.id));
    assert!(super::super::admit_turn(&session).is_ok());
}

#[test]
fn only_a_turn_nothing_runs_is_closed_as_interrupted() {
    let folder = tempfile::tempdir().unwrap();
    let store = Store::open_at(folder.path()).unwrap();
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Recovery".into(),
            operation_id: "local-turn-recovery".into(),
        })
        .unwrap()
        .record
        .id;
    let turns = turns();
    // On another runtime until it has a binding of this one.
    assert!(!turns.reconcile(&store, &session).unwrap());
    let turn = saved(&turns, &store, &session, "recovery");
    let state = || {
        let turns = store.conversation_snapshot(&session).unwrap().turns;
        assert_eq!(turns.len(), 1, "a turn is never sent again");
        turns[0].state.clone()
    };
    turns.own(turn.clone(), ());
    let before = state();
    assert!(turns.reconcile(&store, &session).unwrap());
    assert_eq!(state(), before);
    turns.release(&turn);
    assert!(turns.reconcile(&store, &session).unwrap());
    assert_eq!(state(), "interrupted");
}

#[tokio::test]
async fn a_message_added_to_a_reply_stays_below_it_after_a_reload() {
    let _turn = exclusive_turn_state().await;
    let turns = turns();
    let (store, session, turn) = running(&turns, "added").await;
    let reply = format!("{}-assistant-0", turn.id);
    turn.unsaved.append(&reply, "Table 2 is");
    let events = RecordedEvents::default();
    let added = Added {
        turn: turn.clone(),
        suffix: "user-1".into(),
        text: "And Table 3?".into(),
    };
    added.record(&events).await.unwrap();
    let whole = turn.text_event(reply.clone(), "agentMessage", "Table 2 is wrong.", None);
    turn.emit(&events, whole).await.unwrap();
    turn.unsaved.saved(&reply);
    turns.settle(&events, &turn, Ok(()), None).await;
    let items = store.conversation_snapshot(&session).unwrap().items;
    let texts: Vec<_> = items
        .iter()
        .map(|item| item.payload["text"].clone())
        .collect();
    assert_eq!(
        texts,
        ["Which table is wrong?", "Table 2 is wrong.", "And Table 3?"]
    );
    // The page on screen has the reply already and learns nothing new.
    let events = events.events.lock().unwrap();
    assert!(!events
        .iter()
        .any(|event| matches!(event, NormalizedEvent::ItemStarted { .. })));
}
