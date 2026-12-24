use super::markdown::{strip_preamble, RUN_DETAILS_END, RUN_DETAILS_START};
use super::summary::{
    estimate_cost, format_cost, format_duration, provider_in_api_mode, render_run_summary,
};
use super::*;
use crate::models::PipelineReport;
use crate::settings::Settings;
use std::time::Duration;

#[test]
fn schema_contracts_preserve_report_math_instructions() {
    for directory in [None, Some("/runs/example/artifacts")] {
        for contract in [
            structured_output_format(directory),
            text_artifact_output_format(directory, "Markdown report"),
        ] {
            assert!(contract.contains(r"$\kappa_w = c\lambda_w(1-\beta)$"));
            assert!(contract.contains("`$$` on separate lines"));
            assert!(contract.contains("finding fields (titles"));
            assert!(contract.contains("verbatim evidence quotations"));
            assert!(contract.contains("decoded Markdown"));
        }
    }
}

#[test]
fn schema_backed_text_artifact_round_trips_without_transport_json() {
    let raw = serde_json::json!({"content": "# Report\n\nA result."}).to_string();
    assert_eq!(
        extract_text_artifact(&raw).unwrap(),
        "# Report\n\nA result."
    );
    assert!(extract_text_artifact("```json\n{\"content\":\"x\"}\n```").is_err());
    assert!(extract_text_artifact(r#"{"content":""}"#).is_err());
}

#[test]
fn nonce_report_envelope_accepts_two_unambiguous_boundaries() {
    let nonce = "abc123";
    let (start, end) = report_markers(nonce);
    let clean = format!("{start}\n## Report\n\nClean.\n{end}");
    assert_eq!(
        extract_report_envelope(&clean, nonce).unwrap(),
        "## Report\n\nClean."
    );

    assert_eq!(
        extract_report_envelope(&format!("Here is the report.\n{clean}\nDone."), nonce).unwrap(),
        "## Report\n\nClean."
    );
    assert_eq!(
        extract_report_envelope(
            &format!("{start}\n## Report\n\nRepeated opening label.\n{start}"),
            nonce
        )
        .unwrap(),
        "## Report\n\nRepeated opening label."
    );
    assert_eq!(
        extract_report_envelope(
            &format!("{end}\n## Report\n\nSwapped labels.\n{start}"),
            nonce
        )
        .unwrap(),
        "## Report\n\nSwapped labels."
    );

    assert!(extract_report_envelope(&format!("{start}\npartial"), nonce).is_err());
    assert!(extract_report_envelope(&clean, "different").is_err());
    assert!(extract_report_envelope(&format!("{clean}\n{clean}"), nonce).is_err());
    assert!(extract_report_envelope(&format!("{start}\n{end}"), nonce).is_err());
}

#[test]
fn nonce_report_envelope_rejects_apparent_refusals_but_not_methodological_limits() {
    let nonce = "abc123";
    let (start, end) = report_markers(nonce);
    let refusal = format!(
        "{start}\n# Response\n\nI'm sorry, but I can’t provide the requested report.\n{end}"
    );
    let error = extract_report_envelope(&refusal, nonce).unwrap_err();
    assert_eq!(error.kind(), ReportRejectionKind::Content);
    assert!(error.to_string().contains("apparent refusal"));

    let valid = format!(
        "{start}\n## Data limitation\n\nI cannot verify the reported standard errors from the material supplied.\n{end}"
    );
    assert!(extract_report_envelope(&valid, nonce).is_ok());
}

#[test]
fn report_nonces_are_fresh_and_fixed_width() {
    let first = new_report_nonce().unwrap();
    let second = new_report_nonce().unwrap();
    assert_eq!(first.len(), 32);
    assert_eq!(second.len(), 32);
    assert_ne!(first, second);
}

#[test]
fn math_delimiters_are_normalized_outside_code() {
    let input = "Inline \\(x+1\\).\n\n\\[\ny=2\n\\]\n\n`\\(code\\)`\n\n```tex\n\\[z\\]\n```\n";
    let expected = "Inline $x+1$.\n\n$$\ny=2\n$$\n\n`\\(code\\)`\n\n```tex\n\\[z\\]\n```\n";
    assert_eq!(normalize_math_delimiters(input), expected);
}

#[test]
fn latex_display_environments_are_normalized_outside_code() {
    let input = "\\begin{equation}\ny=x+1\n\\end{equation}\n\n\\begin{align*}\na&=b\\\\\nc&=d\n\\end{align*}\n\n```tex\n\\begin{equation}\nx\n\\end{equation}\n```\n";
    let expected = "$$\ny=x+1\n$$\n\n$$\n\\begin{aligned}\na&=b\\\\\nc&=d\n\\end{aligned}\n$$\n\n```tex\n\\begin{equation}\nx\n\\end{equation}\n```\n";
    assert_eq!(normalize_math_delimiters(input), expected);
}

#[test]
fn clean_export_removes_run_details_but_retains_report_footer() {
    let markdown = format!(
            "# Report\n\n{RUN_DETAILS_START}\nModel metadata\n{RUN_DETAILS_END}\n\nBody\n\n{RUN_DETAILS_START}\n---\n\n## Run summary\n\nTelemetry\n{RUN_DETAILS_END}\n\n---\n"
        );
    let clean = clean_export_markdown(&markdown);
    assert_eq!(clean, "# Report\n\nBody\n\n---\n");
}

// ── strip_to_report ────────────────────────────────────────────

#[test]
fn strip_to_report_extracts_between_markers() {
    let input = "preamble\n<!-- REPORT START -->\nActual report.\n<!-- REPORT END -->\ntrailing";
    assert_eq!(strip_to_report(input), "Actual report.");
}

#[test]
fn strip_to_report_start_without_end() {
    let input = "<!-- REPORT START -->\nContent without end marker";
    assert_eq!(strip_to_report(input), "Content without end marker");
}

#[test]
fn strip_to_report_no_markers_strips_preamble() {
    let input = "I've now read the full paper.\nActual content here.";
    assert_eq!(strip_to_report(input), "Actual content here.");
}

#[test]
fn strip_to_report_no_markers_no_preamble() {
    let input = "## Issues\n\n1. First issue.";
    assert_eq!(strip_to_report(input), "## Issues\n\n1. First issue.");
}

#[test]
fn strip_to_report_empty() {
    assert_eq!(strip_to_report(""), "");
    assert_eq!(strip_to_report("   "), "");
}

// ── strip_preamble ─────────────────────────────────────────────

#[test]
fn strip_preamble_removes_chain_of_thought() {
    let input = "Let me analyze this paper.\nI'll focus on methodology.\n## Real Content";
    assert_eq!(strip_preamble(input), "## Real Content");
}

#[test]
fn strip_preamble_handles_curly_apostrophes() {
    let input =
        "I’ll read the instructions first.\nI’m using the configured voice.\n## Real Content";
    assert_eq!(strip_preamble(input), "## Real Content");
}

#[test]
fn strip_preamble_preserves_clean_text() {
    let input = "## Issues\n\n1. The regression specification...";
    assert_eq!(strip_preamble(input), input);
}

#[test]
fn strip_preamble_empty() {
    assert_eq!(strip_preamble(""), "");
}

// ── format_duration ────────────────────────────────────────────

#[test]
fn format_duration_seconds_only() {
    assert_eq!(format_duration(Duration::from_secs(45)), "45s");
}

#[test]
fn format_duration_minutes_and_seconds() {
    assert_eq!(format_duration(Duration::from_secs(125)), "2m 5s");
}

#[test]
fn format_duration_zero() {
    assert_eq!(format_duration(Duration::from_secs(0)), "0s");
}

#[test]
fn format_duration_exact_minute() {
    assert_eq!(format_duration(Duration::from_secs(60)), "1m 0s");
}

// ── capitalize ─────────────────────────────────────────────────

#[test]
fn capitalize_normal() {
    assert_eq!(capitalize("claude"), "Claude");
}

#[test]
fn capitalize_empty() {
    assert_eq!(capitalize(""), "");
}

#[test]
fn capitalize_already_upper() {
    assert_eq!(capitalize("Claude"), "Claude");
}

#[test]
fn capitalize_single_char() {
    assert_eq!(capitalize("c"), "C");
}

#[test]
fn capitalize_multibyte() {
    assert_eq!(capitalize("über"), "Über");
}

// ── pricing / run summary ──────────────────────────────────────

#[test]
fn model_price_matches_aliases_and_ids() {
    assert_eq!(model_price("opus"), Some((4.0, 20.0)));
    assert_eq!(model_price("claude-opus-4-8"), Some((5.0, 25.0)));
    assert_eq!(model_price("sonnet"), Some((2.0, 10.0)));
    assert_eq!(model_price("gemini-2.5-flash"), Some((0.30, 2.50)));
    // Specific-before-broad: the mini variant must not match plain gpt-4.1.
    assert_eq!(model_price("gpt-4.1-mini"), Some((0.40, 1.60)));
    assert_eq!(model_price("gpt-4.1"), Some((2.0, 8.0)));
    assert_eq!(model_price("some-unknown-model"), None);
    assert_eq!(model_price(""), None);
}

#[test]
fn estimate_cost_computes_from_tokens() {
    // 1M input + 1M output on opus = 4 + 20 = 24.
    let c = estimate_cost("opus", 1_000_000, 1_000_000, 0, 0).unwrap();
    assert!((c - 24.0).abs() < 1e-9);
    assert!(estimate_cost("unknown", 100, 100, 0, 0).is_none());
}

#[test]
fn estimate_cost_partitions_logical_input_at_cache_rates() {
    // Observed Full Review usage: 8.265M logical input already contains
    // 7.574M cache reads. At GPT-5.6-sol base-tier rates this is ~$10.04,
    // rather than charging the full logical total at the $5 fresh rate.
    let cost = estimate_cost("gpt-5.6-sol", 8_265_469, 93_252, 7_573_504, 0).unwrap();
    assert!((cost - 10.044_137).abs() < 1e-9);
}

#[test]
fn format_cost_precision() {
    assert_eq!(format_cost(2.5), "$2.50");
    assert_eq!(format_cost(0.0123), "$0.0123");
}

#[test]
fn provider_api_mode_follows_explicit_access_modes() {
    let mut s = Settings::default();
    assert!(!provider_in_api_mode(&s, "claude"));
    assert!(provider_in_api_mode(&s, "local"));
    s.anthropic_api_key = "sk-x".into();
    assert!(!provider_in_api_mode(&s, "claude"));
    s.claude_access_mode = "api".into();
    assert!(provider_in_api_mode(&s, "claude"));
    assert!(provider_in_api_mode(&s, "")); // empty provider = Anthropic

    // Google subscription dispatch is disabled; Antigravity is always API.
    assert!(provider_in_api_mode(&s, "antigravity"));
}

#[test]
fn native_api_saved_calls_and_legacy_outputs_have_api_billing() {
    use crate::connections::ConnectionId;
    for records in [false, true] {
        for (connection, mode, billed) in [
            (ConnectionId::ClaudeCode, "subscription", false),
            (ConnectionId::ClaudeCodeApi, "code_api", true),
            (ConnectionId::AnthropicApi, "api", true),
        ] {
            let settings = Settings {
                claude_access_mode: mode.into(),
                ..Default::default()
            };
            let mut output = metric_output("Review", "sonnet", "claude", 1, 1000, 100);
            if records {
                output.calls = vec![crate::models::StepCallRecord {
                    connection: Some(connection),
                    provider: "claude".into(),
                    model: "sonnet".into(),
                    model_transport: connection.legacy_transport().into(),
                    input_tokens: 1000,
                    output_tokens: 100,
                    ..Default::default()
                }];
            }
            let (cost, unknown) = super::summary::api_cost_of(&output, &settings);
            assert_eq!(cost > 0.0, billed, "{mode}, records={records}");
            assert_eq!(unknown, 0);
            let summary = render_run_summary(&report_with(vec![output]), &settings).unwrap();
            assert_eq!(
                summary.contains("amount charged to the subscription"),
                !billed
            );
        }
    }
}

fn metric_output(
    label: &str,
    model: &str,
    provider: &str,
    secs: u64,
    tin: u64,
    tout: u64,
) -> crate::models::StepOutput {
    crate::models::StepOutput {
        step_id: label.into(),
        step_label: label.into(),
        phase: "parallel".into(),
        provider: provider.into(),
        agent: provider.into(),
        raw_text: String::new(),
        duration_secs: secs,
        input_tokens: tin,
        output_tokens: tout,
        model: model.into(),
        ..Default::default()
    }
}

fn report_with(outputs: Vec<crate::models::StepOutput>) -> PipelineReport {
    PipelineReport {
        orientation: serde_json::json!({}),
        step_outputs: outputs,
        stage_usage: Vec::new(),
        failed_steps: vec![],
        products: Default::default(),
        quality: Default::default(),
        referee_reports: vec![],
        editor: None,
        report_date: chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
        paper_hash: "hash".into(),
    }
}

#[test]
fn failed_synthesis_is_not_replaced_by_a_parallel_analysis() {
    let mut parallel = metric_output("Technical", "opus", "claude", 0, 0, 0);
    parallel.raw_text = "This is one specialist analysis.".to_string();
    let mut report = report_with(vec![parallel]);
    report.failed_steps.push(crate::models::StepFailure {
        step_id: "synthesis".to_string(),
        step_label: "Consolidate issues".to_string(),
        phase: "sequential".to_string(),
        error: "response contained an apparent refusal".to_string(),
        ..Default::default()
    });

    let markdown = render_markdown(
        &report,
        "Paper Review",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    );
    assert!(markdown.contains("## Final report unavailable"));
    assert!(markdown.contains("has not"));
    assert!(!markdown.contains("This is one specialist analysis."));
}

#[test]
fn empty_published_findings_render_as_a_human_result_not_raw_json() {
    let mut output = metric_output("Validate", "opus", "claude", 0, 0, 0);
    output.phase = "sequential".into();
    output.raw_text = r#"{"findings":[]}"#.into();
    let mut report = report_with(vec![output]);
    report.products = crate::models::RunProducts {
        schema_version: 1,
        primary_step_id: "Validate".into(),
        findings: Some(crate::models::FindingSet {
            schema_version: 1,
            source_step_id: "Validate".into(),
            source_step_label: "Validate".into(),
            taxonomy: Vec::new(),
            paper_review: None,
            by_importance: false,
            findings: Vec::new(),
        }),
        validation_dispositions: Vec::new(),
        named: Vec::new(),
        ..Default::default()
    };

    let markdown = render_markdown(
        &report,
        "Paper Review",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    );
    assert!(markdown.contains("No findings."));
    assert!(!markdown.contains(r#"{"findings":[]}"#));
}

#[test]
fn a_separate_findings_product_does_not_replace_the_primary_report() {
    let mut findings_output = metric_output("findings", "opus", "claude", 0, 0, 0);
    findings_output.phase = "sequential".into();
    findings_output.raw_text = r#"{"findings":[{"id":"finding","title":"Finding","category":"Review","body":"Details","evidence":[]}]}"#.into();
    let mut primary_output = metric_output("primary", "opus", "claude", 0, 0, 0);
    primary_output.phase = "sequential".into();
    primary_output.raw_text = "# Main result\n\nNarrative report.".into();
    let mut report = report_with(vec![findings_output, primary_output]);
    report.products = crate::models::RunProducts {
        schema_version: 1,
        primary_step_id: "primary".into(),
        findings: Some(crate::models::FindingSet {
            schema_version: 1,
            source_step_id: "findings".into(),
            source_step_label: "Findings".into(),
            taxonomy: Vec::new(),
            paper_review: None,
            by_importance: false,
            findings: vec![crate::models::Finding {
                id: "finding".into(),
                title: "Finding".into(),
                category: "Review".into(),
                body: "Details".into(),
                ..Default::default()
            }],
        }),
        validation_dispositions: Vec::new(),
        named: Vec::new(),
        ..Default::default()
    };

    let markdown = render_markdown(
        &report,
        "Paper Review",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    );
    assert!(markdown.contains("Narrative report."));
    assert!(!markdown.contains("**#1. Finding**"));
}

#[test]
fn run_summary_absent_without_metrics() {
    let report = report_with(vec![metric_output("Step", "opus", "claude", 0, 0, 0)]);
    assert!(render_run_summary(&report, &Settings::default()).is_none());
}

#[test]
fn run_summary_labels_api_and_cli_cost_estimates() {
    let report = report_with(vec![metric_output(
        "Technical",
        "opus",
        "claude",
        90,
        500_000,
        100_000,
    )]);

    // Subscription mode: tokens are shown with an API-equivalent cost,
    // explicitly distinguished from an amount charged to the plan.
    let sub = render_run_summary(&report, &Settings::default()).unwrap();
    assert!(sub.contains("Run summary"));
    assert!(sub.contains("Technical"));
    assert!(sub.contains("500.0k logical in = 500.0k fresh · 100.0k out"));
    assert!(sub.contains("1m 30s"));
    assert!(sub.contains("$4.00"));
    assert!(sub.contains("API-equivalent list-price estimate"));

    // API mode: cost estimated (0.5*4 + 0.1*20 = 2 + 2 = 4.00).
    let s = Settings {
        anthropic_api_key: "sk-x".into(),
        claude_access_mode: "api".into(),
        ..Default::default()
    };
    let api = render_run_summary(&report, &s).unwrap();
    assert!(api.contains("$4.00"));
    assert!(api.contains("API-billed calls"));
}

#[test]
fn run_summary_distinguishes_cached_and_warmed_input() {
    let mut output = metric_output(
        "Technical",
        "claude-sonnet-4-6",
        "claude",
        30,
        50_000,
        2_000,
    );
    output.cached_input_tokens = 40_000;
    output.cache_write_input_tokens = 8_000;
    output.model_round_trips = 6;
    output.tool_calls = crate::models::ToolCallCounts {
        text_file: 2,
        image: 1,
        web: 3,
        ..Default::default()
    };
    let summary = render_run_summary(&report_with(vec![output]), &Settings::default()).unwrap();
    assert!(summary.contains(
        "50.0k logical in = 2.0k fresh + 40.0k cache read + 8.0k cache write · 2.0k out"
    ));
    assert!(summary.contains("6 model rounds · 6 tools (2 text/file, 1 image, 3 web)"));
    assert!(summary.contains("only when the provider or CLI reports them"));
    assert!(summary.contains("Cache reads are discounted, not free"));
    assert!(summary.contains("$0.0780"));
}

fn config_without_declared_products() -> crate::pipeline_config::PipelineConfig {
    crate::pipeline_config::PipelineConfig {
        steps: Vec::new(),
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

#[test]
fn undeclared_primary_never_promotes_a_parallel_reviewer_over_a_failed_final_step() {
    let mut parallel = metric_output("Technical", "opus", "claude", 0, 0, 0);
    parallel.step_id = "technical".to_string();
    parallel.phase = "parallel".to_string();
    parallel.raw_text = r#"{"findings": [], "summary": "One reviewer's analysis."}"#.to_string();
    let config = config_without_declared_products();

    let products = crate::findings::build_run_products(&config, std::slice::from_ref(&parallel));
    assert!(products.primary_step_id.is_empty());
    assert!(products.findings.is_none());

    let mut report = report_with(vec![parallel.clone()]);
    report.products = products;
    report.failed_steps.push(crate::models::StepFailure {
        step_id: "synthesis".to_string(),
        step_label: "Consolidate issues".to_string(),
        phase: "sequential".to_string(),
        error: "failed".to_string(),
        ..Default::default()
    });
    let markdown = render_markdown(
        &report,
        "Paper Review",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    );
    assert!(markdown.contains("Final report unavailable"), "{markdown}");
    assert!(!markdown.contains("One reviewer's analysis."));
}

#[test]
fn a_workflow_with_only_parallel_steps_still_reports_its_last_output() {
    let mut parallel = metric_output("Technical", "opus", "claude", 0, 0, 0);
    parallel.phase = "parallel".to_string();
    parallel.raw_text = "The only analysis.".to_string();
    let config = config_without_declared_products();
    let products = crate::findings::build_run_products(&config, std::slice::from_ref(&parallel));

    let mut report = report_with(vec![parallel]);
    report.products = products;
    let markdown = render_markdown(
        &report,
        "Paper Review",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    );
    assert!(markdown.contains("The only analysis."), "{markdown}");
}

fn report_opening_with(opening: &str, schema_version: u32) -> String {
    let mut output = metric_output("Final", "opus", "claude", 0, 0, 0);
    output.phase = "sequential".to_string();
    output.raw_text = format!("{opening}\n\n## Details\n\nMore.");
    let mut report = report_with(vec![output]);
    report.quality.schema_version = schema_version;
    render_markdown(
        &report,
        "Paper Review",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    )
}

#[test]
fn a_current_report_keeps_an_opening_paragraph_that_sounds_like_narration() {
    for opening in [
        "Looking at the proof, the bound fails.",
        "Here are the three main concerns.",
        "After reading the appendix, the sample differs.",
    ] {
        let markdown = report_opening_with(opening, 1);
        assert!(markdown.contains(opening), "{markdown}");
    }
}

#[test]
fn a_legacy_report_still_loses_its_narrated_preamble() {
    let markdown = report_opening_with("Let me compile the report.", 0);
    assert!(!markdown.contains("Let me compile"), "{markdown}");
    assert!(markdown.contains("## Details"));
}

#[test]
fn report_math_survives_schema_decode_and_assembly() {
    let body = r"The slope $\kappa_w = c\lambda_w(1-\beta)$ costs \$5.";
    let json = serde_json::json!({"content": body}).to_string();
    let decoded = extract_text_artifact(&json).unwrap();
    assert_eq!(normalize_math_delimiters(&decoded), body);
    for contract in [
        structured_output_format(None),
        text_artifact_output_format(None, "Markdown report"),
    ] {
        assert!(contract.contains("use `$...$` for inline mathematics"));
        assert!(contract.contains("decoded Markdown"));
        assert!(contract.contains("verbatim evidence quotations"));
    }
}

#[test]
fn only_a_refusal_that_opens_the_report_is_rejected() {
    let nonce = "abc123";
    let (start, end) = report_markers(nonce);
    let wrap = |text: &str| format!("{start}\n{text}\n{end}");
    for refusal in [
        "# Response\n\nI'm unable to provide the requested report.",
        "I'm sorry, but I can't help with that.",
        "**I cannot complete this review.**",
        "Unfortunately, I cannot complete the review of this paper.",
    ] {
        assert!(
            extract_report_envelope(&wrap(refusal), nonce).is_err(),
            "{refusal}"
        );
    }
    for content in [
        "The paper quotes a model that said \"I cannot help with that request\" in its first study.",
        "# Report\n\n> I cannot comply with this request.\n\nThe authors document this refusal pattern.",
        "I cannot complete the review of Appendix C because it was not supplied. The main text is sound.",
        "The references check out. However, I cannot complete the review of the supplement.",
    ] {
        assert!(
            extract_report_envelope(&wrap(content), nonce).is_ok(),
            "{content}"
        );
    }
}

#[test]
fn run_summary_lists_planning_calls_before_the_steps_and_in_the_total() {
    let mut report = report_with(vec![metric_output(
        "Technical",
        "gpt-6.3-astra",
        "codex",
        90,
        500_000,
        1_000,
    )]);
    report.stage_usage = vec![crate::models::StageUsage {
        stage: "orienting".into(),
        label: "Choosing reviewers".into(),
        duration_secs: 73,
        calls: vec![crate::models::StepCallRecord {
            provider: "codex".into(),
            model: "gpt-6.3-astra".into(),
            model_transport: "cli".into(),
            input_tokens: 200_000,
            output_tokens: 7_000,
            ..Default::default()
        }],
    }];
    let summary = render_run_summary(&report, &Settings::default()).unwrap();
    let planning = summary.find("| Choosing reviewers | Codex · gpt-6.3-astra | 1m 13s |");
    let step = summary.find("| Technical |");
    assert!(planning.is_some(), "{summary}");
    assert!(planning < step, "{summary}");
    assert!(
        summary.contains("**700.0k logical in = 700.0k fresh · 8.0k out**"),
        "{summary}"
    );
}

#[test]
fn a_report_is_titled_with_its_workflow() {
    let mut output = metric_output("Final", "opus", "claude", 0, 0, 0);
    output.phase = "sequential".to_string();
    output.raw_text = "Text.".to_string();
    let report = report_with(vec![output]);
    for (workflow, title) in [
        ("Grant Proposal Review", "# Grant Proposal Review\n"),
        ("My\n# *draft* [v2]", "# My \\# \\*draft\\* \\[v2\\]\n"),
        ("  ", "# Review\n"),
    ] {
        let markdown = render_markdown(
            &report,
            workflow,
            None,
            Duration::from_secs(1),
            &Settings::default(),
        );
        assert!(markdown.starts_with(title), "{markdown}");
    }
}

#[test]
fn a_main_step_that_answers_in_fields_is_reported_as_text() {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    let id = config.outputs.primary_step.clone();
    config.outputs.findings_step.clear();
    let step = config.steps.iter_mut().find(|step| step.id == id).unwrap();
    step.output_schema = Some(serde_json::json!({
        "type": "object", "required": ["verdict", "checks"],
        "properties": {
            "verdict": {"type": "string"},
            "checks": {"type": "array", "items": {"type": "object",
                "required": ["name", "met"],
                "properties": {"name": {"type": "string"}, "met": {"type": "boolean"}}}}
        }
    }));
    let mut output = metric_output(&id, "opus", "claude", 0, 0, 0);
    output.phase = "sequential".to_string();
    output.structured_json = true;
    output.raw_text = r#"{"checks":[{"met":true,"name":"Data"}],"verdict":"Ready"}"#.to_string();
    let outputs = vec![output];

    let mut report = report_with(outputs.clone());
    report.products = crate::findings::build_run_products(&config, &outputs);
    // Resume compares each step's saved output with its receipt.
    assert!(report.step_outputs[0].rendered_markdown.is_none());
    let markdown = render_markdown(
        &report,
        "Checklist",
        None,
        Duration::from_secs(1),
        &Settings::default(),
    );
    assert!(
        markdown.contains(
            "**Verdict:** Ready\n\n## Checks\n\n| Name | Met |\n| --- | --- |\n| Data | Yes |"
        ),
        "{markdown}"
    );
    assert!(!markdown.contains(r#""met""#), "{markdown}");
}
