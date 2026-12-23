//! Correcting a rejected answer on the thread that wrote it, against the
//! scripted server.
use super::scripted_tests::{fixture, step, Behavior, PROMPT};
use crate::pipeline::correction::{Correction, CorrectionSlot};
use serde_json::json;

#[tokio::test]
async fn a_rejected_answer_is_corrected_on_its_own_thread_and_counted_once() {
    let fixture = fixture(Behavior::default());
    let slot = CorrectionSlot::default();
    let first = fixture
        .correct(Correction::first(&slot, true), "high")
        .await
        .unwrap();
    assert_eq!(first, "Report thread-1/turn-1");
    let correction = Correction::after(&slot, false, "missing field 'rank'", true);
    assert!(correction.waiting_notice().is_some());

    let second = fixture.correct(correction, "high").await.unwrap();

    assert_eq!(second, "Report thread-1/turn-2");
    assert_eq!(
        fixture.seen(),
        [
            step("thread/start", "thread-1"),
            step("turn/start", "thread-1"),
            step("turn/start", "thread-1"),
            step("thread/delete", "thread-1"),
        ]
    );
    let sent = fixture.sent();
    assert_eq!(sent[0], PROMPT);
    assert!(sent[1].contains("missing field 'rank'") && !sent[1].contains(PROMPT));

    let (before, after) = (
        fixture.receipt("thread-1/turn-1"),
        fixture.receipt("thread-1/turn-2"),
    );
    assert_eq!(before["state"], "completed");
    assert_eq!(before["native_thread_kept_by"], after["id"]);
    assert!(before["native_thread_deleted"].is_null());
    assert_eq!(after["native_thread_deleted"], true);
    assert_eq!(after["native_context_reuse"], true);
    assert_eq!(after["prompt"], sent[1]);
    for receipt in [&before, &after] {
        assert_eq!(receipt["usage"]["input_tokens"], 100, "its own turn only");
        assert_eq!(receipt["usage"]["cached_input_tokens"], 40);
        assert_eq!(receipt["usage"]["output_tokens"], 10);
        assert_eq!(receipt["usage"]["model_round_trips"], 1);
        assert_eq!(
            receipt["rounds"],
            json!([{"input":100,"cached":40,"output":10}])
        );
    }
}

#[tokio::test]
async fn an_accepted_answer_releases_its_thread() {
    let fixture = fixture(Behavior::default());
    let slot = CorrectionSlot::default();
    fixture
        .correct(Correction::first(&slot, true), "high")
        .await
        .unwrap();
    assert!(!fixture.seen().contains(&step("thread/delete", "thread-1")));
    slot.release().await;
    assert!(fixture.seen().contains(&step("thread/delete", "thread-1")));
    assert_eq!(
        fixture.receipt("thread-1/turn-1")["native_thread_deleted"],
        true
    );
    slot.release().await;

    // A cancelled step only drops the slot.
    let slot = CorrectionSlot::default();
    fixture
        .correct(Correction::first(&slot, true), "high")
        .await
        .unwrap();
    drop(slot);
    fixture.wait_for("thread/delete", "thread-2").await;
}

#[tokio::test]
async fn the_last_attempt_leaves_no_thread_open() {
    let fixture = fixture(Behavior::default());
    let slot = CorrectionSlot::default();
    fixture
        .correct(Correction::first(&slot, false), "high")
        .await
        .unwrap();
    assert!(fixture.seen().contains(&step("thread/delete", "thread-1")));
    assert!(Correction::after(&slot, false, "x", false)
        .waiting_notice()
        .is_none());
}

#[tokio::test]
async fn a_refused_correction_starts_over_with_the_full_prompt() {
    let fixture = fixture(Behavior {
        refuse_second_turn: true,
        ..Default::default()
    });
    let slot = CorrectionSlot::default();
    fixture
        .correct(Correction::first(&slot, true), "high")
        .await
        .unwrap();
    let report = fixture
        .correct(Correction::after(&slot, false, "bad", false), "high")
        .await
        .unwrap();
    assert_eq!(report, "Report thread-2/turn-1");
    assert_eq!(fixture.sent().last().unwrap(), PROMPT);
    fixture.wait_for("thread/delete", "thread-1").await;
    fixture.wait_for("thread/delete", "thread-2").await;
    assert_eq!(
        fixture.receipt("thread-2/turn-1")["usage"]["input_tokens"],
        100
    );
}

#[tokio::test]
async fn a_thread_started_differently_is_not_continued() {
    let fixture = fixture(Behavior::default());
    let slot = CorrectionSlot::default();
    fixture
        .correct(Correction::first(&slot, true), "high")
        .await
        .unwrap();
    let report = fixture
        .correct(Correction::after(&slot, false, "bad", false), "low")
        .await
        .unwrap();
    assert_eq!(report, "Report thread-2/turn-1");
    assert_eq!(fixture.sent(), [PROMPT, PROMPT]);
    fixture.wait_for("thread/delete", "thread-1").await;
}
