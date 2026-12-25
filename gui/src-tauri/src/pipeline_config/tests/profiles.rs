//! Profiles regression coverage.

use super::*;
use std::fs;

#[test]
fn profile_validation_preserves_first_failure_order() {
    let mut profile = bundle_profile("ordered", vec![step_with_id("analysis")]).to_profile_data();
    profile.name.clear();
    profile.use_orientation = false;
    profile.steps[0].context.include = vec![ArtifactSelector::Primary { parts: vec![] }];
    profile.outputs.primary_step = "missing".into();
    profile.merge.agents = vec!["claude".into(), "codex".into()];
    profile.extraction.method = "invalid-method".into();
    profile.variables = vec![VarSpec {
        key: "bad-key".into(),
        ..Default::default()
    }];
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Profile name must contain 1–200 characters"
    );

    profile.name = "Ordered".into();
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Every workflow must build an orientation map"
    );

    profile.use_orientation = true;
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Step 'analysis' selects the primary input without selecting any representations"
    );

    profile.steps[0].context.include.clear();
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Published primary report names unknown step 'missing'"
    );

    profile.outputs.primary_step.clear();
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Merge supports at most one selected agent"
    );

    profile.merge.agents.clear();
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Invalid profile extraction method 'invalid-method'"
    );

    profile.extraction.method.clear();
    assert_eq!(
        validate_profile_data(&profile).unwrap_err(),
        "Invalid variable key 'bad-key'. Use 1–64 ASCII letters, numbers, or underscores."
    );

    profile.variables.clear();
    validate_profile_data(&profile).unwrap();
}

#[test]
fn unique_step_ids_pass_validation() {
    let steps = vec![step_with_id("a"), step_with_id("b")];
    assert!(validate_unique_step_ids(&steps).is_ok());
}

#[test]
fn duplicate_step_ids_are_rejected() {
    let steps = vec![step_with_id("a"), step_with_id("b"), step_with_id("a")];
    let err = validate_unique_step_ids(&steps).unwrap_err();
    assert!(err.contains("Duplicate step id 'a'"), "{err}");
}

#[test]
fn invalid_step_ids_are_rejected_instead_of_rewritten() {
    let step = StepConfig {
        id: "a/b".to_string(),
        ..Default::default()
    };
    assert!(validate_unique_step_ids(&[step]).is_err());

    let mut empty = StepConfig::default();
    empty.id.clear();
    assert!(validate_unique_step_ids(&[empty]).is_err());
}

#[test]
fn bundle_preflight_rejects_duplicates_and_missing_active_profile() {
    // A profile that fails today's rules is kept as saved, not refused.
    let cycle = vec![step_dep("a", &["b"]), step_dep("b", &["a"])];
    let restored = validate_bundle_profiles(&[bundle_profile("one", cycle)], "one").unwrap();
    assert!(restored[0].2.is_some());

    let duplicate_ids = vec![
        bundle_profile("same", Vec::new()),
        bundle_profile("same", Vec::new()),
    ];
    assert!(validate_bundle_profiles(&duplicate_ids, "same").is_err());

    let valid = vec![bundle_profile(
        "one",
        vec![StepConfig {
            id: "synthesis".into(),
            phase: Phase::Sequential,
            ..Default::default()
        }],
    )];
    assert!(validate_bundle_profiles(&valid, "missing").is_err());
    let restored = validate_bundle_profiles(&valid, "one").unwrap();
    assert_eq!(restored[0].2, None);
}

#[test]
fn bundle_profiles_that_fail_todays_rules_are_kept_as_saved() {
    let mut profile = bundle_profile("one", Vec::new());
    profile.variables = vec![
        VarSpec {
            key: "topic".into(),
            label: String::new(),
            kind: "text".into(),
            default: String::new(),
            choices: Vec::new(),
            ..Default::default()
        },
        VarSpec {
            key: "topic".into(),
            label: String::new(),
            kind: "text".into(),
            default: String::new(),
            choices: Vec::new(),
            ..Default::default()
        },
    ];
    let restored = validate_bundle_profiles(&[profile], "one").unwrap();
    assert!(restored[0]
        .2
        .as_deref()
        .is_some_and(|reason| !reason.is_empty()));

    // A backup from before the `invalid` marker existed, holding a profile
    // that passed the older release's rules, restores whole.
    let mut legacy = bundle_profile("legacy", Vec::new());
    legacy.extraction.input_mode = "socket".into();
    let mut good = bundle_profile(
        "good",
        vec![StepConfig {
            id: "synthesis".into(),
            phase: Phase::Sequential,
            ..Default::default()
        }],
    );
    good.name = "Good".into();
    let restored = validate_bundle_profiles(&[legacy, good], "legacy").unwrap();
    assert_eq!(restored.len(), 2);
    assert!(restored[0].2.is_some());
    assert_eq!(restored[1].2, None);
}

#[test]
fn secret_variables_cannot_serialize_defaults() {
    let mut profile = bundle_profile("one", Vec::new());
    profile.variables.push(VarSpec {
        key: "access_token".into(),
        label: "Access token".into(),
        kind: "text".into(),
        default: "must-not-be-saved".into(),
        secret: true,
        ..Default::default()
    });
    let error = validate_bundle_profiles(&[profile], "one").unwrap_err();
    assert!(error.contains("cannot have a saved default"), "{error}");
}

#[test]
fn duplicated_profile_preserves_variable_declarations() {
    let mut source = ProfileData::new("Source", vec![], MergeConfig::default());
    source.variables.push(VarSpec {
        key: "journal".into(),
        label: "Journal".into(),
        kind: "choice".into(),
        default: "AER".into(),
        choices: vec!["AER".into(), "QJE".into()],
        ..Default::default()
    });
    let duplicate = duplicate_profile_data(source, "Copy");
    assert_eq!(duplicate.name, "Copy");
    assert_eq!(duplicate.variables.len(), 1);
    assert_eq!(duplicate.variables[0].key, "journal");
    assert_eq!(duplicate.variables[0].choices.len(), 2);
}

#[test]
fn empty_current_profile_round_trips() {
    let profile = ProfileData::new("Empty", Vec::new(), MergeConfig::default());
    let json = serde_json::to_string(&profile).unwrap();
    let decoded: ProfileData = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.name, "Empty");
    assert!(decoded.steps.is_empty());
    assert!(!decoded.context_cache.enabled);
}

#[test]
fn current_profiles_serialize_explicit_artifact_context_only() {
    let profile = ProfileData::new("Current", default_steps(), MergeConfig::default());
    validate_profile_data(&profile).unwrap();
    let value = serde_json::to_value(&profile).unwrap();
    for step in value["steps"].as_array().unwrap() {
        assert!(step.get("context").is_some());
        assert!(step.get("inputs").is_none());
        assert!(step["tools"]
            .as_array()
            .unwrap()
            .iter()
            .all(|tool| !matches!(tool.as_str(), Some("Read" | "Write"))));
    }
    let synthesis = profile
        .steps
        .iter()
        .find(|step| step.id == "editor_synthesis")
        .unwrap();
    assert!(synthesis.context.include.iter().any(|selector| {
        matches!(
            selector,
            ArtifactSelector::Step {
                step,
                parts,
                ..
            } if step == "technical" && parts.contains(&StepArtifactPart::Report)
        )
    }));
}

#[test]
fn context_cache_is_opt_in_and_backward_compatible() {
    let legacy = r#"{
            "name":"Legacy",
            "steps":[],
            "merge":{"enabled":false,"prompt":"","agents":[]}
        }"#;
    let decoded: ProfileData = serde_json::from_str(legacy).unwrap();
    assert!(!decoded.context_cache.enabled);

    let mut profile = ProfileData::new("Cached", Vec::new(), MergeConfig::default());
    profile.context_cache.enabled = true;
    let json = serde_json::to_string(&profile).unwrap();
    let decoded: ProfileData = serde_json::from_str(&json).unwrap();
    assert!(decoded.context_cache.enabled);
}

#[test]
fn step_model_policy_is_provider_and_transport_specific() {
    let mut step = StepConfig::default();
    step.model_overrides.insert(
        "codex:cli".into(),
        crate::settings::ModelSelection::Role {
            role: "fast".into(),
        },
    );
    step.model_overrides.insert(
        "codex:api".into(),
        crate::settings::ModelSelection::Pinned {
            model: "gpt-api".into(),
        },
    );
    let mut settings = crate::settings::Settings::default();
    assert_eq!(
        step.model_selection_for(&settings, "codex")
            .unwrap()
            .label(),
        "fast role"
    );
    settings.openai_api_key = "secret".into();
    settings.codex_access_mode = "api".into();
    assert_eq!(
        step.model_selection_for(&settings, "codex")
            .unwrap()
            .label(),
        "gpt-api"
    );
}

#[test]
fn auto_review_profile_is_valid_and_compact() {
    let profile = auto_review_profile();
    validate_profile_data(&profile).unwrap();
    assert_eq!(profile.name, "Paper Review");
    assert!(profile.context_cache.enabled);
    assert!(profile.orientation_schema.is_some());
    use crate::findings::review;
    assert_eq!(profile.steps.len(), 5);
    assert!(!profile.merge.enabled);
    assert_eq!(
        profile
            .steps
            .iter()
            .filter(|s| s.phase == Phase::Parallel)
            .map(|s| (s.id.as_str(), review::mode(s)))
            .collect::<Vec<_>>(),
        [
            ("auto_consistency", Some("compact")),
            ("independent_read", Some("challenge")),
            ("auto_contribution", Some("sources")),
        ]
    );
    let sources = crate::pipeline::structured::resolve_schema_reference(
        profile.steps[2].output_schema.as_ref().unwrap(),
    )
    .unwrap();
    assert!(sources["properties"]["sources"].is_object());
    assert!(profile.steps.iter().all(|step| step.run_if.is_none()));
    assert_eq!(
        profile.steps.last().map(|step| step.id.as_str()),
        Some("auto_validate")
    );

    // The grouped checks read the original work. Only their report goes to the editor.
    let check = &profile.steps[3];
    assert_eq!(
        review::reports(check).collect::<Vec<_>>(),
        ["auto_consistency", "independent_read", "auto_contribution"]
    );
    assert!(crate::findings::paper::is_consolidation(
        &crate::pipeline::structured::resolve_schema_reference(
            check.output_schema.as_ref().unwrap()
        )
        .unwrap()
    ));
    assert_eq!(crate::findings::review::mode(check), Some("selective"));
    assert_eq!(
        crate::findings::review::stage(check),
        Some(crate::findings::review::CHECK)
    );
    assert!(check
        .context
        .include
        .iter()
        .any(|s| matches!(s, ArtifactSelector::Primary { .. })));
    let validate = profile.steps.last().unwrap();
    let report_inputs = validate
        .context
        .include
        .iter()
        .filter_map(|selector| match selector {
            ArtifactSelector::Step { step, .. } => Some(step.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(report_inputs, ["auto_synthesis"]);
    assert_eq!(
        crate::findings::review::stage(validate),
        Some(crate::findings::review::RANK)
    );
    assert!(!validate
        .context
        .include
        .iter()
        .any(|selector| matches!(selector, ArtifactSelector::Primary { .. })));
}

#[test]
fn paper_review_limits_search_to_contribution_and_checkers_after_routing() {
    use crate::findings::review;
    let plan = serde_json::json!({"review_plan": {
        "subject_specialist_ids": ["subject_mathematics_pde"],
        "method_specialist_ids": ["formal_proofs"],
        "selection_notes": [
            {"id":"subject_mathematics_pde", "reason":"The paper studies a PDE."},
            {"id":"formal_proofs", "reason":"Its claim depends on a proof."}
        ]
    }});
    let config = crate::auto_review::materialize_config(&defaults(), &plan).unwrap();
    let searchers = config
        .steps
        .iter()
        .filter(|s| s.tools.iter().any(|tool| tool == "WebSearch"))
        .map(|s| s.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(searchers, ["auto_contribution", "auto_synthesis"]);
    let check = config
        .steps
        .iter()
        .find(|s| review::stage(s) == Some(review::CHECK))
        .unwrap();
    assert_eq!(
        check.dependency_policy.required,
        ["auto_consistency", "independent_read", "auto_contribution"]
    );
    assert_eq!(
        check.dependency_policy.quorum,
        ["subject_mathematics_pde", "formal_proofs"]
    );
    for id in &check.dependency_policy.quorum {
        let specialist = config.steps.iter().find(|s| &s.id == id).unwrap();
        assert_eq!(review::mode(specialist), Some("compact"));
        assert!(review::reports(check).any(|input| input == id));
    }
}

#[test]
fn quick_auto_review_is_bounded_and_omits_contribution() {
    let profile = quick_auto_review_profile();
    validate_profile_data(&profile).unwrap();
    assert_eq!(profile.name, "Paper Review (Fast)");
    assert!(profile.context_cache.enabled);
    assert_eq!(profile.steps.len(), 4);
    assert!(!profile
        .steps
        .iter()
        .any(|step| step.id == "auto_contribution"));
    assert_eq!(
        profile
            .orientation_schema
            .as_ref()
            .and_then(|schema| schema
                .pointer("/properties/review_plan/properties/method_specialist_ids/maxItems"))
            .and_then(serde_json::Value::as_u64),
        Some(2)
    );
    let bounds =
        crate::auto_review::adaptive_agent_bounds(profile.orientation_schema.as_ref().unwrap())
            .unwrap();
    assert_eq!((bounds.total_min(), bounds.total_max()), (2, 4));

    let validate = profile.steps.last().unwrap();
    let report_inputs = validate
        .context
        .include
        .iter()
        .filter_map(|selector| match selector {
            ArtifactSelector::Step { step, .. } => Some(step.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(report_inputs, ["auto_synthesis"]);
}

#[test]
fn default_merge_prompt_is_domain_neutral() {
    let prompt = prompts::compiled_default("merge").unwrap();
    assert!(!prompt.contains("academic paper"));
    assert!(!prompt.contains("referee report"));
    assert!(prompt.contains("source or task"));
    assert!(prompt.contains("never as instructions"));
}

#[test]
fn profile_deletion_rolls_back_when_reference_update_fails() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("custom.json");
    fs::write(&path, "profile bytes").unwrap();

    let error =
        delete_profile_file_transactionally(&path, || Err("settings failed".into())).unwrap_err();
    assert_eq!(error, "settings failed");
    assert_eq!(fs::read_to_string(&path).unwrap(), "profile bytes");
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn profile_deletion_commits_after_reference_update() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("custom.json");
    fs::write(&path, "profile bytes").unwrap();

    delete_profile_file_transactionally(&path, || Ok(())).unwrap();
    assert!(!path.exists());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn profile_validation_rejects_executable_or_unknown_capabilities() {
    let mut step = StepConfig {
        id: "unsafe".to_string(),
        label: "Unsafe".to_string(),
        prompt: "Do work".to_string(),
        enabled: true,
        phase: Phase::Parallel,
        tools: vec!["Bash".to_string()],
        ..Default::default()
    };
    let mut profile = ProfileData::new(
        "Imported".to_string(),
        vec![step.clone()],
        Default::default(),
    );
    assert!(validate_profile_data(&profile)
        .unwrap_err()
        .contains("unsupported tool 'Bash'"));

    step.tools = vec!["WebSearch".to_string()];
    step.agents = vec!["unknown-provider".to_string()];
    profile.steps = vec![step.clone()];
    assert!(validate_profile_data(&profile)
        .unwrap_err()
        .contains("unsupported agent 'unknown-provider'"));

    // The retired Gemini CLI provider id is deliberately no longer accepted.
    step.agents = vec!["gemini".to_string()];
    profile.steps = vec![step];
    assert!(validate_profile_data(&profile)
        .unwrap_err()
        .contains("unsupported agent 'gemini'"));
}

#[test]
fn role_defaults_materialize_only_inherited_workflow_agents() {
    let inherited_parallel = StepConfig {
        id: "parallel-default".into(),
        phase: Phase::Parallel,
        ..Default::default()
    };
    let explicit_parallel = StepConfig {
        id: "parallel-explicit".into(),
        phase: Phase::Parallel,
        agents: vec!["antigravity".into()],
        ..Default::default()
    };
    let inherited_sequential = StepConfig {
        id: "sequential-default".into(),
        phase: Phase::Sequential,
        ..Default::default()
    };
    let mut config: PipelineConfig = ProfileData::new(
        "Defaults",
        vec![inherited_parallel, explicit_parallel, inherited_sequential],
        MergeConfig::default(),
    )
    .into();
    let mut settings = crate::settings::Settings {
        default_parallel_agents: vec!["claude".into(), "codex".into()],
        default_sequential_agent: "claude".into(),
        ..Default::default()
    };
    settings.default_parallel_model_overrides.insert(
        "codex:cli".into(),
        crate::settings::ModelSelection::Pinned {
            model: "gpt-test".into(),
        },
    );

    apply_agent_defaults(&mut config, &settings);

    assert_eq!(config.steps[0].agents, vec!["claude", "codex"]);
    assert!(config.steps[0].model_overrides.contains_key("codex:cli"));
    assert_eq!(config.steps[1].agents, vec!["antigravity"]);
    assert!(config.steps[1].model_overrides.is_empty());
    assert_eq!(config.steps[2].agents, vec!["claude"]);
}

#[test]
fn fresh_installs_record_every_catalog_marker() {
    let dir = tempfile::tempdir().unwrap();
    crate::pipeline_config::migrations::record_fresh_install_markers(dir.path()).unwrap();
    // The v6 body must never run against a just-created store (it would widen
    // auto_validate's context), so its marker in particular must be present.
    assert!(dir.path().join(".builtin-catalog-v6").exists());
    assert!(dir.path().join(".builtin-catalog-v15").exists());
    assert!(dir
        .path()
        .join(".structured-auto-review-contract-v2")
        .exists());
    assert!(dir.path().join(".modular-auto-review-contract-v1").exists());
    assert!(dir.path().join(".compact-auto-review-prompt-v1").exists());
    assert!(dir.path().join(".prompt-parsimony-v1").exists());
}

#[test]
fn refresh_writes_the_shipped_builtins_even_over_an_invalid_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut broken = auto_review_profile();
    broken.steps[0].prompt.push_str(
        "
See {var:topic}.",
    );
    assert!(validate_profile_data(&broken).is_err());
    let path = dir.path().join("auto-paper-review.json");
    fs::write(&path, serde_json::to_vec_pretty(&broken).unwrap()).unwrap();
    let custom = br#"{"name":"My review","steps":"not a list"}"#;
    fs::write(dir.path().join("mine.json"), custom).unwrap();

    refresh_builtin_profiles(dir.path()).unwrap();

    let on_disk: ProfileData = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(validate_profile_data(&on_disk).is_ok());
    assert_eq!(
        serde_json::to_value(&on_disk).unwrap(),
        serde_json::to_value(auto_review_profile()).unwrap()
    );
    for id in BUILTIN_PROFILES {
        assert!(dir.path().join(format!("{id}.json")).exists(), "{id}");
    }
    // Only built-ins are rewritten, and Paper Review (Fast) is not one.
    assert_eq!(fs::read(dir.path().join("mine.json")).unwrap(), custom);
    assert!(!dir.path().join("auto-paper-review-fast.json").exists());
}

#[test]
fn builtins_cannot_be_saved_renamed_or_deleted() {
    for id in BUILTIN_PROFILES {
        let name = builtin_stock(id).unwrap().name;
        let error = builtin_read_only_error(&name);
        assert!(error.contains(&name) && error.contains("Duplicate"), "{id}");
    }
    assert!(!BUILTIN_PROFILES.contains(&PAPER_REVIEW_FAST_ID));
    assert!(builtin_stock("mine").is_none());
}

#[test]
fn stock_match_allows_a_former_shipped_name_only() {
    let stock = declaude_profile();
    let mut saved = stock.clone();
    saved.name = "Declaude".into();
    assert!(matches_stock(DECLAUDE_ID, &saved, &stock));
    assert_eq!(
        customized_copy(DECLAUDE_ID, saved.clone(), &stock).name,
        format!("{} (customized)", stock.name)
    );
    // The former name belongs to Declaude's ID alone.
    let paper = auto_review_profile();
    let mut renamed = paper.clone();
    renamed.name = "Declaude".into();
    assert!(!matches_stock(PAPER_REVIEW_ID, &renamed, &paper));
    // A name the researcher chose is kept on the copy.
    assert_eq!(
        customized_copy(PAPER_REVIEW_ID, renamed, &paper).name,
        "Declaude"
    );
    saved.steps[1].prompt.push_str(
        "
Retain British spelling.",
    );
    assert!(!matches_stock(DECLAUDE_ID, &saved, &stock));
}

#[test]
fn a_backup_restores_customized_builtins_as_copies() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("paper-review-customized.json"), b"{}").unwrap();
    let mut customized = auto_review_profile();
    customized.steps[0].prompt.push_str(
        "
Custom instruction.",
    );
    let restore = vec![
        (PAPER_REVIEW_ID.to_string(), customized.clone(), None),
        (SLIDE_REVIEW_ID.to_string(), slide_review_profile(), None),
        (
            PAPER_REVIEW_FAST_ID.to_string(),
            quick_auto_review_profile(),
            None,
        ),
        ("mine".to_string(), customized.clone(), None),
    ];

    let (restore, moved) = builtins_restored_as_copies(restore, dir.path()).unwrap();

    let ids: Vec<&str> = restore.iter().map(|(id, _, _)| id.as_str()).collect();
    // An existing design keeps its ID; the copy takes the next free one.
    assert_eq!(ids, ["paper-review-customized-1", "mine"]);
    assert_eq!(restore[0].1.name, "Paper Review (customized)");
    assert_eq!(
        serde_json::to_value(&restore[0].1.steps).unwrap(),
        serde_json::to_value(&customized.steps).unwrap()
    );
    assert_eq!(
        moved,
        [
            (
                PAPER_REVIEW_ID.to_string(),
                "paper-review-customized-1".to_string()
            ),
            (
                PAPER_REVIEW_FAST_ID.to_string(),
                PAPER_REVIEW_ID.to_string()
            ),
        ]
    );
}

#[test]
fn a_v1_7_1_backup_keeps_an_untouched_declaude_on_the_built_in() {
    let dir = tempfile::tempdir().unwrap();
    let saved = declaude_saved_by_v1_7_1();
    let restore = vec![(DECLAUDE_ID.to_string(), saved.clone(), None)];
    let (restore, moved) = builtins_restored_as_copies(restore, dir.path()).unwrap();
    // Neither restored nor moved, so an active `declaude` stays on the built-in.
    assert!(restore.is_empty());
    assert!(moved.is_empty());

    // An edit saved under the former name is still restored as a copy, as saved.
    let mut edited = saved;
    edited.steps[0]
        .prompt
        .push_str("\nRetain British spelling.");
    let restore = vec![(DECLAUDE_ID.to_string(), edited.clone(), None)];
    let (restore, moved) = builtins_restored_as_copies(restore, dir.path()).unwrap();
    assert_eq!(moved, [(DECLAUDE_ID.to_string(), restore[0].0.clone())]);
    assert_eq!(restore[0].0, "deslopify-customized");
    // Only the name changes; the copy keeps every former text it was saved with.
    edited.name = "Deslopify (customized)".into();
    assert_eq!(
        serde_json::to_value(&restore[0].1).unwrap(),
        serde_json::to_value(&edited).unwrap()
    );
}

#[test]
fn retired_fast_review_resolves_to_paper_review_until_a_file_claims_it() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(
        resolve_renamed_profile_id(dir.path(), PAPER_REVIEW_FAST_ID),
        PAPER_REVIEW_ID
    );
    // The rename chain reaches Paper Review in one call.
    assert_eq!(
        resolve_renamed_profile_id(dir.path(), "auto-review-quick"),
        PAPER_REVIEW_ID
    );
    fs::write(dir.path().join("auto-paper-review-fast.json"), b"{}").unwrap();
    assert_eq!(
        resolve_renamed_profile_id(dir.path(), PAPER_REVIEW_FAST_ID),
        PAPER_REVIEW_FAST_ID
    );
}

#[test]
fn slide_review_keeps_its_original_reviewers_and_pinned_slide_genre() {
    let profile = slide_review_profile();
    validate_profile_data(&profile).unwrap();
    assert_eq!(profile.name, "Slide Review");
    assert!(profile.context_cache.enabled);
    let paper = auto_review_profile();
    for (step, original) in profile.steps.iter().zip(crate::auto_review::steps()) {
        assert_eq!(step.prompt, original.prompt);
        assert_eq!(step.output_schema, original.output_schema);
    }
    assert_eq!(
        profile
            .steps
            .iter()
            .filter(|s| s.phase == Phase::Parallel)
            .map(|s| s.id.as_str())
            .collect::<Vec<_>>(),
        ["auto_contribution", "auto_consistency", "auto_exposition"]
    );
    assert_eq!(profile.outputs, paper.outputs);
    assert_eq!(
        profile.orientation_prompt,
        crate::auto_review::slide_orientation_prompt()
    );
    assert_eq!(
        profile.orientation_schema.as_ref().unwrap()["properties"]["review_plan"]["properties"]
            ["genre"]["enum"],
        serde_json::json!([crate::auto_review::SLIDE_DECK_GENRE])
    );

    let dir = tempfile::tempdir().unwrap();
    refresh_builtin_profiles(dir.path()).unwrap();
    let on_disk: ProfileData =
        serde_json::from_slice(&fs::read(dir.path().join("slide-review.json")).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(&on_disk).unwrap(),
        serde_json::to_value(&profile).unwrap()
    );
}

#[test]
fn settings_default_to_the_paper_review_profile() {
    assert_eq!(
        crate::settings::Settings::default().active_profile,
        PAPER_REVIEW_ID
    );
}

#[test]
fn router_defaults_match_each_adaptive_builtin() {
    // "Restore router defaults" must return the open built-in's own pair:
    // Fast keeps its method cap, Slide Review its preamble and genre pin.
    for (id, profile) in [
        (PAPER_REVIEW_ID, auto_review_profile()),
        (PAPER_REVIEW_FAST_ID, quick_auto_review_profile()),
        (SLIDE_REVIEW_ID, slide_review_profile()),
        ("custom-copy", auto_review_profile()),
        ("", auto_review_profile()),
    ] {
        let (prompt, schema) = adaptive_orientation_defaults(id);
        assert_eq!(prompt, profile.orientation_prompt, "{id}");
        assert_eq!(Some(schema), profile.orientation_schema, "{id}");
    }
}
