use super::*;
use crate::commands::run_context::{apply_model_overrides, ReviewModelChoice, RunModelOverrides};
use crate::pipeline_config::{apply_agent_defaults, StepConfig};

fn step(id: &str, phase: Phase, agents: &[&str]) -> StepConfig {
    StepConfig {
        id: id.into(),
        label: id.into(),
        phase,
        agents: agents.iter().map(|agent| agent.to_string()).collect(),
        ..Default::default()
    }
}

fn workflow(steps: Vec<StepConfig>) -> PipelineConfig {
    let mut config: PipelineConfig = crate::pipeline_config::workflow_template().unwrap().config;
    config.steps = steps;
    config.merge.agents.clear();
    config
}

/// Settings where orientation and synthesis run on ChatGPT, as in the
/// report that prompted this list.
fn settings_with_exceptions() -> Settings {
    Settings {
        preferred_provider: "codex".into(),
        default_orientation_agent: "codex".into(),
        default_sequential_agent: "codex".into(),
        pdf_extractor: "pdftotext".into(),
        ..Default::default()
    }
}

fn opus_max() -> RunModelOverrides {
    RunModelOverrides {
        review: Some(ReviewModelChoice {
            provider: "claude".into(),
            model: "claude-opus-5-5".into(),
            effort: "max".into(),
        }),
        ..Default::default()
    }
}

fn roster_for(
    mut settings: Settings,
    raw: PipelineConfig,
    overrides: Option<&RunModelOverrides>,
) -> Vec<RosterEntry> {
    let mut config = raw.clone();
    if let Some(overrides) = overrides {
        apply_model_overrides(&mut settings, &mut config, overrides).unwrap();
    }
    apply_agent_defaults(&mut config, &settings);
    model_roster(&settings, &config, &raw, overrides, false)
}

fn find<'a>(roster: &'a [RosterEntry], stage: &str) -> &'a RosterEntry {
    roster
        .iter()
        .find(|entry| entry.stage == stage)
        .unwrap_or_else(|| panic!("no {stage} entry in {roster:#?}"))
}

#[test]
fn a_review_model_reaches_every_stage_that_inherits_the_default() {
    let raw = workflow(vec![
        step("technical", Phase::Parallel, &[]),
        step("synthesis", Phase::Sequential, &[]),
    ]);
    let settings = Settings {
        preferred_provider: "codex".into(),
        pdf_extractor: "llm".into(),
        ..Default::default()
    };
    let roster = roster_for(settings, raw, Some(&opus_max()));
    let opus = ModelSelection::Pinned {
        model: "claude-opus-5-5".into(),
    };
    for stage in ["extraction", "orientation", "parallel", "sequential"] {
        let entry = find(&roster, stage);
        assert_eq!(entry.provider, "claude", "{stage}");
        assert_eq!(entry.model, opus, "{stage}");
        assert_eq!(entry.effort, "max", "{stage}");
        assert_eq!(entry.source, "review", "{stage}");
    }
}

#[test]
fn optional_pdfs_show_the_extraction_model_without_a_primary_document() {
    let settings = Settings {
        pdf_extractor: "llm".into(),
        ..settings_with_exceptions()
    };
    let mut review = step("review", Phase::Sequential, &["claude"]);
    review.context.attachments = Some(true);
    let mut config = workflow(vec![review]);
    for mode in ["folder", "none"] {
        config.extraction.input_mode = mode.into();
        let roster = |path: &str| {
            let inputs = std::collections::HashMap::from([(
                crate::pipeline::attachments::key(1, false),
                path.to_string(),
            )]);
            model_roster_for_inputs(&settings, &config, &config, None, false, Some(&inputs))
        };
        assert_eq!(
            find(&roster("appendix.PDF"), "extraction").provider,
            "codex"
        );
        assert!(roster("analysis.do")
            .iter()
            .all(|entry| entry.stage != "extraction"));
    }
}

#[test]
fn paper_review_uses_medium_for_inherited_chatgpt_orientation_only() {
    let mut raw = workflow(vec![
        step("technical", Phase::Parallel, &[]),
        step("synthesis", Phase::Sequential, &[]),
    ]);
    raw.orientation_schema = Some(crate::auto_review::orientation_schema());
    let settings = Settings {
        preferred_provider: "codex".into(),
        default_effort: "xhigh".into(),
        ..Default::default()
    };
    let roster = roster_for(settings, raw, None);
    assert_eq!(find(&roster, "orientation").effort, "medium");
    assert!(find(&roster, "orientation").note.is_some());
    assert_eq!(find(&roster, "parallel").effort, "xhigh");
}

#[test]
fn settings_exceptions_survive_and_are_named_until_cleared() {
    let raw = workflow(vec![
        step("technical", Phase::Parallel, &[]),
        step("synthesis", Phase::Sequential, &[]),
    ]);
    let roster = roster_for(settings_with_exceptions(), raw.clone(), Some(&opus_max()));
    assert_eq!(find(&roster, "orientation").provider, "codex");
    assert_eq!(find(&roster, "orientation").source, "settings");
    assert_eq!(find(&roster, "sequential").source, "settings");
    assert_eq!(find(&roster, "parallel").source, "review");

    let cleared = RunModelOverrides {
        clear_settings_exceptions: true,
        ..opus_max()
    };
    let roster = roster_for(settings_with_exceptions(), raw, Some(&cleared));
    assert!(roster
        .iter()
        .filter(|entry| entry.stage != "fallback")
        .all(|entry| entry.provider == "claude" && entry.source == "review"));
}

#[test]
fn workflow_pins_are_kept_and_named_until_overridden() {
    let raw = workflow(vec![
        step("technical", Phase::Parallel, &["codex"]),
        step("synthesis", Phase::Sequential, &[]),
    ]);
    let settings = Settings {
        preferred_provider: "codex".into(),
        pdf_extractor: "pdftotext".into(),
        ..Default::default()
    };
    let roster = roster_for(settings.clone(), raw.clone(), Some(&opus_max()));
    let parallel = find(&roster, "parallel");
    assert_eq!(
        (parallel.provider.as_str(), parallel.source),
        ("codex", "workflow")
    );

    let overridden = RunModelOverrides {
        override_workflow_pins: true,
        ..opus_max()
    };
    let roster = roster_for(settings, raw, Some(&overridden));
    let parallel = find(&roster, "parallel");
    assert_eq!(
        (parallel.provider.as_str(), parallel.source),
        ("claude", "review")
    );
}

#[test]
fn without_a_review_choice_calls_follow_the_default_model() {
    let raw = workflow(vec![step("synthesis", Phase::Sequential, &[])]);
    let settings = Settings {
        preferred_provider: "claude".into(),
        pdf_extractor: "pdftotext".into(),
        usage_limit_fallback_agent: "codex".into(),
        ..Default::default()
    };
    let roster = roster_for(settings, raw, None);
    assert_eq!(find(&roster, "orientation").source, "default");
    assert_eq!(find(&roster, "sequential").model, ModelSelection::Automatic);
    let fallback = find(&roster, "fallback");
    assert_eq!(fallback.note.as_deref(), Some("Only after a usage limit"));
    assert!(roster.iter().all(|entry| entry.stage != "extraction"));
}

#[test]
fn neighbouring_steps_on_one_model_share_a_line() {
    let raw = workflow(vec![
        step("a", Phase::Parallel, &[]),
        step("b", Phase::Parallel, &[]),
        step("c", Phase::Parallel, &["codex"]),
    ]);
    let roster = roster_for(settings_with_exceptions(), raw, Some(&opus_max()));
    let parallel: Vec<_> = roster
        .iter()
        .filter(|entry| entry.stage == "parallel")
        .collect();
    assert_eq!(parallel.len(), 2, "{parallel:#?}");
    assert_eq!(parallel[0].step_ids, ["a", "b"]);
    assert_eq!(parallel[1].step_ids, ["c"]);
    assert!(roster.iter().all(|entry| entry.stage != "adaptive"));
}

#[test]
fn adaptive_agents_inherit_the_first_enabled_parallel_reviewers_models() {
    let mut disabled = step("disabled", Phase::Parallel, &["codex"]);
    disabled.enabled = false;
    let mut analyzer = step("check", Phase::Parallel, &[]);
    analyzer.kind = crate::pipeline_config::StepKind::Analyzer;
    let mut donor = step("donor", Phase::Parallel, &["claude", "codex"]);
    donor.model_overrides.insert(
        "claude".into(),
        ModelSelection::Pinned {
            model: "opus".into(),
        },
    );
    donor.effort_overrides.insert("claude".into(), "max".into());
    let mut raw = workflow(vec![disabled, analyzer, donor]);
    raw.merge.enabled = true;
    raw.orientation_schema = Some(crate::auto_review::quick_orientation_schema());
    let roster = roster_for(settings_with_exceptions(), raw, None);
    assert_eq!(
        find(&roster, "merge").note.as_deref(),
        Some("Also combines the specialists’ feedback")
    );
    let adaptive: Vec<_> = roster
        .iter()
        .filter(|entry| entry.stage == "adaptive")
        .collect();
    assert_eq!(adaptive.len(), 2);
    for (entry, provider) in adaptive.into_iter().zip(["claude", "codex"]) {
        let donor = roster
            .iter()
            .find(|entry| entry.step_ids == ["donor"] && entry.provider == provider)
            .unwrap();
        assert_eq!(entry.provider, donor.provider);
        assert_eq!(entry.transport, donor.transport);
        assert_eq!(entry.model, donor.model);
        assert_eq!(entry.effort, donor.effort);
        assert_eq!(entry.source, donor.source);
        assert_eq!(entry.label, "Subject and method specialists");
        assert!(entry.step_ids.is_empty() && entry.step_labels.is_empty());
        assert!(entry
            .note
            .as_deref()
            .unwrap()
            .starts_with("2–4 calls per document"));
    }
}

#[test]
fn adaptive_agents_show_the_fixed_count_and_one_review_model() {
    let mut raw = workflow(vec![step("donor", Phase::Parallel, &[])]);
    let mut schema = crate::auto_review::orientation_schema();
    schema[crate::auto_review::ADAPTIVE_AGENT_COUNT_KEY] = 4.into();
    raw.orientation_schema = Some(schema);
    let roster = roster_for(settings_with_exceptions(), raw, Some(&opus_max()));
    let adaptive = find(&roster, "adaptive");
    assert_eq!(adaptive.provider, "claude");
    assert_eq!(adaptive.model, find(&roster, "parallel").model);
    assert_eq!(adaptive.effort, "max");
    assert_eq!(adaptive.source, "review");
    assert!(adaptive
        .note
        .as_deref()
        .unwrap()
        .starts_with("4 calls per document"));
}

#[test]
fn an_older_parallel_only_choice_still_replaces_pins() {
    let mut settings = settings_with_exceptions();
    let mut config = workflow(vec![step("technical", Phase::Parallel, &["codex"])]);
    let legacy = RunModelOverrides {
        agents: vec!["claude".into()],
        ..Default::default()
    };
    apply_model_overrides(&mut settings, &mut config, &legacy).unwrap();
    assert_eq!(config.steps[0].agents, ["claude"]);
    // Its serialized form, and so its fingerprint, is unchanged.
    let json = serde_json::to_value(&legacy).unwrap();
    assert!(json.get("review").is_none());
    assert!(json.get("clear_settings_exceptions").is_none());
}

#[test]
fn a_review_model_needs_a_known_provider() {
    let mut settings = settings_with_exceptions();
    let mut config = workflow(vec![]);
    let unknown = RunModelOverrides {
        review: Some(ReviewModelChoice {
            provider: "gemini".into(),
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(apply_model_overrides(&mut settings, &mut config, &unknown).is_err());
}

/// A Claude subscription call never switches to an API-billed backup, so the
/// list must not show such a backup as if it would take over.
#[test]
fn a_backup_claude_subscription_calls_cannot_use_is_not_listed_as_active() {
    let raw = workflow(vec![step("synthesis", Phase::Sequential, &[])]);
    let subscription = Settings {
        preferred_provider: "claude".into(),
        claude_access_mode: "subscription".into(),
        pdf_extractor: "pdftotext".into(),
        google_api_key: "key".into(),
        usage_limit_fallback_agent: "antigravity".into(),
        ..Default::default()
    };
    let roster = roster_for(subscription.clone(), raw.clone(), None);
    assert!(
        roster.iter().all(|entry| entry.stage != "fallback"),
        "{roster:#?}"
    );

    // A ChatGPT subscription backup is eligible.
    let chatgpt = Settings {
        usage_limit_fallback_agent: "codex".into(),
        ..subscription.clone()
    };
    let roster = roster_for(chatgpt, raw.clone(), None);
    assert_eq!(
        find(&roster, "fallback").note.as_deref(),
        Some("Only after a usage limit")
    );

    // With some calls on another provider, the backup serves only those.
    let mixed = Settings {
        default_orientation_agent: "local".into(),
        ..subscription
    };
    let roster = roster_for(mixed, raw, None);
    assert_eq!(
        find(&roster, "fallback").note.as_deref(),
        Some("Only after a usage limit, and never for Claude subscription calls")
    );
}

/// New review's grid: the review model plus added models, assigned to stages
/// and steps by position, with Settings and workflow choices set aside.
fn grid(
    added: &[(&str, &str, &str)],
    stages: &[(&str, &[usize])],
    steps: &[(&str, &[usize])],
) -> RunModelOverrides {
    let assigned = |entries: &[(&str, &[usize])]| {
        entries
            .iter()
            .map(|(key, positions)| (key.to_string(), positions.to_vec()))
            .collect()
    };
    RunModelOverrides {
        clear_settings_exceptions: true,
        override_workflow_pins: true,
        added_models: added
            .iter()
            .map(|(provider, model, effort)| ReviewModelChoice {
                provider: provider.to_string(),
                model: model.to_string(),
                effort: effort.to_string(),
            })
            .collect(),
        stage_models: assigned(stages),
        step_models: assigned(steps),
        ..opus_max()
    }
}

/// Paper Review's shape: two reviewers, specialists, a check and a ranking.
fn paper() -> PipelineConfig {
    let mut raw = workflow(vec![
        step("claims", Phase::Parallel, &[]),
        step("literature", Phase::Parallel, &["codex"]),
        step("check", Phase::Sequential, &[]),
        step("rank", Phase::Sequential, &[]),
    ]);
    raw.merge.enabled = true;
    raw.orientation_schema = Some(crate::auto_review::orientation_schema());
    raw
}

fn models(roster: &[RosterEntry]) -> Vec<(String, String)> {
    roster
        .iter()
        .map(|entry| {
            let who = if entry.step_ids.is_empty() {
                entry.stage.to_string()
            } else {
                entry.step_ids.join("+")
            };
            let model = match &entry.model {
                ModelSelection::Pinned { model } => model.clone(),
                _ => "automatic".into(),
            };
            (who, format!("{}/{model}/{}", entry.provider, entry.effort))
        })
        .collect()
}

#[test]
fn a_review_can_give_each_stage_its_own_model() {
    let choice = grid(
        &[("codex", "gpt-mini", "low"), ("codex", "gpt-big", "high")],
        &[("plan", &[1]), ("review", &[0, 2]), ("check", &[1])],
        &[],
    );
    let roster = roster_for(settings_with_exceptions(), paper(), Some(&choice));
    let opus = "claude/claude-opus-5-5/max".to_string();
    let mini = "codex/gpt-mini/low".to_string();
    let big = "codex/gpt-big/high".to_string();
    assert_eq!(
        models(&roster),
        [
            ("orientation".into(), mini.clone()),
            ("claims".into(), opus.clone()),
            ("claims".into(), big.clone()),
            ("literature".into(), opus.clone()),
            ("literature".into(), big.clone()),
            ("adaptive".into(), opus),
            ("adaptive".into(), big),
            // Combining feedback belongs to the checking stage.
            ("merge".into(), mini.clone()),
            ("check+rank".into(), mini),
        ]
    );
    assert!(
        roster.iter().all(|entry| entry.source == "review"),
        "{roster:#?}"
    );
}

#[test]
fn a_step_choice_wins_over_its_stage_and_stays_on_that_step() {
    let choice = grid(
        &[("codex", "gpt-big", "high")],
        &[("check", &[1])],
        // `claims` is the step specialists copy when nothing is chosen.
        &[("claims", &[1]), ("rank", &[0])],
    );
    let roster = roster_for(settings_with_exceptions(), paper(), Some(&choice));
    let opus = "claude/claude-opus-5-5/max".to_string();
    let big = "codex/gpt-big/high".to_string();
    assert_eq!(
        models(&roster),
        [
            ("orientation".into(), opus.clone()),
            ("claims".into(), big.clone()),
            ("literature".into(), opus.clone()),
            ("adaptive".into(), opus.clone()),
            ("check".into(), big),
            ("rank".into(), opus),
        ]
    );
}

#[test]
fn specialists_and_combining_take_their_own_models() {
    let choice = grid(
        &[("codex", "gpt-big", "high")],
        &[],
        &[("@specialists", &[0, 1]), ("@combine", &[1])],
    );
    let roster = roster_for(settings_with_exceptions(), paper(), Some(&choice));
    let adaptive: Vec<_> = roster
        .iter()
        .filter(|entry| entry.stage == "adaptive")
        .map(|entry| entry.provider.as_str())
        .collect();
    assert_eq!(adaptive, ["claude", "codex"]);
    assert_eq!(find(&roster, "merge").provider, "codex");
    assert_eq!(find(&roster, "parallel").provider, "claude");

    // Readiness covers a provider only the specialists use.
    let mut settings = settings_with_exceptions();
    let mut config = paper();
    let only_specialists = grid(
        &[("codex", "gpt-big", "high")],
        &[],
        &[("@specialists", &[1])],
    );
    apply_model_overrides(&mut settings, &mut config, &only_specialists).unwrap();
    settings.usage_limit_fallback_agent.clear();
    apply_agent_defaults(&mut config, &settings);
    assert_eq!(
        crate::deps::run_providers(&settings, &config, false, None, None),
        ["claude", "codex"]
    );
}

#[test]
fn specialists_added_during_the_run_use_the_models_chosen_for_them() {
    let mut settings = settings_with_exceptions();
    let mut config = paper();
    let choice = grid(
        &[("codex", "gpt-big", "high")],
        &[("review", &[1])],
        &[("claims", &[0])],
    );
    apply_model_overrides(&mut settings, &mut config, &choice).unwrap();
    apply_agent_defaults(&mut config, &settings);
    let mut running = config.clone();
    running
        .steps
        .insert(2, step("subject_labor", Phase::Parallel, &["claude"]));
    crate::auto_review::apply_specialist_models(&mut running, &config, &settings);
    let agents = |id: &str| {
        let step = running.steps.iter().find(|step| step.id == id).unwrap();
        step.agents.join("+")
    };
    assert_eq!(agents("subject_labor"), "codex");
    assert_eq!(agents("claims"), "claude");
    assert_eq!(agents("literature"), "codex");
}

#[test]
fn choices_that_do_not_fit_the_workflow_are_refused() {
    let big = ("codex", "gpt-big", "high");
    for (choice, reason) in [
        (grid(&[big], &[], &[("removed", &[1])]), "no longer match"),
        (grid(&[big], &[("plan", &[2])], &[]), "no longer match"),
        (grid(&[big], &[("check", &[0, 1])], &[]), "no longer match"),
        (grid(&[big], &[("later", &[0])], &[]), "no longer match"),
        (grid(&[big], &[], &[("rank", &[])]), "no longer match"),
        (
            grid(
                &[big, ("codex", "gpt-mini", "low")],
                &[("review", &[1, 2])],
                &[],
            ),
            "can't run two",
        ),
    ] {
        let error = apply_model_overrides(&mut settings_with_exceptions(), &mut paper(), &choice)
            .unwrap_err();
        assert!(error.contains(reason), "{error}");
    }
}

#[test]
fn a_review_without_added_models_keeps_its_saved_form() {
    let json = serde_json::to_value(opus_max()).unwrap();
    for field in ["added_models", "stage_models", "step_models"] {
        assert!(json.get(field).is_none(), "{field}");
    }
    let choice = grid(
        &[("codex", "gpt-big", "high")],
        &[("check", &[1])],
        &[("rank", &[0])],
    );
    let saved: RunModelOverrides =
        serde_json::from_str(&serde_json::to_string(&choice).unwrap()).unwrap();
    assert_eq!(saved.stage_models, choice.stage_models);
    assert_eq!(saved.step_models, choice.step_models);
    assert_eq!(saved.added_models, choice.added_models);
}

#[test]
fn a_workflow_of_pipeline_checks_lists_no_models() {
    let check = StepConfig {
        id: "package".into(),
        kind: crate::pipeline_config::StepKind::Analyzer,
        phase: Phase::Sequential,
        ..Default::default()
    };
    let roster = roster_for(settings_with_exceptions(), workflow(vec![check]), None);
    let calls: Vec<_> = roster
        .iter()
        .filter(|entry| entry.stage != "fallback")
        .map(|entry| entry.stage)
        .collect();
    assert!(calls.is_empty(), "{calls:?}");
}
