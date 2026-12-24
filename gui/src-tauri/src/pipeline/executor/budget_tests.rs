use super::*;
use crate::models::StepCallRecord;
use crate::pipeline_config::{ArtifactSelector, Phase, PipelineConfig, StepConfig};
use crate::settings::ModelSelection;

fn step(id: &str, phase: Phase, agents: &[&str]) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: id.into(),
        phase,
        enabled: true,
        agents: agents.iter().map(|agent| agent.to_string()).collect(),
        ..Default::default()
    }
}

fn config(steps: Vec<StepConfig>) -> PipelineConfig {
    PipelineConfig {
        steps,
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: Default::default(),
        parallel_context_template: String::new(),
        variables: Vec::new(),
    }
}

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

fn priced(provider: &str, _selection: Option<&ModelSelection>) -> ProviderPricing {
    ProviderPricing {
        provider: provider.into(),
        model: "model".into(),
        api: provider != "codex",
        price: (provider == "claude").then_some((3.0, 15.0)),
        cached_input_price: (provider == "claude").then_some(0.3),
        local: None,
    }
}

#[test]
fn a_timed_local_model_gives_a_time_and_reads_the_document_once() {
    use crate::local_models::speed::{Speed, Work};
    let workflow = config(vec![
        step("a", Phase::Parallel, &["local"]),
        step("b", Phase::Parallel, &["local"]),
    ]);
    let estimate = |local: Option<LocalPace>, document: u64| {
        let pricing = |provider: &str, selection: Option<&ModelSelection>| ProviderPricing {
            local,
            api: false,
            ..priced(provider, selection)
        };
        let settings = Settings {
            preferred_provider: "local".into(),
            ..Default::default()
        };
        let budget = RunBudget::from_settings(&settings);
        estimate_usage(&workflow, document, &settings, &pricing, budget, None)
    };
    assert_eq!(estimate(None, 50_000).local_seconds_low, None);
    let speed = Speed {
        read: 500.0,
        write: 40.0,
    };
    let pace = |usual| Some(LocalPace { speed, usual });
    let (short, long) = (estimate(pace(None), 1_000), estimate(pace(None), 51_000));
    // 50,000 more tokens at 500 a second, read once however many reviewers.
    let more = long.local_seconds_low.unwrap() - short.local_seconds_low.unwrap();
    assert!((95..=110).contains(&more), "{more}");
    assert!(long.local_seconds_high > long.local_seconds_low);
    // Once its usual steps are known, they replace the general estimate.
    let work = Work {
        read: 1_000,
        written: 400,
    };
    let known = estimate(pace(Some((work, work))), 5_000);
    let calls = known.calls_low;
    assert_eq!(known.local_seconds_low, Some(calls * 12 + 10));
}

#[test]
fn estimate_spans_a_range_and_flags_limits() {
    let mut synthesis = step("synthesis", Phase::Sequential, &["claude"]);
    synthesis.after = vec!["a".into(), "b".into()];
    let workflow = config(vec![
        step("a", Phase::Parallel, &["claude"]),
        step("b", Phase::Parallel, &["claude"]),
        synthesis,
    ]);
    let estimate = estimate_usage(
        &workflow,
        20_000,
        &Settings {
            default_orientation_agent: "claude".into(),
            ..Default::default()
        },
        &priced,
        RunBudget {
            max_cost_usd: Some(0.10),
            max_calls: Some(3),
            max_minutes: None,
        },
        None,
    );
    // Orientation plus three steps.
    assert_eq!(estimate.calls_low, 4);
    assert_eq!(estimate.calls_high, 4);
    assert!(estimate.input_tokens_low >= 4 * 20_000);
    assert!(estimate.input_tokens_high > estimate.input_tokens_low);
    let (low, high) = (
        estimate.api_cost_low.unwrap(),
        estimate.api_cost_high.unwrap(),
    );
    assert!(low > 0.0 && high > low);
    assert!(estimate.exceeds_cost_limit);
    assert!(estimate.exceeds_call_limit);
    assert_eq!(estimate.subscription_calls_high, 0);
}

#[test]
fn subscription_steps_have_no_cost_and_unknown_prices_are_counted() {
    let workflow = config(vec![
        step("a", Phase::Parallel, &["codex"]),
        step("b", Phase::Parallel, &["local"]),
    ]);
    let estimate = estimate_usage(
        &workflow,
        1_000,
        &Settings {
            default_orientation_agent: "codex".into(),
            ..Default::default()
        },
        &priced,
        RunBudget::default(),
        None,
    );
    // Orientation and step a use codex (subscription); b is unpriced API.
    assert_eq!(estimate.subscription_calls_high, 2);
    assert_eq!(estimate.unpriced_calls, 1);
    assert_eq!(estimate.api_cost_low, Some(0.0));
    assert!(!estimate.exceeds_cost_limit);
}

#[test]
fn fan_out_and_multi_agent_steps_widen_the_range() {
    let mut fan_out = step("each", Phase::Parallel, &["claude", "codex"]);
    fan_out.for_each = Some(crate::pipeline_config::ForEach {
        glob: "*.tex".into(),
        max: 8,
        artifact: None,
    });
    let mut workflow = config(vec![fan_out]);
    workflow.merge.enabled = true;
    let estimate = estimate_usage(
        &workflow,
        1_000,
        &Settings {
            default_orientation_agent: "codex".into(),
            ..Default::default()
        },
        &priced,
        RunBudget::default(),
        None,
    );
    // Orientation 1 + (2 agents + merge) low; (2 agents + merge) x 8 units high.
    assert_eq!(estimate.calls_low, 1 + 3);
    assert_eq!(estimate.calls_high, 1 + 24);
}

#[test]
fn adaptive_estimate_counts_the_configured_specialists_on_each_provider() {
    let settings = Settings {
        default_orientation_agent: "codex".into(),
        ..Default::default()
    };
    let mut workflow = config(vec![step("core", Phase::Parallel, &["claude", "codex"])]);
    workflow.merge.enabled = true;
    let mut schema = crate::auto_review::quick_orientation_schema();
    schema[crate::auto_review::ADAPTIVE_AGENT_COUNT_KEY] = 3.into();
    workflow.orientation_schema = Some(schema);
    let estimate = estimate_usage(
        &workflow,
        1_000,
        &settings,
        &priced,
        RunBudget::default(),
        None,
    );
    // Orientation plus three calls (two providers and one merge) per reviewer.
    assert_eq!((estimate.calls_low, estimate.calls_high), (13, 14));
}

#[test]
fn checked_and_ranked_steps_count_one_group_low_and_share_the_comment_cost() {
    let steps = crate::auto_review::paper_steps()
        .into_iter()
        .filter(|step| step.phase == crate::pipeline_config::Phase::Sequential)
        .collect::<Vec<_>>();
    let workflow = config(steps);
    let cost = |tokens| {
        estimate_usage(
            &workflow,
            tokens,
            &Settings::default(),
            &priced,
            RunBudget::default(),
            None,
        )
    };
    let estimate = cost(1_000);
    // A real review has comments, so the low end runs one checking group and
    // the ranking call after orientation.
    assert_eq!((estimate.calls_low, estimate.calls_high), (3, 10));
    // Orientation and up to eight groups read the document. Each group can
    // search the web and re-sends the document on each of up to 40 round
    // trips. The editor receives checked candidates only, regardless of
    // document length.
    assert_eq!(
        estimate.input_tokens_high - cost(0).input_tokens_high,
        1_500 + 8 * 40 * 1_000
    );
}

#[test]
fn validation_estimate_allows_one_to_five_calls_for_a_full_report() {
    let step = crate::auto_review::legacy_paper_steps().pop().unwrap();
    let workflow = config(vec![step]);
    let estimate = estimate_usage(
        &workflow,
        1_000,
        &Settings::default(),
        &priced,
        RunBudget::default(),
        None,
    );
    // One orientation call and one to five validation groups.
    assert_eq!((estimate.calls_low, estimate.calls_high), (2, 6));
}

#[test]
fn document_estimate_uses_pages_for_pdfs_and_size_for_text() {
    assert_eq!(document_token_estimate("paper.pdf", Some(30)), 21_000);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("paper.md");
    std::fs::write(&path, "x".repeat(4_000)).unwrap();
    assert_eq!(document_token_estimate(path.to_str().unwrap(), None), 1_000);
    assert_eq!(document_token_estimate("/missing/file.tex", None), 0);
}

#[test]
fn author_note_estimate_counts_each_model_call_without_changing_document_size() {
    let workflow = config(vec![
        step("a", Phase::Parallel, &["claude"]),
        step("b", Phase::Sequential, &["claude"]),
    ]);
    let base = estimate_usage(
        &workflow,
        1_000,
        &Settings {
            default_orientation_agent: "claude".into(),
            ..Default::default()
        },
        &priced,
        RunBudget::default(),
        None,
    );
    let noted = estimate_usage(
        &workflow,
        1_000,
        &Settings {
            default_orientation_agent: "claude".into(),
            ..Default::default()
        },
        &priced,
        RunBudget::default(),
        Some("Model assumptions"),
    );
    let tokens = crate::pipeline::author_note::prefix(Some("Model assumptions"))
        .len()
        .div_ceil(4) as u64;
    assert_eq!(base.document_tokens, noted.document_tokens);
    assert_eq!(base.calls_high, noted.calls_high);
    assert_eq!(
        noted.input_tokens_low - base.input_tokens_low,
        tokens * noted.calls_low
    );
    assert_eq!(
        noted.input_tokens_high - base.input_tokens_high,
        tokens * noted.calls_high
    );
    assert!(noted.api_cost_high.unwrap() > base.api_cost_high.unwrap());
}

#[test]
fn mixed_provider_estimates_are_independent_of_reviewer_order() {
    let settings = Settings {
        default_orientation_agent: "codex".into(),
        ..Default::default()
    };
    let mut workflow = config(vec![step("review", Phase::Parallel, &["codex", "claude"])]);
    workflow.merge.enabled = false;
    let first = estimate_usage(
        &workflow,
        1_000,
        &settings,
        &priced,
        RunBudget::default(),
        None,
    );
    workflow.steps[0].agents.reverse();
    let second = estimate_usage(
        &workflow,
        1_000,
        &settings,
        &priced,
        RunBudget::default(),
        None,
    );
    assert_eq!(first, second);
    assert_eq!(first.subscription_calls_high, 2);
    assert!(first.api_cost_high.unwrap() > 0.0);
}

#[test]
fn estimates_follow_default_agents_and_sequential_first_agent_behavior() {
    let settings = Settings {
        preferred_provider: "claude".into(),
        default_orientation_agent: "codex".into(),
        ..Default::default()
    };
    let workflow = config(vec![
        step("default", Phase::Parallel, &[]),
        step("sequential", Phase::Sequential, &["codex", "claude"]),
    ]);
    let estimate = estimate_usage(
        &workflow,
        1_000,
        &settings,
        &priced,
        RunBudget::default(),
        None,
    );
    assert_eq!(estimate.calls_high, 3);
    assert_eq!(estimate.subscription_calls_high, 2);
    assert!(estimate.api_cost_high.unwrap() > 0.0);
}

#[test]
fn estimates_resolve_orientation_merge_and_distinct_step_models() {
    let pinned = |model: &str| ModelSelection::Pinned {
        model: model.into(),
    };
    let mut settings = Settings {
        default_orientation_agent: "claude".into(),
        default_merge_agent: "antigravity".into(),
        ..Default::default()
    };
    settings
        .default_orientation_model_overrides
        .insert("claude".into(), pinned("orientation"));
    settings
        .default_merge_model_overrides
        .insert("antigravity".into(), pinned("merge"));
    let mut first = step("first", Phase::Parallel, &["claude", "codex"]);
    first.model = "first-model".into();
    let mut second = step("second", Phase::Sequential, &["claude"]);
    second.model = "second-model".into();
    let mut workflow = config(vec![first, second]);
    workflow.merge.enabled = true;
    let seen = std::cell::RefCell::new(Vec::new());
    let resolver = |provider: &str, selection: Option<&ModelSelection>| {
        seen.borrow_mut()
            .push((provider.to_string(), selection.cloned()));
        priced(provider, selection)
    };
    let estimate = estimate_usage(
        &workflow,
        1_000,
        &settings,
        &resolver,
        RunBudget::default(),
        None,
    );
    let seen = seen.into_inner();
    for (provider, model) in [
        ("claude", "orientation"),
        ("claude", "first-model"),
        ("codex", "first-model"),
        ("claude", "second-model"),
        ("antigravity", "merge"),
    ] {
        assert!(
            seen.contains(&(provider.to_string(), Some(pinned(model)))),
            "{provider} {model}: {seen:?}"
        );
    }
    assert_eq!(estimate.calls_high, 5);
    assert_eq!(
        estimate.unpriced_calls, 1,
        "the distinct merge provider has no price in this fixture"
    );
}

#[test]
fn agent_turns_resend_their_input_each_round_and_price_repeats_as_cached() {
    let settings = Settings {
        default_orientation_agent: "claude".into(),
        ..Default::default()
    };
    let mut reader = step("reader", Phase::Parallel, &["claude"]);
    reader
        .context
        .include
        .push(ArtifactSelector::Primary { parts: Vec::new() });
    let run = |step: StepConfig| {
        estimate_usage(
            &config(vec![step]),
            20_000,
            &settings,
            &priced,
            RunBudget::default(),
            None,
        )
    };
    let single = run(step("plain", Phase::Parallel, &["claude"]));
    let agent = run(reader);
    // The document and prompt plus the agent's own context, eight times.
    let round = 20_000 + 3_000 + 10_000;
    assert_eq!(
        agent.input_tokens_low - single.input_tokens_low,
        8 * round - 23_000
    );
    assert_eq!(agent.cached_input_tokens_low, 7 * round);
    assert_eq!(single.cached_input_tokens_high, 0);
    assert!(agent.cached_input_tokens_high * 10 > agent.input_tokens_high * 9);
    // Orientation is a single pass; the reviewer's repeats use the cached rate.
    let expected = (23_000.0 * 3.0 + 2_000.0 * 15.0)
        + (round as f64 * 3.0 + 7.0 * round as f64 * 0.3 + 7_000.0 * 15.0);
    assert!((agent.api_cost_low.unwrap() - expected / 1_000_000.0).abs() < 1e-9);
}

#[test]
fn web_search_and_legacy_read_tools_also_make_agent_turns() {
    let settings = Settings {
        default_orientation_agent: "codex".into(),
        ..Default::default()
    };
    let cached = |tools: &[&str]| {
        let mut reviewer = step("reviewer", Phase::Parallel, &["codex"]);
        reviewer.tools = tools.iter().map(|tool| tool.to_string()).collect();
        estimate_usage(
            &config(vec![reviewer]),
            1_000,
            &settings,
            &priced,
            RunBudget::default(),
            None,
        )
        .cached_input_tokens_low
    };
    assert_eq!(cached(&[]), 0);
    assert_eq!(cached(&["Read"]), 7 * (1_000 + 3_000 + 10_000));
    assert_eq!(cached(&["WebSearch"]), 11 * (1_000 + 3_000 + 10_000));
}

#[test]
fn paper_review_estimate_covers_reviewers_that_reread_a_long_paper() {
    // Codex and Claude Code reviews of 90-page papers commonly use 10-40M
    // input tokens, almost all of it repeated context.
    let tokens = document_token_estimate("paper.pdf", Some(90));
    let estimate = estimate_usage(
        &crate::pipeline_config::stock_paper_review(),
        tokens,
        &Settings::default(),
        &priced,
        RunBudget::default(),
        None,
    );
    assert!(
        estimate.input_tokens_low < 10_000_000 && estimate.input_tokens_high > 40_000_000,
        "{estimate:?}"
    );
    assert!(estimate.cached_input_tokens_low * 10 > estimate.input_tokens_low * 8);
    assert!(estimate.output_tokens_high > 500_000, "{estimate:?}");
}

#[test]
fn deslopify_estimate_counts_one_reading_the_test_and_batches() {
    let estimate = |tokens: u64| {
        estimate_usage(
            &crate::pipeline_config::stock_deslopify(),
            tokens,
            &Settings::default(),
            &priced,
            RunBudget::default(),
            None,
        )
    };
    // A reader, its test, habits, suggestions, and a check. No planning call.
    assert_eq!(estimate(2_000).calls_high, 5);
    let paper = estimate(66_000);
    assert!((15..=30).contains(&paper.calls_low), "{paper:?}");
    assert!((35..=65).contains(&paper.calls_high), "{paper:?}");
    assert!(paper.input_tokens_high < 1_500_000, "{paper:?}");
    assert_eq!(paper.cached_input_tokens_high, 0);
    // A book reaches the steps' limits and no further.
    let book = estimate(2_000_000);
    assert_eq!(book.calls_high, 77, "{book:?}");
}

#[test]
fn a_call_limit_is_compared_with_the_requests_an_api_connection_sends() {
    let mut reader = step("reader", Phase::Parallel, &["claude"]);
    reader.tools = vec!["Read".into()];
    let estimate = |mode: &str| {
        estimate_usage(
            &config(vec![reader.clone()]),
            20_000,
            &Settings {
                default_orientation_agent: "claude".into(),
                claude_access_mode: mode.into(),
                ..Default::default()
            },
            &priced,
            RunBudget {
                max_calls: Some(5),
                ..Default::default()
            },
            Some("Look at the tables"),
        )
    };
    let api = estimate("api");
    assert_eq!(api.calls_high, 2, "the overview and one reviewer");
    assert_eq!(api.requests_high, 1 + 24);
    assert!(api.exceeds_call_limit);
    // Claude Code counts one call for each turn, however it is billed.
    for mode in ["subscription", "code_api"] {
        let turns = estimate(mode);
        assert_eq!(turns.requests_high, 2, "{mode}");
        assert!(!turns.exceeds_call_limit, "{mode}");
    }
}

#[test]
fn a_latex_project_is_estimated_with_every_file_it_includes() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("sections")).unwrap();
    let main = dir.path().join("main.tex");
    std::fs::write(
        &main,
        "\\documentclass{article}\\begin{document}\\input{sections/intro}\\end{document}",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("sections/intro.tex"),
        "word ".repeat(60_000),
    )
    .unwrap();
    for path in [dir.path(), main.as_path()] {
        let tokens = document_token_estimate(path.to_str().unwrap(), None);
        assert!((75_000..75_100).contains(&tokens), "{tokens}");
    }
}
