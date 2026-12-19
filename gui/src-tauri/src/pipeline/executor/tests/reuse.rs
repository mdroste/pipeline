//! Resume reuse: checkpoint positions and the run output limit.
use super::super::checkpoints::reuse_outputs;
use super::super::paths::step_write_dir;
use super::*;
use std::path::Path;

fn cached(id: &str) -> StepOutput {
    StepOutput {
        step_id: id.into(),
        step_label: id.into(),
        raw_text: "cached".into(),
        ..Default::default()
    }
}

#[tokio::test]
async fn a_reused_step_checkpoints_its_wave_at_its_own_position() {
    let folder = tempfile::tempdir().unwrap();
    let technical = make_step("technical", Phase::Sequential);
    let mut editor = make_step("editor", Phase::Sequential);
    editor.after = vec!["technical".into()];
    editor.run_if = Some(crate::pipeline_config::RunCondition::SurveyPath {
        pointer: "/missing".into(),
        equals: None,
        exists: Some(true),
        contains: None,
    });
    let config = PipelineConfig {
        steps: vec![technical, editor],
        merge: Default::default(),
        outputs: Default::default(),
        context_cache: Default::default(),
        use_orientation: true,
        orientation_prompt: String::new(),
        orientation_schema: None,
        extraction: Default::default(),
        parallel_context_template: String::new(),
        variables: Vec::new(),
    };
    let preloaded =
        std::collections::HashMap::from([("technical".to_string(), vec![cached("technical")])]);
    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
    let empty = std::collections::HashMap::new();
    let result = execute_steps(crate::pipeline::executor::ExecutionRequest {
        app: &bus,
        config: &config,
        variables: &empty,
        extra_inputs: &empty,
        extra_input_sources: &empty,
        preloaded: &preloaded,
        write_dir: Some(folder.path().to_str().unwrap()),
        settings: &crate::settings::Settings::default(),
        author_note: None,
        sources: crate::pipeline::executor::ExecutionSources {
            orientation_path: "",
            orientation_value: &serde_json::Value::Null,
            paper_text_path: "",
            document_bundle_path: "",
            source_path: "",
            paper_type: "",
            survey_hint: "",
        },
    })
    .await
    .unwrap();
    assert!(result.failed_steps.is_empty());
    assert_eq!(result.outputs.len(), 2);

    // Recovery reads waves in name order, so each wave starts at its step's
    // position: the reused step first, then the step after it.
    let mut waves = std::fs::read_dir(folder.path().join("checkpoints"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| name.starts_with("wave_"))
        .collect::<Vec<_>>();
    waves.sort();
    assert_eq!(
        waves,
        [
            format!("wave_0000_{}.json", step_slug("technical")),
            format!("wave_0001_{}.json", step_slug("editor")),
        ]
    );
}

#[tokio::test]
async fn a_reused_step_over_the_output_limit_fails_alone_and_sets_its_files_aside() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().to_str().unwrap();
    let step = make_step("technical", Phase::Parallel);
    let unit = step_write_dir(Some(root), "technical").unwrap().unwrap();
    std::fs::create_dir_all(Path::new(&unit).join("files")).unwrap();
    std::fs::write(Path::new(&unit).join("files/table.csv"), "a").unwrap();
    let bus: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);

    let full = OutputBudget::used(crate::safety::MAX_RUN_OUTPUT_BYTES);
    let failure = reuse_outputs(&bus, Some(root), &full, &step, &[cached("technical")], 0)
        .await
        .unwrap()
        .unwrap_err();
    assert!(failure.error.contains("safety limit"), "{}", failure.error);
    assert_eq!(failure.phase, "parallel");
    assert!(crate::pipeline::unit_files::call_is_open(Path::new(&unit)));
    assert!(!Path::new(&unit).join("files").exists());
    assert!(folder
        .path()
        .join("rejected-files")
        .join(step_slug("technical"))
        .join(step_slug("technical"))
        .join("attempt-01/table.csv")
        .is_file());
    // Only the open-call marker sits with the checkpoints; no step checkpoint.
    let step_checkpoints = || {
        std::fs::read_dir(folder.path().join("checkpoints"))
            .unwrap()
            .filter(|entry| entry.as_ref().unwrap().path().is_file())
            .count()
    };
    assert_eq!(
        step_checkpoints(),
        0,
        "a refused reuse writes no checkpoint"
    );

    let reused = reuse_outputs(
        &bus,
        Some(root),
        &OutputBudget::fresh(),
        &step,
        &[cached("technical"), cached("technical")],
        3,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(reused.len(), 2);
    let checkpoints = folder.path().join("checkpoints");
    assert!(checkpoints
        .join(format!("wave_0003_{}.json", step_slug("technical")))
        .is_file());
    assert!(checkpoints
        .join(format!("0004_{}.json", step_slug("technical")))
        .is_file());
}
