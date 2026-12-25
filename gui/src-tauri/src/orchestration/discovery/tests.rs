use super::*;
use crate::orchestration::{definition::*, state::Progress, tests::receipt};
use serde_json::Value;
use std::io::Read as _;

mod claim_benchmarks;
mod deadlines;
mod deletion;
mod delivery;
mod listing;
mod manuscript_assessments;
mod repair;
mod reviewer_folders;
mod stopping;

pub(super) fn fixture(mode: Mode, count: usize) -> Portfolio {
    let mut d = Definition {
        mode,
        candidate_count: count,
        shortlist_count: 3,
        paper_count: 2,
        proposal_reviewers: 1,
        paper_reviewers: 1,
        revision_passes: 1,
        research_rounds: 2,
        max_replacements: 0,
        allow_computation: false,
        ..Definition::default()
    };
    d.prompt =
        "Investigate transmission of manuscript variants in medieval historical sources".into();
    Portfolio {
        run: Run {
            id: store::id(),
            revision: 0,
            definition: d,
            workspace_id: "project".into(),
            source_session_id: "source".into(),
            source_scope: store::Scope::default(),
            source_authority: "authority".into(),
            source_context: String::new(),
            input_artifacts: BTreeMap::new(),
            catalog_revision: crate::auto_review::catalog_revision().into(),
            state: "running".into(),
            reason: String::new(),
            phase: Phase::Orient,
            orientation: None,
            specialists: Vec::new(),
            literature: Vec::new(),
            idea_seeds: Vec::new(),
            deep_candidates: Vec::new(),
            selection: None,
            selection_hash: None,
            selected: Vec::new(),
            ranking: Vec::new(),
            actions_reserved: 0,
            active_seconds: 0,
            active_child: None,
            retry_at: None,
            active_scope: None,
            replacements: 0,
            repairs: 0,
            created_at: now(),
            updated_at: now(),
            deadline_at: now() + 3600,
            due_at: Some(now()),
            stop_outcome: None,
            selection_since: None,
        },
        candidates: Vec::new(),
        papers: Vec::new(),
    }
}
use super::qualification::response;
fn adopt(p: &mut Portfolio) -> Result<()> {
    let saved = p.run.active_child.clone();
    p.run.active_child = Some("fixture-action".into());
    let output = json!({"finalText":response(p).to_string()});
    let result = engine::consume(p, &output, BTreeMap::new(), BTreeMap::new());
    p.run.active_child = saved;
    result
}
fn until_selection(p: &mut Portfolio) {
    for _ in 0..150 {
        if matches!(p.run.phase, Phase::Select | Phase::Research { .. }) {
            return;
        }
        adopt(p).unwrap();
    }
    panic!("Funnel did not terminate");
}

#[test]
fn only_a_running_action_blocks_a_run_terminally() {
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
    assert_eq!(failure_state(None, false), "attention");
    assert_eq!(failure_state(Some(&child), false), "attention");
    let receipt = |state: &str| crate::orchestration::state::Receipt {
        label: "Test".into(),
        started_at: now(),
        ..receipt("action", state)
    };
    child
        .progress
        .receipts
        .insert("action".into(), receipt("failed"));
    assert_eq!(failure_state(Some(&child), false), "attention");
    child
        .progress
        .receipts
        .insert("action".into(), receipt("unknown"));
    assert_eq!(failure_state(Some(&child), false), "attention");
    assert_eq!(failure_state(Some(&child), true), "settling");
    child
        .progress
        .receipts
        .insert("action".into(), receipt("running"));
    assert_eq!(failure_state(Some(&child), false), "blocked");
    let mut run = p.run.clone();
    run.state = "attention".into();
    assert!(!run.terminal());
    assert!(notice_transition("running", "attention"));
}

fn coordinator(temp: &tempfile::TempDir) -> Arc<Coordinator> {
    Arc::new(crate::orchestration::tests::coordinator(
        store::Store::open(&temp.path().join("tasks")).unwrap(),
    ))
}

/// A saved run whose source is a real conversation in the disposable Workspace.
fn started(c: &Coordinator) -> (crate::workbench::store::Store, Portfolio) {
    let w = crate::orchestration::tests::disposable_workspace();
    let operation = store::id();
    let session = workspace::legacy_source(&w, &operation, "Lost turns", false).unwrap();
    let b = crate::workbench::tasks::binding(&w, &session).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    p.run.workspace_id = b.workspace_id.clone().unwrap();
    p.run.source_authority = research::source_authority(&w, &session).unwrap();
    p.run.source_session_id = session;
    p.run.source_scope = store::Scope {
        session_id: Some(b.session_id),
        workspace_id: b.workspace_id,
        session_cursor: Some(b.cursor),
        harness_fingerprint: Some(b.harness_fingerprint),
        connection_id: b.connection_id,
        root_identity: Some(b.root_identity),
        runtime_root: Some(b.runtime_root),
        ..store::Scope::default()
    };
    storage::create(&c.store, &p.run, &operation, "fingerprint").unwrap();
    (w, p)
}

/// A run in Research with the author's action admitted and its turn accepted.
fn author_turn(
    c: &Coordinator,
    namespace: &str,
) -> (crate::workbench::store::Store, Portfolio, TaskRun, String) {
    let (w, mut p) = started(c);
    until_selection(&mut p);
    assert_eq!(p.run.phase, Phase::Research { paper: 0 });
    let (scope, authority) = workspace::role(
        &w,
        &p.run.source_scope,
        &p.run.id,
        "paper-1",
        false,
        p.run.deadline_at,
    )
    .unwrap();
    p.papers[0].scope = Some(scope.clone());
    p.papers[0].authority = Some(authority);
    let chain = Chain {
        schema_version: 1,
        name: "Investigate".into(),
        description: String::new(),
        limits: Limits {
            max_api_cost_cents: None,
            max_actions: 1,
            deadline_hours: 1,
            action_timeout_secs: 1800,
        },
        steps: vec![Step {
            id: "action".into(),
            label: "Investigate".into(),
            action: Action::Workspace {
                prompt: "Inspect".into(),
                model: None,
                effort: None,
            },
        }],
    };
    storage::admit(&c.store, &mut p, chain, scope.clone()).unwrap();
    let mut child = c.store.get(p.run.active_child.as_ref().unwrap()).unwrap();
    let operation = store::id();
    let thread = format!("thread-{operation}");
    let binding = w
        .bind_session(scope.session_id.as_ref().unwrap(), namespace, &thread)
        .unwrap();
    w.record_turn_submission(&binding.id, &format!("task-{operation}"), "turn-1")
        .unwrap();
    child.state = "running".into();
    child.due_at = None;
    child.progress.receipts.insert(
        "action".into(),
        crate::orchestration::state::Receipt {
            label: "Investigate".into(),
            operation,
            started_at: now() - 3 * 86400,
            ..receipt("action", "running")
        },
    );
    c.store.save(&mut child, "stepStarted", "Started").unwrap();
    (w, p, child, thread)
}

/// The state the coordinator finds after a restart, once the run comes due.
fn after_restart(c: &Coordinator, p: &mut Portfolio) {
    c.store.recover().unwrap();
    p.run.due_at = Some(now());
    storage::save(&c.store, p, "due", None).unwrap();
}

#[test]
fn a_long_paper_history_is_saved_with_older_versions_read_back_from_their_files() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    for _ in 0..200 {
        if p.run.terminal() {
            break;
        }
        adopt(&mut p).unwrap();
    }
    let template = p.papers[0].versions[0].clone();
    let large = |n: usize, c: &str| c.repeat(n * 1024 * 1024 / c.len());
    let (first, second, newest) = (large(3, "first "), large(1, "second "), large(1, "newest "));
    p.papers[0].versions = [&first, &second, &newest]
        .into_iter()
        .enumerate()
        .map(|(index, text)| {
            let mut version = template.clone();
            version.version = index + 1;
            version.manuscript.markdown = text.clone();
            version.manuscript.bibliography = String::new();
            for (name, content) in [
                ("paper.md", text.as_str()),
                ("paper.tex", version.manuscript.latex.as_str()),
                ("references.bib", ""),
            ] {
                let artifact =
                    adapters::snapshot(&s, &store::Scope::default(), json!(content), name).unwrap();
                version.artifacts.insert(name.into(), artifact);
            }
            version
        })
        .collect();
    storage::create(&s, &p.run, "start", "fingerprint").unwrap();
    storage::save(&s, &mut p, "adopted", None).unwrap();

    let stored = storage::load(&s, &p.run.id).unwrap();
    let versions = &stored.papers[0].versions;
    assert!(versions[0].manuscript.markdown.is_empty());
    assert_eq!(versions[2].manuscript.markdown, newest);
    let full = super::artifacts::full_versions(&s, &stored.papers[0]);
    assert_eq!(full[0].manuscript.markdown, first);
    assert_eq!(full[0].manuscript.latex, template.manuscript.latex);
    assert_eq!(full[1].manuscript.markdown, second);
    assert_eq!(full[0].hash, template.hash);

    let bytes = export::bundle(&s, &stored).unwrap();
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let mut research = String::new();
    zip.by_name("project-1/research.json")
        .unwrap()
        .read_to_string(&mut research)
        .unwrap();
    assert!(research.contains("first first"));
}

#[test]
fn a_paper_stays_refused_when_its_history_is_not_what_exceeds_the_limit() {
    let temp = tempfile::tempdir().unwrap();
    let s = store::Store::open(temp.path()).unwrap();
    let mut p = fixture(Mode::Unsupervised, 50);
    for _ in 0..200 {
        if p.run.terminal() {
            break;
        }
        adopt(&mut p).unwrap();
    }
    p.papers[0]
        .evidence
        .insert("large".into(), json!("x".repeat(5 * 1024 * 1024)));
    storage::create(&s, &p.run, "start", "fingerprint").unwrap();
    assert!(storage::save(&s, &mut p, "adopted", None)
        .unwrap_err()
        .contains("4 MiB"));
}

#[test]
fn the_exported_report_uses_the_name_on_screen() {
    let p = fixture(Mode::Supervised, 50);
    assert!(export::report(&p).starts_with("# Research discovery — choose projects yourself\n"));
    let p = fixture(Mode::Unsupervised, 50);
    assert!(export::report(&p).starts_with("# Research discovery — let Pipeline choose projects\n"));
}

#[test]
fn native_idea_team_confirms_once_then_feeds_distinct_batches() {
    let mut p = fixture(Mode::Supervised, 100);
    p.run.definition.idea_agents = 4;
    p.run.definition.acquire_literature = false;
    let response = |v: Value| json!({"finalText":v.to_string()});
    let orient = response(qualification::response(&p));
    engine::consume(&mut p, &orient, Default::default(), Default::default()).unwrap();
    assert_eq!(p.run.phase, Phase::Brainstorm);
    assert_eq!(p.run.action_cost(), 5);
    let mut output = response(qualification::response(&p));
    assert!(engine::consume(&mut p, &output, Default::default(), Default::default()).is_err());
    output["completedIdeaAgents"] = json!(4);
    engine::consume(&mut p, &output, Default::default(), Default::default()).unwrap();
    assert_eq!(p.run.phase, Phase::Generate);
    assert_eq!(p.run.action_cost(), 1);
    assert_eq!(p.run.idea_seeds.len(), 100);
    let first = prompts::prompt(&p).unwrap();
    assert!(first.contains(&p.run.idea_seeds[0]));
    assert!(!first.contains(&p.run.idea_seeds[BATCH]));
    let batch = response(qualification::response(&p));
    engine::consume(&mut p, &batch, Default::default(), Default::default()).unwrap();
    let second = prompts::prompt(&p).unwrap();
    assert!(second.contains(&p.run.idea_seeds[BATCH]));
    assert!(!second.contains(&p.run.idea_seeds[0]));
}

mod acceptance;
mod idea_budget;
mod turns;

#[test]
fn reviewers_receive_one_copy_of_the_original_inputs() {
    let inputs = (0..4)
        .map(|n| {
            (
                format!("input-{n}"),
                json!({"kind":"artifact","filename":format!("{n}.txt"),"bytes":9*1024*1024}),
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut evidence = inputs.clone();
    evidence.insert(
        "new".into(),
        json!({"kind":"artifact","filename":"extra","bytes":1024}),
    );
    let files = bundle::reviewer_bundle(&inputs, &evidence, None, false).files;
    assert_eq!(files.len(), 5);
    check_artifacts(&files).unwrap();
    let mut large = files;
    large.insert(
        "tooBig".into(),
        json!({"kind":"artifact","bytes":64*1024*1024}),
    );
    assert!(check_artifacts(&large).is_err());
}

#[test]
fn exported_attachment_tree_rejects_traversal_and_collisions() {
    for pair in [
        ["../outside.png", "normal.png"],
        ["a.png", "a.png"],
        ["a", "a/b"],
        ["paper.tex/foo", "b"],
        ["evidence/x", "b"],
    ] {
        assert!(validate::attachment_paths(&pair.map(String::from)).is_err());
    }
}
