//! Recovery regression coverage.

use super::*;

#[test]
fn rerun_cache_preserves_every_output_for_a_base_step() {
    let outputs = vec![
        crate::models::StepOutput {
            step_id: "review/claude".into(),
            raw_text: "one".into(),
            ..Default::default()
        },
        crate::models::StepOutput {
            step_id: "review/antigravity".into(),
            raw_text: "two".into(),
            ..Default::default()
        },
    ];
    let cache = collect_preloaded_outputs(&outputs, &Default::default());
    assert_eq!(cache["review"].len(), 2);
}

#[test]
fn rerun_cache_invalidates_artifacts_when_the_output_contract_changes() {
    let mut config = empty_test_config();
    config.steps = vec![crate::pipeline_config::StepConfig {
        id: "review".into(),
        output_schema: Some(serde_json::json!({
            "type": "object",
            "required": ["verdict"],
            "properties": {"verdict": {"type": "string"}}
        })),
        ..Default::default()
    }];
    let markdown_parent = crate::models::StepOutput {
        step_id: "review".into(),
        raw_text: "# Old report".into(),
        structured_json: false,
        ..Default::default()
    };
    assert!(incompatible_reuse_ids(&config, &[markdown_parent]).contains("review"));

    let valid_json = crate::models::StepOutput {
        step_id: "review".into(),
        raw_text: r#"{"verdict":"accept"}"#.into(),
        structured_json: true,
        ..Default::default()
    };
    assert!(!incompatible_reuse_ids(&config, &[valid_json]).contains("review"));

    let invalid_json = crate::models::StepOutput {
        step_id: "review".into(),
        raw_text: r#"{"score":1}"#.into(),
        structured_json: true,
        ..Default::default()
    };
    assert!(incompatible_reuse_ids(&config, &[invalid_json]).contains("review"));
}

#[tokio::test]
async fn resume_reuses_a_pipeline_check_and_the_steps_that_read_it() {
    let folder = tempfile::tempdir().unwrap();
    let paper = folder.path().join("paper.txt");
    std::fs::write(
        &paper,
        "Body.\n\nReferences\n[1] Card, D. 1994. Minimum wages. AER.\n[2] Neumark, D. 2000. A comment. AER.\n[3] Autor, D. 2013. The China syndrome. AER.",
    )
    .unwrap();
    let mut config = empty_test_config();
    config.steps = vec![
        crate::pipeline_config::StepConfig {
            id: "refs".into(),
            label: "Reference check".into(),
            enabled: true,
            kind: crate::pipeline_config::StepKind::Analyzer,
            analyzer: Some(crate::pipeline_config::AnalyzerSpec {
                id: "reference_audit".into(),
                version: 1,
                options: serde_json::Value::Null,
            }),
            ..Default::default()
        },
        crate::pipeline_config::StepConfig {
            id: "review".into(),
            label: "Review".into(),
            enabled: true,
            after: vec!["refs".into()],
            ..Default::default()
        },
    ];
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let no_values = std::collections::HashMap::new();
    let mut analyzer_only = config.clone();
    analyzer_only.steps.truncate(1);
    let result =
        crate::pipeline::executor::execute_steps(crate::pipeline::executor::ExecutionRequest {
            app: &bus,
            config: &analyzer_only,
            variables: &no_values,
            extra_inputs: &no_values,
            extra_input_sources: &no_values,
            preloaded: &Default::default(),
            write_dir: None,
            settings: &crate::settings::Settings::default(),
            author_note: None,
            sources: crate::pipeline::executor::ExecutionSources {
                orientation_path: "",
                orientation_value: &serde_json::Value::Null,
                paper_text_path: paper.to_str().unwrap(),
                document_bundle_path: "",
                source_path: paper.to_str().unwrap(),
                paper_type: "",
                survey_hint: "",
            },
        })
        .await
        .unwrap();
    assert!(result.failed_steps.is_empty(), "{:?}", result.failed_steps);

    let mut outputs = result.outputs;
    outputs.push(crate::models::StepOutput {
        step_id: "review".into(),
        raw_text: "# Paid review".into(),
        ..Default::default()
    });
    assert!(
        incompatible_reuse_ids(&config, &outputs).is_empty(),
        "{:?}",
        incompatible_reuse_ids(&config, &outputs)
    );

    // A different check, or a result that cannot be read, is not reused.
    let mut changed = outputs.clone();
    changed[0].model = "reference_audit@0".into();
    assert!(incompatible_reuse_ids(&config, &changed).contains("refs"));
    let mut damaged = outputs;
    damaged[0].raw_text = "{ cut off".into();
    assert!(incompatible_reuse_ids(&config, &damaged).contains("refs"));
}

#[test]
fn composite_failure_ids_normalize_to_the_base_step() {
    let failures = vec![crate::models::StepFailure {
        step_id: "review/antigravity".into(),
        step_label: "Review (Antigravity)".into(),
        phase: "parallel".into(),
        error: "failed".into(),
        ..Default::default()
    }];
    let seeds = failed_base_ids(&failures);
    assert_eq!(seeds, ["review".to_string()].into_iter().collect());
}

#[test]
fn resume_starts_at_the_first_missing_step_after_recovery() {
    let report = PipelineReport {
        orientation: serde_json::Value::Null,
        step_outputs: vec![crate::models::StepOutput {
            step_id: "technical".into(),
            raw_text: "complete".into(),
            ..Default::default()
        }],
        stage_usage: Vec::new(),
        failed_steps: vec![crate::models::StepFailure {
            step_id: "__run_cancelled__".into(),
            step_label: "Run cancelled".into(),
            phase: String::new(),
            error: "cancelled".into(),
            ..Default::default()
        }],
        products: Default::default(),
        quality: Default::default(),
        referee_reports: Vec::new(),
        editor: None,
        report_date: chrono::Local::now().date_naive(),
        paper_hash: "test".into(),
    };
    let enabled = vec![
        "technical".to_string(),
        "empirical".to_string(),
        "synthesis".to_string(),
    ];
    let seeds = resume_seed_ids(&enabled, &report);
    assert!(!seeds.contains("technical"));
    assert!(seeds.contains("empirical"));
    assert!(seeds.contains("synthesis"));
}

fn resume_step(id: &str, after: &[&str]) -> crate::pipeline_config::StepConfig {
    crate::pipeline_config::StepConfig {
        id: id.to_string(),
        enabled: true,
        after: after.iter().map(|id| id.to_string()).collect(),
        ..Default::default()
    }
}

fn resume_output(id: &str, text: &str, skipped: bool) -> crate::models::StepOutput {
    crate::models::StepOutput {
        step_id: id.to_string(),
        raw_text: text.to_string(),
        skipped,
        ..Default::default()
    }
}

fn parent_report(step_outputs: Vec<crate::models::StepOutput>) -> PipelineReport {
    PipelineReport {
        orientation: serde_json::Value::Null,
        step_outputs,
        stage_usage: Vec::new(),
        failed_steps: Vec::new(),
        products: Default::default(),
        quality: Default::default(),
        referee_reports: Vec::new(),
        editor: None,
        report_date: chrono::Local::now().date_naive(),
        paper_hash: "test".into(),
    }
}

fn resume_selection(
    config: &PipelineConfig,
    report: &PipelineReport,
) -> std::collections::HashMap<String, Vec<crate::models::StepOutput>> {
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let parent = tempfile::tempdir().unwrap();
    select_reusable_outputs(
        &app,
        "parent",
        parent.path(),
        config,
        report,
        false,
        &Default::default(),
        None,
        true,
    )
}

fn parent_with_a_skipped_step() -> PipelineReport {
    parent_report(vec![
        resume_output("optional", "_(skipped: run_if condition not met)_", true),
        resume_output("summary", "Completed summary", false),
    ])
}

#[test]
fn resume_reuses_the_dependents_of_a_skipped_step() {
    let mut config = empty_test_config();
    config.steps = vec![
        resume_step("optional", &[]),
        resume_step("summary", &["optional"]),
    ];

    let preloaded = resume_selection(&config, &parent_with_a_skipped_step());

    assert_eq!(preloaded["summary"][0].raw_text, "Completed summary");
    // The skipped step itself evaluates its guard again.
    assert!(!preloaded.contains_key("optional"));
}

#[test]
fn a_skipped_producer_needs_no_retained_files() {
    let mut config = empty_test_config();
    let mut summary = resume_step("summary", &["optional"]);
    summary.context.include = vec![crate::pipeline_config::ArtifactSelector::Step {
        step: "optional".to_string(),
        parts: vec![crate::pipeline_config::StepArtifactPart::Files],
        glob: String::new(),
    }];
    config.steps = vec![resume_step("optional", &[]), summary];

    let preloaded = resume_selection(&config, &parent_with_a_skipped_step());

    assert!(preloaded.contains_key("summary"));
}

#[test]
fn a_step_with_no_output_still_invalidates_its_dependents() {
    let mut config = empty_test_config();
    config.steps = vec![resume_step("lost", &[]), resume_step("summary", &["lost"])];
    let report = parent_report(vec![resume_output("summary", "Completed summary", false)]);

    assert!(resume_selection(&config, &report).is_empty());
}

#[test]
fn partial_regenerate_recomputes_changed_earlier_steps_and_their_dependents() {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.steps = vec![
        resume_step("independent", &[]),
        resume_step("edited", &[]),
        resume_step("consumer", &["edited"]),
        resume_step("selected", &[]),
    ];
    let parent = parent_report(
        config
            .steps
            .iter()
            .map(|s| resume_output(&s.id, "old result", false))
            .collect(),
    );
    let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let dir = tempfile::tempdir().unwrap();
    let changed = std::collections::HashSet::from(["edited".into()]);
    let reused = select_reusable_outputs(
        &app,
        "parent",
        dir.path(),
        &config,
        &parent,
        false,
        &changed,
        Some("selected".into()),
        false,
    );
    assert_eq!(reused.keys().collect::<Vec<_>>(), vec!["independent"]);
}
