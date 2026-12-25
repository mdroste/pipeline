//! What the engine accepts: selection, coverage, budgets, exports and records.
use super::*;

#[test]
fn complete_unsupervised_funnels_support_all_candidate_counts() {
    for count in [50, 75, 100] {
        let mut p = fixture(Mode::Unsupervised, count);
        for _ in 0..200 {
            if p.run.terminal() {
                break;
            }
            assert_ne!(p.run.phase, Phase::Select);
            adopt(&mut p).unwrap();
        }
        assert_eq!(p.run.state, "completed");
        assert_eq!(p.candidates.len(), count);
        assert_eq!(p.papers.len(), 2);
        assert_eq!(p.run.ranking.len(), 2);
        assert!(p
            .papers
            .iter()
            .all(|p| p.versions.last().unwrap().reviews.len() == 1));
    }
}
#[test]
fn field_orientation_accepts_cross_disciplinary_standards_but_not_unknown_roles() {
    for field in [
        "History",
        "Molecular biology",
        "Mathematics",
        "Literary studies",
        "Engineering",
        "Qualitative sociology",
    ] {
        let mut p = fixture(Mode::Unsupervised, 50);
        let mut value = response(&p);
        value["fields"] = json!([field]);
        engine::consume(
            &mut p,
            &json!({"text":value.to_string()}),
            BTreeMap::new(),
            BTreeMap::new(),
        )
        .unwrap();
        assert_eq!(p.run.orientation.unwrap().fields, [field]);
        value["subjectIds"] = json!(["invented-runtime-command"]);
        assert!(
            validate::orientation(&serde_json::from_value::<Orientation>(value).unwrap()).is_err()
        );
    }
}
#[test]
fn chosen_specialists_keep_their_text_when_the_catalog_changes() {
    let mut p = fixture(Mode::Unsupervised, 50);
    let mut value = response(&p);
    let chosen = &crate::auto_review::catalog().disciplines[0].roles[0];
    value["subjectIds"] = json!([chosen.id]);
    engine::consume(
        &mut p,
        &json!({"text":value.to_string()}),
        BTreeMap::new(),
        BTreeMap::new(),
    )
    .unwrap();
    assert_eq!(p.run.specialists[0]["description"], chosen.description);
    // As a run saved by an app with other reviewer text would be.
    p.run.catalog_revision = "sha256:earlier".into();
    p.run.specialists[0]["description"] = json!("The description this run began with");
    let prompt = prompts::prompt(&p).unwrap();
    assert!(prompt.contains("The description this run began with"));
    assert!(!prompt.contains(chosen.description));
}
#[test]
fn supervised_selection_is_revision_bound_idempotent_and_never_automatic() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Supervised, 50);
    storage::create(&s, &p.run, "start", "fingerprint").unwrap();
    until_selection(&mut p);
    storage::save(&s, &mut p, "shortlist", None).unwrap();
    assert_eq!(p.run.state, "awaitingSelection");
    assert!(p.papers.is_empty());
    assert!(p.run.due_at.is_none());
    assert!(storage::select(&s, &mut p, "stale", vec![1], "pick").is_err());
    let expected = p.run.selection_hash.clone().unwrap();
    assert!(storage::select(&s, &mut p, &expected, vec![1, 1], "pick").is_err());
    assert!(storage::select(&s, &mut p, &expected, vec![1, 2, 3], "pick").is_err());
    storage::select(&s, &mut p, &expected, vec![1, 2], "pick").unwrap();
    let revision = p.run.revision;
    storage::select(&s, &mut p, &expected, vec![1, 2], "pick").unwrap();
    assert_eq!(p.run.revision, revision);
    assert!(storage::select(&s, &mut p, &expected, vec![2], "pick").is_err());
    let restored = storage::load(&store::Store::open(temp.path()).unwrap(), &p.run.id).unwrap();
    assert_eq!(restored.run.selected, [1, 2]);
}
#[test]
fn boundaries_duplicate_links_and_full_batch_coverage_are_enforced() {
    let mut p = fixture(Mode::Unsupervised, 50);
    for invalid in [0, 10, 25] {
        p.run.definition.paper_count = invalid;
        assert!(validate::definition(&p.run.definition).is_err());
    }
    p.run.definition.paper_count = 2;
    validate::definition(&p.run.definition).unwrap();
    p.run.definition.input_paths = vec!["../private.csv".into()];
    assert!(validate::definition(&p.run.definition).is_err());
    p.run.definition.input_paths.clear();
    adopt(&mut p).unwrap();
    adopt(&mut p).unwrap();
    let a: CandidateAssessment =
        serde_json::from_value(super::qualification::assessment(1)).unwrap();
    assert!(validate::assessments(std::slice::from_ref(&a), &[1, 2], &p.candidates).is_err());
    let mut duplicate = a;
    duplicate.duplicate_of = Some(2);
    assert!(validate::assessments(&[duplicate], &[1], &p.candidates).is_err());
}
#[test]
fn aggregate_admission_is_atomic_and_long_prompts_use_bounded_bindings() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    p.run.definition.idea_agents = 4;
    p.run.phase = Phase::Brainstorm;
    storage::create(&s, &p.run, "create", "f").unwrap();
    let chain = Chain {
        schema_version: 1,
        name: "Managed test".into(),
        description: String::new(),
        limits: Limits {
            max_api_cost_cents: None,
            max_actions: 1,
            deadline_hours: 1,
            action_timeout_secs: 30,
        },
        steps: vec![Step {
            id: "action".into(),
            label: "Test".into(),
            action: Action::Workspace {
                prompt: "x".repeat(90000),
                model: None,
                effort: None,
            },
        }],
    };
    storage::admit(&s, &mut p, chain.clone(), store::Scope::default()).unwrap();
    assert_eq!(p.run.actions_reserved, 5);
    assert_eq!(
        storage::idea_team(&s, p.run.active_child.as_ref().unwrap()).unwrap(),
        Some(4)
    );
    let child = s.get(p.run.active_child.as_ref().unwrap()).unwrap();
    assert_eq!(
        child.inputs["discoveryPrompt"].as_str().unwrap().len(),
        90000
    );
    assert_eq!(s.discovery_of(&child.id).unwrap(), Some(p.run.id.clone()));
    assert!(s.list("active", None, 0).unwrap().is_empty());
    assert!(storage::admit(&s, &mut p, chain, store::Scope::default()).is_err());
    p.run.active_child = None;
    storage::save(&s, &mut p, "adopt", Some(&child.id)).unwrap();
    assert!(storage::idea_team(&s, &child.id).is_err());
    assert!(storage::save(&s, &mut p, "adopt", Some(&child.id)).is_err());
}
#[test]
fn interrupted_child_is_retained_without_replay() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    storage::create(&s, &p.run, "create", "f").unwrap();
    let chain = Chain {
        schema_version: 1,
        name: "Managed test".into(),
        description: String::new(),
        limits: Limits {
            max_api_cost_cents: None,
            max_actions: 1,
            deadline_hours: 1,
            action_timeout_secs: 30,
        },
        steps: vec![Step {
            id: "action".into(),
            label: "Test".into(),
            action: Action::Workspace {
                prompt: "Inspect".into(),
                model: None,
                effort: None,
            },
        }],
    };
    storage::admit(&s, &mut p, chain, store::Scope::default()).unwrap();
    let mut child = s.get(p.run.active_child.as_ref().unwrap()).unwrap();
    child.state = "cancelling".into();
    child.progress = Progress::default();
    s.save(&mut child, "interrupted", "Stopped before acknowledgement")
        .unwrap();
    s.recover().unwrap();
    // The stop stands; the owner accounts for the child when it settles.
    assert_eq!(s.get(&child.id).unwrap().state, "cancelled");
    assert_eq!(storage::get(&s, &p.run.id).unwrap().actions_reserved, 1);
}
#[test]
fn metadata_and_manuscript_claims_cannot_invent_evidence_ids() {
    let mut p = fixture(Mode::Unsupervised, 50);
    until_selection(&mut p);
    while !matches!(p.run.phase, Phase::Draft { .. }) {
        adopt(&mut p).unwrap();
    }
    let mut draft: Manuscript = serde_json::from_value(response(&p)).unwrap();
    draft.evidence_ids = vec!["invented-execution".into()];
    assert!(validate::manuscript(&draft, &p.papers[0]).is_err());
}
#[test]
fn prompts_adapt_to_orientation_and_referees_do_not_receive_proposal_scores() {
    let mut p = fixture(Mode::Unsupervised, 50);
    until_selection(&mut p);
    while !matches!(p.run.phase, Phase::Review { .. }) {
        adopt(&mut p).unwrap();
    }
    let prompt = prompts::prompt(&p).unwrap();
    assert!(prompt.contains("History"));
    assert!(prompt.contains("Source criticism"));
    assert!(!prompt.contains("eligibleCandidates"));
    assert!(!prompt.contains("informationValue"));
    assert!(!prompt.contains("selectedSourceContext"));
}

#[test]
fn exports_verify_exact_bytes_and_keep_credentials_out_of_the_bundle() {
    use std::io::Read;
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    for _ in 0..200 {
        if p.run.terminal() {
            break;
        }
        adopt(&mut p).unwrap();
    }
    let paper = &mut p.papers[0];
    let v = paper.versions.last_mut().unwrap();
    let artifact = adapters::snapshot(
        &s,
        &store::Scope::default(),
        json!(v.manuscript.markdown),
        "paper.md",
    )
    .unwrap();
    v.artifacts.insert("paper.md".into(), artifact.clone());
    v.manuscript.files = vec!["figures/plot.png".into(), "appendix/plot.png".into()];
    for (i, content) in ["first graphic", "second graphic"].into_iter().enumerate() {
        v.artifacts.insert(
            format!("attachment-{i}-plot.png"),
            adapters::snapshot(&s, &store::Scope::default(), json!(content), "plot.png").unwrap(),
        );
    }
    p.run.input_artifacts.insert(
        "input-1-source.txt".into(),
        adapters::snapshot(
            &s,
            &store::Scope::default(),
            json!("Original source bytes"),
            "source.txt",
        )
        .unwrap(),
    );
    let bytes = export::bundle(&s, &p).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut markdown = String::new();
    zip.by_name("project-1/paper.md")
        .unwrap()
        .read_to_string(&mut markdown)
        .unwrap();
    assert_eq!(
        markdown,
        p.papers[0].versions.last().unwrap().manuscript.markdown
    );
    assert!(zip.by_name("inputs/input-1-source.txt").is_ok());
    for (name, want) in [
        ("project-1/figures/plot.png", "first graphic"),
        ("project-1/appendix/plot.png", "second graphic"),
    ] {
        let mut content = String::new();
        zip.by_name(name)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, want);
    }
    let mut meta = String::new();
    zip.by_name("portfolio.json")
        .unwrap()
        .read_to_string(&mut meta)
        .unwrap();
    assert!(!meta.contains("sourceAuthority"));
    assert!(!meta.contains("runtimeRoot"));
    let path = adapters::artifact_path(&s, &artifact).unwrap();
    std::fs::write(path, "tampered").unwrap();
    assert!(export::bundle(&s, &p).is_err());
}

#[test]
fn proposal_versions_and_budget_reservations_remain_bounded() {
    let mut p = fixture(Mode::Unsupervised, 50);
    until_selection(&mut p);
    for id in &p.run.deep_candidates {
        let c = p.candidates.iter().find(|c| c.id == *id).unwrap();
        assert_eq!(c.previous_versions.len(), 1);
        assert_eq!(c.previous_versions[0].assessments.len(), 2);
        assert_eq!(c.assessments.len(), 1);
    }
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    p.run.actions_reserved = p.run.definition.max_actions;
    storage::create(&s, &p.run, "budget", "fingerprint").unwrap();
    let chain = Chain {
        schema_version: 1,
        name: "Budget test".into(),
        description: String::new(),
        limits: Limits {
            max_api_cost_cents: None,
            max_actions: 1,
            deadline_hours: 1,
            action_timeout_secs: 30,
        },
        steps: vec![Step {
            id: "action".into(),
            label: "No dispatch".into(),
            action: Action::Workspace {
                prompt: "Cannot spend".into(),
                model: None,
                effort: None,
            },
        }],
    };
    assert!(storage::admit(&s, &mut p, chain, store::Scope::default()).is_err());
    assert!(storage::get(&s, &p.run.id).unwrap().active_child.is_none());
}

#[test]
fn failed_record_adoption_rolls_back_to_the_last_durable_portfolio() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    storage::create(&s, &p.run, "bounded", "fingerprint").unwrap();
    until_selection(&mut p);
    storage::save(&s, &mut p, "selected", None).unwrap();
    let committed = p.run.revision;
    p.papers[0].reason = "x".repeat(4 * 1024 * 1024 + 1);
    assert!(storage::save(&s, &mut p, "oversized", None).is_err());
    let restored = storage::load(&s, &p.run.id).unwrap();
    assert_eq!(restored.run.revision, committed);
    assert!(restored.papers[0].reason.is_empty());
}
