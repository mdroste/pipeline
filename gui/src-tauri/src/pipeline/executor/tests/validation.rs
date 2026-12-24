//! Validation with real step dispatch and a local, non-billable model fixture.
use super::*;
use crate::pipeline::executor::sequential::{run_sequential_step, SequentialArtifacts};
use crate::pipeline_config::StepArtifactPart;
use std::sync::Arc;

fn step() -> StepConfig {
    let mut step = crate::auto_review::legacy_paper_steps().pop().unwrap();
    step.agents = vec!["local".into()];
    step.context.include = vec![ArtifactSelector::Step {
        step: "auto_synthesis".into(),
        parts: vec![StepArtifactPart::Report],
        glob: String::new(),
    }];
    step
}

fn finding(n: usize) -> Value {
    json!({"id":format!("claim-{n}"),"rank":n,"title":"Test equation","severity":"high",
        "confidence":"high","verification_status":"unverified","reviewer_ids":["specialist"],
        "problem":"Sign","consequence":"Wrong slope","recommended_action":"Reverse sign",
        "evidence":[{"evidence_type":"document","verification_status":"unverified","page":n,"description":"Equation"}]})
}

fn synthesis(count: usize) -> StepOutput {
    StepOutput {
        step_id: "auto_synthesis".into(),
        raw_text:
            json!({"schema_version":2,"findings":(1..=count).map(finding).collect::<Vec<_>>(),
            "comment_dispositions":[{"comment_id":"outside-batch"}]})
            .to_string(),
        ..Default::default()
    }
}

#[test]
fn automatic_validation_batches_only_large_consolidations() {
    for step in [step(), crate::auto_review::quick_steps().pop().unwrap()] {
        let schema = super::super::outputs::effective_output_schema(&step).unwrap();
        for n in [0, 1, 8] {
            assert!(Plan::new(&step, schema.as_ref(), &[synthesis(n)])
                .unwrap()
                .is_none());
        }
        let plan = Plan::new(&step, schema.as_ref(), &[synthesis(40)])
            .unwrap()
            .unwrap();
        assert_eq!(plan.groups.len(), 5);
        assert!(plan.assemble(vec![]).is_err());
    }
    let mut custom = step();
    custom.id = "joint_validation".into();
    assert!(!batches_enabled(&custom));
}

#[test]
fn tool_limit_defers_group_comments_but_cancellation_still_stops_the_review() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let schema = crate::findings::review::group_schema();
    let fail = |error: &str| {
        handle_exhaustion(
            &app,
            Some(&schema),
            None,
            &[synthesis(2)],
            StepCallFailure {
                error: error.into(),
                spent: StepCallResult::default(),
            },
        )
    };
    assert!(fail("Pipeline cancelled").is_err());
    let deferred = fail(crate::pipeline::provider_error::TOOL_LIMIT_MARKER).unwrap();
    let result: Value = serde_json::from_str(&deferred.text).unwrap();
    assert_eq!(result["findings"], json!([]));
    let row = &result["comment_dispositions"][1];
    assert_eq!(row["comment_id"], "auto_synthesis:2");
    assert_eq!(row["disposition"], "deferred");
    assert!(row["reason"]
        .as_str()
        .unwrap()
        .contains("Test equation” against page 2"));
}

#[test]
fn only_a_terminal_tool_limit_defers_the_batch() {
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let schema = crate::findings::paper::schema(true);
    let expected = finding_lineage(&synthesis(2).raw_text).unwrap();
    let fail = |error: &str| {
        handle_exhaustion(
            &app,
            Some(&schema),
            Some(&expected),
            &[synthesis(2)],
            StepCallFailure {
                error: error.into(),
                spent: StepCallResult {
                    duration_secs: 17,
                    ..Default::default()
                },
            },
        )
    };
    for error in [
        "Pipeline cancelled",
        "[codex-outcome-unknown]",
        super::super::budget::BUDGET_STOP_PREFIX,
        "invalid schema",
    ] {
        assert!(fail(error).is_err());
    }
    let deferred = fail(crate::pipeline::provider_error::TOOL_LIMIT_MARKER).unwrap();
    assert_eq!(deferred.duration_secs, 17);
    let value: Value = serde_json::from_str(&deferred.text).unwrap();
    assert_eq!(value["findings"], json!([]));
    let rows = value["validation_dispositions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert!(rows[1]["reason"]
        .as_str()
        .unwrap()
        .contains("Test equation” against page 2"));
    assert!(rows
        .iter()
        .all(|r| r["disposition"] == "deferred_manual_review" && r["before_hash"].is_string()));
}

#[tokio::test]
async fn two_validation_calls_reset_the_reader_and_reassemble_ranked_decisions() {
    let mut replies = Vec::new();
    for range in [1..=8, 9..=10] {
        let mut part = empty_product(&crate::findings::paper::schema(true));
        part["topic_index"] = json!([]);
        for n in range {
            let (decision, reason) = if n == 4 {
                ("deferred_manual_review", "Inspect the sign on page 4.")
            } else {
                part["findings"].as_array_mut().unwrap().push(finding(n));
                part["topic_index"].as_array_mut().unwrap().push(
                    json!({"finding_id":format!("claim-{n}"),"topic":"Slope","short_title":"Sign"}),
                );
                ("retained", "Checked")
            };
            part["validation_dispositions"].as_array_mut().unwrap().push(json!({"finding_id":format!("claim-{n}"),"disposition":decision,"reason":reason}));
        }
        renumber(&mut part);
        // A missing file still charges one read. Each batch gets a fresh
        // allowance and a final request with tools turned off.
        replies.push((200,json!({"choices":[{"finish_reason":"tool_calls","message":{
            "role":"assistant","content":null,"tool_calls":[{"id":"read","type":"function",
            "function":{"name":"Read","arguments":json!({"file_path":"absent.txt"}).to_string()}}]}}]})));
        replies.push((200,json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":part.to_string()}}],
            "usage":{"prompt_tokens":5_000,"completion_tokens":3}})));
    }
    let (url, server) = crate::pipeline::api_common::web_tests::server(replies).await;
    let settings = crate::settings::Settings {
        local_base_url: url,
        local_model: "fixture".into(),
        max_retries: 0,
        review_validation_max_reads: 1,
        ..Default::default()
    };
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_str().unwrap();
    let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let scope = crate::run_scope::ActiveScope::begin("two-validation-batches");
    let result = crate::run_scope::scoped(scope.scope().clone(), async {
        let _guard = crate::settings::freeze_for_run(settings.clone());
        let artifacts = SequentialArtifacts {
            outputs: Arc::new(vec![synthesis(10)]),
            write_dir: Some(root.into()),
            orientation_path: String::new(),
            orientation_value: Value::Null,
            paper_text_path: String::new(),
            document_bundle_path: String::new(),
            source_path: String::new(),
            extra_inputs: Default::default(),
            extra_input_sources: Default::default(),
            context_cache_enabled: false,
            context_pool: Default::default(),
        };
        run_sequential_step(
            &app,
            &step(),
            artifacts,
            "",
            &Default::default(),
            Some(root),
            &settings,
            &Default::default(),
            None,
        )
        .await
    })
    .await
    .unwrap();
    assert_eq!(result.calls.len(), 2);
    assert_eq!(result.output_tokens, 6);
    assert_eq!(
        std::fs::read_dir(dir.path().join("agent-responses"))
            .unwrap()
            .count(),
        2
    );
    let product: Value = serde_json::from_str(&result.raw_text).unwrap();
    assert_eq!(product["findings"][7]["rank"], 8);
    assert_eq!(product["findings"][7]["id"], "claim-9");
    assert_eq!(product["topic_index"][8]["finding_id"], "claim-10");
    let decisions = product["validation_dispositions"].as_array().unwrap();
    assert_eq!(decisions.len(), 10);
    assert_eq!(decisions[3]["disposition"], "deferred_manual_review");
    assert_eq!(decisions[8]["before_hash"], decisions[8]["after_hash"]);
    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 4);
    for (index, pair) in requests.chunks_exact(2).enumerate() {
        let prompt = pair[0]["messages"].to_string();
        assert!(prompt.contains("deferred_manual_review") && prompt.contains("runs unattended"));
        assert!(!prompt.contains("outside-batch"));
        assert_eq!(prompt.contains("claim-8"), index == 0);
        assert_eq!(prompt.contains("claim-9"), index == 1);
        assert_eq!(pair[1]["tool_choice"], "none");
        let history = pair[1]["messages"].to_string();
        assert!(history.contains("File not found"), "{history}");
        assert!(!history.contains("Read limit reached"));
    }
}
