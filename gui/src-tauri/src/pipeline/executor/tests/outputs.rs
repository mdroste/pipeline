//! Outputs regression coverage.

use super::*;

#[test]
fn non_conforming_merge_falls_back_to_first_unit_output() {
    let mut step = make_step("s", Phase::Parallel);
    step.output_schema = Some(serde_json::json!({"type": "object", "required": ["issues"]}));
    let units = vec![
        schema_unit("claude", "{\"issues\": []}"),
        schema_unit("codex", "{\"issues\": [1]}"),
    ];
    let mut merged = vec![merge_output("A narrative merge, not issues JSON.")];
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    enforce_merge_output_schemas(&bus, &[&step], &units, &[], &mut merged);
    assert_eq!(merged[0].raw_text, "{\"issues\": []}");
    assert_eq!(merged[0].agent, "claude");
    assert!(merged[0].calls.iter().any(|c| c.role == "failed_merge"));
    assert!(merged[0].calls.iter().all(|c| c.role != "merge"));
    // The second model's report reaches the next steps too, as its own output.
    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].step_id, "s/claude");
    assert_eq!(merged[1].step_id, "s/codex");
    assert_eq!(merged[1].raw_text, "{\"issues\": [1]}");
    assert!(merged[1].calls.iter().all(|c| c.role != "failed_merge"));
    assert!(merged[0]
        .coverage_note
        .as_deref()
        .unwrap()
        .contains("could not be combined, so each one was used"));
}

#[test]
fn a_step_that_accounts_for_findings_gets_one_list_of_them() {
    let findings = serde_json::json!({"type": "object", "required": ["findings"]});
    let mut review = make_step("s", Phase::Parallel);
    review.output_schema = Some(findings.clone());
    let mut check = make_step("check", Phase::Sequential);
    check.output_schema = Some(findings);
    check.output_schema.as_mut().unwrap()[crate::pipeline::structured::PRESERVE_FINDINGS_KEY] =
        "s".into();
    let units = vec![
        schema_unit("claude", r#"{"findings":[{"id":"a"}]}"#),
        schema_unit("codex", r#"{"findings":[{"id":"a"},{"id":"b"}]}"#),
    ];
    let mut merged = vec![merge_output("Not JSON")];
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    enforce_merge_output_schemas(&bus, &[&review, &check], &units, &[], &mut merged);
    // Two lists would leave the check to answer for one it can't tell apart.
    assert_eq!(merged.len(), 1);
    assert_eq!(merged[0].step_id, "s");
    assert_eq!(merged[0].raw_text, units[0].raw_text);
    let kept = preserved_finding_ids("check", check.output_schema.as_ref(), &merged)
        .unwrap()
        .unwrap();
    assert_eq!(kept.len(), 1);

    // A note about the step's items joins the one about its reports.
    let notes = vec![("s".to_string(), "Read 2 of 9 files.".to_string())];
    super::super::run::record_coverage_notes(&mut merged, notes);
    let note = merged[0].coverage_note.as_deref().unwrap();
    assert!(note.contains("only the first one was used"), "{note}");
    assert!(note.contains("Read 2 of 9 files."), "{note}");
}

#[test]
fn banner_fallback_for_schema_step_is_replaced_by_first_unit() {
    let mut step = make_step("s", Phase::Parallel);
    step.output_schema = Some(serde_json::json!({"type": "object", "required": ["issues"]}));
    let units = vec![
        schema_unit("claude", "{\"issues\": []}"),
        schema_unit("codex", "{\"issues\": [1]}"),
    ];
    // merge.rs's merge-failure fallback: a banner plus concatenated unit
    // outputs (which contain extractable JSON) and no successful merge call.
    let mut banner = merge_output(
        "> **Note**: Multi-agent merge failed. Showing individual agent outputs.\n\n{\"issues\": []}\n\n---\n\n{\"issues\": [1]}",
    );
    banner.calls[1].role = "failed_merge".into();
    let mut merged = vec![banner];
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    enforce_merge_output_schemas(&bus, &[&step], &units, &[], &mut merged);
    assert_eq!(merged[0].raw_text, "{\"issues\": []}");
    assert_eq!(merged[0].agent, "claude");
}

#[test]
fn conforming_merge_and_schemaless_step_are_untouched() {
    let mut schema_step = make_step("s", Phase::Parallel);
    schema_step.output_schema = Some(serde_json::json!({"type": "object", "required": ["issues"]}));
    let plain_step = make_step("p", Phase::Parallel);
    let units = vec![
        schema_unit("claude", "{\"issues\": []}"),
        StepOutput {
            step_id: "p/claude".into(),
            merge_group: "p".into(),
            agent: "claude".into(),
            raw_text: "plain unit".into(),
            ..Default::default()
        },
    ];
    let mut plain_merge = merge_output("Narrative merge of a schemaless step.");
    plain_merge.step_id = "p".into();
    let mut merged = vec![merge_output("{\"issues\": [1, 2]}"), plain_merge];
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    enforce_merge_output_schemas(&bus, &[&schema_step, &plain_step], &units, &[], &mut merged);
    assert_eq!(merged[0].raw_text, "{\"issues\": [1, 2]}");
    assert!(merged[0].calls.iter().any(|c| c.role == "merge"));
    assert_eq!(merged[1].raw_text, "Narrative merge of a schemaless step.");
}

#[test]
fn fallback_records_partition_usage_without_changing_effective_provenance() {
    use crate::model_catalog::ResolvedModel;
    use crate::models::CallUsage;
    use crate::pipeline::call::UsageLimitFallback;
    use crate::settings::ModelSelection;
    let resolution = |model: &str| ResolvedModel {
        connection: None,
        selection: ModelSelection::Pinned {
            model: model.into(),
        },
        command_model: Some(model.into()),
        resolved_model: model.into(),
        transport: "api".into(),
        source: "test-catalog".into(),
        catalog_updated_at: "fixture-version".into(),
        supported_efforts: vec![],
    };
    let primary = resolution("primary-model");
    let fallback_usage = CallUsage {
        peak_input_tokens: None,
        input_tokens: 11,
        output_tokens: 7,
        cached_input_tokens: 3,
        cache_write_input_tokens: 2,
        provider_attempts: 2,
        model_round_trips: 4,
        tool_calls: crate::models::ToolCallCounts {
            image: 2,
            web: 3,
            ..Default::default()
        },
    };
    let primary_usage = CallUsage {
        peak_input_tokens: None,
        input_tokens: 19,
        output_tokens: 5,
        cached_input_tokens: 4,
        cache_write_input_tokens: 1,
        provider_attempts: 3,
        model_round_trips: 6,
        tool_calls: crate::models::ToolCallCounts {
            text_file: 4,
            unknown: 1,
            ..Default::default()
        },
    };
    let mut usage = primary_usage;
    usage.add_usage(fallback_usage);
    let fallback = UsageLimitFallback {
        provider: "codex".into(),
        resolution: resolution("fallback-model"),
        effort: "high".into(),
        reported_model: None,
        primary_usage,
        primary_duration_secs: 13,
        fallback_usage,
        fallback_duration_secs: 17,
    };
    let output = step_output(
        "step/claude",
        "Step",
        "parallel",
        "claude",
        "reviewer",
        StepCallResult {
            text: "report".into(),
            rendered_markdown: None,
            duration_secs: 30,
            usage,
            attempt_count: 2,
            usage_limit_fallbacks: vec![fallback.clone()],
            effective_fallback: Some(fallback),
            reported_model: None,
        },
        &primary,
        "  ",
        false,
    );
    assert_eq!(output.provider, "codex");
    assert_eq!(output.model, "fallback-model");
    assert_eq!(output.attempt_count, 2); // Logical attempts differ from provider invocations.
    assert_eq!(
        output
            .calls
            .iter()
            .map(|call| call.role.as_str())
            .collect::<Vec<_>>(),
        vec!["usage_limit_primary", "usage_limit_fallback"]
    );
    assert_eq!(output.calls[0].agent, "reviewer");
    assert_eq!(output.calls[0].effort, "");
    assert_eq!(output.calls[0].duration_secs, 13);
    assert_eq!(output.calls[1].duration_secs, 17);
    let records = &output.calls;
    assert_eq!(
        records.iter().map(|call| call.input_tokens).sum::<u64>(),
        usage.input_tokens
    );
    assert_eq!(
        records.iter().map(|call| call.output_tokens).sum::<u64>(),
        usage.output_tokens
    );
    assert_eq!(
        records
            .iter()
            .map(|call| call.cached_input_tokens)
            .sum::<u64>(),
        usage.cached_input_tokens
    );
    assert_eq!(
        records
            .iter()
            .map(|call| call.cache_write_input_tokens)
            .sum::<u64>(),
        usage.cache_write_input_tokens
    );
    assert_eq!(
        records
            .iter()
            .map(|call| call.model_round_trips)
            .sum::<u64>(),
        usage.model_round_trips
    );
    assert_eq!(
        records
            .iter()
            .map(|call| u64::from(call.attempt_count))
            .sum::<u64>(),
        usage.provider_attempts
    );
    assert_eq!(records[0].tool_calls, primary_usage.tool_calls);
    assert_eq!(records[1].tool_calls, fallback_usage.tool_calls);
}

#[test]
fn successful_fallback_merge_is_retained_and_lineage_is_enforced() {
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let mut step = make_step("s", Phase::Parallel);
    step.output_schema = Some(
        serde_json::json!({"type":"object", "required":["findings"], crate::pipeline::structured::PRESERVE_FINDINGS_KEY:"source"}),
    );
    let upstream = vec![findings_output(
        "source",
        r#"{"findings":[{"id":"a"},{"id":"b"}]}"#,
    )];
    let units = vec![schema_unit(
        "claude",
        r#"{"findings":[{"id":"a"},{"id":"b"}]}"#,
    )];
    let mut valid = merge_output(r#"{"findings":[{"id":"b"}]}"#);
    valid.calls[1].role = "usage_limit_fallback_merge".into();
    let mut merged = vec![valid];
    let rejected = enforce_merge_output_schemas(&bus, &[&step], &units, &upstream, &mut merged);
    assert!(rejected.is_empty());
    assert_eq!(finding_ids(&merged[0].raw_text).unwrap(), ["b"]);
    assert!(merged[0]
        .calls
        .iter()
        .any(|c| c.role == "usage_limit_fallback_merge"));
    for invalid in [
        r#"{"findings":[{"id":"invented"}]}"#,
        r#"{"findings":[{"id":"b"},{"id":"a"}]}"#,
    ] {
        let mut merged = vec![merge_output(invalid)];
        let rejected = enforce_merge_output_schemas(&bus, &[&step], &units, &upstream, &mut merged);
        assert_eq!(merged[0].raw_text, units[0].raw_text);
        assert!(merged[0].calls.iter().any(|c| c.role == "failed_merge"));
        // Findings it was given need one verdict each.
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].step_id, "s");
        assert!(merged[0]
            .coverage_note
            .as_deref()
            .unwrap()
            .contains("only the first one was used"));
        // The merge response's journal entry is closed as rejected, not accepted.
        assert_eq!(rejected.keys().collect::<Vec<_>>(), ["s"]);
        assert!(!rejected["s"].is_empty());
    }
}

#[test]
fn fan_out_merges_are_checked_against_every_source_output() {
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let mut step = make_step("b", Phase::Parallel);
    step.output_schema = Some(
        serde_json::json!({"type":"object", "required":["findings"], crate::pipeline::structured::PRESERVE_FINDINGS_KEY:"a"}),
    );
    step.for_each = Some(crate::pipeline_config::ForEach {
        glob: String::new(),
        max: 1,
        artifact: Some(crate::pipeline_config::ForEachArtifact {
            step: "a".into(),
            pointer: "/findings".into(),
        }),
    });
    let upstream = vec![
        findings_output("a/x", r#"{"findings":[{"id":"x1"},{"id":"x2"}]}"#),
        findings_output("a/y", r#"{"findings":[{"id":"y1"}]}"#),
    ];
    let group = |item: &str, id: &str| {
        let unit = StepOutput {
            step_id: format!("b/{item}/claude"),
            merge_group: format!("b/{item}"),
            agent: "claude".into(),
            raw_text: format!(r#"{{"findings":[{{"id":"{id}"}}],"note":"unit"}}"#),
            ..Default::default()
        };
        let mut merged = merge_output(&format!(r#"{{"findings":[{{"id":"{id}"}}]}}"#));
        merged.step_id = format!("b/{item}");
        (unit, merged)
    };
    let (first_unit, first) = group("item_001", "x1");
    let (third_unit, third) = group("item_003", "y1");
    let units = vec![first_unit, third_unit];
    let mut merged = vec![first.clone(), third.clone()];
    enforce_merge_output_schemas(&bus, &[&step], &units, &upstream, &mut merged);
    assert_eq!(finding_ids(&merged[0].raw_text).unwrap(), ["x1"]);
    assert_eq!(finding_ids(&merged[1].raw_text).unwrap(), ["y1"]);
    assert!(merged
        .iter()
        .all(|output| output.calls.iter().all(|c| c.role != "failed_merge")));

    // A merge that swaps in another source finding is still refused.
    let (unit, mut wrong) = group("item_003", "x2");
    wrong.raw_text = r#"{"findings":[{"id":"x2"}]}"#.into();
    let mut merged = vec![wrong];
    enforce_merge_output_schemas(
        &bus,
        &[&step],
        std::slice::from_ref(&unit),
        &upstream,
        &mut merged,
    );
    assert_eq!(merged[0].raw_text, unit.raw_text);
    assert!(merged[0].calls.iter().any(|c| c.role == "failed_merge"));
}
