//! Snapshots regression coverage.

use super::*;

#[test]
fn runtime_snapshot_identity_is_order_stable_and_value_sensitive() {
    let snapshot = || {
        let mut config = empty_test_config();
        config.variables = ["alpha", "beta"]
            .into_iter()
            .map(|key| crate::pipeline_config::VarSpec {
                key: key.to_string(),
                ..Default::default()
            })
            .collect();
        config.extraction.extra_inputs = vec![crate::pipeline_config::InputSlot {
            key: "rubric".to_string(),
            ..Default::default()
        }];
        RunSnapshot {
            review_handoff_id: None,
            author_note: None,
            style_examples: None,
            settings: crate::settings::Settings::default(),
            config,
            profile_name: "test".to_string(),
            config_fingerprint: "profile-base".to_string(),
            fingerprint: "profile-base".to_string(),
            workflow_source: String::new(),
            workflow_fingerprint: String::new(),
            workflow_json: String::new(),
            specialist_catalog_revision: String::new(),
            agent_overrides: None,
        }
    };
    let variables_a = std::collections::HashMap::from([
        ("alpha".to_string(), "one".to_string()),
        ("beta".to_string(), "two".to_string()),
    ]);
    let variables_b = std::collections::HashMap::from([
        ("beta".to_string(), "two".to_string()),
        ("alpha".to_string(), "one".to_string()),
    ]);
    let inputs =
        std::collections::HashMap::from([("rubric".to_string(), "/tmp/rubric.pdf".to_string())]);
    let first = bind_runtime_snapshot(snapshot(), &variables_a, &inputs)
        .unwrap()
        .fingerprint;
    let reordered = bind_runtime_snapshot(snapshot(), &variables_b, &inputs)
        .unwrap()
        .fingerprint;
    assert_eq!(first, reordered);

    let changed = bind_runtime_snapshot(
        snapshot(),
        &std::collections::HashMap::from([
            ("alpha".to_string(), "changed".to_string()),
            ("beta".to_string(), "two".to_string()),
        ]),
        &inputs,
    )
    .unwrap()
    .fingerprint;
    assert_ne!(first, changed);

    // A batch and a single launch both compare this fingerprint with the
    // preview. Changing an optional document invalidates it in either case.
    let folder = tempfile::tempdir().unwrap();
    let with_document = |name: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, "Context").unwrap();
        let mut with_attachment = inputs.clone();
        crate::commands::attachments::add(
            &mut with_attachment,
            vec![path.to_str().unwrap().to_owned()],
        )
        .unwrap();
        bind_runtime_snapshot(snapshot(), &variables_a, &with_attachment)
            .unwrap()
            .fingerprint
    };
    let attached = with_document("notes.md");
    assert_ne!(first, attached);
    assert_eq!(attached, with_document("notes.md"));
    assert_ne!(attached, with_document("appendix.md"));

    let first_launch = bind_foreground_launch(
        bind_runtime_snapshot(snapshot(), &variables_a, &inputs).unwrap(),
        "/papers/a.pdf",
        None,
        false,
    )
    .unwrap()
    .fingerprint;
    let other_path = bind_foreground_launch(
        bind_runtime_snapshot(snapshot(), &variables_a, &inputs).unwrap(),
        "/papers/b.pdf",
        None,
        false,
    )
    .unwrap()
    .fingerprint;
    let other_diff = bind_foreground_launch(
        bind_runtime_snapshot(snapshot(), &variables_a, &inputs).unwrap(),
        "/papers/a.pdf",
        None,
        true,
    )
    .unwrap()
    .fingerprint;
    assert_ne!(first_launch, other_path);
    assert_ne!(first_launch, other_diff);
}

#[test]
fn profile_snapshot_identity_is_stable_across_nested_override_map_order() {
    let selections = |first: &str, second: &str| {
        let mut values = std::collections::HashMap::new();
        for key in [first, second] {
            values.insert(
                key.to_string(),
                crate::settings::ModelSelection::Pinned {
                    model: format!("{key}-model"),
                },
            );
        }
        values
    };
    let efforts = |entries: [(&str, &str); 2]| {
        let mut values = std::collections::HashMap::new();
        for (key, effort) in entries {
            values.insert(key.to_string(), effort.to_string());
        }
        values
    };

    let settings_a = crate::settings::Settings {
        default_parallel_model_overrides: selections("claude:cli", "codex:cli"),
        default_parallel_effort_overrides: efforts([
            ("claude:cli", "high"),
            ("codex:cli", "medium"),
        ]),
        ..Default::default()
    };
    let settings_b = crate::settings::Settings {
        default_parallel_model_overrides: selections("codex:cli", "claude:cli"),
        default_parallel_effort_overrides: efforts([
            ("codex:cli", "medium"),
            ("claude:cli", "high"),
        ]),
        ..Default::default()
    };

    let step = |model_overrides, effort_overrides| crate::pipeline_config::StepConfig {
        id: "parallel".into(),
        phase: crate::pipeline_config::Phase::Parallel,
        model_overrides,
        effort_overrides,
        ..Default::default()
    };
    let mut config_a = empty_test_config();
    config_a.steps = vec![step(
        selections("claude:cli", "codex:cli"),
        efforts([("claude:cli", "high"), ("codex:cli", "medium")]),
    )];
    let mut config_b = empty_test_config();
    config_b.steps = vec![step(
        selections("codex:cli", "claude:cli"),
        efforts([("codex:cli", "medium"), ("claude:cli", "high")]),
    )];

    let first = stable_snapshot_fingerprint(&(settings_a, config_a)).unwrap();
    let reordered = stable_snapshot_fingerprint(&(settings_b, config_b)).unwrap();
    assert_eq!(first, reordered);
}

#[test]
fn parallel_override_snapshot_identity_is_order_stable_and_value_sensitive() {
    let snapshot = || RunSnapshot {
        review_handoff_id: None,
        author_note: None,
        style_examples: None,
        settings: crate::settings::Settings::default(),
        config: empty_test_config(),
        profile_name: "test".to_string(),
        config_fingerprint: "profile-base".to_string(),
        fingerprint: "profile-base".to_string(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        workflow_json: String::new(),
        specialist_catalog_revision: String::new(),
        agent_overrides: None,
    };
    let overrides = |entries: [(&str, &str, &str); 2]| {
        let mut model_overrides = std::collections::HashMap::new();
        let mut effort_overrides = std::collections::HashMap::new();
        for (key, model, effort) in entries {
            model_overrides.insert(
                key.to_string(),
                crate::settings::ModelSelection::Pinned {
                    model: model.to_string(),
                },
            );
            effort_overrides.insert(key.to_string(), effort.to_string());
        }
        RunModelOverrides {
            agents: vec!["claude".into(), "codex".into()],
            model_overrides,
            effort_overrides,
            ..Default::default()
        }
    };

    let first = bind_model_overrides(
        snapshot(),
        Some(&overrides([
            ("claude:cli", "claude-model", "high"),
            ("codex:cli", "codex-model", "medium"),
        ])),
    )
    .unwrap()
    .fingerprint;
    let reordered = bind_model_overrides(
        snapshot(),
        Some(&overrides([
            ("codex:cli", "codex-model", "medium"),
            ("claude:cli", "claude-model", "high"),
        ])),
    )
    .unwrap()
    .fingerprint;
    assert_eq!(first, reordered);

    let changed = bind_model_overrides(
        snapshot(),
        Some(&overrides([
            ("claude:cli", "different-model", "high"),
            ("codex:cli", "codex-model", "medium"),
        ])),
    )
    .unwrap()
    .fingerprint;
    assert_ne!(first, changed);
}

#[test]
fn snapshot_fingerprint_tracks_secrets_without_exposing_them() {
    let mut settings = crate::settings::Settings {
        openai_api_key: "raw-secret-one".to_string(),
        ..Default::default()
    };
    let first = settings_for_snapshot_fingerprint(&settings);
    let serialized = serde_json::to_string(&first).unwrap();
    assert!(!serialized.contains("raw-secret-one"));
    assert!(first.openai_api_key.starts_with("<digest:"));

    settings.openai_api_key = "raw-secret-two".to_string();
    let second = settings_for_snapshot_fingerprint(&settings);
    assert_ne!(first.openai_api_key, second.openai_api_key);
}

#[test]
fn one_run_parallel_override_replaces_explicit_and_inherited_parallel_agents() {
    let mut config = empty_test_config();
    config.steps = vec![
        crate::pipeline_config::StepConfig {
            id: "explicit".into(),
            phase: crate::pipeline_config::Phase::Parallel,
            agents: vec!["claude".into()],
            model: "old-model".into(),
            ..Default::default()
        },
        crate::pipeline_config::StepConfig {
            id: "inherited".into(),
            phase: crate::pipeline_config::Phase::Parallel,
            ..Default::default()
        },
        crate::pipeline_config::StepConfig {
            id: "sequential".into(),
            phase: crate::pipeline_config::Phase::Sequential,
            agents: vec!["antigravity".into()],
            ..Default::default()
        },
    ];
    let snapshot = RunSnapshot {
        review_handoff_id: None,
        author_note: None,
        style_examples: None,
        settings: crate::settings::Settings::default(),
        config,
        profile_name: "Test".into(),
        config_fingerprint: "base".into(),
        fingerprint: "base".into(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        workflow_json: String::new(),
        specialist_catalog_revision: String::new(),
        agent_overrides: None,
    };
    let overrides = RunModelOverrides {
        agents: vec!["codex".into(), "antigravity".into()],
        model_overrides: std::collections::HashMap::from([(
            "codex:cli".into(),
            crate::settings::ModelSelection::Pinned {
                model: "gpt-exact".into(),
            },
        )]),
        effort_overrides: std::collections::HashMap::from([("codex:cli".into(), "high".into())]),
        ..Default::default()
    };

    let bound = bind_model_overrides(snapshot, Some(&overrides)).unwrap();

    for step in &bound.config.steps[..2] {
        assert_eq!(step.agents, vec!["codex", "antigravity"]);
        assert!(step.model.is_empty());
        assert_eq!(
            step.model_overrides["codex:cli"],
            crate::settings::ModelSelection::Pinned {
                model: "gpt-exact".into()
            }
        );
    }
    assert_eq!(bound.config.steps[2].agents, vec!["antigravity"]);
    assert_ne!(bound.fingerprint, "base");
    assert_eq!(bound.config_fingerprint, "base");
}

#[test]
fn added_models_skip_pipeline_checks_and_editorial_stages_keep_one_editor() {
    use crate::pipeline_config::{Phase, StepConfig, StepKind};
    let mut config = empty_test_config();
    config.steps = vec![
        StepConfig {
            id: "review".into(),
            phase: Phase::Parallel,
            ..Default::default()
        },
        StepConfig {
            id: "editor".into(),
            phase: Phase::Parallel,
            output_schema: Some(serde_json::json!({
                "type": "object",
                "x-pipeline-editorial-stage": "candidates-v1"
            })),
            ..Default::default()
        },
        StepConfig {
            id: "check".into(),
            phase: Phase::Parallel,
            kind: StepKind::Analyzer,
            ..Default::default()
        },
    ];
    let snapshot = RunSnapshot {
        review_handoff_id: None,
        author_note: None,
        style_examples: None,
        settings: crate::settings::Settings::default(),
        config,
        profile_name: "Test".into(),
        config_fingerprint: "base".into(),
        fingerprint: "base".into(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        workflow_json: String::new(),
        specialist_catalog_revision: String::new(),
        agent_overrides: None,
    };
    let overrides = RunModelOverrides {
        agents: vec!["codex".into(), "claude".into()],
        ..Default::default()
    };

    let bound = bind_model_overrides(snapshot, Some(&overrides)).unwrap();

    assert_eq!(bound.config.steps[0].agents, vec!["codex", "claude"]);
    assert_eq!(bound.config.steps[1].agents, vec!["codex"]);
    assert!(bound.config.steps[2].agents.is_empty());

    // Settings with several Parallel models follow the same rule.
    let mut defaults = bound.config.clone();
    defaults.steps[1].agents.clear();
    let settings = crate::settings::Settings {
        default_parallel_agents: vec!["claude".into(), "codex".into()],
        ..Default::default()
    };
    crate::pipeline_config::apply_agent_defaults(&mut defaults, &settings);
    assert_eq!(defaults.steps[1].agents, vec!["claude"]);
    assert!(defaults.steps[2].agents.is_empty());
}

#[test]
fn one_run_merge_override_replaces_the_workflow_merge_provider_and_policy() {
    let mut config = empty_test_config();
    config.merge.agents = vec!["antigravity".into()];
    let snapshot = RunSnapshot {
        review_handoff_id: None,
        author_note: None,
        style_examples: None,
        settings: crate::settings::Settings::default(),
        config,
        profile_name: "Test".into(),
        config_fingerprint: "base".into(),
        fingerprint: "base".into(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        workflow_json: String::new(),
        specialist_catalog_revision: String::new(),
        agent_overrides: None,
    };
    let overrides = RunModelOverrides {
        agents: vec!["claude".into(), "codex".into()],
        merge_agent: Some("codex".into()),
        merge_model_overrides: std::collections::HashMap::from([(
            "codex:cli".into(),
            crate::settings::ModelSelection::Pinned {
                model: "gpt-merge".into(),
            },
        )]),
        merge_effort_overrides: std::collections::HashMap::from([(
            "codex:cli".into(),
            "high".into(),
        )]),
        ..Default::default()
    };

    let bound = bind_model_overrides(snapshot, Some(&overrides)).unwrap();

    assert!(bound.config.merge.agents.is_empty());
    assert_eq!(bound.settings.merge_agent(), "codex");
    assert_eq!(
        bound.settings.merge_model_selection("codex"),
        Some(crate::settings::ModelSelection::Pinned {
            model: "gpt-merge".into()
        })
    );
    assert_eq!(bound.settings.merge_effort("codex"), "high");
    assert_ne!(bound.fingerprint, "base");
}

#[test]
fn rerun_variables_overlay_new_defaults_like_a_fresh_run() {
    let mut config = empty_test_config();
    config.variables = vec![
        crate::pipeline_config::VarSpec {
            key: "kept".to_string(),
            default: "declared".to_string(),
            ..Default::default()
        },
        crate::pipeline_config::VarSpec {
            key: "added_later".to_string(),
            default: "new default".to_string(),
            ..Default::default()
        },
    ];
    let parent = std::collections::HashMap::from([("kept".to_string(), "chosen".to_string())]);

    let variables = rerun_variables(&config, &parent, Default::default()).unwrap();

    assert_eq!(variables["kept"], "chosen");
    assert_eq!(variables["added_later"], "new default");
    validate_runtime_bindings(&config, &variables, &Default::default(), true).unwrap();
}

#[test]
fn rerun_drops_variables_and_named_inputs_the_edited_workflow_removed() {
    let mut config = empty_test_config();
    config.variables = vec![crate::pipeline_config::VarSpec {
        key: "kept".to_string(),
        ..Default::default()
    }];
    config.extraction.extra_inputs =
        vec![serde_json::from_value(serde_json::json!({"key": "data"})).unwrap()];
    let parent = std::collections::HashMap::from([
        ("kept".to_string(), "chosen".to_string()),
        ("journal".to_string(), "Econometrica".to_string()),
    ]);
    let sources = std::collections::HashMap::from([
        ("data".to_string(), "/inputs/data.csv".to_string()),
        ("appendix".to_string(), "/inputs/appendix.pdf".to_string()),
    ]);

    let variables = rerun_variables(&config, &parent, Default::default()).unwrap();
    let sources = rerun_extra_input_sources(&config, &sources);

    assert_eq!(variables.len(), 1);
    assert_eq!(variables["kept"], "chosen");
    assert_eq!(sources.len(), 1);
    assert_eq!(sources["data"], "/inputs/data.csv");
    validate_runtime_bindings(&config, &variables, &sources, true).unwrap();
}

#[test]
fn a_run_with_a_secret_resumes_only_with_the_secret_entered_again_and_never_keeps_it() {
    let mut config = empty_test_config();
    config.variables = vec![
        crate::pipeline_config::VarSpec {
            key: "token".to_string(),
            label: "Token".to_string(),
            required: true,
            secret: true,
            ..Default::default()
        },
        crate::pipeline_config::VarSpec {
            key: "plain".to_string(),
            ..Default::default()
        },
    ];
    let parent = durable_variables(
        &config,
        &std::collections::HashMap::from([("token".to_string(), "original".to_string())]),
    );
    assert!(!serde_json::to_string(&parent).unwrap().contains("original"));

    // The saved run can only offer the placeholder, which is refused.
    assert_eq!(
        secrets_to_reenter(&config, &parent)
            .iter()
            .map(|spec| spec.key.as_str())
            .collect::<Vec<_>>(),
        ["token"]
    );
    let without = rerun_variables(&config, &parent, Default::default()).unwrap();
    let refused =
        validate_runtime_bindings(&config, &without, &Default::default(), true).unwrap_err();
    assert!(refused.contains("must be entered again"), "{refused}");

    let entered = std::collections::HashMap::from([("token".to_string(), "typed".to_string())]);
    let variables = rerun_variables(&config, &parent, entered).unwrap();
    validate_runtime_bindings(&config, &variables, &Default::default(), true).unwrap();
    assert_eq!(variables["token"], "typed");

    // The child run's manifest is as redacted as its parent's.
    let child = durable_variables(&config, &variables);
    assert!(!serde_json::to_string(&child).unwrap().contains("typed"));
    assert_eq!(secrets_to_reenter(&config, &child).len(), 1);

    // Only declared secrets may arrive this way.
    let error = rerun_variables(
        &config,
        &parent,
        std::collections::HashMap::from([("plain".to_string(), "x".to_string())]),
    )
    .unwrap_err();
    assert!(error.contains("not a secret variable"), "{error}");
}

#[test]
fn author_note_snapshot_is_normalized_optional_and_value_sensitive() {
    let snapshot = RunSnapshot {
        review_handoff_id: None,
        author_note: None,
        style_examples: None,
        settings: crate::settings::Settings::default(),
        config: empty_test_config(),
        profile_name: "test".into(),
        config_fingerprint: "config".into(),
        fingerprint: "runtime".into(),
        workflow_source: String::new(),
        workflow_fingerprint: String::new(),
        workflow_json: String::new(),
        specialist_catalog_revision: String::new(),
        agent_overrides: None,
    };
    let empty = bind_author_note(snapshot.clone(), Some(" \r\n ")).unwrap();
    assert_eq!(empty.fingerprint, snapshot.fingerprint);
    assert!(empty.author_note.is_none());
    let first = bind_author_note(snapshot.clone(), Some(" Model\r\nassumptions ")).unwrap();
    let normalized = bind_author_note(snapshot.clone(), Some("Model\nassumptions")).unwrap();
    assert_eq!(first.fingerprint, normalized.fingerprint);
    assert_eq!(first.config_fingerprint, snapshot.config_fingerprint);
    assert_ne!(first.fingerprint, empty.fingerprint);
    assert_ne!(
        first.fingerprint,
        bind_author_note(snapshot.clone(), Some("Presentation"))
            .unwrap()
            .fingerprint
    );
    assert_eq!(first.author_note.as_deref(), Some("Model\nassumptions"));
    assert!(bind_author_note(snapshot, Some(&"x".repeat(4001))).is_err());
}

#[test]
fn style_examples_bind_only_for_declaude_editors_and_join_the_fingerprint() {
    let directory = tempfile::tempdir().unwrap();
    let folder = directory.path().join("researcher");
    crate::researcher::save_note(&folder, crate::researcher::Note::Style, "Short openings.")
        .unwrap();
    let snapshot = |ids: &[&str]| {
        let mut config = empty_test_config();
        config.steps = ids
            .iter()
            .map(|id| crate::pipeline_config::StepConfig {
                id: (*id).into(),
                enabled: true,
                ..Default::default()
            })
            .collect();
        RunSnapshot {
            review_handoff_id: None,
            author_note: None,
            style_examples: None,
            settings: crate::settings::Settings::default(),
            config,
            profile_name: "test".into(),
            config_fingerprint: "config".into(),
            fingerprint: "runtime".into(),
            workflow_source: String::new(),
            workflow_fingerprint: String::new(),
            workflow_json: String::new(),
            specialist_catalog_revision: String::new(),
            agent_overrides: None,
        }
    };
    let declaude = snapshot(&["declaude_referee_1", "declaude_editor"]);

    // Not asked for: nothing is read and the plan is unchanged.
    let off = bind_style_examples_from(declaude.clone(), None).unwrap();
    assert!(off.style_examples.is_none());
    assert_eq!(off.fingerprint, declaude.fingerprint);

    let on = bind_style_examples_from(declaude.clone(), Some(&folder)).unwrap();
    let block = on.style_examples.as_deref().unwrap();
    assert!(block.contains("Short openings."));
    assert_ne!(on.fingerprint, declaude.fingerprint);
    // The workflow itself is not changed by binding; the run applies it.
    assert_eq!(on.config_fingerprint, declaude.config_fingerprint);
    assert!(on
        .config
        .steps
        .iter()
        .all(|step| step.system_prompt.is_empty()));

    // Different notes give a different plan, so a change before launch is caught.
    crate::researcher::save_note(&folder, crate::researcher::Note::Style, "Long openings.")
        .unwrap();
    let changed = bind_style_examples_from(declaude.clone(), Some(&folder)).unwrap();
    assert_ne!(changed.fingerprint, on.fingerprint);

    // A workflow without Declaude's editors takes none, even when asked.
    let referee = snapshot(&["contribution", "technical"]);
    let other = bind_style_examples_from(referee.clone(), Some(&folder)).unwrap();
    assert!(other.style_examples.is_none());
    assert_eq!(other.fingerprint, referee.fingerprint);

    // Nothing in About you: nothing to send.
    let empty = tempfile::tempdir().unwrap();
    let none = bind_style_examples_from(declaude.clone(), Some(empty.path())).unwrap();
    assert!(none.style_examples.is_none());
    assert_eq!(none.fingerprint, declaude.fingerprint);
}
