//! Reviewers sharing one loaded copy of their material, against the scripted
//! server.
use super::scripted_tests::{fixture, step, Behavior, Fixture, PROMPT};
use crate::pipeline::context_cache::{PreparedContext, PreparedContextPool};
use crate::pipeline::correction::{Correction, CorrectionSlot};
use std::sync::Arc;
use std::time::Duration;

const PASSAGE: &str = "DISTINCTIVE PASSAGE";

/// The paper every reviewer starts from, with `readers` of them expected.
fn material(readers: usize) -> Arc<PreparedContext> {
    let paper = format!("{PASSAGE} {}", "paper text ".repeat(5_000));
    let context = PreparedContextPool::default()
        .prepare(&paper, &serde_json::Value::Null)
        .unwrap();
    context.expect_readers(None, readers);
    context
}

impl Fixture {
    async fn review(&self, prompt: &str, context: &Arc<PreparedContext>) -> String {
        self.call(prompt, "high", Some(context.clone()), None)
            .await
            .unwrap()
    }
}

#[tokio::test]
async fn reviewers_who_start_together_send_the_paper_once() {
    let fixture = fixture(Behavior::default());
    let context = material(3);
    let reports = tokio::join!(
        fixture.review("Check claims.", &context),
        fixture.review("Check methods.", &context),
        fixture.review("Check data.", &context),
    );
    for report in [&reports.0, &reports.1, &reports.2] {
        assert!(report.starts_with("Report fork-"), "{report}");
    }
    assert_eq!(fixture.count("thread/start"), 1);
    assert_eq!(fixture.count("thread/fork"), 3);
    let sent = fixture.sent();
    assert_eq!(sent.len(), 4);
    assert_eq!(
        sent.iter().filter(|text| text.contains(PASSAGE)).count(),
        1,
        "only the loading turn carries the paper"
    );
    assert!(sent[0].contains(PASSAGE) && !sent[0].contains("Check "));
    for task in ["Check claims.", "Check methods.", "Check data."] {
        assert!(sent[1..].iter().any(|text| text.ends_with(task)));
    }

    let loader = fixture.receipt("thread-1/turn-1");
    assert_eq!(loader["purpose"], "shared_material");
    assert_eq!(loader["usage"]["input_tokens"], 100);
    for fork in ["fork-1", "fork-2", "fork-3"] {
        let receipt = fixture.receipt(&format!("{fork}/turn-1"));
        assert_eq!(receipt["forked_from"], loader["id"]);
        assert_eq!(receipt["model_reported"], loader["model_reported"]);
        assert_eq!(receipt["native_context_reuse"], true);
        assert_eq!(receipt["native_thread_ephemeral"], true);
        assert_eq!(
            receipt["native_thread_deleted"], true,
            "closed when settled"
        );
        // The parent's usage was counted once, on the parent.
        assert_eq!(receipt["usage"]["input_tokens"], 100);
        assert_eq!(receipt["usage"]["cached_input_tokens"], 90);
        assert_eq!(receipt["usage"]["output_tokens"], 10);
    }
    // Later reviewers of the same material reuse it too.
    fixture.review("Check scope.", &context).await;
    assert_eq!(fixture.count("thread/start"), 1);

    assert_eq!(fixture.count("thread/delete"), 0);
    context.codex_threads().release().await;
    assert!(fixture.seen().contains(&step("thread/delete", "thread-1")));
    assert_eq!(
        fixture.receipt("thread-1/turn-1")["native_thread_deleted"],
        true
    );
}

/// A report calls a step's extra attempts retries, and a clean review has none.
#[tokio::test]
async fn loading_or_asking_again_is_not_reported_as_a_retry() {
    for behavior in [
        Behavior::default(),
        Behavior {
            refuse_one_fork: true,
            ..Default::default()
        },
        Behavior {
            refuse_forks: true,
            ..Default::default()
        },
    ] {
        let fixture = fixture(behavior);
        let context = material(2);
        let (_, usage) =
            crate::pipeline::logging::measure_usage(fixture.review(PROMPT, &context)).await;
        assert_eq!(usage.provider_attempts, 1);
        assert_eq!(usage.input_tokens, 200, "the loading turn's usage counts");
    }
}

#[tokio::test]
async fn a_run_that_stops_early_still_deletes_the_loaded_paper() {
    let fixture = fixture(Behavior::default());
    let context = material(2);
    fixture.review(PROMPT, &context).await;
    drop(context);
    fixture.wait_for("thread/delete", "thread-1").await;
}

#[tokio::test]
async fn one_reviewer_or_little_text_is_not_worth_loading() {
    let fixture = fixture(Behavior::default());
    fixture.review(PROMPT, &material(1)).await;
    let short = PreparedContextPool::default()
        .prepare(PASSAGE, &serde_json::Value::Null)
        .unwrap();
    short.expect_readers(None, 9);
    fixture.review(PROMPT, &short).await;
    assert_eq!(fixture.count("thread/fork"), 0);
    let sent = fixture.sent();
    assert_eq!(sent.len(), 2);
    assert!(sent
        .iter()
        .all(|text| text.contains(PASSAGE) && text.ends_with(PROMPT)));
}

#[tokio::test]
async fn copies_that_pay_for_the_paper_again_stop_the_sharing() {
    let fixture = fixture(Behavior {
        forks_miss: true,
        ..Default::default()
    });
    let context = material(3);
    assert_eq!(
        fixture.review(PROMPT, &context).await,
        "Report fork-1/turn-1"
    );
    assert_eq!(
        fixture.review(PROMPT, &context).await,
        "Report thread-2/turn-1"
    );
    assert_eq!(
        fixture.review(PROMPT, &context).await,
        "Report thread-3/turn-1"
    );
    assert_eq!(fixture.count("thread/fork"), 1);
    assert!(fixture.sent().last().unwrap().contains(PASSAGE));
}

#[tokio::test]
async fn a_refused_copy_falls_back_to_the_full_prompt() {
    let fixture = fixture(Behavior {
        refuse_forks: true,
        ..Default::default()
    });
    let context = material(3);
    assert_eq!(
        fixture.review(PROMPT, &context).await,
        "Report thread-2/turn-1"
    );
    let asked = fixture.count("thread/fork");
    assert!(asked > 1, "a refusal is asked again before giving up");
    fixture.review(PROMPT, &context).await;
    assert_eq!(fixture.count("thread/fork"), asked, "not tried again");
    assert!(fixture.sent()[1].contains(PASSAGE) && fixture.sent()[1].ends_with(PROMPT));
    fixture.wait_for("thread/delete", "thread-1").await;
}

#[tokio::test]
async fn a_copy_refused_for_a_moment_is_asked_for_again() {
    let fixture = fixture(Behavior {
        refuse_one_fork: true,
        ..Default::default()
    });
    let context = material(3);
    let reports = tokio::join!(
        fixture.review("Check claims.", &context),
        fixture.review("Check methods.", &context),
        fixture.review("Check data.", &context),
    );
    for report in [&reports.0, &reports.1, &reports.2] {
        assert!(report.starts_with("Report fork-"), "{report}");
    }
    assert_eq!(fixture.count("thread/start"), 1);
    assert_eq!(
        fixture
            .receipts()
            .iter()
            .filter(|receipt| receipt["fork_refused"] == "thread not found")
            .count(),
        1,
        "the receipt says what happened"
    );
}

#[tokio::test]
async fn a_rejected_answer_is_corrected_on_its_copy() {
    let fixture = fixture(Behavior::default());
    let context = material(2);
    let slot = CorrectionSlot::default();
    fixture
        .call(
            PROMPT,
            "high",
            Some(context.clone()),
            Some(Correction::first(&slot, true)),
        )
        .await
        .unwrap();
    let corrected = fixture
        .call(
            PROMPT,
            "high",
            Some(context.clone()),
            Some(Correction::after(&slot, false, "bad rank", false)),
        )
        .await
        .unwrap();
    assert_eq!(corrected, "Report fork-1/turn-2");
    assert_eq!(fixture.count("thread/fork"), 1);
    let receipt = fixture.receipt("fork-1/turn-2");
    assert_eq!(receipt["usage"]["input_tokens"], 100, "its own turn only");
    assert_eq!(receipt["native_thread_ephemeral"], true);
    assert_eq!(receipt["native_thread_deleted"], true);
    assert!(fixture
        .seen()
        .contains(&step("thread/unsubscribe", "fork-1")));
}

/// A saved thread recovers from a lagging event queue by being read back. A
/// copy can't be, so its events must not be lost in the first place.
#[tokio::test]
async fn a_flood_from_other_reviewers_costs_a_copy_nothing() {
    let fixture = fixture(Behavior {
        flood: true,
        ..Default::default()
    });
    let context = material(2);
    assert_eq!(
        fixture.review(PROMPT, &context).await,
        "Report fork-1/turn-1"
    );
    assert_eq!(fixture.receipt("fork-1/turn-1")["state"], "completed");
    assert_eq!(fixture.count("thread/read"), 0);
}

#[tokio::test]
async fn stopping_a_reviewer_settles_its_copy_and_leaves_the_others_running() {
    let fixture = fixture(Behavior {
        forks_hang: true,
        ..Default::default()
    });
    let context = material(2);
    {
        let review = fixture.review(PROMPT, &context);
        tokio::pin!(review);
        tokio::select! {
            report = &mut review => panic!("the turn never finishes: {report}"),
            () = async {
                fixture.wait_for("turn/start", "fork-1").await;
                // Let the call record the accepted turn before it is dropped.
                tokio::time::sleep(Duration::from_millis(300)).await;
            } => {}
        }
    }
    fixture.wait_for("turn/interrupt", "fork-1").await;
    fixture.wait_for("thread/unsubscribe", "fork-1").await;
    let _released = tokio::time::timeout(Duration::from_secs(5), fixture.c.activity.write())
        .await
        .unwrap();
    let receipt = fixture.receipt("fork-1/turn-1");
    assert_eq!(receipt["cleanup"], "terminal_reconciled");
    assert_eq!(receipt["native_thread_deleted"], true);
    assert!(
        !fixture.c.native.client.is_closed(),
        "the shared connection survives"
    );
    assert!(super::journal::list_unresolved(&fixture.c.attempts)
        .unwrap()
        .is_empty());
}

/// After a crash there is no thread to read, and the app must say what to do
/// instead of asking the server for one.
#[tokio::test]
async fn checking_a_lost_copy_explains_that_nothing_was_saved() {
    let fixture = fixture(Behavior::default());
    let id = format!("{:032x}", 5);
    std::fs::write(
        fixture.c.attempts.join(format!("{id}.json")),
        serde_json::json!({"id":id,"state":"outcome_unknown","label":"Review","thread_id":"fork-1",
            "turn_id":"fork-1/turn-1","native_thread_ephemeral":true})
        .to_string(),
    )
    .unwrap();
    *fixture.c.recovery.lock().await =
        super::journal::list_unresolved(&fixture.c.attempts).unwrap();
    let error = super::connection::reconcile(&fixture.c, &id)
        .await
        .unwrap_err();
    assert!(error.contains("Continue without it"), "{error}");
    assert!(fixture.seen().is_empty());
    assert_eq!(fixture.c.recovery.lock().await.len(), 1, "still listed");
}
