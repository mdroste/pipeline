//! Analyzer steps through the real scheduler, without any provider.
use super::*;
use crate::pipeline_config::{AnalyzerSpec, StepKind};

fn analyzer(id: &str, phase: Phase, analyzer: &str) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: id.into(),
        phase,
        kind: StepKind::Analyzer,
        analyzer: Some(AnalyzerSpec {
            id: analyzer.into(),
            version: 1,
            options: serde_json::Value::Null,
        }),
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

async fn run(
    config: &PipelineConfig,
    paper_text_path: &str,
    source_path: &str,
) -> (ExecutionResult, Vec<(String, serde_json::Value)>) {
    let empty = std::collections::HashMap::new();
    execute(config, paper_text_path, source_path, &empty).await
}

async fn execute(
    config: &PipelineConfig,
    paper_text_path: &str,
    source_path: &str,
    extra_inputs: &std::collections::HashMap<String, String>,
) -> (ExecutionResult, Vec<(String, serde_json::Value)>) {
    let recorder = Arc::new(crate::emit::Recorded::default());
    let bus: crate::emit::EventBus = recorder.clone();
    let empty = std::collections::HashMap::new();
    let preloaded = std::collections::HashMap::new();
    let result = execute_steps(crate::pipeline::executor::ExecutionRequest {
        app: &bus,
        config,
        variables: &empty,
        extra_inputs,
        extra_input_sources: &empty,
        preloaded: &preloaded,
        write_dir: None,
        settings: &crate::settings::Settings::default(),
        author_note: None,
        sources: crate::pipeline::executor::ExecutionSources {
            orientation_path: "",
            orientation_value: &serde_json::Value::Null,
            paper_text_path,
            document_bundle_path: "",
            source_path,
            paper_type: "",
            survey_hint: "",
        },
    })
    .await
    .unwrap();
    let events = recorder.0.lock().unwrap().clone();
    (result, events)
}

#[tokio::test]
async fn analyzer_steps_run_on_the_host_in_both_phases() {
    let package = tempfile::tempdir().unwrap();
    std::fs::write(package.path().join("main.do"), "use \"data.dta\"\n").unwrap();
    let paper = package.path().join("paper.txt");
    std::fs::write(
        &paper,
        "Body.\n\nReferences\n[1] Card, D. 1994. Minimum wages. AER.\n[2] Neumark, D. 2000. A comment. AER.\n[3] Autor, D. 2013. The China syndrome. AER.",
    )
    .unwrap();
    let mut refs = analyzer("refs", Phase::Sequential, "reference_audit");
    refs.after = vec!["package".into()];
    let workflow = config(vec![
        analyzer("package", Phase::Parallel, "replication_static"),
        refs,
    ]);
    let (result, events) = run(
        &workflow,
        paper.to_str().unwrap(),
        package.path().to_str().unwrap(),
    )
    .await;
    assert!(
        result.failed_steps.is_empty(),
        "{:?}",
        result.failed_steps.first().map(|f| &f.error)
    );
    assert!(result.budget_stop.is_none());
    assert_eq!(result.outputs.len(), 2);
    for output in &result.outputs {
        assert_eq!(output.provider, "pipeline");
        assert!(output.structured_json);
        assert!(output.calls.is_empty());
        assert_eq!(output.input_tokens, 0);
    }
    let package_output: serde_json::Value =
        serde_json::from_str(&result.outputs[0].raw_text).unwrap();
    assert_eq!(package_output["analyzer"], "replication_static");
    let refs_output: serde_json::Value = serde_json::from_str(&result.outputs[1].raw_text).unwrap();
    assert_eq!(refs_output["reference_count"], 3);
    assert_eq!(result.outputs[1].phase, "sequential");
    let done: Vec<&str> = events
        .iter()
        .filter(|(event, payload)| event == "pipeline:pass" && payload["status"] == "done")
        .filter_map(|(_, payload)| payload["name"].as_str())
        .collect();
    assert_eq!(done, vec!["package", "refs"]);
}

#[tokio::test]
async fn a_failed_parallel_check_is_recorded_and_the_run_continues() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("paper.pdf");
    std::fs::write(&file, "not a folder").unwrap();
    let mut refs = analyzer("refs", Phase::Sequential, "reference_audit");
    refs.after = vec!["package".into()];
    let workflow = config(vec![
        analyzer("package", Phase::Parallel, "replication_static"),
        refs,
    ]);
    let (result, _) = run(&workflow, "", file.to_str().unwrap()).await;
    assert_eq!(result.failed_steps.len(), 1);
    assert_eq!(result.failed_steps[0].step_id, "package");
    assert!(result.failed_steps[0].error.contains("needs a folder"));
    assert_eq!(result.outputs.len(), 1);
    assert_eq!(result.outputs[0].step_id, "refs");
}

/// Accepts Crossref requests and never answers them.
fn silent_crossref() -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        while let Ok((stream, _)) = listener.accept() {
            held.push(stream);
        }
    });
    format!("http://{address}")
}

struct WaitingCheck {
    _folder: tempfile::TempDir,
    paper: String,
    step: StepConfig,
    api: String,
}

/// A reference check waiting on its first Crossref request.
fn waiting_check() -> WaitingCheck {
    let folder = tempfile::tempdir().unwrap();
    let paper = folder.path().join("paper.txt");
    std::fs::write(
        &paper,
        "Body.\n\nReferences\n[1] Card, D. 1994. Minimum wages. AER.\n[2] Neumark, D. 2000. A comment. AER.\n[3] Autor, D. 2013. The China syndrome. AER.",
    )
    .unwrap();
    let mut step = analyzer("refs", Phase::Sequential, "reference_audit");
    step.analyzer.as_mut().unwrap().options = serde_json::json!({"network": true});
    WaitingCheck {
        paper: paper.to_str().unwrap().to_string(),
        _folder: folder,
        step,
        api: silent_crossref(),
    }
}

async fn run_check(
    check: &WaitingCheck,
) -> Result<Result<StepOutput, crate::models::StepFailure>, String> {
    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    super::super::analyzer_step::analyzer_result(
        &bus,
        &check.step,
        &super::super::analyzer_step::AnalyzerInputs {
            document_bundle_path: "",
            paper_text_path: &check.paper,
            source_path: "",
            crossref_api: &check.api,
            extra_input_sources: &Default::default(),
            extra_inputs: &Default::default(),
            steps: &[],
            run: "",
        },
        &[],
        &OutputBudget::fresh(),
    )
    .await
}

#[tokio::test]
async fn the_x_on_a_waiting_reference_check_fails_only_that_check() {
    let check = waiting_check();
    let run = crate::run_scope::ActiveScope::begin("analyzer-pass-cancel-test");
    let scope = run.scope().clone();
    let canceller = scope.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        canceller.cancel_pass("refs");
    });
    let started = std::time::Instant::now();
    let outcome = crate::run_scope::scoped(scope, run_check(&check)).await;
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let failure = outcome.unwrap().unwrap_err();
    assert_eq!(failure.error, "Pass 'refs' cancelled");
}

#[tokio::test]
async fn stop_ends_a_waiting_reference_check_at_once() {
    let check = waiting_check();
    let run = crate::run_scope::ActiveScope::begin("analyzer-stop-test");
    let scope = run.scope().clone();
    let canceller = scope.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        canceller.cancel();
    });
    let started = std::time::Instant::now();
    let outcome = crate::run_scope::scoped(scope, run_check(&check)).await;
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    assert_eq!(outcome.err().as_deref(), Some("Pipeline cancelled"));
}

/// Answers each Crossref request with no matches after a short delay.
fn slow_crossref() -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            std::thread::spawn(move || {
                let mut buffer = [0u8; 8192];
                let _ = stream.read(&mut buffer);
                std::thread::sleep(std::time::Duration::from_millis(400));
                let body = r#"{"message":{"items":[]}}"#;
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            });
        }
    });
    format!("http://{address}")
}

fn pass_position(events: &[(String, serde_json::Value)], name: &str, status: &str) -> usize {
    events
        .iter()
        .position(|(event, payload)| {
            event == "pipeline:pass" && payload["name"] == name && payload["status"] == status
        })
        .unwrap_or_else(|| panic!("no {status} event for {name}: {events:?}"))
}

#[tokio::test]
async fn a_network_check_runs_alongside_the_reviewers_in_its_wave() {
    let check = waiting_check();
    let mut refs = check.step.clone();
    refs.phase = Phase::Parallel;
    // A reviewer that fails while it is prepared, so no provider is needed.
    let mut reviewer = make_step("reviewer", Phase::Parallel);
    reviewer.context.include.push(ArtifactSelector::NamedInput {
        key: "appendix".into(),
        parts: vec![NamedInputArtifactPart::Text],
    });
    let workflow = config(vec![refs, reviewer]);
    let missing = std::path::Path::new(&check.paper).with_file_name("missing-appendix.md");
    let inputs = std::collections::HashMap::from([(
        "appendix".to_string(),
        missing.to_str().unwrap().to_string(),
    )]);
    let (result, events) = super::super::analyzer_step::TEST_CROSSREF_API
        .scope(
            slow_crossref(),
            execute(&workflow, &check.paper, "", &inputs),
        )
        .await;
    let output: serde_json::Value = serde_json::from_str(&result.outputs[0].raw_text).unwrap();
    assert!(output["requests"].as_u64().unwrap() >= 1, "{output}");
    assert_eq!(result.failed_steps[0].step_id, "reviewer");
    assert!(
        pass_position(&events, "reviewer", "pending") < pass_position(&events, "refs", "done"),
        "the reviewer waited for the check: {events:?}"
    );
}

#[tokio::test]
async fn a_sequential_step_whose_artifacts_cannot_be_staged_fails_alone() {
    let package = tempfile::tempdir().unwrap();
    std::fs::write(package.path().join("main.do"), "display 1\n").unwrap();
    let mut synthesis = make_step("synthesis", Phase::Sequential);
    synthesis.after = vec!["package".into()];
    synthesis
        .context
        .include
        .push(ArtifactSelector::NamedInput {
            key: "appendix".into(),
            parts: vec![NamedInputArtifactPart::Text],
        });
    let workflow = config(vec![
        analyzer("package", Phase::Parallel, "replication_static"),
        synthesis,
    ]);
    let missing = package.path().join("missing").join("appendix.md");
    let inputs = std::collections::HashMap::from([(
        "appendix".to_string(),
        missing.to_str().unwrap().to_string(),
    )]);
    let (result, events) = execute(&workflow, "", package.path().to_str().unwrap(), &inputs).await;
    assert_eq!(result.outputs.len(), 1, "prior outputs are kept");
    assert_eq!(result.outputs[0].step_id, "package");
    assert_eq!(result.failed_steps.len(), 1);
    assert_eq!(result.failed_steps[0].step_id, "synthesis");
    assert!(
        result.failed_steps[0].error.contains("Failed to stage"),
        "{}",
        result.failed_steps[0].error
    );
    pass_position(&events, "synthesis", "error");
}

#[tokio::test]
async fn an_analyzer_over_the_run_output_limit_fails_only_that_check() {
    let package = tempfile::tempdir().unwrap();
    std::fs::write(package.path().join("main.do"), "use \"data.dta\"\n").unwrap();
    let step = analyzer("package", Phase::Parallel, "replication_static");
    let recorder = Arc::new(crate::emit::Recorded::default());
    let bus: crate::emit::EventBus = recorder.clone();
    let inputs = super::super::analyzer_step::AnalyzerInputs {
        document_bundle_path: "",
        paper_text_path: "",
        source_path: package.path().to_str().unwrap(),
        crossref_api: "",
        extra_input_sources: &Default::default(),
        extra_inputs: &Default::default(),
        steps: &[],
        run: "",
    };
    let full = OutputBudget::used(crate::safety::MAX_RUN_OUTPUT_BYTES);
    let failure = super::super::analyzer_step::analyzer_result(&bus, &step, &inputs, &[], &full)
        .await
        .expect("an output over the limit does not end the Review")
        .unwrap_err();
    assert!(failure.error.contains("safety limit"), "{}", failure.error);
    assert_eq!(failure.phase, "parallel");
    assert!(recorder.0.lock().unwrap().iter().any(|(event, payload)| {
        event == "pipeline:pass" && payload["name"] == "package" && payload["status"] == "error"
    }));

    let output = super::super::analyzer_step::analyzer_result(
        &bus,
        &step,
        &inputs,
        &[],
        &OutputBudget::fresh(),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(output.provider, "pipeline");
}

#[test]
fn a_workflow_of_checks_plans_no_overview_and_estimates_no_calls() {
    let checks = config(vec![analyzer(
        "package",
        Phase::Sequential,
        "replication_static",
    )]);
    let kinds = |config: &PipelineConfig| {
        execution_plan(config)
            .unwrap()
            .into_iter()
            .map(|stage| stage.kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds(&checks), ["extracting", "synthesizing", "done"]);

    let settings = crate::settings::Settings::default();
    let estimate = |config: &PipelineConfig| {
        estimate::estimate_usage(
            config,
            20_000,
            &settings,
            &|_, _| unreachable!("a workflow of checks prices no model"),
            crate::pipeline::budget::RunBudget::from_settings(&settings),
            Some("Focus on the README."),
        )
    };
    let usage = estimate(&checks);
    assert_eq!((usage.calls_low, usage.calls_high), (0, 0));
    assert_eq!(usage.input_tokens_high, 0);
    assert_eq!(usage.api_cost_high, None);

    // One model step brings the overview back.
    let mut with_model = checks;
    with_model
        .steps
        .push(make_step("summary", Phase::Sequential));
    assert!(kinds(&with_model).contains(&"orienting".to_string()));
}
