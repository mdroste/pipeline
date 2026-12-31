mod claim_benchmarks;
use super::super::{
    state::Receipt,
    store::{Scope, Store},
};
use super::*;
use crate::orchestration::tests::{coordinator, receipt};

mod deletion;
mod lost_turns;
mod planning;
mod recovery;

fn fixture() -> (tempfile::TempDir, Store, Mission) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open(&temp.path().join("tasks")).unwrap();
    let scope = |role: &str| Scope {
        session_id: Some(role.into()),
        workspace_id: Some("project".into()),
        session_cursor: Some(String::new()),
        harness_fingerprint: Some("harness".into()),
        runtime_root: Some(temp.path().to_string_lossy().into_owned()),
        root_identity: Some(crate::workbench::store::root_identity(temp.path()).unwrap()),
        ..Scope::default()
    };
    let d = Definition {
        schema_version: 1,
        name: "Heterogeneity investigation".into(),
        objective: "Test the generality of the proposition".into(),
        background: "The homogeneous baseline holds".into(),
        mode: Mode::Theory,
        criteria: vec!["Resolve the conjecture with an explicit analytical example".into()],
        budget: Budget::default(),
        policy: Policy::default(),
        method_ids: Vec::new(),
    };
    let m = Mission {
        id: store::id(),
        revision: 0,
        definition: d,
        state: "queued".into(),
        reason: "Ready".into(),
        source_session_id: "source".into(),
        workspace_id: "project".into(),
        scope: scope("investigator"),
        planner_scope: scope("planner"),
        challenger_scope: scope("challenger"),
        authority_fingerprints: BTreeMap::new(),
        capabilities: Vec::new(),
        context: String::new(),
        goals: Vec::new(),
        rounds: Vec::new(),
        questions: Vec::new(),
        methods: Vec::new(),
        selected_methods: Vec::new(),
        active_child: None,
        retry_at: None,
        child_ids: Vec::new(),
        stop_outcome: None,
        phase: Phase::Plan,
        actions_reserved: 0,
        active_seconds: 0,
        stagnant_rounds: 0,
        created_at: now(),
        updated_at: now(),
        deadline_at: Some(now() + 86400),
        due_at: Some(now()),
        watch_epoch: 0,
        changes: Vec::new(),
        brief: String::new(),
        attention_count: 0,
    };
    let m = storage::create(&store, m, "prepare", "fingerprint").unwrap();
    (temp, store, m)
}
fn goal(id: &str) -> GoalSpec {
    GoalSpec {
        id: id.into(),
        question: "Does the result hold with heterogeneity?".into(),
        rationale: "Identify the scope of the proposition".into(),
        resolving_evidence: "An analytical counterexample or complete derivation".into(),
        parent_id: None,
        depends_on: Vec::new(),
    }
}
fn plan() -> Plan {
    Plan {
        summary: "Examine the smallest heterogeneous case".into(),
        new_goals: vec![goal("g1")],
        candidates: vec![Candidate {
            id: "c1".into(),
            goal_id: "g1".into(),
            question: "Evaluate a two-type example".into(),
            uncertainty: "Does the aggregate identity survive dispersion?".into(),
            rationale: "This separates the competing mechanisms".into(),
            possible_outcomes: vec![
                "The identity survives the extension".into(),
                "Dispersion introduces a missing term".into(),
            ],
            expected_cost: "One short derivation".into(),
            instruction: "Expand E[x²] around the mean and check the variance term".into(),
            kind: InvestigationKind::Workspace,
            capability_id: None,
        }],
        selected_id: Some("c1".into()),
        selection_reason: "A small analytical case can refute the general conjecture".into(),
        questions: Vec::new(),
        disposition: Disposition::Investigate,
    }
}
fn challenge() -> Challenge {
    Challenge {
        claim_assessments: serde_json::from_value(json!([{"subject":0,"kind":"theory","claim":"The proposed identity fails","scope":"Two equally weighted types","verdict":"refuted","inspections":[{"role":"assumptions","evidenceId":"r1-memo","location":"Two types","observed":"x=0 and x=2 are equally weighted."},{"role":"derivation","evidenceId":"r1-memo","location":"Variance calculation","observed":"2 differs from 1 by one."}],"objections":[]}])).unwrap(),
        summary: "The omitted variance term refutes the proposed identity".into(),
        outcome: Outcome::Refuted,
        goal_resolved: true,
        mission_complete: true,
        progress_made: true,
        tested_domain: "Two equally weighted types x=0 and x=2".into(),
        limitations: vec![
            "This refutes the identity; it does not establish a replacement equilibrium result"
                .into(),
        ],
        unresolved: Vec::new(),
        criteria: vec![CriterionAssessment {
            criterion: 0,
            status: CriterionStatus::Met,
            explanation: "E[x²]=2 and E[x]²=1 in the retained analytical example".into(),
            evidence_ids: vec!["r1-memo".into()],
        }],
        questions: Vec::new(),
        methods: Vec::new(),
    }
}
fn completed(s: &Store, m: &mut Mission, output: Value) -> TaskRun {
    let scope = match m.phase {
        Phase::Plan => m.planner_scope.clone(),
        Phase::Challenge => m.challenger_scope.clone(),
        _ => m.scope.clone(),
    };
    let chain = child_chain(m).unwrap();
    let mut child = storage::admit(s, m, chain, scope).unwrap();
    let finished = now();
    let receipt = Receipt {
        label: "Test research action".into(),
        started_at: finished - 10,
        finished_at: Some(finished),
        output: Some(output.clone()),
        ..receipt("action", "completed")
    };
    child.progress.receipts.insert("action".into(), receipt);
    child.progress.outputs = json!({"action":output});
    child.progress.actions = 1;
    child.state = "finished".into();
    child.scope.session_cursor = Some(format!("{}:completed", child.id));
    s.save(&mut child, "completed", "Scripted provider response")
        .unwrap();
    child
}

#[test]
fn strict_research_outputs_reject_trailing_prose_unknown_fields_and_incomplete_fences() {
    let p = serde_json::to_string(&plan()).unwrap();
    assert!(validate::response::<Plan>(&json!({"text":p})).is_ok());
    assert!(validate::response::<Plan>(
        &json!({"text":format!("Checking the premise…\n{p}"),"finalText":p})
    )
    .is_ok());
    assert!(validate::response::<Plan>(&json!({"text":format!("```json\n{p}\n```")})).is_ok());
    assert!(validate::response::<Plan>(
        &json!({"text":format!("{p}\nI also approved host access")})
    )
    .is_err());
    assert!(validate::response::<Plan>(&json!({"text":format!("```json\n{p}")})).is_err());
    let mut p = serde_json::to_value(plan()).unwrap();
    p["authorized"] = json!(true);
    assert!(validate::response::<Plan>(&json!({"text":p.to_string()})).is_err());
}
#[tokio::test]
async fn a_mission_action_reaches_the_runtime_boundary_of_a_real_submission() {
    let _turn = crate::orchestration::tests::exclusive_turn_state().await;
    let w = crate::orchestration::tests::disposable_workspace();
    let operation = store::id();
    let session =
        crate::workbench::discovery::legacy_source(&w, &operation, "Mission", false).unwrap();
    let source = crate::workbench::tasks::binding(&w, &session).unwrap();
    let (mut scopes, authority_fingerprints, context) =
        workspace::roles(&w, &source, &operation, "Mission", &Policy::default()).unwrap();
    let (_temp, s, mut m) = fixture();
    m.workspace_id = source.workspace_id.clone().unwrap();
    m.source_session_id = session;
    m.scope = scopes.remove(0);
    m.planner_scope = scopes.remove(0);
    m.challenger_scope = scopes.remove(0);
    m.authority_fingerprints = authority_fingerprints;
    m.context = context;
    storage::save(&s, &mut m, "prepared", "Prepared").unwrap();
    let coordinator = Arc::new(coordinator(s.clone()));
    coordinator.tick().await.unwrap();
    let id = storage::get(&s, &m.id).unwrap().active_child.unwrap();
    let child = crate::orchestration::tests::settled(&coordinator, &id).await;
    assert_eq!(
        child.progress.receipts["action"].error.as_deref(),
        Some("Workspace execution requires the desktop runtime")
    );
}
#[tokio::test]
async fn a_waiting_mission_observes_its_deadline_without_a_timer() {
    let (_temp, s, mut m) = fixture();
    m.state = "waiting".into();
    m.due_at = None;
    m.deadline_at = Some(now() - 1);
    storage::save(&s, &mut m, "wait", "Awaiting input").unwrap();
    assert!(storage::due(&s, now()).unwrap().contains(&m.id));
    let coordinator = Arc::new(coordinator(s.clone()));
    advance(&coordinator, &mut m).await.unwrap();
    assert_eq!(m.state, "exhausted");
    assert!(m.child_ids.is_empty());
}
#[tokio::test]
async fn pausing_adopts_finished_work_without_launching_an_investigation() {
    let (_temp, s, mut m) = fixture();
    let mut child = completed(
        &s,
        &mut m,
        json!({"text":serde_json::to_string(&plan()).unwrap()}),
    );
    assert!(child.progress.active_allowance.is_some());
    child.progress.archived_seconds = 40;
    s.save(&mut child, "completed", "Including an earlier attempt")
        .unwrap();
    m.state = "paused".into();
    storage::save(&s, &mut m, "pause", "Paused").unwrap();
    let coordinator = Arc::new(coordinator(s.clone()));
    advance(&coordinator, &mut m).await.unwrap();
    assert_eq!(m.state, "paused");
    assert_eq!(m.phase, Phase::Investigate);
    assert_eq!(m.child_ids, vec![child.id]);
    assert!(m.active_child.is_none());
    assert_eq!(m.active_seconds, 50);
    advance(&coordinator, &mut m).await.unwrap();
    assert_eq!(m.active_seconds, 50);
    advance(&coordinator, &mut m).await.unwrap();
    assert_eq!(m.actions_reserved, 1);
}

#[tokio::test]
async fn stop_and_pause_apply_to_a_mission_that_moved_on_while_they_were_confirmed() {
    let (_temp, s, m) = fixture();
    let coordinator = coordinator(s.clone());
    let seen = m.revision;
    for (state, action, after) in [
        ("running", "pause", "paused"),
        ("waiting", "stop", "stopped"),
        ("attention", "stop", "stopped"),
        // One that ended, or already stopped moving, is only shown again.
        ("completed", "stop", "completed"),
        ("stopping", "stop", "stopping"),
        ("attention", "pause", "attention"),
    ] {
        let mut current = storage::get(&s, &m.id).unwrap();
        current.state = state.into();
        storage::save(&s, &mut current, "fixture", "Moved on").unwrap();
        assert_ne!(current.revision, seen);
        let shown = commands::control(&coordinator, m.id.clone(), seen, action.into())
            .await
            .unwrap();
        assert_eq!(shown.state, after, "{action} {state}");
        assert_eq!(storage::get(&s, &m.id).unwrap().state, after);
    }
    let refused = commands::control(&coordinator, m.id.clone(), seen, "retry".into())
        .await
        .unwrap_err();
    assert!(refused.contains("changed"), "{refused}");
}

#[test]
fn mission_migration_preserves_existing_tasks_and_keeps_a_v1_backup() {
    let (_temp, s, m) = fixture();
    let ordinary = s
        .create(
            "ordinary-before-migration",
            child_chain(&m).unwrap(),
            m.scope.clone(),
            json!({}),
            now(),
            false,
        )
        .unwrap();
    s.connection().unwrap().execute_batch("DROP TABLE usage_calls; DROP TABLE damaged_records; DROP TABLE discovery_selections; DROP TABLE discovery_events; DROP TABLE discovery_children; DROP TABLE discovery_records; DROP TABLE discovery_runs; DROP TABLE mission_answers; DROP TABLE mission_events; DROP TABLE mission_children; DROP TABLE missions; PRAGMA user_version=1;").unwrap();
    let migrated = Store::open(&s.root).unwrap();
    assert_eq!(migrated.get(&ordinary.id).unwrap().name, ordinary.name);
    assert!(storage::list(&migrated, None, 0, false).unwrap().is_empty());
    let backup =
        rusqlite::Connection::open(s.root.join("tasks-before-missions-v2.sqlite3")).unwrap();
    assert_eq!(
        backup
            .query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        1
    );
    assert_eq!(
        backup
            .query_row(
                "SELECT COUNT(*) FROM runs WHERE id=?1",
                [ordinary.id],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        1
    );
}

#[test]
fn host_execution_findings_excerpt_long_instructions_so_adoption_succeeds() {
    let candidate = Candidate {
        id: "c1".into(),
        goal_id: "g1".into(),
        question: "Does the estimate survive clustering?".into(),
        uncertainty: "High".into(),
        rationale: "Standard errors are suspect".into(),
        possible_outcomes: vec!["Yes".into(), "No".into()],
        expected_cost: "small".into(),
        instruction: "x".repeat(5000),
        kind: InvestigationKind::Check,
        capability_id: Some("check-1".into()),
    };
    let finding = host_finding(&candidate, "completed");
    assert_eq!(validate::finding(&finding), Ok(()));
    assert!(finding.tested_domain.len() <= 4000);
    assert!(finding.tested_domain.starts_with("xxxx"));
    assert!(finding.outcome.contains("completed"));
}

#[test]
fn mission_prompts_are_bound_opaquely_so_binding_syntax_in_content_cannot_break_them() {
    let (_temp, s, mut m) = fixture();
    m.definition.background = "see {{input:document}} and {{output:nope}}".into();
    let chain = child_chain(&m).unwrap();
    let scope = m.planner_scope.clone();
    let child = storage::admit(&s, &mut m, chain, scope).unwrap();
    let Action::Workspace { prompt, .. } = &child.chain.steps[0].action else {
        panic!("planner child is a Workspace action");
    };
    assert_eq!(prompt, "{{input:missionPrompt}}");
    let rendered =
        crate::orchestration::definition::render_prompt(prompt, &json!({}), &child.inputs).unwrap();
    assert!(rendered.contains("{{input:document}}"));
    assert!(rendered.contains("{{output:nope}}"));
}

#[test]
fn failed_computation_cannot_complete_mission_with_goal_left_open() {
    let (_temp, _, mut m) = fixture();
    apply_plan(&mut m, plan(), "planner").unwrap();
    m.rounds[0]
        .evidence
        .insert("r1-execution".into(), json!({"result":{"passed":false}}));
    let mut c = challenge();
    c.goal_resolved = false;
    c.methods.clear();
    c.criteria[0].evidence_ids = vec!["r1-execution".into()];
    assert!(apply_challenge(&mut m, c.clone(), "challenge").is_err());
    assert_ne!(m.state, "completed");
    m.rounds[0]
        .evidence
        .insert("r1-memo".into(), json!({"kind":"artifact"}));
    c.criteria[0].evidence_ids.push("r1-memo".into());
    apply_challenge(&mut m, c, "challenge").unwrap();
    assert_eq!(m.state, "attention");
    assert!(!m.rounds[0].claim_record.as_ref().unwrap().supported);
}

/// A round as planning leaves it, ready for its investigation.
fn apply_round(m: &mut Mission) -> Round {
    apply_plan(m, plan(), "planner-task").unwrap();
    m.rounds.pop().unwrap()
}

fn timed_receipt(state: &str, started_at: i64, finished_at: Option<i64>) -> Receipt {
    Receipt {
        label: "Research".into(),
        started_at,
        finished_at,
        ..receipt("action", state)
    }
}

fn plain_task(s: &Store) -> TaskRun {
    s.create(
        "plain-work",
        Chain {
            schema_version: 1,
            name: "Plain".into(),
            description: String::new(),
            steps: vec![Step {
                id: "wait".into(),
                label: "Wait".into(),
                action: Action::Delay { seconds: 60 },
            }],
            limits: Limits::default(),
        },
        Scope::default(),
        json!({}),
        now(),
        true,
    )
    .unwrap()
}

#[tokio::test]
async fn a_mission_too_large_to_save_needs_attention_and_stops_nothing_else() {
    let (_temp, s, mut m) = fixture();
    let child = completed(
        &s,
        &mut m,
        json!({"text":serde_json::to_string(&plan()).unwrap()}),
    );
    // Close enough to the record limit that adopting this plan passes it.
    let body = serde_json::to_string(&m).unwrap().len();
    m.context = "x".repeat(4 * 1024 * 1024 - body - 512);
    m.due_at = Some(now());
    storage::save(&s, &mut m, "large", "Large").unwrap();
    let plain = plain_task(&s);
    let c = Arc::new(coordinator(s.clone()));
    c.tick().await.unwrap();
    let stored = storage::get(&s, &m.id).unwrap();
    assert_eq!(stored.state, "attention");
    assert!(stored.reason.contains("4 MiB"), "{}", stored.reason);
    assert_eq!(stored.active_child.as_ref(), Some(&child.id));
    assert_eq!(s.get(&plain.id).unwrap().progress.actions, 1);
}

#[tokio::test]
async fn a_mission_that_cannot_be_read_stops_nothing_else() {
    let (_temp, s, m) = fixture();
    let plain = plain_task(&s);
    s.connection()
        .unwrap()
        .execute("UPDATE missions SET body='{}' WHERE id=?1", [&m.id])
        .unwrap();
    let c = Arc::new(coordinator(s.clone()));
    assert!(c.tick().await.is_err());
    assert_eq!(s.get(&plain.id).unwrap().progress.actions, 1);
    // It waits its turn instead of failing the next tick at once.
    let due: i64 = s
        .connection()
        .unwrap()
        .query_row("SELECT due_at FROM missions WHERE id=?1", [&m.id], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(due > now());
    c.tick().await.unwrap();
}

#[tokio::test]
async fn a_wait_that_an_earlier_version_kept_checking_goes_quiet() {
    let w = crate::orchestration::tests::disposable_workspace();
    let (_temp, s, mut m) = fixture();
    let workspace = w
        .create_legacy_workspace(crate::workbench::store::CreateWorkspaceRequest {
            name: "Monitored".into(),
            root: None,
            operation_id: store::id(),
        })
        .unwrap()
        .record
        .id;
    m.workspace_id = workspace;
    m.state = "waiting".into();
    m.due_at = Some(now());
    storage::save(&s, &mut m, "wait", "Waiting for a change").unwrap();
    let revision = m.revision;
    let events = storage::events(&s, &m.id, 0).unwrap().len();
    let c = Arc::new(coordinator(s.clone()));
    tick(&c).await.unwrap();
    assert_eq!(storage::get(&s, &m.id).unwrap().revision, revision);
    assert_eq!(storage::events(&s, &m.id, 0).unwrap().len(), events);
    assert!(s
        .connection()
        .unwrap()
        .query_row("SELECT due_at FROM missions WHERE id=?1", [&m.id], |r| {
            r.get::<_, Option<i64>>(0)
        })
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn a_running_child_polls_without_writing_a_revision_or_event() {
    let (_temp, s, mut m) = fixture();
    let chain = child_chain(&m).unwrap();
    let scope = m.planner_scope.clone();
    let mut child = storage::admit(&s, &mut m, chain, scope).unwrap();
    child.state = "running".into();
    child
        .progress
        .receipts
        .insert("action".into(), timed_receipt("running", now(), None));
    s.save(&mut child, "running", "Started").unwrap();
    m = storage::get(&s, &m.id).unwrap();
    let revision = m.revision;
    let events = storage::events(&s, &m.id, 0).unwrap().len();
    let c = Arc::new(coordinator(s.clone()));
    for _ in 0..3 {
        advance(&c, &mut m).await.unwrap();
    }
    assert_eq!(storage::get(&s, &m.id).unwrap().revision, revision);
    assert_eq!(storage::events(&s, &m.id, 0).unwrap().len(), events);
}

#[test]
fn a_long_question_in_any_script_makes_a_valid_action() {
    let (_temp, _s, mut m) = fixture();
    m.definition.name = "研".repeat(53);
    let mut round = apply_round(&mut m);
    round.selected.as_mut().unwrap().question = "究".repeat(160);
    m.rounds = vec![round];
    m.phase = Phase::Investigate;
    let chain = child_chain(&m).unwrap();
    crate::orchestration::definition::validate(&chain).unwrap();
    assert!(chain.steps[0].label.len() <= 200);
    assert!(chain.name.len() <= 200);
    assert!(chain.name.starts_with('研'));
    assert!(chain.steps[0].label.starts_with('究'));
}

#[test]
fn a_large_review_and_many_sources_leave_the_challenge_within_its_limit() {
    let (_temp, _s, mut m) = fixture();
    let mut evidence = BTreeMap::new();
    for i in 0..400 {
        evidence.insert(
            format!("r1-source{i}"),
            json!({"kind":"researchSource","reference":{"id":format!("s{i}")},
                "object":{"title":"<title>","text":"<p>".repeat(2000)}}),
        );
    }
    let mut round = apply_round(&mut m);
    m.goals = (0..64)
        .map(|i| Goal {
            spec: GoalSpec {
                id: format!("g{i}"),
                ..goal("g")
            },
            state: "open".into(),
            assessment: "<unresolved>".repeat(40),
            resolved_round: None,
        })
        .collect();
    round.finding = Some(Finding {
        execution_ids: vec![],
        summary: "<s>".repeat(5000),
        outcome: "Inconclusive".into(),
        method: "Inspection".into(),
        tested_domain: "All".into(),
        limitations: vec!["None".into()],
        sources: Vec::new(),
        files: Vec::new(),
    });
    round.evidence = evidence;
    round.review = Some(json!({"runId":"r","complete":true,"highPriorityCount":1,
        "report":"<f>".repeat(128 * 1024 / 3),"paperText":"p".repeat(128 * 1024),
        "findings":vec![json!({"claim":"c".repeat(1000)});100]}));
    m.rounds = vec![round];
    let prompt = prompts::challenge(&m).unwrap();
    assert!(prompt.len() < 65536, "{}", prompt.len());
    for i in 0..400 {
        assert!(prompt.contains(&format!("r1-source{i}\"")), "r1-source{i}");
    }
}

#[test]
fn a_review_is_retained_as_a_bounded_summary_with_its_journal() {
    let (_temp, s, mut m) = fixture();
    let child = completed(&s, &mut m, json!({}));
    let output = json!({"runId":"r","complete":false,"highPriorityCount":2,"unknownPriorityCount":0,
        "report":"研".repeat(64 * 1024),"paperText":"p".repeat(128 * 1024),
        "findings":vec![json!({"claim":"c".repeat(1000)});100]});
    let review = prompts::retained_review(&output, &child);
    assert!(review.to_string().len() < 20 * 1024);
    assert_eq!(review["highPriorityCount"], 2);
    assert_eq!(review["findingCount"], 100);
    assert_eq!(review["journal"]["taskId"], child.id);
    assert_eq!(
        review["journal"]["operations"][0],
        child.progress.receipts["action"].operation
    );
}

#[test]
fn evidence_preview_shows_text_cut_inside_a_character_but_not_a_binary_file() {
    let (_temp, s, mut m) = fixture();
    apply_plan(&mut m, plan(), "planner").unwrap();
    let snapshot = |bytes: Vec<u8>, name: &str| {
        let path = s.root.join(name);
        std::fs::write(&path, bytes).unwrap();
        let root = path.parent().unwrap();
        let scope = Scope {
            runtime_root: Some(root.to_string_lossy().into_owned()),
            root_identity: Some(crate::workbench::store::root_identity(root).unwrap()),
            ..Scope::default()
        };
        adapters::snapshot(&s, &scope, json!({"path":name}), name).unwrap()
    };
    // Three bytes a character, so the 128 KiB cut lands inside one.
    let long = "研".repeat(44_000).into_bytes();
    assert_ne!(128 * 1024 % 3, 0);
    m.rounds[0]
        .evidence
        .insert("text".into(), snapshot(long, "long.md"));
    let mut binary = vec![b'a'; 128 * 1024 + 8];
    binary[100] = 0xff;
    m.rounds[0]
        .evidence
        .insert("binary".into(), snapshot(binary, "data.bin"));
    storage::save(&s, &mut m, "fixture", "Evidence").unwrap();

    let text = commands::evidence(&s, &m.id, "text").unwrap();
    assert_eq!(text["truncated"], true);
    let shown = text["text"].as_str().expect("readable text is shown");
    assert!(shown.starts_with('研') && shown.ends_with('研'));
    assert!(shown.len() > 128 * 1024 - 4);

    let binary = commands::evidence(&s, &m.id, "binary").unwrap();
    assert!(binary["text"].is_null());
}

#[test]
fn equivalent_investigations_ignore_numbered_memos_but_keep_evidence_changes() {
    let finding:Finding=serde_json::from_value(json!({"summary":"Confirmed","outcome":"confirmed","method":"check","testedDomain":"table","limitations":[],"sources":[],"files":[]})).unwrap();
    let fingerprint = |number: u32, receipt: &str| {
        investigation_fingerprint(
            &finding,
            number,
            &std::collections::BTreeMap::from([
                (
                    format!("r{number}-memo"),
                    json!({"hash":format!("memo-{number}")}),
                ),
                (format!("r{number}-execution"), json!({"result":receipt})),
            ]),
        )
        .unwrap()
    };
    assert_eq!(fingerprint(1, "first"), fingerprint(2, "first"));
    assert_ne!(fingerprint(1, "first"), fingerprint(2, "changed"));
    let (_tmp, _store, mut mission) = fixture();
    let mut legacy = apply_round(&mut mission);
    legacy.number = 1;
    legacy.finding = Some(finding.clone());
    legacy.evidence = BTreeMap::from([
        ("r1-memo".into(), json!({"hash":"memo-1"})),
        ("r1-review".into(), json!({"reviewRunId":"separate-review"})),
        ("r1-execution".into(), json!({"result":"first"})),
    ]);
    legacy.result_fingerprint = Some("old-format".into());
    upgrade_round_fingerprints(std::slice::from_mut(&mut legacy)).unwrap();
    assert_eq!(legacy.result_fingerprint.unwrap(), fingerprint(2, "first"));
}
#[test]
fn an_excerpt_cut_inside_a_character_keeps_the_text_before_it() {
    // 600 three-byte characters: the 1,600-byte cut lands inside the 534th.
    let text = "中".repeat(600);
    let mut read = text.as_bytes()[..INSPECTION_EXCERPT + 1].to_vec();
    assert_eq!(utf8_prefix(&read, INSPECTION_EXCERPT).unwrap().len(), 1599);
    // A file that really ends inside a character is not text.
    read.truncate(INSPECTION_EXCERPT);
    assert_eq!(utf8_prefix(&read[..1597], INSPECTION_EXCERPT), None);
    assert_eq!(utf8_prefix(b"\xffabc", INSPECTION_EXCERPT), None);
    assert_eq!(utf8_prefix(b"plain", INSPECTION_EXCERPT), Some("plain"));
}
