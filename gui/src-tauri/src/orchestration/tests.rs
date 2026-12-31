use super::coordinator::scheduler;
use super::*;
use definition::*;
use serde_json::{json, Value};
use state::{Advance, Receipt};
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use store::*;
use tokio::sync::{watch, Notify};
use triggers::*;
fn chain(steps: Vec<Step>) -> Chain {
    Chain {
        schema_version: 1,
        name: "Test".into(),
        description: String::new(),
        steps,
        limits: Limits::default(),
    }
}
fn step(id: &str, action: Action) -> Step {
    Step {
        id: id.into(),
        label: id.into(),
        action,
    }
}
fn delay(id: &str) -> Step {
    step(id, Action::Delay { seconds: 60 })
}
/// A step that does something, unlike a wait, and needs no conversation.
fn note(id: &str) -> Step {
    step(
        id,
        Action::Snapshot {
            input: Binding::Literal {
                value: json!("Note"),
            },
            filename: "note.md".into(),
            require_change: false,
        },
    )
}
fn done(p: &mut state::Progress, ready: &state::Ready, value: Value) {
    p.receipts.insert(
        ready.address.clone(),
        Receipt {
            sequence: 0,
            step_id: ready.step.id.clone(),
            label: ready.step.label.clone(),
            finished_at: Some(1),
            output: Some(value.clone()),
            ..receipt(&ready.address, "completed")
        },
    );
    p.outputs[&ready.step.id] = value;
}
fn output(step: &str, pointer: &str) -> Binding {
    Binding::Output {
        step: step.into(),
        pointer: pointer.into(),
    }
}

fn failed_attempt(s: &Store, status: &str) -> TaskRun {
    let mut run = s
        .create(
            "retry-fixture",
            chain(vec![delay("action")]),
            Scope::default(),
            json!({}),
            0,
            true,
        )
        .unwrap();
    run.state = "attention".into();
    run.progress.actions = 1;
    run.progress.receipts.insert(
        "action".into(),
        Receipt {
            label: "Prior action".into(),
            started_at: 10,
            finished_at: Some(20),
            output: Some(json!({"preview":"Original"})),
            error: Some("Interrupted action".into()),
            child: Some(json!({"runId":"original-child"})),
            ..receipt("action", status)
        },
    );
    s.save(&mut run, "attention", "Interrupted action").unwrap();
    run
}

pub(crate) use crate::test_support::{disposable_workspace, exclusive_turn_state};

/// Waits for a dispatched action and returns its run once the action settles.
pub(super) async fn settled(c: &Coordinator, id: &str) -> TaskRun {
    for _ in 0..1000 {
        let run = c.store.get(id).unwrap();
        if run.progress.receipts.values().any(|r| r.state != "running") {
            return run;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    panic!("The dispatched action never settled");
}

mod contracts;
mod conversations;
mod coordinator;
mod deletion;

mod availability;
mod event_schedules;
mod interpreter;
mod receipts;
mod recovery;
mod retries;
mod revisions;
mod schedules;
mod snapshots;
mod turns;

mod lists;
mod migrations;

mod delivery;

/// A coordinator of `store` with nothing running.
pub(crate) fn coordinator(store: Store) -> Coordinator {
    let owner = std::fs::File::create(store.root.join("test-owner")).unwrap();
    Coordinator {
        store,
        gate: tokio::sync::Mutex::new(()),
        wake: Notify::new(),
        active: Mutex::new(HashMap::new()),
        stopping: AtomicBool::new(false),
        background: AtomicBool::new(false),
        listening: AtomicBool::new(true),
        _owner: owner,
        app: None,
    }
}

/// A new receipt of the step at `address`: no times, output, error or child.
pub(crate) fn receipt(address: &str, state: &str) -> Receipt {
    Receipt {
        action_kind: None,
        sequence: 1,
        address: address.into(),
        step_id: address.into(),
        label: String::new(),
        state: state.into(),
        operation: store::id(),
        started_at: 0,
        finished_at: None,
        wake_at: None,
        output: None,
        error: None,
        child: None,
    }
}

/// An enabled schedule of one short wait, not due.
pub(crate) fn schedule(id: &str, trigger: Trigger) -> Schedule {
    Schedule {
        id: id.into(),
        revision: 0,
        name: id.into(),
        enabled: true,
        chain: chain(vec![delay("x")]),
        scope: Scope::default(),
        inputs: json!({}),
        trigger,
        next_due_at: None,
        created_at: 0,
        tzdb_version: chrono_tz::IANA_TZDB_VERSION.into(),
        pending_event: None,
        waiting_since: None,
        after_failure: Default::default(),
    }
}
