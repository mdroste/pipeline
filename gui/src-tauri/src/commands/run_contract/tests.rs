use super::*;
use crate::pipeline_config::{AnalyzerSpec, StepConfig, StepKind};

#[test]
fn automatic_planning_tracks_the_order_and_contents_of_selected_inputs() {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.orientation_schema = Some(crate::auto_review::orientation_schema());
    let settings = Settings::default();
    let key = |supporting: &[orient::SupportingInput]| {
        let recipe = OrientationRecipe::new(
            &config,
            &settings,
            "document",
            "draft",
            None,
            None,
            &[],
            supporting,
        )
        .unwrap();
        assert!(!recipe.plan.to_string().contains("appendix text"));
        recipe.key
    };
    let mut inputs = [
        orient::SupportingInput {
            key: "appendix".into(),
            text: "appendix text".into(),
        },
        orient::SupportingInput {
            key: "code".into(),
            text: "scripts".into(),
        },
    ];
    let original = key(&inputs);
    assert_eq!(original, key(&inputs));
    assert_ne!(original, key(&inputs[1..]));
    assert_ne!(original, key(&[]));
    inputs.swap(0, 1);
    assert_ne!(original, key(&inputs));
    inputs.swap(0, 1);
    inputs[0].text.push('!');
    assert_ne!(original, key(&inputs));
}

#[test]
fn changed_instructions_invalidate_only_their_consumers() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "original").unwrap();
    let settings = Settings::default();
    let mut workflow = crate::pipeline_config::workflow_template().unwrap().config;
    workflow.orientation_prompt = "Identify the central claims: {input_text}".into();
    workflow.steps = vec![
        StepConfig {
            id: "check".into(),
            kind: StepKind::Analyzer,
            enabled: true,
            analyzer: Some(AnalyzerSpec {
                id: "reference_audit".into(),
                version: 1,
                options: serde_json::json!({"network":false}),
            }),
            ..Default::default()
        },
        StepConfig {
            id: "summary".into(),
            enabled: true,
            after: vec!["check".into()],
            ..Default::default()
        },
        StepConfig {
            id: "separate".into(),
            enabled: true,
            prompt: "Assess figures".into(),
            ..Default::default()
        },
    ];
    let recipe = |config: &PipelineConfig| {
        OrientationRecipe::new(config, &settings, "document", "draft", None, None, &[], &[])
            .unwrap()
    };
    let response = serde_json::json!({"topic":"trade"});
    let inputs = HashMap::new();
    let build = |cfg: &PipelineConfig, w: &RunWriter| {
        ExecutionContract::build(
            cfg,
            &settings,
            &recipe(cfg),
            &response,
            vec![],
            None,
            &inputs,
            &inputs,
            w.artifacts(),
        )
        .unwrap()
    };
    let mut old = build(&workflow, &writer);
    old.save(&mut writer, std::iter::empty()).unwrap();
    let parent = ExecutionContract::load(writer.dir()).unwrap();
    assert!(parent
        .matches_orientation(&recipe(&workflow), &response)
        .unwrap());
    workflow.steps[0].analyzer.as_mut().unwrap().options = serde_json::json!({"network":true});
    let new = build(&workflow, &writer);
    let changed = new.changed_steps(Some(&parent));
    assert_eq!(changed, HashSet::from(["check".to_string()]));
    assert_eq!(
        crate::pipeline::executor::dependents_of(&workflow, &changed),
        HashSet::from(["summary".to_string()])
    );
    assert_eq!(new.changed_steps(None).len(), 3); // older run
    workflow.orientation_prompt = "Prioritize identification: {input_text}".into();
    assert!(!parent
        .matches_orientation(&recipe(&workflow), &response)
        .unwrap());
    workflow.orientation_prompt = "Identify the central claims: {input_text}".into();
    assert!(!parent
        .matches_orientation(&recipe(&workflow), &serde_json::json!({}))
        .unwrap());
}

#[test]
fn a_new_fan_out_limit_repeats_the_check_that_lists_the_items() {
    let root = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(root.path(), "limit").unwrap();
    let settings = Settings::default();
    let mut workflow = crate::pipeline_config::workflow_template().unwrap().config;
    let mut compare = StepConfig {
        id: "compare".into(),
        enabled: true,
        phase: Phase::Parallel,
        prompt: "Compare {item}".into(),
        ..Default::default()
    };
    compare.for_each = Some(crate::pipeline_config::ForEach {
        glob: String::new(),
        max: 20,
        artifact: Some(crate::pipeline_config::ForEachArtifact {
            step: "plan".into(),
            pointer: "/items".into(),
        }),
    });
    workflow.steps = vec![
        StepConfig {
            id: "plan".into(),
            kind: StepKind::Analyzer,
            enabled: true,
            analyzer: Some(AnalyzerSpec {
                id: "paper_code_plan".into(),
                version: 1,
                options: serde_json::Value::Null,
            }),
            ..Default::default()
        },
        compare,
    ];
    let recipe = OrientationRecipe::new(
        &workflow,
        &settings,
        "document",
        "draft",
        None,
        None,
        &[],
        &[],
    )
    .unwrap();
    let response = serde_json::json!({});
    let inputs = HashMap::new();
    let build = |cfg: &PipelineConfig| {
        ExecutionContract::build(
            cfg,
            &settings,
            &recipe,
            &response,
            vec![],
            None,
            &inputs,
            &inputs,
            writer.artifacts(),
        )
        .unwrap()
    };
    let parent = build(&workflow);
    workflow.steps[1].for_each.as_mut().unwrap().max = 40;
    let changed = build(&workflow).changed_steps(Some(&parent));
    assert_eq!(
        changed,
        HashSet::from(["plan".to_string(), "compare".to_string()])
    );
}

#[test]
fn a_reentered_secret_never_proves_reuse() {
    let root = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(root.path(), "secret").unwrap();
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.variables = vec![serde_json::from_value(
        serde_json::json!({"key":"key","label":"Key","kind":"text","secret":true}),
    )
    .unwrap()];
    config.steps[0].prompt = "Use {var: key }".into();
    let s = Settings::default();
    let recipe =
        OrientationRecipe::new(&config, &s, "document", "draft", None, None, &[], &[]).unwrap();
    let secret = HashMap::from([("key".into(), "secret-value".into())]);
    let c = ExecutionContract::build(
        &config,
        &s,
        &recipe,
        &serde_json::json!({}),
        vec![],
        None,
        &secret,
        &HashMap::new(),
        writer.artifacts(),
    )
    .unwrap();
    assert!(c.changed_steps(Some(&c)).contains(&config.steps[0].id));
    assert!(!serde_json::to_string(&c).unwrap().contains("secret-value"));
}
/// A workflow with a check, a reviewer and planning, as `settings` runs it.
fn recorded(settings: &Settings, prompt: &str) -> (OrientationRecipe, ExecutionContract) {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.orientation_prompt = "Identify the central claims: {input_text}".into();
    config.steps = vec![
        StepConfig {
            id: "check".into(),
            kind: StepKind::Analyzer,
            enabled: true,
            analyzer: Some(AnalyzerSpec {
                id: "reference_audit".into(),
                version: 1,
                options: serde_json::json!({"network":false}),
            }),
            ..Default::default()
        },
        StepConfig {
            id: "claims".into(),
            enabled: true,
            phase: Phase::Parallel,
            prompt: prompt.into(),
            ..Default::default()
        },
    ];
    crate::pipeline_config::apply_agent_defaults(&mut config, settings);
    let recipe = OrientationRecipe::new(
        &config,
        settings,
        "document",
        "draft",
        None,
        Some("Look at the tables"),
        &["Two pages were scanned".into()],
        &[],
    )
    .unwrap();
    let contract = ExecutionContract::build(
        &config,
        settings,
        &recipe,
        &serde_json::json!({"topic":"trade"}),
        vec!["Two pages were scanned".into()],
        Some("Look at the tables"),
        &HashMap::new(),
        &HashMap::new(),
        &[],
    )
    .unwrap();
    (recipe, contract)
}

fn with_backup(backup: &str) -> Settings {
    Settings {
        preferred_provider: "codex".into(),
        usage_limit_fallback_agent: backup.into(),
        ..Default::default()
    }
}

/// The record an earlier release saved for the same work. It didn't say
/// which code ran a check.
fn version_1(settings: &Settings, prompt: &str, release: &str) -> ExecutionContract {
    let (recipe, mut contract) = recorded(settings, prompt);
    let backup = json(&fallback(settings)).unwrap();
    let [plan, note, notes] = recipe.version_1.as_deref().unwrap() else {
        panic!("the plan, note and quality notes");
    };
    let mut plan = plan.clone();
    plan["backup"] = backup.clone();
    contract.version = 1;
    contract.orientation = digest(&(release, &plan, note, notes)).unwrap();
    contract.plan["orientation"] = plan;
    for (id, identity) in &contract.identities {
        let [effective, parallel, bindings, note, cache] = identity.as_slice() else {
            panic!("five parts");
        };
        let mut effective = effective.clone();
        effective.as_object_mut().unwrap().remove("code");
        let backup = if id == "check" {
            &serde_json::Value::Null
        } else {
            &backup
        };
        let key = digest(&(release, &effective, parallel, bindings, note, backup, cache));
        contract.steps.insert(id.clone(), Some(key.unwrap()));
    }
    serde_json::from_str(&serde_json::to_string(&contract).unwrap()).unwrap()
}

#[test]
fn a_new_usage_limit_backup_keeps_finished_work() {
    let response = serde_json::json!({"topic":"trade"});
    let (_, before) = recorded(&with_backup(""), "Check {input_text}");
    let (recipe, after) = recorded(&with_backup("claude"), "Check {input_text}");
    assert!(with_backup("claude").usage_limit_fallback_agent().is_some());
    assert!(before.matches_orientation(&recipe, &response).unwrap());
    assert!(after.changed_steps(Some(&before)).is_empty());
}

#[test]
fn a_check_runs_again_when_its_code_changed() {
    let settings = with_backup("");
    let (_, now) = recorded(&settings, "Check {input_text}");
    let (_, mut before) = recorded(&settings, "Check {input_text}");
    assert!(now.changed_steps(Some(&before)).is_empty());
    let mut identity = before.identities["check"].clone();
    assert!(identity[0]["code"].is_string());
    assert!(before.identities["claims"][0].get("code").is_none());
    identity[0]["code"] = "the code of an earlier release".into();
    before
        .steps
        .insert("check".into(), Some(key_of(&identity).unwrap()));
    assert_eq!(
        now.changed_steps(Some(&before)),
        HashSet::from(["check".to_string()])
    );
}

#[test]
fn records_from_earlier_releases_still_prove_reuse() {
    let response = serde_json::json!({"topic":"trade"});
    for (saved, now) in [
        ("", ""),
        ("", "claude"),
        ("claude", ""),
        ("claude", "claude"),
    ] {
        let old = version_1(&with_backup(saved), "Check {input_text}", "1.8.3");
        let (recipe, new) = recorded(&with_backup(now), "Check {input_text}");
        assert!(old.matches_orientation(&recipe, &response).unwrap());
        // An earlier release may have run the check with other code.
        assert_eq!(
            new.changed_steps(Some(&old)),
            HashSet::from(["check".to_string()]),
            "{saved} {now}"
        );

        // Different instructions or another model are still different work.
        let (_, edited) = recorded(&with_backup(now), "Check the proofs in {input_text}");
        assert_eq!(edited.changed_steps(Some(&old)).len(), 2);
        let other = Settings {
            preferred_provider: "claude".into(),
            ..with_backup("")
        };
        let (recipe, other) = recorded(&other, "Check {input_text}");
        assert!(!old.matches_orientation(&recipe, &response).unwrap());
        assert_eq!(
            recipe.changed_since(&old),
            "the planning model or its settings"
        );
        assert_eq!(other.changed_steps(Some(&old)).len(), 2);
    }
    // A release whose results were never comparable proves nothing.
    let unknown = version_1(&with_backup(""), "Check {input_text}", "1.7.0");
    let (recipe, new) = recorded(&with_backup(""), "Check {input_text}");
    assert!(!unknown.matches_orientation(&recipe, &response).unwrap());
    assert_eq!(new.changed_steps(Some(&unknown)).len(), 2);
}

#[test]
fn a_plan_made_without_the_catalog_in_its_template_names_the_reviewers() {
    let mut config = crate::pipeline_config::workflow_template().unwrap().config;
    config.orientation_schema = Some(crate::auto_review::orientation_schema());
    let recipe = |config: &PipelineConfig| {
        OrientationRecipe::new(
            config,
            &Settings::default(),
            "document",
            "draft",
            None,
            None,
            &[],
            &[],
        )
        .unwrap()
    };
    config.orientation_prompt = crate::auto_review::orientation_prompt();
    let listed = recipe(&config);
    assert!(listed.plan["reviewers"].is_string());
    assert!(listed.version_1.is_some());
    config.orientation_prompt = "Choose reviewers for {input_text}".into();
    let unlisted = recipe(&config);
    assert!(unlisted.plan["reviewers"].is_string());
    assert!(unlisted.version_1.is_none());
}

#[test]
fn attachment_text_and_folder_contents_only_invalidate_readers() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "attachments").unwrap();
    let settings = Settings::default();
    let workflow = crate::pipeline_config::workflow_template().unwrap().config;
    let recipe = OrientationRecipe::new(
        &workflow,
        &settings,
        "document",
        "paper",
        None,
        None,
        &[],
        &[],
    )
    .unwrap();
    let key = "attachment-01-folder";
    let rel = "context/inputs/00_attachment-01-folder.txt";
    let record = format!(
        "named-sources/{}/context/source-snapshot.json",
        crate::runs::step_slug(key)
    );
    writer
        .add_text(rel, "Inventory", "context", "main.py")
        .unwrap();
    writer
        .add_text(&record, "Folder identity", "context", "first revision")
        .unwrap();
    let named = HashMap::from([(key.into(), rel.into())]);
    let build = |inputs: &HashMap<String, String>, artifacts: &[ArtifactEntry]| {
        ExecutionContract::build(
            &workflow,
            &settings,
            &recipe,
            &serde_json::json!({}),
            vec![],
            None,
            &HashMap::new(),
            inputs,
            artifacts,
        )
        .unwrap()
    };
    let original = build(&named, writer.artifacts());
    let check = |next: ExecutionContract| {
        assert_eq!(
            next.changed_steps(Some(&original)),
            HashSet::from(["analysis".to_string()])
        );
    };
    check(build(&HashMap::new(), writer.artifacts()));
    for changed in [rel, &record] {
        let mut artifacts = writer.artifacts().to_vec();
        artifacts
            .iter_mut()
            .find(|file| file.rel_path == changed)
            .unwrap()
            .sha256 = "changed".into();
        check(build(&named, &artifacts));
    }
}
