//! Cross-domain tests for the modular research harness.

use super::config::find_preset;
use super::*;
use crate::workbench::store::{CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest};

#[path = "tests/about_you.rs"]
mod about_you;
#[path = "tests/agent_profiles.rs"]
mod agent_profiles;
#[path = "tests/automation_identity.rs"]
mod automation_identity;
#[path = "tests/document_types.rs"]
mod document_types;
#[path = "tests/field_conventions.rs"]
mod field_conventions;
#[path = "tests/paper_imports.rs"]
mod paper_imports;
#[path = "tests/paper_listing.rs"]
mod paper_listing;
#[path = "tests/session_moves.rs"]
mod session_moves;

struct Fixture {
    _temporary: tempfile::TempDir,
    store: Store,
    root: PathBuf,
    workspace_id: String,
    session_id: String,
}

fn fixture() -> Fixture {
    let temporary = tempfile::tempdir().unwrap();
    let root = temporary.path().join("research-root");
    fs::create_dir(&root).unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Research".into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: "create-workspace".into(),
        })
        .unwrap()
        .record;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace.id.clone()),
            title: "Question".into(),
            operation_id: "create-session".into(),
        })
        .unwrap()
        .record;
    Fixture {
        _temporary: temporary,
        store,
        root,
        workspace_id: workspace.id,
        session_id: session.id,
    }
}

fn select_preset(fixture: &Fixture, preset: &str, mode: &str) {
    let session = fixture
        .store
        .session_snapshot(&fixture.session_id)
        .unwrap()
        .session;
    fixture
        .store
        .update_session(UpdateSessionRequest {
            session_id: session.id,
            expected_revision: session.revision,
            operation_id: format!("select-{preset}"),
            title: None,
            draft: None,
            overrides: Some(json!({"mode":mode})),
            archived: None,
            preset_id: Some(preset.into()),
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
}

/// Records a running turn on the binding with the conversation's current
/// settings, as submitting a message does.
fn start_turn(fixture: &Fixture, binding_id: &str, turn: &str) {
    let prepared = prepare_turn(&fixture.store, &fixture.session_id).unwrap();
    let submission = format!("submission-{turn}");
    fixture
        .store
        .record_turn_submission(binding_id, &submission, turn)
        .unwrap();
    fixture
        .store
        .attach_turn_snapshots(
            binding_id,
            &submission,
            &prepared.config_snapshot_id,
            &prepared.context_snapshot_id,
        )
        .unwrap();
}

#[test]
fn harness_is_inherited_snapshotted_and_capability_gated() {
    let fixture = fixture();
    save_config(
        &fixture.store,
        SaveWorkspaceConfigRequest {
            workspace_id: Some(fixture.workspace_id.clone()),
            expected_revision: Some(0),
            body: json!({"contextBudgetBytes":16384,"commandNetwork":true}),
            operation_id: "save-config".into(),
        },
    )
    .unwrap();
    create_note(
        &fixture.store,
        CreateNoteRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            kind: "question".into(),
            body: "What is the sufficient statistic?".into(),
            state: Some("accepted".into()),
            origin: "user".into(),
            pinned: true,
            operation_id: "note-one".into(),
        },
        false,
    )
    .unwrap();
    select_preset(&fixture, "data_code", "edit");
    let effective = resolve_harness(&fixture.store, &fixture.session_id).unwrap();
    assert_eq!(effective.context_budget_bytes, 16_384);
    assert!(effective.command_network);
    assert!(effective.context_preview.contains("sufficient statistic"));
    assert!(effective
        .unavailable_modules
        .contains(&"research_execution".to_string()));
    assert!(!effective
        .dynamic_tools
        .iter()
        .any(|tool| tool["name"] == "workbench_research_run"));
    let _prepared = prepare_turn(&fixture.store, &fixture.session_id).unwrap();
    assert!(fs::read_dir(fixture.store.root_path().join("context"))
        .unwrap()
        .next()
        .is_some());
}

#[test]
fn paper_revisions_preserve_locators_and_stale_prior_evidence() {
    let fixture = fixture();
    let paper_path = fixture.root.join("paper.tex");
    fs::write(&paper_path, "Output rises with productivity.\n").unwrap();
    let first = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            title: "Paper".into(),
            role: "manuscript".into(),
            document_type: None,
            path: paper_path.to_string_lossy().into_owned(),
            operation_id: "paper-one".into(),
        },
    )
    .unwrap();
    let first_revision = first.revision.unwrap();
    let hit = paper_search(
        &fixture.store,
        &fixture.workspace_id,
        &first_revision.id,
        "productivity",
        10,
    )
    .unwrap()
    .remove(0);
    assert_eq!(hit.excerpt, "Output rises with productivity.");
    let claim = propose_claim(
        &fixture.store,
        ProposeClaimRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: Some(first.paper.id.clone()),
            claim: "Productivity raises output.".into(),
            kind: "mechanism".into(),
            origin: "user".into(),
            operation_id: "claim-one".into(),
        },
        false,
    )
    .unwrap();
    let evidence = propose_evidence(
        &fixture.store,
        ProposeEvidenceRequest {
            workspace_id: fixture.workspace_id.clone(),
            claim_version_id: claim.version_id,
            target_type: "paper_revision".into(),
            target_id: first_revision.id.clone(),
            locator: Some(json!({"start":hit.start,"end":hit.end})),
            relation: "supports".into(),
            assessor: "model:test".into(),
            operation_id: "evidence-one".into(),
        },
        true,
    )
    .unwrap();
    assert_eq!(evidence.assessment, "model_assessed");
    let confirmed = confirm_evidence(
        &fixture.store,
        ConfirmEvidenceRequest {
            evidence_id: evidence.id,
            operation_id: "confirm-one".into(),
        },
    )
    .unwrap();
    assert_eq!(confirmed.assessment, "human_confirmed");
    fs::write(&paper_path, "Output may fall with productivity.\n").unwrap();
    let second = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: Some(first.paper.id),
            title: "Paper".into(),
            role: "manuscript".into(),
            document_type: None,
            path: paper_path.to_string_lossy().into_owned(),
            operation_id: "paper-two".into(),
        },
    )
    .unwrap();
    assert_ne!(
        second.revision.unwrap().content_hash,
        first_revision.content_hash
    );
    let ledger = research_ledger(&fixture.store, &fixture.workspace_id).unwrap();
    assert_eq!(ledger.evidence[0].freshness, "stale");
}

#[test]
fn a_snapshot_names_the_access_its_conversation_inherits() {
    let f = fixture();
    let check = |expected: &str| {
        let session = f.store.session_snapshot(&f.session_id).unwrap();
        let conversation = f.store.conversation_snapshot(&f.session_id).unwrap();
        assert_eq!(session.inherited_mode.as_deref(), Some(expected));
        assert_eq!(conversation.inherited_mode, session.inherited_mode);
        // The label must match what a response in this conversation may do.
        assert_eq!(
            resolve_harness(&f.store, &f.session_id).unwrap().mode,
            expected
        );
    };
    let save = |workspace_id: Option<&str>, mode: serde_json::Value, operation: &str| {
        let revision = load_config(&f.store, workspace_id).unwrap().revision;
        save_config(
            &f.store,
            SaveWorkspaceConfigRequest {
                workspace_id: workspace_id.map(str::to_string),
                expected_revision: Some(revision),
                body: json!({ "mode": mode }),
                operation_id: operation.into(),
            },
        )
        .unwrap();
    };
    check("inspect");
    save(None, json!("edit"), "default-edit");
    check("edit");
    save(Some(&f.workspace_id), json!("inspect"), "project-read");
    check("inspect");
    // A project that clears its choice follows the default again.
    save(Some(&f.workspace_id), json!(null), "project-inherits");
    check("edit");
}

#[test]
fn dynamic_tools_are_scoped_and_exactly_once() {
    let first_fixture = fixture();
    select_preset(&first_fixture, "research", "inspect");
    let binding = first_fixture
        .store
        .bind_session(&first_fixture.session_id, "runtime-one", "thread-one")
        .unwrap();
    start_turn(&first_fixture, &binding.id, "turn-one");
    let call = json!({"threadId":"thread-one","turnId":"turn-one","callId":"call-one","tool":"workbench_note_propose","arguments":{"kind":"question","body":"Can this be identified?"}});
    let first = handle_dynamic_tool_call(&first_fixture.store, &call).unwrap();
    let repeated = handle_dynamic_tool_call(&first_fixture.store, &call).unwrap();
    assert_eq!(first, repeated);
    assert!(first["success"].as_bool().unwrap());
    assert_eq!(
        list_notes(&first_fixture.store, &first_fixture.workspace_id, true)
            .unwrap()
            .len(),
        1
    );

    let other = fixture();
    let path = other.root.join("other.txt");
    fs::write(&path, "secret evidence").unwrap();
    let paper = import_paper(
        &other.store,
        ImportPaperRequest {
            workspace_id: other.workspace_id,
            paper_id: None,
            title: "Other".into(),
            role: "other".into(),
            document_type: None,
            path: path.to_string_lossy().into_owned(),
            operation_id: "other-paper".into(),
        },
    )
    .unwrap();
    let foreign = json!({"threadId":"thread-one","turnId":"turn-one","callId":"call-two","tool":"workbench_paper_read","arguments":{"revisionId":paper.revision.unwrap().id}});
    let denied = handle_dynamic_tool_call(&first_fixture.store, &foreign).unwrap();
    assert!(!denied["success"].as_bool().unwrap());
}

#[test]
fn dynamic_tools_run_only_inside_a_recorded_running_turn() {
    let f = fixture();
    select_preset(&f, "research", "inspect");
    let binding = f
        .store
        .bind_session(&f.session_id, "runtime", "thread-turn-check")
        .unwrap();
    let call = |id: &str| json!({"threadId":"thread-turn-check","turnId":"turn","callId":id,"tool":"workbench_note_propose","arguments":{"kind":"question","body":"Is this identified?"}});
    let notes = || list_notes(&f.store, &f.workspace_id, true).unwrap().len();
    // Without its turn, the call can't tell which settings apply.
    let early = handle_dynamic_tool_call(&f.store, &call("early")).unwrap_err();
    assert!(
        early.message.contains("active conversation turn"),
        "{early:?}"
    );

    start_turn(&f, &binding.id, "turn");
    let connection = f.store.connection().unwrap();
    let snapshot: String = connection
        .query_row(
            "SELECT config_snapshot_id FROM turns WHERE provider_turn_id='turn'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    let saved: String = connection
        .query_row(
            "SELECT body_json FROM config_snapshots WHERE id=?1",
            [&snapshot],
            |row| row.get(0),
        )
        .unwrap();
    connection
        .execute(
            "UPDATE config_snapshots SET body_json='\"unreadable\"' WHERE id=?1",
            [&snapshot],
        )
        .unwrap();
    let unreadable = handle_dynamic_tool_call(&f.store, &call("unreadable")).unwrap_err();
    assert!(
        unreadable.message.contains("can't be read"),
        "{unreadable:?}"
    );
    connection
        .execute(
            "UPDATE config_snapshots SET body_json=?2 WHERE id=?1",
            params![snapshot, saved],
        )
        .unwrap();
    assert_eq!(notes(), 0);

    let admitted = handle_dynamic_tool_call(&f.store, &call("admitted")).unwrap();
    assert_eq!(admitted["success"], true, "{admitted}");
    assert_eq!(notes(), 1);

    // A late call for a turn that ended is refused too.
    connection
        .execute(
            "UPDATE turns SET terminal_at='2026-12-16T00:00:00Z' WHERE provider_turn_id='turn'",
            [],
        )
        .unwrap();
    let late = handle_dynamic_tool_call(&f.store, &call("late")).unwrap_err();
    assert!(
        late.message.contains("active conversation turn"),
        "{late:?}"
    );
    assert_eq!(notes(), 1);
}

#[test]
fn source_duplicates_remain_separate_and_record_access_provenance() {
    let fixture = fixture();
    let path = fixture.root.join("source.bib");
    fs::write(&path, "@article{x, title={A Paper}}").unwrap();
    let request = |operation_id: &str| ImportSourceRequest {
        workspace_id: fixture.workspace_id.clone(),
        title: "A Paper".into(),
        citation_key: Some("x".into()),
        identifiers: json!({"doi":"10.1/example"}),
        version_label: None,
        path: Some(path.to_string_lossy().into_owned()),
        locator: None,
        access_state: "full".into(),
        acquired_via: "local_bibtex".into(),
        operation_id: operation_id.into(),
    };
    let first = import_source(&fixture.store, request("source-one")).unwrap();
    assert!(first.duplicate_candidates.is_empty());
    let second = import_source(&fixture.store, request("source-two")).unwrap();
    assert_eq!(second.duplicate_candidates.len(), 1);
    assert_ne!(first.source.id, second.source.id);
    assert_eq!(second.source.acquired_via, "local_bibtex");
}

#[test]
fn only_identifiers_that_name_a_work_make_sources_duplicates() {
    let fixture = fixture();
    let import = |title: &str, identifiers: Value, operation: &str| {
        import_source(
            &fixture.store,
            ImportSourceRequest {
                workspace_id: fixture.workspace_id.clone(),
                title: title.into(),
                citation_key: None,
                identifiers,
                version_label: None,
                path: None,
                locator: None,
                access_state: "metadata".into(),
                acquired_via: "manual".into(),
                operation_id: operation.into(),
            },
        )
        .unwrap()
    };
    let library = json!({"type":"user","id":7});
    let zotero = |key: &str, doi: Value| json!({"zoteroKey":key,"zoteroVersion":12,"serverId":"local","library":library,"doi":doi,"year":2020});
    import("First", zotero("AAAA", json!(null)), "zotero-one");
    // Same library, version, year and a missing DOI: not the same work.
    let other = import("Second", zotero("BBBB", json!(null)), "zotero-two");
    assert!(other.duplicate_candidates.is_empty());
    let other = import("Third", zotero("CCCC", json!("10.1/three")), "zotero-three");
    assert!(other.duplicate_candidates.is_empty());
    // The same item, or the same DOI written another way, is.
    let same = import("First, again", zotero("AAAA", json!("")), "zotero-four");
    assert_eq!(same.duplicate_candidates.len(), 1);
    let doi = import(
        "Third elsewhere",
        json!({"doi":"https://doi.org/10.1/THREE"}),
        "web-three",
    );
    assert_eq!(doi.duplicate_candidates.len(), 1);
    assert_eq!(doi.duplicate_candidates[0].title, "Third");
}

#[test]
fn source_tree_identity_tracks_included_files_without_following_symlinks() {
    let fixture = fixture();
    let tree = fixture.root.join("tex-project");
    fs::create_dir(&tree).unwrap();
    fs::write(tree.join("main.tex"), "\\input{section}").unwrap();
    fs::write(tree.join("section.tex"), "First result.").unwrap();
    let first = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            title: "Tree".into(),
            role: "manuscript".into(),
            document_type: None,
            path: tree.to_string_lossy().into_owned(),
            operation_id: "tree-one".into(),
        },
    )
    .unwrap();
    let first_revision = first.revision.unwrap();
    assert_eq!(first_revision.input_kind, "source_tree");
    assert!(
        paper_search(
            &fixture.store,
            &fixture.workspace_id,
            &first_revision.id,
            "First result",
            5
        )
        .unwrap()
        .len()
            == 1
    );
    fs::write(tree.join("section.tex"), "Revised result.").unwrap();
    let second = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: Some(first.paper.id),
            title: "Tree".into(),
            role: "manuscript".into(),
            document_type: None,
            path: tree.to_string_lossy().into_owned(),
            operation_id: "tree-two".into(),
        },
    )
    .unwrap();
    assert_ne!(
        first_revision.content_hash,
        second.revision.unwrap().content_hash
    );
}

#[cfg(unix)] // Unix tools or journalled project writes
#[test]
fn execution_profiles_validate_stata_batch_shape_and_require_tests_before_runs() {
    let fixture = fixture();
    let direct = save_execution_profile(
        &fixture.store,
        SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: fixture.workspace_id.clone(),
            name: "Bad Stata".into(),
            adapter: "stata".into(),
            argv: vec!["stata".into(), "-b".into(), "do x.do".into()],
            cwd: fixture.root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec![],
            timeout_seconds: 30,
            outputs: vec![],
            expected_revision: None,
            operation_id: "bad-stata".into(),
        },
    );
    assert!(direct.unwrap_err().message.contains("batch mode"));
    let profile = save_execution_profile(
        &fixture.store,
        SaveExecutionProfileRequest {
            profile_id: None,
            workspace_id: fixture.workspace_id.clone(),
            name: "Fixture".into(),
            adapter: "command".into(),
            argv: vec!["/usr/bin/true".into()],
            cwd: fixture.root.to_string_lossy().into_owned(),
            environment: json!({}),
            inputs: vec![],
            timeout_seconds: 30,
            outputs: vec![],
            expected_revision: None,
            operation_id: "profile-one".into(),
        },
    )
    .unwrap();
    assert!(run_execution(
        &fixture.store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id.clone(),
            session_id: Some(fixture.session_id.clone()),
            test_only: false,
            operation_id: "early-run".into()
        }
    )
    .is_err());
    let preview = preview_host_execution(&fixture.store, &profile.id).unwrap();
    authorize_host_execution(&fixture.store, &profile.id, &preview.fingerprint).unwrap();
    let tested = run_execution(
        &fixture.store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id.clone(),
            session_id: Some(fixture.session_id.clone()),
            test_only: true,
            operation_id: "test-run".into(),
        },
    )
    .unwrap();
    assert_eq!(tested.outcome, "completed");
    let run = run_execution(
        &fixture.store,
        RunExecutionRequest {
            plan_id: None,
            profile_id: profile.id,
            session_id: Some(fixture.session_id.clone()),
            test_only: false,
            operation_id: "real-run".into(),
        },
    )
    .unwrap();
    assert_eq!(run.outcome, "completed");
    assert_eq!(run.snapshot_consistency, "uncertain");
}

#[test]
fn stata_output_validation_requires_every_declared_log_to_be_clean() {
    let fixture = fixture();
    fs::write(fixture.root.join("first.log"), "completed\n").unwrap();
    fs::write(fixture.root.join("second.log"), "failed\nr(198);\n").unwrap();
    let profile = ExecutionProfile {
        is_build: false,
        entrypoint: None,
        id: "stata-profile".into(),
        workspace_id: fixture.workspace_id,
        name: "Stata validation".into(),
        adapter: "stata".into(),
        argv: vec![
            "/bin/zsh".into(),
            "-lic".into(),
            "oldstata -q -b do test.do".into(),
        ],
        cwd: fixture.root.to_string_lossy().into_owned(),
        environment: json!({}),
        inputs: vec![],
        timeout_seconds: 30,
        outputs: vec!["first.log".into(), "second.log".into()],
        tested_at: None,
        test_status: None,
        revision: 1,
    };
    let (failed, valid) = execution::validate_execution_outputs(&profile, "completed");
    assert!(!valid);
    assert_eq!(failed["checks"][2]["passed"], false);

    fs::write(fixture.root.join("second.log"), "completed\n").unwrap();
    let (passed, valid) = execution::validate_execution_outputs(&profile, "completed");
    assert!(valid);
    assert_eq!(passed["checks"][2]["passed"], true);
}

#[test]
fn numeric_comparison_refuses_undeclared_incompatibilities() {
    let result = |sample: &str, estimate: f64| ResearchResultV1 {
        result_id: format!("result-{sample}"),
        estimand: "ATE".into(),
        specification_id: "spec-one".into(),
        sample_id: sample.into(),
        estimate,
        standard_error: Some(0.1),
        confidence_interval: Some([estimate - 0.2, estimate + 0.2]),
        n: Some(100),
        units: "percentage points".into(),
        transformation: None,
        uncertainty_method: Some("robust".into()),
        source_execution_id: "execution-one".into(),
        artifact_locator: "results.json#1".into(),
    };
    let comparison = compare_results(CompareResultsRequest {
        left: result("sample-one", 1.0),
        right: result("sample-two", 1.01),
        absolute_tolerance: 0.02,
        rationale: None,
    })
    .unwrap();
    assert!(!comparison.comparable);
    assert!(!comparison.passed);
    let justified = compare_results(CompareResultsRequest {
        left: result("sample-one", 1.0),
        right: result("sample-two", 1.01),
        absolute_tolerance: 0.02,
        rationale: Some("Documented overlapping samples".into()),
    })
    .unwrap();
    assert!(justified.comparable && justified.passed);
}

#[test]
fn an_absent_and_an_empty_transformation_compare_as_the_same() {
    let result = |transformation: Option<&str>| ResearchResultV1 {
        result_id: "result".into(),
        estimand: "ATE".into(),
        specification_id: "spec-one".into(),
        sample_id: "sample-one".into(),
        estimate: 1.0,
        standard_error: None,
        confidence_interval: None,
        n: None,
        units: "percentage points".into(),
        transformation: transformation.map(str::to_owned),
        uncertainty_method: None,
        source_execution_id: "execution-one".into(),
        artifact_locator: "results.json#1".into(),
    };
    let same = compare_results(CompareResultsRequest {
        left: result(None),
        right: result(Some("")),
        absolute_tolerance: 0.0,
        rationale: None,
    })
    .unwrap();
    assert!(same.comparable && same.passed);
    assert!(same.incompatibilities.is_empty());
    let different = compare_results(CompareResultsRequest {
        left: result(None),
        right: result(Some("log")),
        absolute_tolerance: 0.0,
        rationale: None,
    })
    .unwrap();
    assert!(!different.comparable && !different.passed);
    assert_eq!(different.incompatibilities, vec!["transformation"]);
}

#[test]
fn structured_result_rechecks_create_host_receipts() {
    let fixture = fixture();
    let connection = fixture.store.connection().unwrap();
    for (id, hash) in [
        ("execution-left", "hash-left"),
        ("execution-right", "hash-right"),
    ] {
        connection.execute("INSERT INTO research_executions (id, workspace_id, adapter, command_json, cwd, input_manifest_json, dependency_hash, outcome, output_manifest_json, validation_json, snapshot_consistency, created_at) VALUES (?1, ?2, 'command', '[]', ?3, '{}', ?4, 'completed', '{\"artifacts\":[{\"path\":\"result.json\"}]}', '{}', 'complete', ?5)", params![id, fixture.workspace_id, fixture.root.to_string_lossy(), hash, now()]).unwrap();
    }
    let result = |id: &str, execution: &str, estimate: f64| ResearchResultV1 {
        result_id: id.into(),
        estimand: "ATE".into(),
        specification_id: "spec-one".into(),
        sample_id: "sample-one".into(),
        estimate,
        standard_error: Some(0.1),
        confidence_interval: None,
        n: Some(100),
        units: "points".into(),
        transformation: None,
        uncertainty_method: Some("robust".into()),
        source_execution_id: execution.into(),
        artifact_locator: "result.json#results/0".into(),
    };
    record_structured_result(
        &fixture.store,
        RecordStructuredResultRequest {
            workspace_id: fixture.workspace_id.clone(),
            result: result("result-left", "execution-left", 1.0),
            operation_id: "record-left".into(),
        },
    )
    .unwrap();
    record_structured_result(
        &fixture.store,
        RecordStructuredResultRequest {
            workspace_id: fixture.workspace_id.clone(),
            result: result("result-right", "execution-right", 1.01),
            operation_id: "record-right".into(),
        },
    )
    .unwrap();
    let claim = propose_claim(
        &fixture.store,
        ProposeClaimRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            claim: "The estimates reproduce.".into(),
            kind: "result".into(),
            origin: "user".into(),
            operation_id: "verification-claim".into(),
        },
        false,
    )
    .unwrap();
    let evidence = propose_evidence(
        &fixture.store,
        ProposeEvidenceRequest {
            workspace_id: fixture.workspace_id.clone(),
            claim_version_id: claim.version_id,
            target_type: "execution".into(),
            target_id: "execution-right".into(),
            locator: None,
            relation: "supports".into(),
            assessor: "user".into(),
            operation_id: "verification-evidence".into(),
        },
        false,
    )
    .unwrap();
    let receipt = verify_evidence_results(
        &fixture.store,
        VerifyEvidenceResultsRequest {
            evidence_id: evidence.id.clone(),
            left_result_id: "result-left".into(),
            right_result_id: "result-right".into(),
            absolute_tolerance: 0.02,
            rationale: None,
            operation_id: "verification-run".into(),
        },
    )
    .unwrap();
    assert!(receipt.passed);
    assert_eq!(
        get_evidence(&fixture.store, &fixture.workspace_id, &evidence.id)
            .unwrap()
            .assessment,
        "check_passed"
    );
}

#[test]
fn derived_availability_and_sections_do_not_change_the_fingerprint() {
    let fixture = fixture();
    select_preset(&fixture, "data_code", "inspect");
    let effective = resolve_harness(&fixture.store, &fixture.session_id).unwrap();

    let execution = effective
        .module_availability
        .iter()
        .find(|module| module.id == "research_execution")
        .expect("catalog module availability");
    assert!(!execution.available);
    assert!(execution
        .reasons
        .iter()
        .any(|reason| reason.contains("Needs Allow edits")));
    assert!(execution
        .reasons
        .iter()
        .any(|reason| reason.contains("passed its test")));
    let paper = effective
        .module_availability
        .iter()
        .find(|module| module.id == "paper_context")
        .unwrap();
    assert!(paper.available && paper.reasons.is_empty());
    assert_eq!(
        effective.module_availability.len(),
        harness_modules().len(),
        "availability covers the whole catalog, not only preset modules"
    );

    let ids = effective
        .instruction_sections
        .iter()
        .map(|section| section.id.as_str())
        .collect::<Vec<_>>();
    assert!(ids.starts_with(&["preamble", "preset"]));
    for section in &effective.instruction_sections {
        assert!(effective.developer_instructions.contains(&section.text));
    }

    let mut hashed = effective.clone();
    hashed.fingerprint = String::new();
    hashed.module_availability.clear();
    hashed.instruction_sections.clear();
    let bytes = serde_json::to_vec(&hashed).unwrap();
    assert_eq!(crate::sha256::hex(&bytes), effective.fingerprint);
    assert!(!String::from_utf8(bytes)
        .unwrap()
        .contains("moduleAvailability"));
}

#[cfg(unix)]
#[test]
fn launch_manifest_hashes_symlinked_zsh_startup_files() {
    if !Path::new("/bin/zsh").is_file() {
        return;
    }
    let temporary = tempfile::tempdir().unwrap();
    let zdotdir = temporary.path().join("zdot");
    fs::create_dir(&zdotdir).unwrap();
    let real = zdotdir.join("zshrc.real");
    fs::write(&real, "export PATH=$HOME/bin:$PATH\n").unwrap();
    std::os::unix::fs::symlink(&real, zdotdir.join(".zshrc")).unwrap();
    let cwd = temporary.path().join("work");
    fs::create_dir(&cwd).unwrap();
    let profile = ExecutionProfile {
        is_build: false,
        entrypoint: None,
        id: "profile".into(),
        workspace_id: "workspace".into(),
        name: "zsh".into(),
        adapter: "command".into(),
        argv: vec!["/bin/zsh".into(), "-c".into(), "true".into()],
        cwd: cwd.to_string_lossy().into_owned(),
        environment: json!({"ZDOTDIR": zdotdir.to_string_lossy()}),
        inputs: vec![],
        timeout_seconds: 10,
        outputs: vec![],
        tested_at: None,
        test_status: None,
        revision: 1,
    };
    let launch = execution::launch_manifest(&profile).unwrap();
    let (expected, _) = papers::hash_file(&real).unwrap();
    let startup = launch["shellStartupFiles"].as_array().unwrap();
    let zshrc = startup
        .iter()
        .find(|entry| entry["path"].as_str().unwrap().ends_with("/.zshrc"))
        .unwrap();
    assert_eq!(zshrc["hash"], expected);
    assert_eq!(zshrc["path"], json!(zdotdir.join(".zshrc")));
    assert_eq!(startup.len(), 4);
}

#[test]
fn paper_search_excerpts_stay_bounded_on_single_line_documents() {
    let fixture = fixture();
    let paper_path = fixture.root.join("results.txt");
    let mut line = String::new();
    while line.len() < 1024 * 1024 {
        line.push_str("coef=0.4213 ");
    }
    line.push('\n');
    fs::write(&paper_path, &line).unwrap();
    let paper = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            title: "Results".into(),
            role: "other".into(),
            document_type: None,
            path: paper_path.to_string_lossy().into_owned(),
            operation_id: "results".into(),
        },
    )
    .unwrap();
    let hits = paper_search(
        &fixture.store,
        &fixture.workspace_id,
        &paper.revision.unwrap().id,
        "coef",
        20,
    )
    .unwrap();
    assert!(!hits.is_empty());
    assert!(hits.iter().all(|hit| hit.excerpt.len() <= 160 + 4 + 160));
    assert!(serde_json::to_vec(&hits).unwrap().len() < 64 * 1024);
}

#[test]
fn paper_search_counts_lines_from_one_hit_to_the_next() {
    let fixture = fixture();
    let paper_path = fixture.root.join("notes.txt");
    fs::write(&paper_path, "one alpha\ntwo\nalpha three\n\nfour ALPHA end").unwrap();
    let paper = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            title: "Notes".into(),
            role: "other".into(),
            document_type: None,
            path: paper_path.to_string_lossy().into_owned(),
            operation_id: "notes".into(),
        },
    )
    .unwrap();
    let revision = paper.revision.unwrap().id;
    let hits = paper_search(
        &fixture.store,
        &fixture.workspace_id,
        &revision,
        "alpha",
        20,
    )
    .unwrap();
    let found = hits
        .iter()
        .map(|hit| (hit.line, hit.excerpt.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        found,
        vec![(1, "one alpha"), (3, "alpha three"), (5, "four ALPHA end")]
    );
}

#[test]
fn paper_search_finds_a_phrase_that_the_page_broke() {
    let fixture = fixture();
    let paper_path = fixture.root.join("notes.txt");
    let text = "We use clustered standard   errors at the\n   county level for employ-\n   ment. \u{c9}COLE.\n";
    fs::write(&paper_path, text).unwrap();
    let paper = import_paper(
        &fixture.store,
        ImportPaperRequest {
            workspace_id: fixture.workspace_id.clone(),
            paper_id: None,
            title: "Notes".into(),
            role: "other".into(),
            document_type: None,
            path: paper_path.to_string_lossy().into_owned(),
            operation_id: "notes".into(),
        },
    )
    .unwrap();
    let revision = paper.revision.unwrap().id;
    let found = |query: &str| {
        paper_search(&fixture.store, &fixture.workspace_id, &revision, query, 20)
            .unwrap()
            .into_iter()
            .map(|hit| (hit.line, text[hit.start..hit.end].to_string()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        found("Clustered standard errors at the county level"),
        [(
            1,
            "clustered standard   errors at the\n   county level".to_string()
        )]
    );
    assert_eq!(found("employment"), [(2, "employ-\n   ment".to_string())]);
    assert_eq!(found("\u{e9}cole"), [(3, "\u{c9}COLE".to_string())]);
    assert!(found("clustered errors").is_empty());
}

#[test]
fn a_folders_text_starts_with_the_paper_and_ends_with_its_references() {
    let fixture = fixture();
    let document = |body: &str| {
        format!("\\documentclass{{article}}\\begin{{document}}{body}\\end{{document}}")
    };
    let main = document("\\input{sections/intro}\\input{sections/data}\\include{appendix}");
    let short = document(&format!("{}\\input{{z}}", "Buses. ".repeat(60)));
    let long = document(&"Proofs. ".repeat(300));
    for (folder, files, order, note) in [
        (
            "paper",
            vec![
                ("README.md", "readme text"),
                ("appendix.tex", "appendix text"),
                ("biblio.bib", "@article{k,title={Filler}}"),
                ("old_draft.tex", "draft text"),
                ("sections/data.tex", "data text"),
                ("sections/intro.tex", "intro text"),
                ("main.tex", &main),
            ],
            "main.tex sections/intro.tex sections/data.tex appendix.tex old_draft.tex README.md biblio.bib",
            "starting with main.tex",
        ),
        // Two files could be the paper.
        (
            "two",
            vec![("appendix.tex", long.as_str()), ("main.tex", &short), ("z.tex", "z text")],
            "main.tex z.tex appendix.tex",
            "could be the paper: main.tex, appendix.tex",
        ),
    ] {
        let tree = fixture.root.join(folder);
        fs::create_dir_all(tree.join("sections")).unwrap();
        for (name, text) in files {
            fs::write(tree.join(name), text).unwrap();
        }
        let paper = import_paper(
            &fixture.store,
            ImportPaperRequest {
                workspace_id: fixture.workspace_id.clone(),
                paper_id: None,
                title: "Tree".into(),
                role: "manuscript".into(),
                document_type: None,
                path: tree.to_string_lossy().into_owned(),
                operation_id: folder.into(),
            },
        )
        .unwrap();
        let revision = paper.revision.unwrap();
        let text = fs::read_to_string(revision.text_reference.unwrap()).unwrap();
        let names: Vec<_> = text
            .lines()
            .filter_map(|line| line.strip_prefix("===== ")?.strip_suffix(" ====="))
            .map(|name| name.replace('\\', "/"))
            .collect();
        assert_eq!(names.join(" "), order);
        let notes = revision.extraction["qualityNotes"].to_string();
        assert!(notes.contains(note), "{notes}");
    }
}

fn bound_scope(fixture: &Fixture) -> (crate::orchestration::store::Scope, String) {
    let binding = crate::workbench::tasks::binding(&fixture.store, &fixture.session_id).unwrap();
    let scope = crate::orchestration::store::Scope {
        session_id: Some(fixture.session_id.clone()),
        workspace_id: binding.workspace_id.clone(),
        session_cursor: Some(binding.cursor.clone()),
        harness_fingerprint: Some(binding.harness_fingerprint.clone()),
        runtime_root: Some(binding.runtime_root.clone()),
        root_identity: Some(binding.root_identity.clone()),
        ..Default::default()
    };
    let authority =
        crate::workbench::missions::authority(&fixture.store, &fixture.session_id).unwrap();
    (scope, authority)
}

#[test]
fn a_source_conversation_draft_does_not_block_a_discovery_run() {
    use crate::workbench::missions::{refresh_scope, refresh_source_scope};

    let fixture = fixture();
    let (scope, authority) = bound_scope(&fixture);
    assert!(refresh_scope(&fixture.store, &scope, &authority).is_ok());
    // An unsent draft blocks a mission (it submits there) but not a
    // self-discovery run that only reads its source conversation.
    let session = fixture
        .store
        .session_snapshot(&fixture.session_id)
        .unwrap()
        .session;
    fixture
        .store
        .update_session(UpdateSessionRequest {
            session_id: session.id.clone(),
            expected_revision: session.revision,
            operation_id: "draft".into(),
            title: None,
            draft: Some("a note I have not sent".into()),
            overrides: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    assert!(refresh_scope(&fixture.store, &scope, &authority).is_err());
    assert!(refresh_source_scope(&fixture.store, &scope, &authority).is_ok());
}

#[test]
fn retry_readopts_a_cursor_moved_by_a_steering_message() {
    use crate::agent_runtime::events::NormalizedEvent;
    use crate::workbench::missions::{readopt_scope, refresh_scope, refresh_source_scope};

    let fixture = fixture();
    let (scope, authority) = bound_scope(&fixture);
    let bound = fixture
        .store
        .bind_session(&fixture.session_id, "codex-epoch-1", "thread-1")
        .unwrap();
    fixture
        .store
        .project_codex_event(
            &bound.id,
            &NormalizedEvent::TurnCompleted {
                epoch: 1,
                thread_id: "thread-1".into(),
                turn_id: "turn-1".into(),
                status: "completed".into(),
                turn: json!({"id": "turn-1", "status": "completed", "items": []}),
            },
        )
        .unwrap();
    assert!(refresh_scope(&fixture.store, &scope, &authority).is_err());
    // A discovery only reads its source conversation, so using it is fine.
    assert!(refresh_source_scope(&fixture.store, &scope, &authority).is_ok());
    let adopted = readopt_scope(&fixture.store, &scope, &authority, true).unwrap();
    assert_ne!(adopted.session_cursor, scope.session_cursor);
    assert!(refresh_scope(&fixture.store, &adopted, &authority).is_ok());
}

#[test]
fn excluded_sources_are_blocked_before_new_reads_and_receipt_replay() {
    let f = fixture();
    select_preset(&f, "research", "inspect");
    let binding = f
        .store
        .bind_session(&f.session_id, "runtime", "thread")
        .unwrap();
    start_turn(&f, &binding.id, "turn");
    let path = f.root.join("source.txt");
    fs::write(&path, "Retained research text").unwrap();
    let source = import_source(
        &f.store,
        ImportSourceRequest {
            workspace_id: f.workspace_id.clone(),
            title: "Fixture source".into(),
            citation_key: None,
            identifiers: json!({}),
            version_label: None,
            path: Some(path.to_string_lossy().into_owned()),
            locator: None,
            access_state: "full".into(),
            acquired_via: "local_file".into(),
            operation_id: "source".into(),
        },
    )
    .unwrap()
    .source;
    let call = json!({"threadId":"thread","turnId":"turn","callId":"call","tool":"workbench_source_read","arguments":{"sourceVersionId":source.version_id}});
    assert_eq!(
        handle_dynamic_tool_call(&f.store, &call).unwrap()["success"],
        true
    );
    crate::workbench::desk::insert(
        &f.store,
        &f.workspace_id,
        "acquisition",
        "Excluded",
        json!({"sourceVersionId":source.version_id,"state":"excluded"}),
        None,
        "exclude",
    )
    .unwrap();
    assert!(handle_dynamic_tool_call(&f.store, &call).is_err());
    let mut fresh = call;
    fresh["callId"] = json!("fresh");
    assert!(handle_dynamic_tool_call(&f.store, &fresh).is_err());
    // Explicit historical/manual reads remain available to the researcher.
    assert!(
        source_read(&f.store, &f.workspace_id, &source.version_id, 0, 100)
            .unwrap()
            .text
            .contains("Retained")
    );
}
