use super::*;

// Run the real queue worker against its own HOME. The storage location
// is process-wide, so a test thread cannot switch it in place.
#[cfg(unix)]
#[tokio::test]
async fn a_capped_second_planning_round_publishes_a_partial_child() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    const CHILD: &str = "PIPELINE_CAPPED_REPLAN_TEST_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let home = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "a_capped_second_planning_round_publishes_a_partial_child",
                ),
                "--nocapture",
            ])
            .env(CHILD, home.path())
            .env("HOME", home.path())
            .env("RUST_MIN_STACK", "16777216")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(home.path().join("verified").exists());
        return;
    };
    let home = std::path::PathBuf::from(home);
    assert_eq!(
        crate::storage::local_root().unwrap(),
        home.join(".pipeline")
    );
    let mut parent = crate::runs::RunWriter::create("parent").unwrap();
    let parent_dir = parent.dir().to_owned();
    let text = "<!-- PAGE 1 -->\nLabor supply.\n<!-- PAGE 2 -->\nTheorem 1. Proof of equilibrium.";
    parent
        .add_text(crate::runs::DOCUMENT_TEXT_PATH, "Paper", "document", text)
        .unwrap();
    parent
        .add_text(
            "report.json",
            "Report",
            "context",
            r#"{"paper_hash":"1234567890abcdef"}"#,
        )
        .unwrap();
    parent
        .finish(crate::runs::RunFinishMeta {
            status: "done".into(),
            input_mode: "document".into(),
            input_path: "paper.pdf".into(),
            ..Default::default()
        })
        .unwrap();
    let before = std::fs::read(parent_dir.join("manifest.json")).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let local_base_url = orient::serve_survey(calls.clone(), |_, _| {
        serde_json::json!({
            "evidence_requests":[{"locator":"page:2","question":"What supports equilibrium?"}]
        })
    });
    let mut plan = RerunPlan::fixture();
    plan.settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        default_orientation_agent: "local".into(),
        local_base_url,
        local_model: "fixture".into(),
        review_max_calls: 1,
        max_saved_runs: 0,
        max_saved_run_bytes: 0,
        ..Default::default()
    };
    let config = &mut plan.workflow.document.config;
    config.orientation_schema = Some(crate::auto_review::orientation_schema());
    config.orientation_prompt = "Plan {input_text}".into();
    for step in &mut config.steps {
        step.agents = vec!["local".into()];
    }
    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let run = crate::run_scope::ActiveScope::begin("replan-budget");
    let result = crate::run_scope::scoped(
        run.scope().clone(),
        Box::pin(rerun_run_inner(
            &bus,
            "parent",
            None,
            false,
            Default::default(),
            plan,
        )),
    )
    .await
    .unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(result["status"], "partial");
    let child_id = result["run_id"].as_str().unwrap();
    let child = crate::runs::load_manifest(child_id).unwrap();
    assert_eq!(child.parent_run_id.as_deref(), Some("parent"));
    assert_eq!(child.usage.provider_attempts, 1);
    assert_eq!(child.status, "partial");
    let report = load_run_report(child_id).unwrap();
    assert!(crate::pipeline::budget::review::stopped(
        &report.failed_steps[0].error
    ));
    assert_eq!(
        read_run_file(child_id, crate::runs::DOCUMENT_TEXT_PATH).unwrap(),
        text
    );
    assert_eq!(
        std::fs::read(parent_dir.join("manifest.json")).unwrap(),
        before
    );
    std::fs::write(home.join("verified"), "").unwrap();
}

// Rebuilding the plan calls a model, so the report's usage lists it, as a
// new review's does.
#[cfg(unix)]
#[tokio::test]
async fn a_rebuilt_plan_is_counted_in_the_reports_usage() {
    use std::sync::{atomic::AtomicUsize, Arc};
    const CHILD: &str = "PIPELINE_REPLAN_USAGE_TEST_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let home = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "a_rebuilt_plan_is_counted_in_the_reports_usage",
                ),
                "--nocapture",
            ])
            .env(CHILD, home.path())
            .env("HOME", home.path())
            .env("RUST_MIN_STACK", "16777216")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(home.path().join("verified").exists());
        return;
    };
    let home = std::path::PathBuf::from(home);
    let mut parent = crate::runs::RunWriter::create("parent").unwrap();
    for (path, text) in [
        (
            crate::runs::DOCUMENT_TEXT_PATH,
            "<!-- PAGE 1 -->\nLabor supply.",
        ),
        ("report.json", r#"{"paper_hash":"1234567890abcdef"}"#),
    ] {
        parent.add_text(path, "Saved", "document", text).unwrap();
    }
    parent
        .finish(crate::runs::RunFinishMeta {
            status: "done".into(),
            input_mode: "document".into(),
            input_path: "paper.pdf".into(),
            ..Default::default()
        })
        .unwrap();

    let calls = Arc::new(AtomicUsize::new(0));
    let local_base_url = orient::serve_survey(calls.clone(), |call, _| {
        if call == 0 {
            serde_json::json!({"summary": "Labor supply."})
        } else {
            serde_json::json!({"content": "The labor supply result holds as stated."})
        }
    });
    let mut plan = RerunPlan::fixture();
    plan.settings = crate::settings::Settings {
        preferred_provider: "local".into(),
        default_orientation_agent: "local".into(),
        local_base_url,
        local_model: "fixture".into(),
        max_saved_runs: 0,
        max_saved_run_bytes: 0,
        ..Default::default()
    };
    let config = &mut plan.workflow.document.config;
    config.outputs = Default::default();
    config.orientation_schema = Some(serde_json::json!({"type": "object"}));
    config.orientation_prompt = "Describe {input_text}".into();
    config.steps = vec![crate::pipeline_config::StepConfig {
        id: "report".into(),
        label: "Report".into(),
        phase: crate::pipeline_config::Phase::Sequential,
        prompt: "Review the paper.".into(),
        agents: vec!["local".into()],
        ..Default::default()
    }];

    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let run = crate::run_scope::ActiveScope::begin("replan-usage");
    let result = crate::run_scope::scoped(
        run.scope().clone(),
        Box::pin(rerun_run_inner(
            &bus,
            "parent",
            None,
            false,
            Default::default(),
            plan,
        )),
    )
    .await
    .unwrap();
    let report = load_run_report(result["run_id"].as_str().unwrap()).unwrap();
    assert_eq!(report.step_outputs.len(), 1);
    let [planning] = &report.stage_usage[..] else {
        panic!("expected the planning stage: {:?}", report.stage_usage);
    };
    assert_eq!(planning.stage, "orienting");
    assert_eq!(planning.label, "Identifying content");
    assert_eq!(planning.calls.len(), 1);
    assert_eq!(planning.calls[0].input_tokens, 100_000);
    std::fs::write(home.join("verified"), "").unwrap();
}

// A re-run of a workflow of Pipeline checks makes no overview either, and
// reaches its report with no provider configured.
#[cfg(unix)]
#[tokio::test]
async fn a_workflow_of_checks_is_rerun_without_a_model() {
    const CHILD: &str = "PIPELINE_MODEL_FREE_RERUN_TEST_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let home = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "a_workflow_of_checks_is_rerun_without_a_model",
                ),
                "--nocapture",
            ])
            .env(CHILD, home.path())
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .env("RUST_MIN_STACK", "16777216")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(home.path().join("verified").exists());
        return;
    };
    let home = std::path::PathBuf::from(home);
    let mut parent = crate::runs::RunWriter::create("parent").unwrap();
    for (path, text) in [
        (
            crate::runs::DOCUMENT_TEXT_PATH,
            "<!-- PAGE 1 -->\nLabor supply.",
        ),
        ("report.json", r#"{"paper_hash":"1234567890abcdef"}"#),
    ] {
        parent.add_text(path, "Saved", "document", text).unwrap();
    }
    parent
        .finish(crate::runs::RunFinishMeta {
            status: "done".into(),
            input_mode: "document".into(),
            input_path: "paper.pdf".into(),
            ..Default::default()
        })
        .unwrap();

    let mut plan = RerunPlan::fixture();
    plan.settings.max_saved_runs = 0;
    plan.settings.max_saved_run_bytes = 0;
    let config = &mut plan.workflow.document.config;
    config.outputs = Default::default();
    config.steps = vec![crate::pipeline_config::StepConfig {
        id: "refs".into(),
        label: "Check References".into(),
        kind: crate::pipeline_config::StepKind::Analyzer,
        analyzer: Some(crate::pipeline_config::AnalyzerSpec {
            id: "reference_audit".into(),
            version: 1,
            options: serde_json::json!({ "network": false }),
        }),
        phase: crate::pipeline_config::Phase::Sequential,
        ..Default::default()
    }];
    let stages: Vec<_> = plan.stages().into_iter().map(|stage| stage.kind).collect();
    assert!(!stages.contains(&"orienting".to_string()), "{stages:?}");

    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let run = crate::run_scope::ActiveScope::begin("model-free-rerun");
    let result = crate::run_scope::scoped(
        run.scope().clone(),
        Box::pin(rerun_run_inner(
            &bus,
            "parent",
            None,
            false,
            Default::default(),
            plan,
        )),
    )
    .await
    .unwrap();
    let child_id = result["run_id"].as_str().unwrap();
    let child = crate::runs::load_manifest(child_id).unwrap();
    assert_eq!(child.status, "done");
    assert_eq!(child.usage.provider_attempts, 0);
    let report = load_run_report(child_id).unwrap();
    assert_eq!(report.orientation, serde_json::json!({}));
    assert_eq!(report.step_outputs[0].provider, "pipeline");
    assert!(read_run_file(child_id, "context/orientation.json").is_err());
    std::fs::write(home.join("verified"), "").unwrap();
}

// A whole Pangram Check: sent once, saved with the review, and kept when
// the review is repeated.
#[cfg(unix)]
#[tokio::test]
async fn a_pangram_check_is_saved_and_a_repeat_sends_nothing() {
    use crate::pangram::stand_in::{accepted, paper, result, sent_text, Stand};
    const CHILD: &str = "PIPELINE_PANGRAM_REVIEW_TEST_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let home = tempfile::tempdir().unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "a_pangram_check_is_saved_and_a_repeat_sends_nothing",
                ),
                "--nocapture",
            ])
            .env(CHILD, home.path())
            .env("HOME", home.path())
            .env("PATH", "/usr/bin:/bin")
            .env("RUST_MIN_STACK", "16777216")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(home.path().join("verified").exists());
        return;
    };
    let home = std::path::PathBuf::from(home);
    let text = paper();
    let mut parent = crate::runs::RunWriter::create("parent").unwrap();
    for (path, text) in [
        (crate::runs::DOCUMENT_TEXT_PATH, text.as_str()),
        ("report.json", r#"{"paper_hash":"1234567890abcdef"}"#),
    ] {
        parent.add_text(path, "Saved", "document", text).unwrap();
    }
    parent
        .finish(crate::runs::RunFinishMeta {
            status: "done".into(),
            input_mode: "document".into(),
            input_path: "paper.tex".into(),
            ..Default::default()
        })
        .unwrap();
    let plan = |approved: bool| {
        let mut plan = RerunPlan::fixture();
        plan.settings.max_saved_runs = 0;
        plan.settings.max_saved_run_bytes = 0;
        plan.workflow.document.name = "Pangram Check".into();
        let config = &mut plan.workflow.document.config;
        *config = crate::pipeline_config::stock_builtin("pangram-check");
        if approved {
            crate::pangram::approve(
                config,
                &crate::pangram::Approval {
                    approval: "0123456789abcdef0123456789abcdef".into(),
                    max_words: 500,
                    appendices: false,
                },
            )
            .unwrap();
        }
        plan
    };
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let run = |parent: String, plan: RerunPlan| {
        let bus = bus.clone();
        async move {
            let run = crate::run_scope::ActiveScope::begin("pangram-review");
            crate::run_scope::scoped(
                run.scope().clone(),
                Box::pin(rerun_run_inner(
                    &bus,
                    &parent,
                    None,
                    false,
                    Default::default(),
                    plan,
                )),
            )
            .await
        }
    };
    let stand = Stand::with(vec![accepted(), result(&sent_text())]).await;
    crate::pangram::TEST_API
        .scope(stand.api.clone(), async {
            // Without a price nobody saw, it never starts.
            let refused = run("parent".into(), plan(false)).await.unwrap_err();
            assert!(refused.contains("New review"), "{refused}");
            // Without an account it says where to connect one.
            let unconnected = run("parent".into(), plan(true)).await.unwrap();
            assert_ne!(unconnected["status"], "done");
            assert_eq!(stand.sent(), 0);

            crate::pangram::save_test_key();
            let first = run("parent".into(), plan(true)).await.unwrap();
            assert_eq!(first["status"], "done");
            let id = first["run_id"].as_str().unwrap().to_string();
            let report = load_run_report(&id).unwrap();
            let labels = report.products.pangram.as_ref().unwrap();
            assert_eq!(labels.generated, 0.25);
            assert_eq!(labels.paragraphs[1].pieces[0].segment, Some(1));
            let markdown = read_run_file(&id, "report.md").unwrap();
            assert!(markdown.starts_with("# Pangram Check"), "{markdown}");
            assert!(!markdown.contains("**LLM**"), "{markdown}");
            assert_eq!(stand.sent(), 1);

            let again = run(id, plan(true)).await.unwrap();
            assert_eq!(again["status"], "done");
            let repeated = load_run_report(again["run_id"].as_str().unwrap()).unwrap();
            assert_eq!(repeated.products.pangram.as_ref(), Some(labels));
            assert_eq!(stand.sent(), 1);
        })
        .await;
    // The key is nowhere in what the reviews saved.
    for entry in std::fs::read_dir(home.join(".pipeline/runs")).unwrap() {
        for file in ["report.json", "manifest.json", "logs/run.log"] {
            let saved = std::fs::read_to_string(entry.as_ref().unwrap().path().join(file));
            assert!(!saved.unwrap_or_default().contains("pk-test"));
        }
    }
    std::fs::write(home.join("verified"), "").unwrap();
}

#[test]
fn plan_lists_every_stage_a_resumed_run_reuses_or_has_yet_to_reach() {
    let stages = RerunPlan::fixture().stages();
    let kinds = stages
        .iter()
        .map(|stage| stage.kind.as_str())
        .collect::<Vec<_>>();
    assert_eq!(kinds[..2], ["extracting", "orienting"]);
    assert_eq!(kinds.last(), Some(&"done"));
    assert!(kinds.len() > 3, "{kinds:?}");
}

#[test]
fn approved_plan_rejects_design_edits_and_active_profile_switches() {
    let mut plan = RerunPlan::fixture();
    let approved = plan.fingerprint().unwrap();
    plan.verify(Some(&approved)).unwrap();
    plan.settings.active_profile = "b".into();
    assert!(plan.verify(Some(&approved)).is_err());
    let mut edited = RerunPlan::fixture();
    edited.workflow.document.fingerprint = "edited".into();
    assert!(edited.verify(Some(&approved)).is_err());
}
