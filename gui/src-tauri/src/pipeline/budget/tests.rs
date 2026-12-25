use super::*;
use crate::models::StepCallRecord;

fn api_output(input_tokens: u64, output_tokens: u64) -> StepOutput {
    StepOutput {
        step_id: "s".into(),
        calls: vec![StepCallRecord {
            provider: "claude".into(),
            model: "claude-sonnet-4-6".into(),
            model_transport: "api".into(),
            input_tokens,
            output_tokens,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn subscription_output() -> StepOutput {
    StepOutput {
        step_id: "s".into(),
        calls: vec![StepCallRecord {
            provider: "codex".into(),
            model: "gpt-5.6-sol".into(),
            model_transport: "cli".into(),
            input_tokens: 5_000_000,
            output_tokens: 1_000_000,
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn zero_and_invalid_settings_mean_no_limit() {
    let mut settings = Settings::default();
    assert!(RunBudget::from_settings(&settings).is_unlimited());
    settings.review_max_cost_usd = f64::NAN;
    assert!(RunBudget::from_settings(&settings).is_unlimited());
    settings.review_max_cost_usd = -3.0;
    settings.review_max_calls = 12;
    let budget = RunBudget::from_settings(&settings);
    assert_eq!(budget.max_cost_usd, None);
    assert_eq!(budget.max_calls, Some(12));
}

#[test]
fn cost_limit_counts_only_direct_api_calls() {
    let settings = Settings {
        review_max_cost_usd: 1.0,
        ..Default::default()
    };
    let mut ledger = BudgetLedger::new(&settings, BudgetStart::now());
    ledger.record(&[subscription_output()], &settings);
    assert_eq!(
        ledger.exhausted(),
        None,
        "subscription calls are not metered"
    );
    // Sonnet-class list price: $3/M in, $15/M out -> 0.3 + 0.75 = $1.05.
    ledger.record(&[api_output(100_000, 50_000)], &settings);
    let reason = ledger.exhausted().expect("cost limit reached");
    assert!(reason.starts_with("cost limit of $1.00"), "{reason}");
}

#[test]
fn call_limit_counts_every_call_including_subscriptions() {
    let settings = Settings {
        review_max_calls: 2,
        ..Default::default()
    };
    let mut ledger = BudgetLedger::new(&settings, BudgetStart::now());
    ledger.record(&[subscription_output()], &settings);
    assert_eq!(ledger.exhausted(), None);
    let skipped = StepOutput {
        skipped: true,
        ..Default::default()
    };
    ledger.record(&[skipped], &settings);
    assert_eq!(ledger.exhausted(), None, "skipped steps make no calls");
    ledger.record(&[subscription_output()], &settings);
    assert_eq!(
        ledger.exhausted().as_deref(),
        Some("limit of 2 model calls (2 made or reserved)")
    );
}

#[test]
fn call_limit_counts_attempts_that_leave_no_output() {
    let settings = Settings {
        review_max_calls: 5,
        ..Default::default()
    };
    let mut ledger = BudgetLedger::new(&settings, BudgetStart::now());
    // Orientation plus a unit that failed all three attempts.
    ledger.observe(&CallUsage {
        provider_attempts: 4,
        ..Default::default()
    });
    assert_eq!(ledger.exhausted(), None);
    ledger.record(&[subscription_output()], &settings);
    ledger.observe(&CallUsage {
        provider_attempts: 5,
        ..Default::default()
    });
    assert_eq!(
        ledger.exhausted().as_deref(),
        Some("limit of 5 model calls (5 made or reserved)")
    );
}

#[test]
fn cost_limit_counts_calls_of_failed_units() {
    let settings = Settings {
        review_max_cost_usd: 1.0,
        ..Default::default()
    };
    let mut ledger = BudgetLedger::new(&settings, BudgetStart::now());
    ledger.record_failed_calls(&subscription_output().calls, &settings);
    assert_eq!(ledger.exhausted(), None);
    // Three failed Sonnet-class attempts of 35k in / 17k out: about $1.08.
    let failed = StepCallRecord {
        model: "claude-sonnet-4-6".into(),
        model_transport: "api".into(),
        input_tokens: 105_000,
        output_tokens: 51_000,
        attempt_count: 3,
        ..Default::default()
    };
    ledger.record_failed_calls(&[failed], &settings);
    let reason = ledger.exhausted().expect("failed attempts are paid for");
    assert!(reason.starts_with("cost limit of $1.00"), "{reason}");
}

#[test]
fn limits_count_spend_and_time_before_the_first_wave() {
    let settings = Settings {
        review_max_cost_usd: 1.0,
        ..Default::default()
    };
    let orientation = BudgetStart {
        started: Instant::now(),
        api_cost_usd: 1.25,
    };
    let reason = BudgetLedger::new(&settings, orientation)
        .exhausted()
        .expect("orientation spend counts");
    assert!(reason.contains("spend so far: $1.25"), "{reason}");

    let settings = Settings {
        review_max_minutes: 1,
        ..Default::default()
    };
    let Some(started) = Instant::now().checked_sub(std::time::Duration::from_secs(61)) else {
        return;
    };
    let ledger = BudgetLedger::new(
        &settings,
        BudgetStart {
            started,
            api_cost_usd: 0.0,
        },
    );
    assert_eq!(
        ledger.exhausted().as_deref(),
        Some("time limit of 1 minutes")
    );
}

#[test]
fn run_start_is_scoped_to_the_run() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let Some(started) = Instant::now().checked_sub(std::time::Duration::from_secs(5)) else {
        return;
    };
    let start = BudgetStart {
        started,
        api_cost_usd: 0.5,
    };
    let seen = runtime.block_on(counted_from(start, async { run_start() }));
    assert_eq!(seen.started, started);
    assert_eq!(seen.api_cost_usd, 0.5);
    let unscoped = run_start();
    assert!(unscoped.started > started);
    assert_eq!(unscoped.api_cost_usd, 0.0);
}

#[test]
fn orientation_spend_is_priced_only_for_direct_api_orientation() {
    let before = CallUsage {
        input_tokens: 1_000,
        output_tokens: 500,
        ..Default::default()
    };
    let after = CallUsage {
        input_tokens: 101_000,
        output_tokens: 50_500,
        ..Default::default()
    };
    let usage = usage_since(&before, &after);
    assert_eq!((usage.input_tokens, usage.output_tokens), (100_000, 50_000));

    let mut settings = Settings {
        default_orientation_agent: "claude".into(),
        ..Default::default()
    };
    assert_eq!(
        priced_usage("claude", "claude-sonnet-4-6", &usage, &settings),
        0.0,
        "subscription orientation is not metered"
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    assert_eq!(runtime.block_on(orientation_cost(&usage, &settings)), 0.0);
    settings.claude_access_mode = "api".into();
    let cost = priced_usage("claude", "claude-sonnet-4-6", &usage, &settings);
    // $3/M in, $15/M out -> 0.3 + 0.75.
    assert!((cost - 1.05).abs() < 1e-9, "{cost}");
    assert_eq!(
        runtime.block_on(orientation_cost(&CallUsage::default(), &settings)),
        0.0,
        "a reused orientation made no calls"
    );
}
