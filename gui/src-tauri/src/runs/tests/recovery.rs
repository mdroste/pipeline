use super::*;
use std::fs;
use std::path::{Path, PathBuf};

#[test]
fn history_recovers_and_lists_in_one_pass_without_touching_a_live_run() {
    let temp = tempfile::tempdir().unwrap();
    let runs = temp.path().join("runs");
    fs::create_dir(&runs).unwrap();
    let lock_path = temp.path().join("run.lock");
    let mut writer = RunWriter::create_in(&runs, "history_recovery").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Document", "document", "body")
        .unwrap();
    let dir = writer.dir().to_path_buf();
    std::mem::forget(writer);
    let lock = open_run_lock(&lock_path).unwrap();
    lock.try_lock().unwrap();
    let active = super::super::history::list_with_recovery_at(&runs, &lock_path).unwrap();
    assert_eq!(active[0].status, "running");
    assert!(!dir.join("report.json").exists());
    std::fs::File::unlock(&lock).unwrap();
    let recovered = super::super::history::list_with_recovery_at(&runs, &lock_path).unwrap();
    assert_eq!(recovered[0].status, "interrupted");
    assert!(recovered[0].resumable);
    assert!(dir.join("report.json").is_file());
    assert_eq!(
        serde_json::to_value(recovered).unwrap(),
        serde_json::to_value(
            super::super::history::list_runs_in(&runs, super::super::history::listing_walk())
                .unwrap()
        )
        .unwrap()
    );
    let foreign = runs.join("foreign");
    fs::create_dir(&foreign).unwrap();
    fs::write(foreign.join("manifest.json"), r#"{"future_schema":true}"#).unwrap();
    let listed = super::super::history::list_with_recovery_at(&runs, &lock_path).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        fs::read_to_string(foreign.join("manifest.json")).unwrap(),
        r#"{"future_schema":true}"#
    );
}

#[test]
fn history_does_not_publish_recovery_state_that_failed_to_save() {
    let temp = tempfile::tempdir().unwrap();
    let runs = temp.path().join("runs");
    fs::create_dir(&runs).unwrap();
    let writer = RunWriter::create_in(&runs, "recovery_cannot_grow").unwrap();
    let dir = writer.dir().to_path_buf();
    let mut manifest = writer.current_manifest();
    std::mem::forget(writer);
    // "interrupted" is longer than "running": recovery cannot publish it to
    // this valid manifest at the size limit, so the saved status must win.
    let size = serde_json::to_vec_pretty(&manifest).unwrap().len();
    manifest.title = "x".repeat(MAX_MANIFEST_BYTES - size);
    write_manifest(&dir, &manifest).unwrap();
    let listed =
        super::super::history::list_with_recovery_at(&runs, &temp.path().join("run.lock")).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].status, "running");
    let saved: RunManifest =
        serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(saved.status, listed[0].status);
}

#[test]
fn document_path_selection_is_versioned_at_the_legacy_boundary() {
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "versioned_document_run").unwrap();
    let run_dir = writer.dir().to_path_buf();
    fs::create_dir_all(run_dir.join("context")).unwrap();
    fs::write(run_dir.join(DOCUMENT_TEXT_PATH), "current document").unwrap();
    fs::write(
        run_dir.join(LEGACY_EXTRACTED_TEXT_PATH),
        "legacy exact extraction",
    )
    .unwrap();

    let current = writer.current_manifest();
    assert_eq!(
        captured_document_rel_path(&run_dir, &current).unwrap(),
        DOCUMENT_TEXT_PATH
    );
    fs::remove_file(run_dir.join(DOCUMENT_TEXT_PATH)).unwrap();
    assert!(captured_document_rel_path(&run_dir, &current).is_err());

    let mut legacy = current.clone();
    legacy.artifact_schema_version = 0;
    assert_eq!(
        captured_document_rel_path(&run_dir, &legacy).unwrap(),
        LEGACY_EXTRACTED_TEXT_PATH
    );

    fs::write(run_dir.join(DOCUMENT_TEXT_PATH), "current document").unwrap();
    fs::remove_file(run_dir.join(LEGACY_EXTRACTED_TEXT_PATH)).unwrap();
    assert!(captured_document_rel_path(&run_dir, &legacy).is_err());
}

#[test]
fn abrupt_run_recovery_builds_report_from_step_checkpoints() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "abc123_run").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    writer
        .add_text(
            "context/orientation.json",
            "Orientation map",
            "context",
            r#"{"metadata":{"title":"Test"}}"#,
        )
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    let output = crate::models::StepOutput {
        step_id: "technical".to_string(),
        step_label: "Technical".to_string(),
        phase: "parallel".to_string(),
        raw_text: "Recovered analysis".to_string(),
        ..Default::default()
    };
    fs::write(
        checkpoint_dir.join("0000_technical.json"),
        serde_json::to_vec_pretty(&output).unwrap(),
    )
    .unwrap();
    // Simulate an abort: Drop never gets the opportunity to mark the run
    // failed or persist its in-memory artifact index.
    std::mem::forget(writer);

    let manifest_json = fs::read_to_string(run_dir.join("manifest.json")).unwrap();
    let mut manifest: RunManifest = serde_json::from_str(&manifest_json).unwrap();
    assert_eq!(manifest.status, "running");
    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());

    assert_eq!(manifest.status, "interrupted");
    assert_eq!(manifest.step_count, 1);
    let report: crate::models::PipelineReport =
        serde_json::from_str(&fs::read_to_string(run_dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report.step_outputs.len(), 1);
    assert_eq!(report.step_outputs[0].raw_text, "Recovered analysis");
    assert!(run_dir.join("report.md").is_file());
}

#[test]
fn a_recovered_report_totals_what_the_run_recorded() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "abc123_run").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    let output = crate::models::StepOutput {
        step_id: "technical".to_string(),
        step_label: "Technical".to_string(),
        phase: "parallel".to_string(),
        raw_text: "Recovered analysis".to_string(),
        input_tokens: 50_000,
        output_tokens: 2_000,
        ..Default::default()
    };
    fs::write(
        checkpoint_dir.join("0000_technical.json"),
        serde_json::to_vec_pretty(&output).unwrap(),
    )
    .unwrap();
    std::mem::forget(writer);

    // Stopped by hand: the record has the whole run's usage, planning included.
    let manifest_json = fs::read_to_string(run_dir.join("manifest.json")).unwrap();
    let mut manifest: RunManifest = serde_json::from_str(&manifest_json).unwrap();
    manifest.status = "cancelled".into();
    manifest.usage.input_tokens = 80_000;
    manifest.usage.output_tokens = 3_000;
    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());

    let markdown = fs::read_to_string(run_dir.join("report.md")).unwrap();
    let total = markdown
        .lines()
        .find(|line| line.contains("**Total**"))
        .unwrap();
    assert!(total.contains("80.0k logical in"), "{total}");
    assert!(total.contains("3.0k out"), "{total}");
}

#[test]
fn abrupt_auto_review_recovery_does_not_publish_a_specialist_checkpoint() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "structured_recovery").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let mut workflow: serde_json::Value = serde_json::from_str(
        &crate::pipeline_config::workflow_template()
            .unwrap()
            .canonical_json,
    )
    .unwrap();
    workflow["outputs"]["findings_step"] = serde_json::json!("synthesis");
    workflow["steps"][1]["output_schema"] = serde_json::json!({
        "type": "object",
        crate::pipeline::structured::SCHEMA_REFERENCE_KEY: "findings-v1",
    });
    let workflow =
        crate::pipeline_config::parse_workflow_document_strict(&workflow.to_string()).unwrap();
    writer
        .add_text(
            "context/workflow.json",
            "Workflow snapshot",
            "context",
            &workflow.canonical_json,
        )
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    let specialist = crate::models::StepOutput {
        step_id: "analysis/codex".into(),
        step_label: "Independent analysis".into(),
        phase: "parallel".into(),
        structured_json: true,
        raw_text: r#"{"findings":[{"title":"T","in_the_paper":"Claim","problem":"Problem","consequence":"Consequence","what_would_help":"Fix","evidence":[]}]}"#.into(),
        ..Default::default()
    };
    fs::write(
        checkpoint_dir.join("0000_analysis_codex.json"),
        serde_json::to_vec_pretty(&specialist).unwrap(),
    )
    .unwrap();
    std::mem::forget(writer);

    let mut manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());

    let report: crate::models::PipelineReport =
        serde_json::from_str(&fs::read_to_string(run_dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report.products.primary_step_id, "synthesis");
    assert!(report.products.findings.is_none());
}

/// The saved snapshot predates the reviewers the plan adds. Recovery must add
/// them back, or their comments cannot be matched to the checked report.
#[test]
fn recovered_paper_review_matches_the_comments_of_planned_reviewers() {
    use serde_json::json;
    let config = crate::pipeline_config::stock_paper_review();
    let workflow = crate::pipeline_config::WorkflowDocument::from_profile_data(
        crate::pipeline_config::ProfileData {
            name: "Paper Review".into(),
            steps: config.steps.clone(),
            merge: config.merge.clone(),
            outputs: config.outputs.clone(),
            context_cache: config.context_cache.clone(),
            use_orientation: true,
            orientation_prompt: config.orientation_prompt.clone(),
            orientation_schema: config.orientation_schema.clone(),
            extraction: config.extraction.clone(),
            parallel_context_template: config.parallel_context_template.clone(),
            variables: config.variables.clone(),
        },
    )
    .unwrap();
    let orientation = json!({
        "metadata": {"title": "A paper", "authors": [], "date": "", "paper_type": "theory",
            "page_count": 0, "has_appendix": false, "has_online_appendix": false},
        "review_plan": {
            "primary_domain": "mathematics", "subject": "partial differential equations",
            "paper_forms": ["formal_theory"], "methods": ["proof"],
            "subject_specialist_ids": ["subject_mathematics_pde"],
            "method_specialist_ids": ["formal_proofs"],
            "genre": "research_article",
            "selection_notes": [
                {"id": "subject_mathematics_pde", "reason": "The main result concerns a nonlinear PDE."},
                {"id": "formal_proofs", "reason": "The theorem and proof carry the contribution."}
            ],
            "routing_uncertainty": []
        },
        "sections": [], "formal_results": [], "tables_figures": [], "notation": [],
        "stated_contribution": "A contribution.", "key_references": [],
        "extraction_quality_notes": []
    });
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "planned_reviewers").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    writer
        .add_text(
            "context/workflow.json",
            "Workflow snapshot",
            "context",
            &workflow.canonical_json,
        )
        .unwrap();
    writer
        .add_text(
            "context/orientation.json",
            "Document overview",
            "context",
            &orientation.to_string(),
        )
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    let evidence = json!([{"evidence_type":"document","page":2,"description":"Proof","verification_status":"unverified"}]);
    let finding = json!({"id":"gap","rank":1,"title":"Proof gap","severity":"high","confidence":"high",
        "verification_status":"unverified","reviewer_ids":["formal_proofs"],"problem":"A step is missing.",
        "consequence":"The theorem is unproven.","recommended_action":"Supply the step.","evidence":evidence});
    let output = |id: &str, phase: &str, raw: serde_json::Value| crate::models::StepOutput {
        step_id: id.into(),
        step_label: id.into(),
        phase: phase.into(),
        structured_json: true,
        raw_text: raw.to_string(),
        ..Default::default()
    };
    let outputs = vec![
        output(
            "formal_proofs",
            "parallel",
            json!({"findings":[{"title":"Proof gap","in_the_paper":"Theorem 1",
            "problem":"A step is missing.","consequence":"The theorem is unproven.","what_would_help":"Supply the step.",
            "evidence":evidence}]}),
        ),
        output(
            "auto_synthesis",
            "sequential",
            json!({"schema_version":2,"findings":[finding],
            "comment_dispositions":[{"comment_id":"formal_proofs:1","disposition":"included",
                "finding_ids":["gap"],"reason":"Checked against the proof."}]}),
        ),
        output(
            "auto_validate",
            "sequential",
            json!({"schema_version":2,"findings":[finding],
            "topic_index":[{"finding_id":"gap","topic":"Proofs","short_title":"Proof gap"}],
            "priorities":["gap"],
            "validation_dispositions":[{"finding_id":"gap","disposition":"selected","reason":"Selected as finding 1."}]}),
        ),
    ];
    fs::write(
        checkpoint_dir.join("wave_0000.json"),
        serde_json::to_vec(&json!({"checkpointVersion":1,
            "steps":["formal_proofs","auto_synthesis","auto_validate"],"outputs":outputs}))
        .unwrap(),
    )
    .unwrap();
    std::mem::forget(writer);

    let mut manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());
    let report: crate::models::PipelineReport =
        serde_json::from_str(&fs::read_to_string(run_dir.join("report.json")).unwrap()).unwrap();
    let findings = report.products.findings.expect("recovered findings");
    let comments = findings
        .paper_review
        .expect("paper review index")
        .comments
        .expect("matched reviewer comments");
    assert_eq!(comments.len(), 1);
    assert_eq!(comments[0].reviewer, "formal_proofs");
    assert_eq!(findings.findings[0].sources, ["formal_proofs"]);
}

#[test]
fn cancelled_run_becomes_resumable_from_its_last_checkpoint() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "def456_run").unwrap();
    writer
        .set_pending_meta(RunFinishMeta {
            input_path: "/papers/test.pdf".to_string(),
            input_mode: "document".to_string(),
            profile_id: "deep-review".to_string(),
            profile_name: "Deep Review".to_string(),
            ..Default::default()
        })
        .unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    writer
        .add_text(
            "context/orientation.json",
            "Orientation map",
            "context",
            r#"{"metadata":{"title":"Test"}}"#,
        )
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    let output = crate::models::StepOutput {
        step_id: "technical".to_string(),
        step_label: "Technical".to_string(),
        raw_text: "Durable work".to_string(),
        ..Default::default()
    };
    fs::write(
        checkpoint_dir.join("0000_technical.json"),
        serde_json::to_vec_pretty(&output).unwrap(),
    )
    .unwrap();

    let mut manifest = writer.current_manifest();
    manifest.status = "cancelled".to_string();
    write_manifest(&run_dir, &manifest).unwrap();
    std::mem::forget(writer);

    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());
    assert_eq!(manifest.status, "cancelled");
    assert_eq!(manifest.step_count, 1);
    assert_eq!(manifest.failed_steps, vec!["Run cancelled", "technical"]);
    assert!(run_has_resume_files(&run_dir, &manifest));
    let report: crate::models::PipelineReport =
        serde_json::from_str(&fs::read_to_string(run_dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report.step_outputs[0].raw_text, "Durable work");
    assert_eq!(report.failed_steps[0].step_label, "Run cancelled");
}

#[test]
fn failed_run_without_a_captured_document_is_not_resumable() {
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "no_context_run").unwrap();
    let run_dir = writer.dir().to_path_buf();
    let mut manifest = writer.current_manifest();
    manifest.status = "failed".to_string();
    write_manifest(&run_dir, &manifest).unwrap();
    std::mem::forget(writer);

    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).is_err());
    assert!(!run_has_resume_files(&run_dir, &manifest));
    assert!(!run_dir.join("report.json").exists());
}

#[test]
fn a_run_that_died_before_its_document_stops_showing_as_running() {
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "no_document_run").unwrap();
    let run_dir = writer.dir().to_path_buf();
    let mut manifest = writer.current_manifest();
    std::mem::forget(writer);
    assert_eq!(manifest.status, "running");

    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).is_err());

    let saved: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(saved.status, "interrupted");
    assert!(!run_has_resume_files(&run_dir, &saved));
}

#[test]
fn a_run_that_died_after_its_report_stops_showing_as_running() {
    let temp = tempfile::tempdir().unwrap();
    let writer = RunWriter::create_in(temp.path(), "reported_run").unwrap();
    let run_dir = writer.dir().to_path_buf();
    let mut manifest = writer.current_manifest();
    std::mem::forget(writer);
    fs::write(
        run_dir.join("report.json"),
        serde_json::to_vec(&empty_report()).unwrap(),
    )
    .unwrap();

    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());
    assert!(run_dir.join("report.md").is_file());

    let saved: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(saved.status, "interrupted");
}

fn empty_report() -> crate::models::PipelineReport {
    crate::models::PipelineReport {
        orientation: serde_json::Value::Null,
        step_outputs: Vec::new(),
        stage_usage: Vec::new(),
        failed_steps: Vec::new(),
        products: Default::default(),
        quality: Default::default(),
        referee_reports: Vec::new(),
        editor: None,
        report_date: chrono::Local::now().date_naive(),
        paper_hash: "hash".to_string(),
    }
}

fn stopped_run_with_a_checkpoint(root: &Path, status: &str) -> PathBuf {
    let mut writer = RunWriter::create_in(root, "stopped_run").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    let output = crate::models::StepOutput {
        step_id: "technical".to_string(),
        raw_text: "Durable work".to_string(),
        ..Default::default()
    };
    fs::write(
        checkpoint_dir.join("wave_0000_technical.json"),
        serde_json::to_vec(&serde_json::json!({
            "checkpointVersion": 1, "steps": ["technical"], "outputs": [output]
        }))
        .unwrap(),
    )
    .unwrap();
    let mut manifest = writer.current_manifest();
    manifest.status = status.to_string();
    write_manifest(&run_dir, &manifest).unwrap();
    std::mem::forget(writer);
    run_dir
}

#[test]
fn a_stopped_run_recovers_on_its_own_while_another_review_holds_the_lock() {
    let temp = tempfile::tempdir().unwrap();
    let run_dir = stopped_run_with_a_checkpoint(temp.path(), "cancelled");
    // The store-wide pass stands aside for the active review.
    let lock_path = temp.path().join("run.lock");
    let active_review = open_run_lock(&lock_path).unwrap();
    active_review.try_lock().unwrap();
    assert_eq!(
        recover_resumable_runs_at(temp.path(), &lock_path).unwrap(),
        0
    );
    assert!(!run_dir.join("report.json").exists());

    assert!(recover_stopped_run_dir(&run_dir).unwrap());

    let report: crate::models::PipelineReport =
        serde_json::from_str(&fs::read_to_string(run_dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report.step_outputs[0].raw_text, "Durable work");
}

#[test]
fn single_run_recovery_leaves_a_running_run_alone() {
    let temp = tempfile::tempdir().unwrap();
    let run_dir = stopped_run_with_a_checkpoint(temp.path(), "running");

    assert!(!recover_stopped_run_dir(&run_dir).unwrap());

    assert!(!run_dir.join("report.json").exists());
    let saved: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(saved.status, "running");
}

#[test]
fn recovery_preserves_checkpointed_failure_identity() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "failed_step_run").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let checkpoint_dir = run_dir.join("artifacts/checkpoints");
    fs::create_dir_all(&checkpoint_dir).unwrap();
    fs::write(
        checkpoint_dir.join("failure_empirical.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "failure": crate::models::StepFailure {
                step_id: "empirical/antigravity".to_string(),
                step_label: "Empirical [Antigravity]".to_string(),
                phase: "parallel".to_string(),
                error: "provider failed".to_string(),
                ..Default::default()
            }
        }))
        .unwrap(),
    )
    .unwrap();
    let mut manifest = writer.current_manifest();
    manifest.status = "failed".to_string();
    write_manifest(&run_dir, &manifest).unwrap();
    std::mem::forget(writer);

    assert!(recover_resumable_run_dir(&run_dir, &mut manifest).unwrap());
    let report: crate::models::PipelineReport =
        serde_json::from_str(&fs::read_to_string(run_dir.join("report.json")).unwrap()).unwrap();
    assert_eq!(report.failed_steps[0].step_id, "empirical/antigravity");
    assert_eq!(manifest.failed_steps, vec!["Empirical [Antigravity]"]);
}

#[test]
fn foreign_but_valid_manifest_is_preserved_not_quarantined() {
    // Valid JSON that isn't a RunManifest (e.g. written by a newer version) is
    // preserved untouched so a downgrade cannot rewrite healthy runs as failed.
    assert!(manifest_is_foreign_but_valid(
        Some("{\"schema_from_the_future\": 99}"),
        true
    ));
    // Genuinely broken bytes (not JSON) are eligible for recovery.
    assert!(!manifest_is_foreign_but_valid(Some("{not json"), true));
    // A missing/unreadable manifest is an orphan directory, also recoverable.
    assert!(!manifest_is_foreign_but_valid(None, false));
    assert!(!manifest_is_foreign_but_valid(Some("{}"), false));
}

#[test]
fn tombstoned_directory_is_finished_deleting_not_resurrected() {
    let temp = tempfile::tempdir().unwrap();
    let remnant = temp.path().join("half-deleted-run");
    fs::create_dir(&remnant).unwrap();
    fs::write(remnant.join(DELETE_TOMBSTONE), "{}").unwrap();
    fs::write(remnant.join("locked.bin"), "leftover").unwrap();

    assert!(recover_orphan_manifest(&remnant).is_none());
    assert!(!remnant.exists());
}

#[test]
fn manifestless_directory_is_recovered_as_failed() {
    let temp = tempfile::tempdir().unwrap();
    let orphan = temp.path().join("old-run");
    fs::create_dir(&orphan).unwrap();
    fs::write(orphan.join("partial.log"), "unfinished").unwrap();

    let manifest = recover_orphan_manifest(&orphan).unwrap();
    assert_eq!(manifest.status, "failed");
    assert!(orphan.join("manifest.json").is_file());
}

#[test]
fn manifestless_current_document_recovers_current_artifact_schema() {
    let temp = tempfile::tempdir().unwrap();
    let orphan = temp.path().join("current-run");
    fs::create_dir_all(orphan.join("context")).unwrap();
    fs::write(orphan.join(DOCUMENT_TEXT_PATH), "exact document").unwrap();

    let manifest = recover_orphan_manifest(&orphan).unwrap();
    assert_eq!(
        manifest.artifact_schema_version,
        CURRENT_ARTIFACT_SCHEMA_VERSION
    );
    assert_eq!(
        captured_document_rel_path(&orphan, &manifest).unwrap(),
        DOCUMENT_TEXT_PATH
    );
}

#[test]
fn recovery_requires_logical_receipts_and_atomically_overlays_final_waves() {
    for (published, unit_count) in [(false, 1), (false, 2), (true, 2)] {
        let temp = tempfile::tempdir().unwrap();
        let mut writer = RunWriter::create_in(temp.path(), "wave-recovery").unwrap();
        writer
            .add_text(DOCUMENT_TEXT_PATH, "Document", "document", "paper")
            .unwrap();
        let run = writer.dir().to_path_buf();
        let checkpoints = run.join("artifacts/checkpoints");
        fs::create_dir_all(&checkpoints).unwrap();
        let unit = crate::models::StepOutput {
            step_id: "technical/claude".into(),
            step_label: "Technical".into(),
            raw_text: "first result".into(),
            ..Default::default()
        };
        fs::write(
            checkpoints.join("0000_unit.json"),
            serde_json::to_vec(&unit).unwrap(),
        )
        .unwrap();
        let second = crate::models::StepOutput {
            step_id: "technical/codex".into(),
            raw_text: "second result".into(),
            ..unit.clone()
        };
        if unit_count == 2 {
            fs::write(
                checkpoints.join("0001_unit.json"),
                serde_json::to_vec(&second).unwrap(),
            )
            .unwrap();
        }
        // A failed/incomplete publication is ignored without deleting either
        // previously committed unit. A complete publication replaces them once.
        if published {
            let merged = crate::models::StepOutput {
                step_id: "technical".into(),
                raw_text: "merged result".into(),
                ..unit.clone()
            };
            fs::write(checkpoints.join("wave_0000.json"), serde_json::to_vec(&serde_json::json!({"checkpointVersion":1,"steps":["technical"],"outputs":[merged]})).unwrap()).unwrap();
        } else {
            fs::write(checkpoints.join("wave_0000.json"), "{incomplete write").unwrap();
        }
        let mut manifest: RunManifest =
            serde_json::from_str(&fs::read_to_string(run.join("manifest.json")).unwrap()).unwrap();
        assert!(recover_resumable_run_dir(&run, &mut manifest).unwrap());
        let report: crate::models::PipelineReport =
            serde_json::from_str(&fs::read_to_string(run.join("report.json")).unwrap()).unwrap();
        assert_eq!(
            report.step_outputs.len(),
            if published { 1 } else { unit_count }
        );
        assert_eq!(
            report.failed_steps.iter().any(|f| f.step_id == "technical"),
            !published
        );
        assert!(checkpoints.join("0000_unit.json").exists());
    }
}

#[test]
fn recovery_yields_to_the_run_lock_held_by_the_pipeline_guard() {
    let temp = tempfile::tempdir().unwrap();
    let runs = temp.path().join("runs");
    let lock_path = temp.path().join("run.lock");
    fs::create_dir_all(&runs).unwrap();
    let mut writer = RunWriter::create_in(&runs, "abc123_live").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    std::mem::forget(writer);

    // The same lock file the pipeline guard takes, held as the guard holds it.
    let guard = open_run_lock(&lock_path).unwrap();
    guard.try_lock().unwrap();
    assert_eq!(recover_resumable_runs_at(&runs, &lock_path).unwrap(), 0);
    let manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest.status, "running");
    assert!(!run_dir.join("report.json").exists());

    std::fs::File::unlock(&guard).unwrap();
    assert_eq!(recover_resumable_runs_at(&runs, &lock_path).unwrap(), 1);
    let manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest.status, "interrupted");
}

#[test]
fn a_running_run_is_recovered_however_long_the_walk_over_the_store_takes() {
    let temp = tempfile::tempdir().unwrap();
    let runs = temp.path().join("runs");
    fs::create_dir_all(&runs).unwrap();
    for index in 0..40 {
        let mut writer = RunWriter::create_in(&runs, &format!("abc123_finished_{index}")).unwrap();
        writer
            .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
            .unwrap();
        let dir = writer.dir().to_path_buf();
        let mut manifest = writer.current_manifest();
        std::mem::forget(writer);
        manifest.status = "done".to_string();
        write_manifest(&dir, &manifest).unwrap();
    }
    let mut writer = RunWriter::create_in(&runs, "abc123_interrupted").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    std::mem::forget(writer);

    assert_eq!(
        recover_runs_in(&runs, store_walk().overdue()).unwrap(),
        1,
        "an overdue store walk must still reach every run"
    );
    let manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(run_dir.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest.status, "interrupted");
}

#[test]
fn history_lists_every_run_however_slow_the_folder_is() {
    let temp = tempfile::tempdir().unwrap();
    let runs = temp.path();
    let mut writer = RunWriter::create_in(runs, "abc123_slow").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "paper")
        .unwrap();
    let run_dir = writer.dir().to_path_buf();
    let mut manifest = writer.current_manifest();
    std::mem::forget(writer);
    manifest.status = "partial".to_string();
    write_manifest(&run_dir, &manifest).unwrap();
    fs::write(run_dir.join("report.json"), "not parsed when listing").unwrap();

    let walk = super::super::history::listing_walk().overdue();
    let listed = super::super::history::list_runs_in(runs, walk).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].resumable);
}

#[test]
fn recovery_keeps_large_published_partial_reports() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "large_partial").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Captured", "document", "paper")
        .unwrap();
    let dir = writer.dir();
    let mut manifest = writer.current_manifest();
    manifest.status = "partial".into();
    let path = dir.join("report.json");
    let data = serde_json::to_vec(&empty_report()).unwrap();
    // Use a writable handle for both padding and the later resize on Windows.
    use std::io::Write;
    let mut file = fs::File::create(&path).unwrap();
    file.write_all(&data).unwrap();
    let padding = vec![b' '; 1024 * 1024];
    for _ in 0..64 {
        file.write_all(&padding).unwrap();
    }
    fs::write(dir.join("report.md"), "Delivered findings").unwrap();
    assert!(run_has_resume_files(dir, &manifest));
    // The two publications stay intact. Recovery registers their missing
    // entries and the next pass has no work.
    assert!(recover_resumable_run_dir(dir, &mut manifest).unwrap());
    assert!(!recover_resumable_run_dir(dir, &mut manifest).unwrap());
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        data.len() as u64 + (64 << 20)
    );
    assert_eq!(
        fs::read_to_string(dir.join("report.md")).unwrap(),
        "Delivered findings"
    );
    // A legacy report outside today's budget is still a published file.
    file.set_len(MAX_REPORT_BYTES as u64 + 1).unwrap();
    assert!(!run_has_resume_files(dir, &manifest));
    assert!(!recover_resumable_run_dir(dir, &mut manifest).unwrap());
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        MAX_REPORT_BYTES as u64 + 1
    );
    fs::remove_file(dir.join("report.md")).unwrap();
    let error = recover_resumable_run_dir(dir, &mut manifest).unwrap_err();
    assert!(
        error.contains("size limit") && error.contains("backup"),
        "{error}"
    );
    assert_eq!(
        fs::metadata(&path).unwrap().len(),
        MAX_REPORT_BYTES as u64 + 1
    );
    assert!(!dir.join("report.md").exists());
}

#[test]
fn incomplete_extraction_cannot_restart_but_an_input_free_review_can() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "empty_extraction").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", "")
        .unwrap();
    let dir = writer.dir().to_owned();
    let mut report = empty_report();
    report.quality.status = "partial".into();
    report.quality.extraction_method = "incomplete".into();
    fs::write(
        dir.join("report.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    let mut manifest = writer.current_manifest();
    manifest.status = "partial".into();
    manifest.input_mode = "paper".into();
    write_manifest(&dir, &manifest).unwrap();
    assert!(!run_has_resume_files(&dir, &manifest));
    assert!(captured_document_rel_path(&dir, &manifest).is_err());
    manifest.input_mode = "none".into();
    report.quality.extraction_method = "none".into();
    fs::write(
        dir.join("report.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    assert!(run_has_resume_files(&dir, &manifest));
    assert_eq!(
        captured_document_rel_path(&dir, &manifest).unwrap(),
        DOCUMENT_TEXT_PATH
    );
}

#[test]
fn a_failed_run_keeps_why_it_failed_how_long_it_took_and_its_log() {
    let temp = tempfile::tempdir().unwrap();
    let saved = |document: bool| {
        let id = format!("abc_run-{document}");
        let mut writer = RunWriter::create_in(temp.path(), &id).unwrap();
        if document {
            writer
                .add_text(DOCUMENT_TEXT_PATH, "Document", "document", "body")
                .unwrap();
        }
        let dir = writer.dir().to_path_buf();
        fs::create_dir_all(dir.join("logs")).unwrap();
        fs::write(dir.join("logs/run.log"), "[12:00:00] [warn] slow answer").unwrap();
        drop(writer); // what an error from the run does
        dir
    };
    let manifest = |dir: &Path| -> RunManifest {
        serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap()
    };
    let took = std::time::Duration::from_secs(125);

    let dir = saved(true);
    close_stopped_run_dir(&dir, "The document does not fit Paper Review.", took).unwrap();
    let closed = manifest(&dir);
    assert_eq!(closed.status, "failed");
    assert_eq!(closed.duration_secs, 125);
    let logs = |manifest: &RunManifest| {
        let entries = manifest.artifacts.iter();
        entries.filter(|a| a.rel_path == "logs/run.log").count()
    };
    assert_eq!(logs(&closed), 1);
    assert!(run_has_resume_files(&dir, &closed));
    let report = fs::read_to_string(dir.join("report.json")).unwrap();
    let report: crate::models::PipelineReport = serde_json::from_str(&report).unwrap();
    assert_eq!(
        report.failed_steps[0].error,
        "The document does not fit Paper Review."
    );

    // With a report, the record is final.
    close_stopped_run_dir(&dir, "Something later", std::time::Duration::ZERO).unwrap();
    assert_eq!(manifest(&dir).duration_secs, 125);
    assert_eq!(manifest(&dir).failure, closed.failure);

    // Nothing to resume, and still a record of what happened.
    let dir = saved(false);
    close_stopped_run_dir(&dir, "The appendix can't be read.", took).unwrap();
    let closed = manifest(&dir);
    assert_eq!(
        closed.failure.as_deref(),
        Some("The appendix can't be read.")
    );
    assert_eq!(logs(&closed), 1);
    assert!(!run_has_resume_files(&dir, &closed));
}

#[test]
fn a_crashed_run_keeps_its_log() {
    let temp = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(temp.path(), "abc_crash").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Document", "document", "body")
        .unwrap();
    let dir = writer.dir().to_path_buf();
    fs::create_dir_all(dir.join("logs")).unwrap();
    fs::write(dir.join("logs/run.log"), "[12:00:00] [info] reading").unwrap();
    std::mem::forget(writer);
    let mut manifest: RunManifest =
        serde_json::from_str(&fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    recover_resumable_run_dir(&dir, &mut manifest).unwrap();
    assert_eq!(manifest.status, "interrupted");
    assert!(manifest
        .artifacts
        .iter()
        .any(|artifact| artifact.rel_path == "logs/run.log"));
}

#[test]
fn restart_finishes_each_report_publication_once_without_replacing_existing_files() {
    for markdown_written in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let dir = stopped_run_with_a_checkpoint(temp.path(), "cancelled");
        let first = fs::read(dir.join("manifest.json")).unwrap();
        assert!(recover_stopped_run_dir(&dir).unwrap());
        let json = fs::read(dir.join("report.json")).unwrap();
        let markdown = dir.join("report.md");
        fs::write(dir.join("manifest.json"), first).unwrap();
        if markdown_written {
            fs::write(&markdown, "First publication").unwrap();
        } else {
            fs::remove_file(&markdown).unwrap();
        }
        assert!(recover_stopped_run_dir(&dir).unwrap());
        let rendered = fs::read_to_string(&markdown).unwrap();
        if markdown_written {
            assert_eq!(rendered, "First publication");
        } else {
            assert!(!rendered.is_empty());
        }
        let published = fs::read(dir.join("manifest.json")).unwrap();
        let manifest: RunManifest = serde_json::from_slice(&published).unwrap();
        assert_eq!(manifest.step_count, 1);
        assert_eq!(manifest.status, "cancelled");
        for name in [
            "report.json",
            "report.md",
            "artifacts/checkpoints/wave_0000_technical.json",
        ] {
            assert_eq!(
                manifest
                    .artifacts
                    .iter()
                    .filter(|file| file.rel_path == name)
                    .count(),
                1
            );
        }
        assert!(!recover_stopped_run_dir(&dir).unwrap());
        assert_eq!(fs::read(dir.join("manifest.json")).unwrap(), published);
        assert_eq!(fs::read(&markdown).unwrap(), rendered.as_bytes());
        assert_eq!(fs::read(dir.join("report.json")).unwrap(), json);
    }
}

#[test]
fn an_unreadable_publication_is_preserved_and_reports_a_repair_action() {
    let temp = tempfile::tempdir().unwrap();
    let dir = stopped_run_with_a_checkpoint(temp.path(), "failed");
    fs::write(dir.join("report.json"), "incomplete").unwrap();
    let error = recover_stopped_run_dir(&dir).unwrap_err();
    assert!(error.contains("backup"), "{error}");
    assert_eq!(
        fs::read_to_string(dir.join("report.json")).unwrap(),
        "incomplete"
    );
    assert!(!dir.join("report.md").exists());
}
