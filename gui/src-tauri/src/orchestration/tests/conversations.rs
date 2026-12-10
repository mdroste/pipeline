//! An automation's conversation step takes its own conversation's slot. It runs
//! beside composer turns and steps in other conversations, and waits only for
//! its own conversation.

use super::coordinator::coordinator_fixture;
use super::*;

fn delivery_in(m: &Coordinator, operation: &str, session: &str) -> String {
    let scope = Scope {
        session_id: Some(session.into()),
        ..Scope::default()
    };
    let action = Action::Deliver {
        input: Binding::Literal {
            value: json!("result"),
        },
    };
    m.store
        .create(
            operation,
            chain(vec![step("deliver", action)]),
            scope,
            json!({}),
            now(),
            true,
        )
        .unwrap()
        .id
}

async fn tick_due(m: &Arc<Coordinator>, ids: &[&str]) {
    for id in ids {
        m.store
            .connection()
            .unwrap()
            .execute("UPDATE runs SET due_at=0 WHERE id=?1", [id])
            .unwrap();
    }
    m.tick().await.unwrap();
}

fn waiting(m: &Coordinator, id: &str) -> bool {
    let run = m.store.get(id).unwrap();
    run.progress.receipts.is_empty()
        && run.reason.as_deref() == Some("Waiting for an execution slot")
}

#[tokio::test]
async fn a_step_waits_only_for_a_step_in_its_own_conversation() {
    let _turns = exclusive_turn_state().await;
    disposable_workspace();
    let (_temp, m) = coordinator_fixture();
    let (stop, _) = watch::channel(false);
    m.active.lock().unwrap().insert(
        "earlier/step".into(),
        ("workspace:conversation-busy".into(), stop),
    );
    let same = delivery_in(&m, "same-conversation", "conversation-busy");
    let other = delivery_in(&m, "other-conversation", "conversation-free");
    tick_due(&m, &[&same, &other]).await;
    assert!(waiting(&m, &same));
    assert_eq!(m.store.get(&other).unwrap().progress.actions, 1);
    settled(&m, &other).await;
}

#[tokio::test]
async fn a_step_runs_beside_a_composer_turn_in_another_conversation() {
    let _turns = exclusive_turn_state().await;
    disposable_workspace();
    let (_temp, m) = coordinator_fixture();
    crate::workbench::runtime::turns::run_test_turn(
        "composer-conversation",
        901,
        "composer-thread",
        "composer-turn",
    );
    let blocked = delivery_in(&m, "composer-conversation-step", "composer-conversation");
    let beside = delivery_in(&m, "beside-composer-step", "automation-conversation");
    tick_due(&m, &[&blocked, &beside]).await;
    // A step in the busy conversation waits as a send there would be refused.
    assert!(waiting(&m, &blocked));
    assert_eq!(m.store.get(&beside).unwrap().progress.actions, 1);
    settled(&m, &beside).await;
    crate::workbench::runtime::finish_local_turn(901, "composer-thread", "composer-turn");
    assert!(crate::workbench::runtime::conversation_available(
        "composer-conversation"
    ));
}
