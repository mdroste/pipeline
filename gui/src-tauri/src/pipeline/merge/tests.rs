use super::task::failed_merge_records;
use super::*;
use crate::pipeline::provenance::{call_record, CallFacts};

fn output(id: &str, merge_group: &str) -> StepOutput {
    StepOutput {
        step_id: id.to_string(),
        merge_group: merge_group.to_string(),
        ..Default::default()
    }
}

/// Panics in the merge task itself, past every provider-call boundary.
struct PanicsWhenAMergeStarts;

impl crate::emit::Events for PanicsWhenAMergeStarts {
    fn emit_event(
        &self,
        event: &str,
        payload: serde_json::Value,
    ) -> Result<(), crate::emit::EmitError> {
        assert!(!(event == "pipeline:pass" && payload["status"] == "running"));
        Ok(())
    }
}

#[tokio::test]
async fn a_panicked_merge_falls_back_to_that_groups_agent_outputs() {
    let agent_output = |id: &str, agent: &str, text: &str| StepOutput {
        step_id: id.to_string(),
        step_label: "Review".to_string(),
        merge_group: "review".to_string(),
        agent: agent.to_string(),
        raw_text: text.to_string(),
        ..Default::default()
    };
    let app: crate::emit::EventBus = Arc::new(PanicsWhenAMergeStarts);
    let run = crate::run_scope::ActiveScope::begin("merge-panic-test");
    let merged = crate::run_scope::scoped(run.scope().clone(), async {
        merge_step_outputs(
            &app,
            &[
                agent_output("review/claude", "claude", "first analysis"),
                agent_output("review/codex", "codex", "second analysis"),
                output("summary", ""),
            ],
            &MergeConfig {
                prompt: "{topic} {agent_reports}".to_string(),
                ..Default::default()
            },
            &Arc::new(Semaphore::new(1)),
            None,
            &crate::settings::Settings::default(),
            &BTreeMap::new(),
            None,
        )
        .await
    })
    .await
    .unwrap()
    .outputs;

    assert_eq!(merged.len(), 2);
    assert_eq!(merged[0].step_id, "review");
    assert!(merged[0].raw_text.contains("first analysis"));
    assert!(merged[0].raw_text.contains("second analysis"));
    assert_eq!(merged[1].step_id, "summary");
}

async fn merged_by(
    replies: &[serde_json::Value],
    schema: Option<serde_json::Value>,
) -> (Vec<StepOutput>, Vec<serde_json::Value>) {
    merged_with_journal(replies, schema, None).await
}

async fn merged_with_journal(
    replies: &[serde_json::Value],
    schema: Option<serde_json::Value>,
    root: Option<&str>,
) -> (Vec<StepOutput>, Vec<serde_json::Value>) {
    let replies = replies
        .iter()
        .map(|content| {
            let body = serde_json::json!({
                "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":content.to_string()}}],
                "usage":{"prompt_tokens":6,"completion_tokens":3}
            });
            (200, body)
        })
        .collect();
    let (url, server) = crate::pipeline::api_common::web_tests::server(replies).await;
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_retries: 1,
        ..Default::default()
    };
    let unit = |agent: &str| StepOutput {
        step_id: format!("claims/{agent}"),
        step_label: "Claims".into(),
        merge_group: "claims".into(),
        agent: agent.into(),
        raw_text: format!("{agent} analysis"),
        ..Default::default()
    };
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let run = crate::run_scope::ActiveScope::begin("merge-retry-test");
    let merged = crate::run_scope::scoped(
        run.scope().clone(),
        merge_step_outputs(
            &app,
            &[unit("claude"), unit("codex")],
            &MergeConfig {
                prompt: "{topic} {agent_reports}".into(),
                agents: vec!["local".into()],
                ..Default::default()
            },
            &Arc::new(Semaphore::new(1)),
            root,
            &settings,
            &schema
                .map(|schema| BTreeMap::from([("claims".to_string(), schema)]))
                .unwrap_or_default(),
            None,
        ),
    )
    .await
    .unwrap();
    (merged.outputs, server.await.unwrap())
}

#[tokio::test]
async fn a_refused_merge_is_corrected_before_its_reports_are_kept_apart() {
    let schema = serde_json::json!({"type":"object","required":["findings"],
        "properties":{"findings":{"type":"array","items":{"type":"string"}}}});
    let wrong = serde_json::json!({"findings":"one"});
    let right = serde_json::json!({"findings":["one"]});
    let (merged, requests) = merged_by(&[wrong.clone(), right.clone()], Some(schema.clone())).await;
    let roles = |output: &StepOutput| -> Vec<String> {
        output.calls.iter().map(|call| call.role.clone()).collect()
    };
    assert_eq!(merged.len(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&merged[0].raw_text).unwrap(),
        right
    );
    assert!(merged[0].coverage_note.is_none());
    assert_eq!(roles(&merged[0])[2..], ["failed_merge", "merge"]);
    assert_eq!(merged[0].output_tokens, 6, "both tries were paid for");
    assert!(!requests[0].to_string().contains("RETRY NOTICE"));
    assert!(requests[1].to_string().contains("RETRY NOTICE"));

    let (merged, requests) = merged_by(&[wrong.clone(), wrong], Some(schema)).await;
    assert_eq!(requests.len(), 2, "one retry, as Settings say");
    assert_eq!(roles(&merged[0])[2..], ["failed_merge", "failed_merge"]);
    assert!(merged[0].raw_text.contains("claude analysis"));
    assert!(merged[0].raw_text.contains("codex analysis"));
    assert!(merged[0]
        .coverage_note
        .as_deref()
        .unwrap()
        .contains("'Claims' could not be combined"));
}

#[test]
fn a_failed_merge_keeps_the_usage_limit_fallback_calls_usage() {
    let usage = |input_tokens, output_tokens| crate::models::CallUsage {
        input_tokens,
        output_tokens,
        ..Default::default()
    };
    let resolution = crate::model_catalog::ResolvedModel {
        connection: None,
        selection: crate::settings::ModelSelection::Automatic,
        command_model: None,
        resolved_model: "fixture-model".into(),
        transport: "cli".into(),
        source: "account".into(),
        catalog_updated_at: "fixture-version".into(),
        supported_efforts: vec![],
    };
    let primary = call_record(
        CallFacts {
            role: "usage_limit_primary_merge",
            provider: "claude",
            agent: "claude",
            resolution: &resolution,
            reported_model: None,
            effort: "",
        },
        3,
        usage(100, 10),
    );
    let fallback = super::super::call::UsageLimitFallback {
        provider: "api_openai".into(),
        resolution: resolution.clone(),
        effort: String::new(),
        reported_model: None,
        primary_usage: usage(100, 10),
        primary_duration_secs: 3,
        fallback_usage: usage(2_000, 400),
        fallback_duration_secs: 40,
    };
    let records = failed_merge_records(primary.clone(), Some(&fallback));
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].role, "failed_merge");
    assert_eq!(records[1].role, "failed_fallback_merge");
    let input: u64 = records.iter().map(|record| record.input_tokens).sum();
    let output: u64 = records.iter().map(|record| record.output_tokens).sum();
    let seconds: u64 = records.iter().map(|record| record.duration_secs).sum();
    assert_eq!((input, output, seconds), (2_100, 410, 43));
    assert_eq!(failed_merge_records(primary, None).len(), 1);
}

#[tokio::test]
async fn a_merge_response_is_journaled_with_the_final_decision() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_str().unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let open = |group: &'static str| async move {
        OpenMergeResponse {
            merge_group: group.to_string(),
            capture: super::super::response_journal::capture(
                Some(root),
                &format!("merge/{group}"),
                1,
                "terminal",
                "{\"findings\":[]}",
            )
            .await
            .unwrap()
            .unwrap(),
            accepted: "Validated.",
        }
    };
    let journal = |group: &str| {
        let prefix = format!("merge-{group}--");
        std::fs::read_dir(folder.path().join("agent-responses"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.starts_with(&prefix))
            .collect::<Vec<_>>()
    };
    let responses = vec![open("kept").await, open("lineage").await];
    let rejected = HashMap::from([("lineage".to_string(), "Dropped finding a".to_string())]);
    close_merge_responses(&app, responses, &rejected, None).await;
    assert!(journal("kept")[0].ends_with("-accepted.md"));
    assert!(journal("lineage")[0].ends_with("-rejected-schema.md"));

    close_merge_responses(
        &app,
        vec![open("over").await],
        &rejected,
        Some("Over the limit"),
    )
    .await;
    assert!(journal("over")[0].ends_with("-ignored.md"));
    assert_eq!(journal("over").len(), 1, "the open capture is retired");
}

#[test]
fn slash_ids_do_not_imply_agent_merging() {
    let outputs = [output("review/file_a", ""), output("review/file_b", "")];
    let groups = group_outputs(&outputs);
    assert_eq!(groups.len(), 2);
    assert!(groups.iter().all(|(_, group)| group.len() == 1));
}

#[test]
fn agent_outputs_merge_only_within_their_item() {
    let outputs = [
        output("review/a/claude", "review/a"),
        output("review/a/antigravity", "review/a"),
        output("review/b/claude", "review/b"),
        output("review/b/antigravity", "review/b"),
    ];
    let groups = group_outputs(&outputs);
    assert_eq!(groups.len(), 2);
    assert_eq!(groups[0].0, "review/a");
    assert_eq!(groups[1].0, "review/b");
    assert!(groups.iter().all(|(_, group)| group.len() == 2));
}

#[tokio::test]
async fn journal_failure_keeps_both_inputs_without_retrying_the_merge() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("agent-responses"), "blocked").unwrap();
    let schema = serde_json::json!({"type":"object","required":["findings"],
        "properties":{"findings":{"type":"array","items":{"type":"string"}}}});
    let (merged, requests) = merged_with_journal(
        &[serde_json::json!({"findings":["unrecorded"]})],
        Some(schema),
        dir.path().to_str(),
    )
    .await;
    assert_eq!(requests.len(), 1);
    assert_eq!(merged.len(), 1);
    let output = &merged[0];
    assert!(output.raw_text.contains("claude analysis"));
    assert!(output.raw_text.contains("codex analysis"));
    assert!(!output.raw_text.contains("unrecorded"));
    assert!(output.coverage_note.is_some());
    assert_eq!(output.output_tokens, 3);
    assert_eq!(output.calls.last().unwrap().role, "failed_merge");
}

#[tokio::test]
async fn a_late_prompt_overflow_waits_for_admission_and_keeps_earlier_merges() {
    let dir = tempfile::tempdir().unwrap();
    let body = serde_json::json!({
        "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"{\"findings\":[\"saved\"]}"}}],
        "usage":{"prompt_tokens":6,"completion_tokens":3}
    });
    let (url, server) = crate::pipeline::api_common::web_tests::server(vec![(200, body)]).await;
    let settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        local_base_url: url,
        local_model: "fixture".into(),
        max_retries: 0,
        ..Default::default()
    };
    let mut outputs = vec![
        output("a/first", "a"),
        output("a/second", "a"),
        output("b/first", "b"),
        output("b/second", "b"),
    ];
    outputs[2].raw_text = "x".repeat(crate::safety::MAX_EXPANDED_PROMPT_BYTES);
    outputs[3].raw_text = "last report".into();
    let config = MergeConfig {
        prompt: "{topic} {agent_reports}".into(),
        agents: vec!["local".into()],
        ..Default::default()
    };
    let schemas = BTreeMap::from([(
        "a".to_string(),
        serde_json::json!({"type":"object","required":["findings"],
        "properties":{"findings":{"type":"array","items":{"type":"string"}}}}),
    )]);
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let run = crate::run_scope::ActiveScope::begin("merge-limit-test");
    let workers = Arc::new(Semaphore::new(0));
    let mut future = std::pin::pin!(crate::run_scope::scoped(
        run.scope().clone(),
        merge_step_outputs(
            &app,
            &outputs,
            &config,
            &workers,
            dir.path().to_str(),
            &settings,
            &schemas,
            None
        )
    ));
    // Without a slot, even the bad group's oversized prompt remains unbuilt.
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(10), &mut future)
            .await
            .is_err()
    );
    workers.add_permits(1);
    let merged = future.await.unwrap();
    assert_eq!(merged.outputs.len(), 2);
    assert!(merged.outputs[0].raw_text.contains("saved"));
    assert_eq!(merged.outputs[0].output_tokens, 3);
    assert!(merged.outputs[1].raw_text.contains("last report"));
    assert_eq!(merged.responses.len(), 1);
    close_merge_responses(&app, merged.responses, &HashMap::new(), None).await;
    assert_eq!(server.await.unwrap().len(), 1);
    assert_eq!(workers.available_permits(), 1);
}
