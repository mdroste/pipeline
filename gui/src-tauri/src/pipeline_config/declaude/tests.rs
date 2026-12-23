use super::v1::{
    first_declaude_profile, orientation_prompt, CONTRACT as FIRST_CONTRACT, EDITOR as COMBINER,
    GENERAL_TOPIC, REFEREES, REPORT,
};
use super::v2::{editor_id, CHECKER};
use super::*;
use crate::pipeline::analyzers::prose::PARTS as DOCUMENT_PARTS;
use crate::pipeline::structured;
use serde_json::json;

fn brief() -> serde_json::Value {
    json!({
        "document": {"type": "paper", "subject": "Wage setting", "audience": "Economists",
            "purpose": "Report estimates", "language": "English", "classification_evidence": "Abstract and methods sections"},
        "style_target": "Direct economic exposition", "style_anchors": [],
        "referees": [GENERAL_TOPIC], "selection_notes": "General topic editor: review available prose.",
        "sections": [], "protected_content": [], "extraction_quality_notes": []
    })
}

fn portable(profile: ProfileData) -> crate::pipeline_config::WorkflowDocument {
    validate_profile_data(&profile).unwrap();
    let document = WorkflowDocument::from_profile_data(profile).unwrap();
    let loaded = parse_workflow_document_strict(&document.canonical_json).unwrap();
    assert_eq!(document.fingerprint, loaded.fingerprint);
    loaded
}

fn waves(profile: &ProfileData) -> Vec<Vec<String>> {
    crate::pipeline::executor::execution_plan(&profile.clone().into())
        .unwrap()
        .into_iter()
        .map(|stage| stage.step_ids)
        .filter(|ids| !ids.is_empty())
        .collect()
}

#[test]
fn several_searches_read_the_whole_document_then_one_writes_and_one_checks() {
    let profile = declaude_profile();
    assert!(profile_summary(DECLAUDE_ID.into(), &profile).builtin);
    assert_eq!(profile.outputs.primary_step, LIST);
    assert!(profile.outputs.findings_step.is_empty());
    let loaded = portable(profile.clone());
    assert_eq!(loaded.config.outputs, profile.outputs);
    assert!(!crate::auto_review::uses_auto_review_contract(
        &loaded.config
    ));
    let searches: Vec<String> = SEARCHES.iter().map(|search| search.id.into()).collect();
    let one = |id: &str| vec![id.to_string()];
    assert_eq!(
        waves(&profile),
        [
            one(PARTS),
            searches,
            one(MARKS),
            one(REWRITE),
            one(VERSIONS),
            one(MEANING),
            one(LIST)
        ]
    );
    for step in &profile.steps {
        if let Some(spec) = &step.analyzer {
            let info = crate::pipeline::analyzers::registry::find(&spec.id, spec.version).unwrap();
            crate::pipeline::analyzers::registry::validate_options(info, &spec.options).unwrap();
            continue;
        }
        // A step gets its text in the prompt, and may not look for more.
        assert!(step.context.include.is_empty() && step.tools.is_empty());
        assert!(step.for_each.is_some() && step.prompt.contains("{item}"));
        structured::provider_schema(step.output_schema.as_ref().unwrap()).unwrap();
    }
}

#[test]
fn a_run_shows_three_steps_and_plans_nothing() {
    let config: PipelineConfig = declaude_profile().into();
    assert!(config.calls_model() && !config.makes_overview());
    let plan = crate::pipeline::executor::execution_plan(&config).unwrap();
    assert!(plan.iter().all(|stage| stage.kind != "orienting"));
    let shown: Vec<_> = plan
        .iter()
        .filter(|stage| !stage.bookkeeping && !stage.step_ids.is_empty())
        .map(|stage| stage.step_labels.join(", "))
        .collect();
    assert_eq!(
        shown,
        [
            "Defensive writing, Staged writing, Needless jargon, Commentary",
            "Write new versions",
            "Check the meaning"
        ]
    );
    // Copies of the workflow before it still plan, as they always did.
    assert!(PipelineConfig::from(third_declaude_profile()).makes_overview());
}

/// The numbered names a prompt lists, in order.
fn listed(prompt: &str) -> Vec<&str> {
    prompt
        .lines()
        .filter(|line| line.starts_with(|first: char| first.is_ascii_digit()))
        .filter_map(|line| line.split(". ").nth(1))
        .collect()
}

#[test]
fn each_search_is_offered_only_the_patterns_its_answer_allows() {
    let steps = declaude_profile().steps;
    let mut every = std::collections::HashSet::new();
    for search in &SEARCHES {
        assert_eq!(listed(search.kind), search.patterns, "{}", search.id);
        let step = steps.iter().find(|step| step.id == search.id).unwrap();
        assert!(step.prompt.contains(search.kind.trim()) && !step.prompt.contains("{kind}"));
        let allowed = step
            .output_schema
            .as_ref()
            .unwrap()
            .pointer("/properties/marks/items/properties/pattern/enum");
        assert_eq!(allowed, Some(&json!(search.patterns)));
        // Two searches for one pattern would report agreement that isn't there.
        assert!(search.patterns.iter().all(|pattern| every.insert(*pattern)));
    }
    assert_eq!(
        listed(include_str!("../../../prompts/declaude/v3/find.md")),
        super::v3::PATTERNS
    );
    let prompt = include_str!("../../../prompts/declaude/rewrite.md");
    for kind in prose::schemas::KINDS {
        assert!(prompt.contains(&format!("\n- {kind}: ")), "{kind}");
    }
}

#[test]
fn style_examples_reach_only_the_step_that_writes() {
    let mut config: PipelineConfig = declaude_profile().into();
    assert!(crate::pipeline::style_examples::accepts(&config));
    crate::pipeline::style_examples::apply(&mut config, Some("STYLE EXAMPLES FROM THE AUTHOR"));
    for step in &config.steps {
        assert_eq!(
            step.system_prompt.contains("STYLE EXAMPLES"),
            step.id == REWRITE,
            "{}",
            step.id
        );
    }
}

#[test]
fn the_second_workflow_edits_by_part_then_checks() {
    let profile = second_declaude_profile();
    assert_eq!(profile.outputs.primary_step, CHECKER);
    assert!(profile.outputs.findings_step.is_empty());
    assert!(profile
        .steps
        .iter()
        .all(|step| step.enabled && step.tools.is_empty()));
    assert!(!profile.merge.enabled);
    let labels: Vec<_> = profile
        .steps
        .iter()
        .map(|step| step.label.as_str())
        .collect();
    assert_eq!(
        labels,
        [
            "Edit the opening and conclusion",
            "Edit the body",
            "Edit exhibits and appendices",
            "Check the meaning"
        ]
    );
    let loaded = portable(profile.clone());
    assert_eq!(loaded.config.outputs, profile.outputs);
    // Keep this workflow out of Paper Review's materialization and count policy.
    assert!(!crate::auto_review::uses_auto_review_contract(
        &loaded.config
    ));
    let editors = DOCUMENT_PARTS.map(editor_id);
    assert_eq!(
        waves(&profile),
        [editors.to_vec(), vec![CHECKER.to_string()]]
    );
    for schema in profile
        .steps
        .iter()
        .filter_map(|step| step.output_schema.as_ref())
        .chain(profile.orientation_schema.as_ref())
    {
        structured::provider_schema(schema).unwrap();
    }
}

#[test]
fn an_editor_runs_only_when_the_scan_found_its_part() {
    let profile = second_declaude_profile();
    let runs = |parts: &[&str]| -> Vec<bool> {
        let notes = json!({"prose_scan": {"present": parts}});
        profile.steps[..3]
            .iter()
            .map(|step| {
                step.run_if.as_ref().is_none_or(|condition| {
                    crate::pipeline::conditions::condition_met(condition, &notes, &[])
                })
            })
            .collect()
    };
    assert_eq!(runs(&["opening"]), [true, false, false]);
    assert_eq!(runs(&["opening", "body"]), [true, true, false]);
    assert_eq!(runs(&DOCUMENT_PARTS), [true, true, true]);
}

#[test]
fn style_examples_reach_the_second_workflows_editors_and_checker() {
    let mut config: PipelineConfig = second_declaude_profile().into();
    assert!(crate::pipeline::style_examples::accepts(&config));
    crate::pipeline::style_examples::apply(&mut config, Some("STYLE EXAMPLES FROM THE AUTHOR"));
    let given: Vec<_> = config
        .steps
        .iter()
        .map(|step| step.system_prompt.contains("STYLE EXAMPLES"))
        .collect();
    assert_eq!(given, [true; 4]);
}

#[test]
fn an_untouched_copy_of_an_earlier_workflow_is_still_the_built_in() {
    let stock = declaude_profile();
    for earlier in [
        first_declaude_profile(),
        second_declaude_profile(),
        third_declaude_profile(),
    ] {
        assert!(matches_stock(DECLAUDE_ID, &earlier, &stock));
        let mut edited = earlier;
        edited.steps[1]
            .prompt
            .push_str("\nRetain British spelling.");
        assert!(!matches_stock(DECLAUDE_ID, &edited, &stock));
    }
}

#[test]
fn earlier_workflows_stay_portable_for_copies_of_them() {
    portable(third_declaude_profile());
    portable(second_declaude_profile());
    let profile = first_declaude_profile();
    let loaded = portable(profile.clone());
    assert_eq!(loaded.config.steps[0].system_prompt, FIRST_CONTRACT);
    assert_eq!(
        crate::pipeline::editorial::stage(
            profile
                .steps
                .last()
                .unwrap()
                .output_schema
                .as_ref()
                .unwrap()
        ),
        Some("verified-v1")
    );
}

#[test]
fn declaude_orientation_enforces_one_to_three_unique_allowlisted_topics() {
    let schema = schemas::orientation_schema();
    let ids = [
        GENERAL_TOPIC,
        crate::auto_review::SUBJECTS[0].id,
        crate::auto_review::SUBJECTS[1].id,
    ];
    for count in 1..=3 {
        let mut value = brief();
        value["referees"] = json!(&ids[..count]);
        structured::validate(&schema, &value).unwrap();
        let profile = first_declaude_profile();
        let selected = profile.steps[..3]
            .iter()
            .filter(|step| {
                step.run_if.as_ref().is_none_or(|condition| {
                    crate::pipeline::conditions::condition_met(condition, &value, &[])
                })
            })
            .count();
        assert_eq!(selected, count);
    }
    for invalid in [
        json!([]),
        json!(["invented_role"]),
        json!([GENERAL_TOPIC, GENERAL_TOPIC]),
        json!(["a", "b", "c", "d"]),
    ] {
        let mut value = brief();
        value["referees"] = invalid;
        assert!(structured::validate(&schema, &value).is_err());
    }
    let prompt = orientation_prompt();
    for id in schema["properties"]["referees"]["items"]["enum"]
        .as_array()
        .unwrap()
    {
        assert!(prompt.contains(&format!("- {}:", id.as_str().unwrap())));
    }
    for kind in ["slides", "website", "mixed", "unknown"] {
        let mut value = brief();
        value["document"]["type"] = json!(kind);
        structured::validate(&schema, &value).unwrap();
    }
    let mut sampled = brief();
    sampled["extraction_quality_notes"] = json!([{
        "page_range": "global", "description": "Orientation used a section-aware sample."
    }]);
    structured::validate(&schema, &sampled).unwrap();
}

#[test]
fn declaude_schema_accepts_clean_documents_and_requires_exact_edit_records() {
    let schema = schemas::edits_schema();
    let value = json!({"stage":"candidates-v1", "source_hash":"test",
        "coverage":{"reviewed":["Section 1"],"limitations":[],"incomplete":false},
        "edits":[], "unresolved":[]});
    structured::validate(&schema, &value).unwrap();
    let mut invalid = value.clone();
    invalid.as_object_mut().unwrap().remove("source_hash");
    assert!(structured::validate(&schema, &invalid).is_err());
    for schema in [
        schemas::edits_schema(),
        schemas::consolidated_schema(),
        schemas::verification_schema(),
    ] {
        structured::provider_schema(&schema).unwrap();
    }
}

#[test]
fn declaude_dependencies_wait_for_all_slots_and_require_verification() {
    let profile = first_declaude_profile();
    let steps: Vec<_> = profile.steps.iter().collect();
    let dependencies = resolve_dependencies(&steps);
    for id in REFEREES {
        assert!(dependencies[3].contains(id));
        assert!(dependencies[4].contains(id));
    }
    assert!(dependencies[4].contains(COMBINER));
    assert_eq!(profile.steps[3].dependency_policy.required, [REFEREES[0]]);
    assert_eq!(
        profile.steps[4].dependency_policy.required,
        [REFEREES[0], COMBINER]
    );
    let plan = crate::pipeline::executor::execution_plan(&profile.into()).unwrap();
    assert_eq!(plan[2].step_ids, REFEREES);
    assert_eq!(plan[3].step_ids, [COMBINER]);
    assert_eq!(plan[4].step_ids, [REPORT]);
}

#[test]
fn declaude_install_keeps_an_existing_file_and_refresh_restores_stock() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("declaude.json");
    let profile = declaude_profile();
    super::super::builtins::write_builtin_if_missing(&path, &profile).unwrap();
    let mut customized = profile.clone();
    customized.steps[1].prompt.push_str(
        "
Retain British spelling.",
    );
    save_profile_unlocked_at(&path, &customized).unwrap();
    super::super::builtins::write_builtin_if_missing(&path, &profile).unwrap();
    let saved: ProfileData = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(saved.steps[1].prompt, customized.steps[1].prompt);
    super::super::builtins::refresh_builtin_profiles(directory.path()).unwrap();
    let refreshed: ProfileData = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_value(refreshed).unwrap(),
        serde_json::to_value(profile).unwrap()
    );
}

#[test]
fn declaude_markdown_is_primary_and_failed_verification_never_publishes_candidates() {
    let profile = first_declaude_profile();
    let markdown = "# Deslopify review\n\n## Recommended edits\n\n**Original**\n> Importantly, employment falls by 2%.\n\n**Replacement**\n> Employment falls by 2%.";
    let mut report: crate::models::PipelineReport = serde_json::from_value(json!({
        "orientation": brief(), "products": {"primary_step_id": profile.outputs.primary_step},
        "step_outputs": [
            {"step_id": COMBINER, "step_label": "Candidates", "phase": "sequential", "raw_text": "unverified candidates", "structured_json": true},
            {"step_id": REPORT, "step_label": "Report", "phase": "sequential", "raw_text": "{\"stage\":\"verified-v1\"}", "structured_json": true, "rendered_markdown": markdown}
        ]
    })).unwrap();
    report.products = crate::findings::build_run_products(&profile.into(), &report.step_outputs);
    assert!(report.products.findings.is_none());
    assert_eq!(report.final_output(), Some(markdown));
    let rendered = crate::output::render_markdown(
        &report,
        None,
        std::time::Duration::ZERO,
        &crate::settings::Settings::default(),
    );
    assert!(rendered.contains(markdown));
    report.step_outputs.pop();
    report.failed_steps.push(crate::models::StepFailure {
        step_id: REPORT.into(),
        step_label: "Report".into(),
        phase: "sequential".into(),
        error: "Verification failed".into(),
        ..Default::default()
    });
    assert!(report.final_output().is_none());
    let rendered = crate::output::render_markdown(
        &report,
        None,
        std::time::Duration::ZERO,
        &crate::settings::Settings::default(),
    );
    assert!(rendered.contains("Final report unavailable"));
}

#[test]
fn declaude_prevents_unvalidated_multi_agent_merges_and_fanout() {
    let mut profile = first_declaude_profile();
    profile.steps[0].agents = vec!["claude".into(), "codex".into()];
    assert!(validate_profile_data(&profile).is_err());
}
