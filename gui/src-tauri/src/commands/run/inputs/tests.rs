use super::*;

#[tokio::test]
async fn captured_named_input_keeps_bytes_events_and_tempfile_lifetime() {
    let selected = tempfile::tempdir().unwrap();
    let original = selected.path().join("rubric.md");
    let text = "# Rubric\n\nUse exact evidence.\n";
    std::fs::write(&original, text).unwrap();
    let run_input_dir = tempfile::tempdir().unwrap();
    let run_store = tempfile::tempdir().unwrap();
    let mut writer =
        crate::runs::RunWriter::create_in(run_store.path(), "named-input-fixture").unwrap();
    let mut config: crate::pipeline_config::PipelineConfig =
        crate::pipeline_config::ProfileData::new(
            "Named input fixture",
            Vec::new(),
            crate::pipeline_config::MergeConfig {
                enabled: false,
                prompt: String::new(),
                agents: Vec::new(),
            },
        )
        .into();
    config.extraction.method = "pdftotext".into();
    config.extraction.extra_inputs = vec![crate::pipeline_config::InputSlot {
        key: "rubric".into(),
        label: "Rubric".into(),
        required: true,
        ..Default::default()
    }];
    let provided = HashMap::from([(
        "rubric".to_string(),
        original.to_string_lossy().into_owned(),
    )]);
    let recorded = std::sync::Arc::new(crate::emit::Recorded::default());
    let bus: crate::emit::EventBus = recorded.clone();
    let active = crate::run_scope::ActiveScope::begin("named-input-lifetime-fixture");
    crate::run_scope::scoped(active.scope().clone(), async {
        let _settings = crate::review_run::settings::freeze_for_run(crate::settings::Settings {
            pdf_extractor: "pdftotext".into(),
            ..Default::default()
        });
        let NamedInputs {
            resolved_inputs,
            persisted_inputs,
            extra_tmps,
            runtime_extra_sources,
            extra_sources,
            planning_inputs,
        } = capture_named_inputs(
            &bus,
            &config,
            &provided,
            crate::pipeline::extract::MAX_FOLDER_COPY_FILES,
            &run_input_dir,
            &mut writer,
        )
        .await
        .unwrap();
        assert_eq!(planning_inputs[0].key, "rubric");
        assert_eq!(planning_inputs[0].text, text);
        assert_eq!(extra_sources, provided);
        assert_eq!(persisted_inputs["rubric"], "context/inputs/00_rubric.txt");
        let durable = writer.dir().join(&persisted_inputs["rubric"]);
        assert_eq!(std::fs::read_to_string(&durable).unwrap(), text);
        assert_eq!(
            std::fs::read_to_string(&runtime_extra_sources["rubric"]).unwrap(),
            text
        );
        assert_ne!(runtime_extra_sources["rubric"], extra_sources["rubric"]);
        let readable = std::path::PathBuf::from(&resolved_inputs["rubric"]);
        assert_eq!(std::fs::read_to_string(&readable).unwrap(), text);
        assert_eq!(extra_tmps.len(), 1);
        {
            let events = recorded.0.lock().unwrap();
            let [(event, payload)] = events.as_slice() else {
                panic!("{events:?}");
            };
            assert_eq!(event, "pipeline:log");
            assert_eq!(
                payload["line"],
                format!(
                    "Extra input 'rubric' extracted via text ({} chars)",
                    text.len()
                )
            );
        }
        drop(extra_tmps);
        assert!(!readable.exists());
        assert_eq!(std::fs::read_to_string(durable).unwrap(), text);
    })
    .await;
}

#[tokio::test]
async fn attachments_capture_code_and_a_bounded_tree_separately_from_planning() {
    let selected = tempfile::tempdir().unwrap();
    let folder = selected.path().join("replication");
    std::fs::create_dir_all(folder.join("scripts")).unwrap();
    let script = folder.join("scripts/analysis.do");
    std::fs::write(&script, "reg y x, robust").unwrap();
    std::fs::write(folder.join(".private"), "private").unwrap();
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.extraction.method = "pdftotext".into();
    let mut paths = vec![
        folder.to_string_lossy().into_owned(),
        script.to_string_lossy().into_owned(),
    ];
    let pdf = crate::env::resolve_command("pdftotext").is_some();
    if pdf {
        let appendix = selected.path().join("appendix.pdf");
        std::fs::copy(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../scripts/release/fixtures/poppler/text-layout.pdf"),
            &appendix,
        )
        .unwrap();
        paths.push(appendix.to_string_lossy().into_owned());
    }
    let mut provided = HashMap::new();
    crate::commands::attachments::add(&mut provided, paths).unwrap();
    crate::commands::validate_named_input_paths(&config, &provided, true).unwrap();
    let inputs = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let mut writer = crate::runs::RunWriter::create_in(store.path(), "references").unwrap();
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let active = crate::run_scope::ActiveScope::begin("attachment-fixture");
    let captured = crate::run_scope::scoped(active.scope().clone(), async {
        let _settings = crate::review_run::settings::freeze_for_run(Default::default());
        capture_named_inputs(&bus, &config, &provided, 100, &inputs, &mut writer)
            .await
            .unwrap()
    })
    .await;
    drop(selected);
    assert!(captured.planning_inputs.is_empty());
    assert!(config.extraction.extra_inputs.is_empty());
    let read = |key: &str| std::fs::read_to_string(&captured.resolved_inputs[key]).unwrap();
    let inventory = read("attachment-01-folder");
    assert!(inventory.contains("replication"));
    assert!(inventory.contains("scripts/analysis.do"));
    assert!(!inventory.contains(".private"));
    assert!(!inventory.contains(inputs.path().to_str().unwrap()));
    let copy = std::path::Path::new(&captured.runtime_extra_sources["attachment-01-folder"]);
    assert_eq!(
        std::fs::read_to_string(copy.join("scripts/analysis.do")).unwrap(),
        "reg y x, robust"
    );
    assert!(!copy.join(".private").exists());
    assert!(read("attachment-02-document").contains("reg y x, robust"));
    if pdf {
        let text = read("attachment-03-document");
        assert!(text.contains("Research finding 1"));
        assert!(text.contains("<!-- PAGE 1 -->"));
    }
    let manifest = writer
        .finish(crate::runs::RunFinishMeta {
            extra_input_sources: captured.extra_sources.clone(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(manifest.extra_input_sources, provided);
    assert_eq!(manifest.extra_inputs, captured.persisted_inputs);
}

#[tokio::test]
async fn a_document_that_cannot_be_read_is_named() {
    let selected = tempfile::tempdir().unwrap();
    let appendix = selected.path().join("Online appendix.docx");
    std::fs::write(&appendix, "not a Word file").unwrap();
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.extraction.method = "pdftotext".into();
    let mut provided = HashMap::new();
    crate::commands::attachments::add(&mut provided, vec![appendix.to_string_lossy().into_owned()])
        .unwrap();
    let inputs = tempfile::tempdir().unwrap();
    let store = tempfile::tempdir().unwrap();
    let mut writer = crate::runs::RunWriter::create_in(store.path(), "unreadable").unwrap();
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let active = crate::run_scope::ActiveScope::begin("unreadable-attachment-fixture");
    let captured = crate::run_scope::scoped(active.scope().clone(), async {
        let _settings = crate::review_run::settings::freeze_for_run(Default::default());
        capture_named_inputs(&bus, &config, &provided, 100, &inputs, &mut writer).await
    })
    .await;
    let error = captured.err().unwrap();
    assert!(
        error.starts_with("Optional document · Online appendix.docx: "),
        "{error}"
    );
    assert_eq!(
        name_failure("Appendix", "Pipeline cancelled".into()),
        "Pipeline cancelled"
    );
}

#[test]
fn a_file_over_the_workflow_limit_is_refused_in_megabytes() {
    let selected = tempfile::tempdir().unwrap();
    let data = selected.path().join("data.txt");
    std::fs::write(&data, vec![b'x'; 1_250_000]).unwrap();
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.extraction.extra_inputs = vec![crate::pipeline_config::InputSlot {
        key: "data".into(),
        label: "Data".into(),
        max_bytes: 1_000_000,
        ..Default::default()
    }];
    let provided = HashMap::from([("data".into(), data.to_string_lossy().into_owned())]);
    assert_eq!(
        crate::commands::validate_named_input_paths(&config, &provided, true).unwrap_err(),
        "Named input 'Data' is 1.25 MB; its workflow allows 1 MB"
    );
}
