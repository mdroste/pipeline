use super::*;

#[test]
fn a_partial_plan_keeps_required_and_optional_captures_for_the_next_attempt() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = crate::runs::RunWriter::create_in(root.path(), "parent").unwrap();
    let dir = writer.dir().to_owned();
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    for (key, text, required) in [
        ("appendix", "Appendix A", true),
        ("code", "Script B", false),
    ] {
        config
            .extraction
            .extra_inputs
            .push(crate::pipeline_config::InputSlot {
                key: key.to_string(),
                required,
                ..Default::default()
            });
        let rel = format!("context/inputs/{key}.txt");
        writer.add_text(&rel, key, "context", text).unwrap();
        writer.record_extra_input(key, &rel).unwrap();
    }
    // A limit before execution leaves the caller's completion map empty.
    let parent = writer
        .finish(crate::runs::RunFinishMeta {
            status: "partial".into(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(parent.extra_inputs.len(), 2);
    let input_dir = tempfile::tempdir().unwrap();
    let mut child = crate::runs::RunWriter::create_in(root.path(), "child").unwrap();
    config.extraction.extra_inputs.reverse();
    let restored = restore_named_inputs(&dir, &parent, &config, &input_dir, &mut child).unwrap();
    for (index, (key, text)) in [("code", "Script B"), ("appendix", "Appendix A")]
        .into_iter()
        .enumerate()
    {
        assert_eq!(restored.planning_inputs[index].key, key);
        assert_eq!(restored.planning_inputs[index].text, text);
        assert_eq!(
            std::fs::read_to_string(&restored.resolved_inputs[key]).unwrap(),
            text
        );
        let copy = child.dir().join(&restored.persisted_inputs[key]);
        assert_eq!(std::fs::read_to_string(copy).unwrap(), text);
    }
}

#[test]
fn missing_captured_named_input_preserves_required_and_optional_admission() {
    let directory = tempfile::tempdir().unwrap();
    let parent: crate::runs::RunManifest = serde_json::from_value(serde_json::json!({
        "run_id": "old-parent",
        "created": "2026-10-29T00:00:00Z",
        "input_path": "",
        "input_mode": "none",
        "profile_id": "fixture",
        "profile_name": "Fixture",
        "provider": "claude",
        "artifacts": []
    }))
    .unwrap();
    let mut config: crate::pipeline_config::PipelineConfig =
        crate::pipeline_config::ProfileData::new(
            "Restore fixture",
            Vec::new(),
            crate::pipeline_config::MergeConfig {
                enabled: false,
                prompt: String::new(),
                agents: Vec::new(),
            },
        )
        .into();
    config.extraction.extra_inputs = vec![crate::pipeline_config::InputSlot {
        key: "rubric".into(),
        label: "Rubric".into(),
        required: true,
        ..Default::default()
    }];
    let store = tempfile::tempdir().unwrap();
    let mut writer = crate::runs::RunWriter::create_in(store.path(), "child").unwrap();
    let result = restore_named_inputs(directory.path(), &parent, &config, &directory, &mut writer);
    match result {
        Err(error) => assert_eq!(
            error,
            "Re-run requires named input 'Rubric', but the parent run did not capture it. Start a new run and select the input again."
        ),
        Ok(_) => panic!("missing required captured input must fail"),
    }
    config.extraction.extra_inputs[0].required = false;
    let restored =
        restore_named_inputs(directory.path(), &parent, &config, &directory, &mut writer).unwrap();
    assert!(restored.runtime_extra_sources.is_empty());
    assert!(restored.resolved_inputs.is_empty());
    assert!(restored.persisted_inputs.is_empty());
    assert!(restored.extra_tmps.is_empty());
    assert!(writer.artifacts().is_empty());
    assert_eq!(std::fs::read_dir(directory.path()).unwrap().count(), 0);
}

#[test]
fn optional_folder_restores_without_reopening_the_original_and_requires_its_inventory() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = crate::runs::RunWriter::create_in(root.path(), "parent").unwrap();
    let dir = writer.dir().to_owned();
    let selected = tempfile::tempdir().unwrap();
    std::fs::write(selected.path().join("main.py"), "original").unwrap();
    let key = "attachment-01-folder";
    let source = crate::pipeline::extract::ScopedSourceContext {
        source_path: Some(selected.path().into()),
        read_root: Some(selected.path().into()),
    };
    crate::commands::reuse_artifacts::retain_named_source(key, &source, &mut writer).unwrap();
    writer
        .record_extra_input_source(key, selected.path().to_str().unwrap())
        .unwrap();
    let rel = "context/inputs/00_attachment-01-folder.txt";
    writer
        .add_text(rel, "Inventory", "context", "main.py")
        .unwrap();
    writer.record_extra_input(key, rel).unwrap();
    let mut parent = writer
        .finish(crate::runs::RunFinishMeta {
            extra_input_sources: HashMap::from([(
                key.into(),
                selected.path().to_string_lossy().into_owned(),
            )]),
            ..Default::default()
        })
        .unwrap();
    drop(selected);
    let config = crate::pipeline_config::workflow_template().unwrap().config;
    assert_eq!(
        crate::commands::rerun_extra_input_sources(&config, &parent.extra_input_sources),
        parent.extra_input_sources
    );
    let input_dir = tempfile::tempdir().unwrap();
    let mut child = crate::runs::RunWriter::create_in(root.path(), "child").unwrap();
    let restored = restore_named_inputs(&dir, &parent, &config, &input_dir, &mut child).unwrap();
    assert!(restored.planning_inputs.is_empty());
    let copy = std::path::Path::new(&restored.runtime_extra_sources[key]);
    assert_eq!(
        std::fs::read_to_string(copy.join("main.py")).unwrap(),
        "original"
    );
    assert_eq!(
        std::fs::read_to_string(&restored.resolved_inputs[key]).unwrap(),
        "main.py"
    );
    parent.extra_inputs.clear();
    let error = restore_named_inputs(&dir, &parent, &config, &input_dir, &mut child)
        .err()
        .unwrap();
    assert!(error.contains("not fully captured"));

    // Rebuilding a lost manifest can clear both maps, while the captured
    // folder is still on disk. It must not become a review with no context.
    parent.extra_input_sources.clear();
    parent.artifacts.clear();
    let error = restore_named_inputs(&dir, &parent, &config, &input_dir, &mut child)
        .err()
        .unwrap();
    assert!(error.contains("lost its list of optional documents"));
}
