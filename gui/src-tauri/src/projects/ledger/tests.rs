use super::*;

pub(super) fn occurrence(
    key: &str,
    run_id: &str,
    title: &str,
    section: &str,
    input_mode: &str,
) -> ProjectIssueOccurrence {
    ProjectIssueOccurrence {
        key: key.to_string(),
        run_id: run_id.to_string(),
        issue_id: "stable-finding".to_string(),
        source_key: String::new(),
        document_hash: String::new(),
        observed_at: format!("2026-08-0{}T00:00:00Z", run_id.len()),
        profile_id: "review".to_string(),
        profile_name: "Review".to_string(),
        input_name: "input".to_string(),
        input_mode: input_mode.to_string(),
        input_interpretation: input_mode.to_string(),
        step_id: "synthesis".to_string(),
        step_label: "Synthesis".to_string(),
        title: title.to_string(),
        severity: "high".to_string(),
        section: section.to_string(),
        body: "Details".to_string(),
        evidence: Vec::new(),
        annotation_status: String::new(),
        annotation_note: String::new(),
    }
}

#[test]
fn conservative_matching_is_report_type_neutral_and_preserves_decisions() {
    let first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Unbounded retry loop",
        "worker.rs",
        "folder",
    );
    let second = occurrence(
        "occ-bbbbbbbb",
        "run_22",
        "Unbounded retry loop",
        "worker.rs",
        "document",
    );
    let mut ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![first, second],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues.len(), 1);
    assert_eq!(ledger.issues[0].occurrences.len(), 2);
    ledger.issues[0].status = "dismissed".to_string();
    ledger.issues[0].decision_updated = "2026-08-10T00:00:00Z".to_string();

    let refreshed = sync_ledger(
        ledger,
        "project",
        vec![occurrence(
            "occ-bbbbbbbb",
            "run_22",
            "Unbounded retry loop",
            "worker.rs",
            "folder",
        )],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(refreshed.issues.len(), 1);
    assert_eq!(refreshed.issues[0].status, "dismissed");
    assert_eq!(refreshed.issues[0].occurrences.len(), 1);
}

#[test]
fn decisions_survive_purged_and_unreadable_runs() {
    let first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Unbounded retry loop",
        "worker.rs",
        "document",
    );
    let mut ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![first.clone()],
        Vec::new(),
        &Unscanned::default(),
    );
    ledger.issues[0].status = "dismissed".to_string();
    ledger.issues[0].decision_updated = "2026-08-10T00:00:00Z".to_string();
    ledger.issues[0].note = "Intentional design".to_string();

    // run_1 could not be re-scanned (unreadable report): retained, not dropped.
    let warned = sync_ledger(
        ledger,
        "project",
        Vec::new(),
        Vec::new(),
        &Unscanned {
            runs: HashSet::from(["run_1".to_string()]),
            ..Unscanned::default()
        },
    );
    assert_eq!(warned.issues.len(), 1);
    assert!(warned.issues[0].archived);
    assert_eq!(warned.issues[0].occurrences.len(), 1);

    // run_1 was purged from the project entirely: the decision, note, and
    // last-known occurrences survive as an archived issue.
    let purged = sync_ledger(
        warned,
        "project",
        Vec::new(),
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(purged.issues.len(), 1);
    assert!(purged.issues[0].archived);
    assert_eq!(purged.issues[0].status, "dismissed");
    assert_eq!(purged.issues[0].note, "Intentional design");
    assert_eq!(purged.issues[0].occurrences.len(), 1);

    // A fresh observation of the same occurrence reactivates the issue.
    let reobserved = sync_ledger(
        purged,
        "project",
        vec![first],
        Vec::new(),
        &Unscanned::default(),
    );
    assert!(!reobserved.issues[0].archived);
    assert_eq!(reobserved.issues[0].status, "dismissed");
}

fn unscanned(runs: &[&str], trashed: &[&str]) -> Unscanned {
    let set = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect();
    Unscanned {
        runs: set(runs),
        trashed: set(trashed),
    }
}

#[test]
fn a_finding_whose_reports_are_all_in_trash_stays_active_until_trash_deletes_them() {
    let first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Unbounded retry loop",
        "worker.rs",
        "document",
    );
    let mut ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![first.clone()],
        Vec::new(),
        &Unscanned::default(),
    );
    ledger.issues[0].note = "Check the appendix".to_string();
    ledger.issues[0].updated = "2026-08-10T00:00:00Z".to_string();

    // Its only report moved to Trash: the finding keeps its place unchanged.
    let in_trash = sync_ledger(
        ledger.clone(),
        "project",
        Vec::new(),
        Vec::new(),
        &unscanned(&["run_1"], &["run_1"]),
    );
    assert_eq!(in_trash.issues, ledger.issues);
    assert!(!in_trash.issues[0].archived);

    // Restoring the report observes it again, and nothing is duplicated.
    let restored = sync_ledger(
        in_trash.clone(),
        "project",
        vec![first],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(restored.issues.len(), 1);
    assert!(!restored.issues[0].archived);
    assert_eq!(restored.issues[0].note, "Check the appendix");

    // Once Trash deletes it permanently the finding is archived, as for any
    // report that can no longer be read, and keeps its note.
    let deleted = sync_ledger(
        in_trash,
        "project",
        Vec::new(),
        Vec::new(),
        &unscanned(&["run_1"], &[]),
    );
    assert!(deleted.issues[0].archived);
    assert_eq!(deleted.issues[0].note, "Check the appendix");
    assert_eq!(deleted.issues[0].occurrences.len(), 1);
}

#[test]
fn one_report_left_in_trash_keeps_a_finding_active() {
    let older = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Unbounded retry loop",
        "worker.rs",
        "document",
    );
    let newer = occurrence(
        "occ-bbbbbbbb",
        "run_22",
        "Unbounded retry loop",
        "worker.rs",
        "document",
    );
    let ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![older, newer],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues.len(), 1);

    // The older report was deleted permanently; the newer one is in Trash.
    let refreshed = sync_ledger(
        ledger.clone(),
        "project",
        Vec::new(),
        Vec::new(),
        &unscanned(&["run_1", "run_22"], &["run_22"]),
    );
    assert!(!refreshed.issues[0].archived);
    assert_eq!(refreshed.issues[0].occurrences.len(), 2);

    // Once neither report is left, the finding is archived.
    let deleted = sync_ledger(
        ledger,
        "project",
        Vec::new(),
        Vec::new(),
        &unscanned(&["run_1", "run_22"], &[]),
    );
    assert!(deleted.issues[0].archived);
}

#[test]
fn short_generic_titles_do_not_merge_without_a_stable_source_key() {
    let mut first = occurrence("occ-aaaaaaaa", "run_1", "Missing test", "", "folder");
    let mut second = occurrence("occ-bbbbbbbb", "run_22", "Missing test", "", "folder");
    first.issue_id = "1".to_string();
    second.issue_id = "2".to_string();
    let ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![first, second],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues.len(), 2);
}

#[test]
fn generated_ordinal_ids_do_not_override_conservative_matching() {
    let mut first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Missing authorization check",
        "src/api.rs",
        "folder",
    );
    let mut second = occurrence(
        "occ-bbbbbbbb",
        "run_22",
        "Unbounded retry policy",
        "src/worker.rs",
        "folder",
    );
    first.issue_id = "issue-1".to_string();
    second.issue_id = "issue-1".to_string();
    let ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![first, second],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues.len(), 2);
}

#[test]
fn a_number_a_review_gives_a_finding_never_passes_a_decision_to_another() {
    const OLD: &str = "Attrition differs across treatment arms";
    const NEW: &str = "Table 4 counts the clusters wrong";
    for id in [
        "confirmed-1",
        "local-3",
        "group-2-9",
        "group-2-9x",
        "F12",
        // Reports saved by earlier releases keep these.
        "reference-12-not_found",
        "references-duplicate-3-9",
    ] {
        let item = |key: &str, run: &str, id: &str, title: &str, section: &str| {
            let mut item = occurrence(key, run, title, section, "document");
            item.issue_id = id.to_string();
            item
        };
        let first = item("occ-aaaaaaaa", "run_1", id, OLD, "Identification");
        let mut ledger = sync_ledger(
            empty_ledger("project"),
            "project",
            vec![first.clone()],
            Vec::new(),
            &Unscanned::default(),
        );
        ledger.issues[0].status = "dismissed".into();
        ledger.issues[0].decision_updated = "2026-08-06T00:00:00Z".into();
        ledger.issues[0].note = "Already handled in footnote 4".into();
        // The next review numbers another finding the same, and repeats the
        // first one under whatever number it has this time.
        let second = item("occ-bbbbbbbb", "run_22", id, NEW, "Inference");
        let repeat = item(
            "occ-cccccccc",
            "run_22",
            "confirmed-7",
            OLD,
            "Identification",
        );
        let next = sync_ledger(
            ledger,
            "project",
            vec![first, second, repeat],
            Vec::new(),
            &Unscanned::default(),
        );
        assert_eq!(next.issues.len(), 2, "{id}");
        let find = |title: &str| next.issues.iter().find(|issue| issue.title == title);
        let (old, new) = (find(OLD).unwrap(), find(NEW).unwrap());
        assert_eq!(old.status, "dismissed", "{id}");
        assert_eq!(old.note, "Already handled in footnote 4", "{id}");
        assert_eq!(old.occurrences.len(), 2, "{id}");
        assert_eq!(
            (
                new.status.as_str(),
                new.note.as_str(),
                new.decision_updated.as_str()
            ),
            ("open", "", ""),
            "{id}"
        );
    }
}

#[test]
fn descriptive_ids_and_rule_numbers_still_match_a_reworded_finding() {
    for (id, source_key) in [("endogeneity", ""), ("confirmed-1", "CWE-79")] {
        let observed = ["Wages and tenure move together", "Tenure is a choice"]
            .iter()
            .enumerate()
            .map(|(index, title)| {
                let run = "r".repeat(index + 1);
                let key = format!("occ-aaaaaaa{index}");
                let mut item = occurrence(&key, &run, title, "Model", "document");
                item.issue_id = id.to_string();
                item.source_key = source_key.to_string();
                item
            })
            .collect();
        let ledger = sync_ledger(
            empty_ledger("project"),
            "project",
            observed,
            Vec::new(),
            &Unscanned::default(),
        );
        assert_eq!(ledger.issues.len(), 1, "{id}");
    }
}

#[test]
fn run_annotations_can_mark_an_automatic_regression() {
    let mut first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Identification assumption is unstated",
        "Model",
        "document",
    );
    first.annotation_status = "done".to_string();
    let second = occurrence(
        "occ-bbbbbbbb",
        "run_22",
        "Identification assumption is unstated",
        "Model",
        "document",
    );
    let ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![first, second],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues[0].status, "regressed");
}

#[test]
fn generic_issue_aliases_and_duplicate_ids_match_run_annotations() {
    let report: crate::models::PipelineReport = serde_json::from_value(serde_json::json!({
        "step_outputs": [{
            "step_id": "audit",
            "step_label": "Source audit",
            "raw_text": r#"{"issues":[
                {"issue_id":"issue-1","message":"Retry loop has no bound","priority":"critical","file":"src/worker.rs","explanation":"Terminal failures retry forever.","evidence":[{"file":"src/worker.rs","line":41,"line_end":45,"label":"Retry branch"},{"artifact_path":"../outside.txt","page":4,"description":"Relevant source"}]},
                {"issue_id":"issue-1","summary":"Missing authorization check","level":"medium","path":"src/api.rs","detail":"The handler trusts the caller."}
            ]}"#
        }]
    }))
    .unwrap();
    let manifest: crate::runs::RunManifest = serde_json::from_value(serde_json::json!({
        "run_id": "run_source",
        "created": "2026-08-10T00:00:00Z",
        "input_path": "/work/repository",
        "input_mode": "folder",
        "input_interpretation": "source_tree",
        "profile_id": "code-review",
        "profile_name": "Code Review",
        "provider": "codex",
        "artifacts": [{
            "rel_path": "artifacts/source/src/worker.rs",
            "label": "worker.rs",
            "kind": "code",
            "bytes": 100,
            "sha256": "abc",
            "group": "source"
        }]
    }))
    .unwrap();
    let annotations = HashMap::from([(
        "issue-1#2".to_string(),
        ("done".to_string(), "Fixed in the next revision".to_string()),
    )]);

    let product = crate::findings::canonical_findings(&report).unwrap();
    let occurrences = extract_occurrences(&product, &manifest, &annotations);
    assert_eq!(occurrences.len(), 2);
    assert_eq!(occurrences[0].title, "Retry loop has no bound");
    assert_eq!(occurrences[0].severity, "high");
    assert_eq!(occurrences[0].section, "src/worker.rs");
    assert_eq!(
        occurrences[0].evidence[0].artifact_path,
        "artifacts/source/src/worker.rs"
    );
    assert_eq!(occurrences[0].evidence[0].line_start, Some(41));
    assert_eq!(occurrences[0].evidence[0].line_end, Some(45));
    assert_eq!(occurrences[0].evidence[0].description, "Retry branch");
    let outside = &occurrences[0].evidence[1];
    assert_eq!(outside.page, Some(4));
    assert!(outside.artifact_path.is_empty());
    assert!(outside.source_path.is_empty());
    assert_eq!(occurrences[1].issue_id, "issue-1#2");
    assert_eq!(occurrences[1].annotation_status, "done");
}

fn issue_with(id: usize, archived: bool, note: &str, occurrences: usize) -> ProjectIssue {
    let occurrences = (0..occurrences)
        .map(|index| {
            let mut occurrence = occurrence(
                &format!("occ-{id}x{index}"),
                "run_1",
                "Issue",
                "Section",
                "document",
            );
            occurrence.observed_at = format!("2026-08-01T00:00:{:02}Z", index % 60);
            occurrence
        })
        .collect();
    ProjectIssue {
        id: format!("issue-{id}"),
        title: "Issue".to_string(),
        severity: "high".to_string(),
        section: "Section".to_string(),
        status: "open".to_string(),
        note: note.to_string(),
        created: "2026-08-01T00:00:00Z".to_string(),
        updated: "2026-08-01T00:00:00Z".to_string(),
        decision_updated: String::new(),
        archived,
        occurrences,
    }
}

#[test]
fn refresh_drops_old_history_instead_of_exceeding_the_occurrence_limit() {
    let mut issues = vec![
        issue_with(1, true, "", 3),
        issue_with(2, true, "Keep this note", 1),
        issue_with(3, false, "", MAX_LEDGER_OCCURRENCES + 5),
    ];
    let mut warnings = Vec::new();
    limits::fit_within_limits(&mut issues, &mut warnings);
    let ids = issues
        .iter()
        .map(|issue| issue.id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(ids, ["issue-2", "issue-3"]);
    let total = issues
        .iter()
        .map(|issue| issue.occurrences.len())
        .sum::<usize>();
    assert_eq!(total, MAX_LEDGER_OCCURRENCES);
    assert_eq!(issues[0].occurrences.len(), 1);
    assert_eq!(warnings.len(), 2);
    let ledger = ProjectIssueLedger {
        issues,
        warnings,
        ..empty_ledger("project")
    };
    validate_ledger(&ledger, "project").unwrap();
}

#[test]
fn refresh_stops_adding_new_issues_at_the_issue_limit() {
    let mut issues = (0..MAX_LEDGER_ISSUES + 2)
        .map(|id| issue_with(id, false, "", 1))
        .collect::<Vec<_>>();
    let mut warnings = Vec::new();
    limits::fit_within_limits(&mut issues, &mut warnings);
    assert_eq!(issues.len(), MAX_LEDGER_ISSUES);
    assert_eq!(
        issues.last().map(|issue| issue.id.as_str()),
        Some(format!("issue-{}", MAX_LEDGER_ISSUES - 1).as_str())
    );
    assert!(warnings[0].starts_with("2 issues were not added"));
}

#[test]
fn an_unchanged_refresh_produces_an_identical_ledger() {
    let observed = vec![
        occurrence(
            "occ-aaaaaaaa",
            "run_1",
            "Unbounded retry loop",
            "worker.rs",
            "folder",
        ),
        occurrence(
            "occ-bbbbbbbb",
            "run_22",
            "Missing check",
            "api.rs",
            "folder",
        ),
    ];
    let first = sync_ledger(
        empty_ledger("project"),
        "project",
        observed.clone(),
        Vec::new(),
        &Unscanned::default(),
    );
    let second = sync_ledger(
        first.clone(),
        "project",
        observed,
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(first.issues, second.issues);
    assert_eq!(first.warnings, second.warnings);
}

#[test]
fn invalid_evidence_is_dropped_instead_of_failing_the_ledger() {
    let report: crate::models::PipelineReport = serde_json::from_value(serde_json::json!({
        "step_outputs": [{
            "step_id": "review",
            "step_label": "Review",
            "raw_text": r#"{"issues":[{"id":"a","title":"Claim is unsupported","body":"Details","evidence":[
                {"source_path":"/Users/me/paper.pdf","page":2,"quote":"We show"},
                {"source_path":"paper.md","page":9999},
                {"source_path":"paper.md","line_start":4}
            ]}]}"#
        }]
    }))
    .unwrap();
    let manifest: crate::runs::RunManifest = serde_json::from_value(serde_json::json!({
        "run_id": "run_paper",
        "created": "2026-08-10T00:00:00Z",
        "input_path": "/work/paper.pdf",
        "input_mode": "file",
        "input_interpretation": "document",
        "profile_id": "review",
        "profile_name": "Review",
        "provider": "claude",
        "artifacts": []
    }))
    .unwrap();
    let product = crate::findings::canonical_findings(&report).unwrap();
    let occurrences = extract_occurrences(&product, &manifest, &HashMap::new());
    let evidence = &occurrences[0].evidence;
    assert!(evidence
        .iter()
        .all(|item| validate_evidence(item).is_ok() && item.page != Some(9999)));
    assert!(evidence
        .iter()
        .any(|item| item.quote == "We show" && item.source_path.is_empty()));
    let ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        occurrences,
        Vec::new(),
        &Unscanned::default(),
    );
    validate_ledger(&ledger, "project").unwrap();
}

#[test]
fn oversized_merge_preserves_both_records_and_notes() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let project = crate::projects::create_project_in(dir, "Notes", "").unwrap();
    let id = &project.id;
    let a = occurrence("occ-a", "run1", "First problem", "text", "document");
    let mut b = occurrence("occ-b", "run2", "Other problem", "code", "document");
    b.issue_id = "other-finding".into();
    let mut ledger = sync_ledger(
        empty_ledger(id),
        id,
        vec![a, b],
        vec![],
        &Unscanned::default(),
    );
    ledger.issues[0].note = "critical source note".into();
    ledger.issues[1].note = "é".repeat(MAX_NOTE_BYTES / 2);
    write_ledger_to(dir, &ledger).unwrap();
    let (source, target) = (&ledger.issues[0].id, &ledger.issues[1].id);
    let error = merge_project_issues_in(dir, id, source, target, [None, None]).unwrap_err();
    assert!(error.contains("combined note"));
    assert_eq!(load_ledger_from(dir, id).unwrap().issues, ledger.issues);
}

#[test]
fn an_explicit_revision_reopens_only_on_a_later_match() {
    let first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Missing proof",
        "Theory",
        "document",
    );
    let mut ledger = sync_ledger(
        empty_ledger("p"),
        "p",
        vec![first.clone()],
        vec![],
        &Unscanned::default(),
    );
    assert!(!ledger.issues[0].planned());
    ledger.issues[0].decision_updated = "2026-08-06T00:00:00Z".into();
    assert!(ledger.issues[0].planned());
    ledger.issues[0].status = "addressed".into();
    let older = occurrence("occ-bbbbbbbb", "old", "Missing proof", "Theory", "document");
    let ledger = sync_ledger(
        ledger,
        "p",
        vec![first.clone(), older.clone()],
        vec![],
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues[0].status, "addressed");
    let later = occurrence(
        "occ-cccccccc",
        "run_333",
        "Missing proof",
        "Theory",
        "document",
    );
    let ledger = sync_ledger(
        ledger,
        "p",
        vec![first, older, later],
        vec![],
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues.len(), 1);
    assert_eq!(ledger.issues[0].status, "regressed");
    assert!(ledger.issues[0].planned());
}

#[test]
fn rerunning_a_review_of_the_same_document_keeps_a_revision_addressed() {
    let mut first = occurrence(
        "occ-aaaaaaaa",
        "run_1",
        "Missing proof",
        "Theory",
        "document",
    );
    first.document_hash = "draft-one".into();
    let mut ledger = sync_ledger(
        empty_ledger("p"),
        "p",
        vec![first.clone()],
        vec![],
        &Unscanned::default(),
    );
    ledger.issues[0].status = "addressed".into();
    ledger.issues[0].decision_updated = "2026-08-06T00:00:00Z".into();
    // Retry failed steps or Regenerate on draft one: a later run, same content.
    let mut rerun = occurrence(
        "occ-bbbbbbbb",
        "run_333",
        "Missing proof",
        "Theory",
        "document",
    );
    rerun.document_hash = "draft-one".into();
    let ledger = sync_ledger(
        ledger,
        "p",
        vec![first.clone(), rerun.clone()],
        vec![],
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues[0].occurrences.len(), 2);
    assert_eq!(ledger.issues[0].status, "addressed");
    // A later review of different content still reports it again.
    let mut revised = occurrence(
        "occ-cccccccc",
        "run_4444",
        "Missing proof",
        "Theory",
        "document",
    );
    revised.document_hash = "draft-two".into();
    let ledger = sync_ledger(
        ledger,
        "p",
        vec![first, rerun, revised],
        vec![],
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues[0].status, "regressed");
}

#[test]
fn a_stale_edit_never_overwrites_a_newer_decision_or_note() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let project = crate::projects::create_project_in(dir, "Edits", "").unwrap();
    let id = &project.id;
    let a = occurrence("occ-a", "run1", "First problem", "text", "document");
    let mut b = occurrence("occ-b", "run2", "Other problem", "code", "document");
    b.issue_id = "other-finding".into();
    let ledger = sync_ledger(
        empty_ledger(id),
        id,
        vec![a, b],
        vec![],
        &Unscanned::default(),
    );
    write_ledger_to(dir, &ledger).unwrap();
    let issue = ledger.issues[0].id.clone();
    let token = ledger.issues[0].updated.clone();
    let saved = update_project_issue_in(
        dir,
        id,
        &issue,
        "addressed".into(),
        "Fixed in section 3".into(),
        Some(token.clone()),
    )
    .unwrap();
    let error = update_project_issue_in(
        dir,
        id,
        &issue,
        "dismissed".into(),
        String::new(),
        Some(token.clone()),
    )
    .unwrap_err();
    assert!(error.contains("changed elsewhere"));
    let current = load_ledger_from(dir, id).unwrap();
    assert_eq!(current.issues, saved.issues);
    assert_eq!(current.issues[0].note, "Fixed in section 3");

    let other = &current.issues[1];
    let error = merge_project_issues_in(
        dir,
        id,
        &issue,
        &other.id,
        [Some(token), Some(other.updated.clone())],
    )
    .unwrap_err();
    assert!(error.contains("changed elsewhere"));
    assert_eq!(load_ledger_from(dir, id).unwrap().issues, saved.issues);
    let fresh = current.issues[0].updated.clone();
    let merged = merge_project_issues_in(
        dir,
        id,
        &issue,
        &other.id,
        [Some(fresh), Some(other.updated.clone())],
    )
    .unwrap();
    assert_eq!(merged.issues.len(), 1);
}

#[test]
fn the_overview_row_carries_what_counting_a_shared_finding_once_needs() {
    let mut issue = issue_with(7, false, "Check table 2", 2);
    issue.decision_updated = "2026-08-02T00:00:00Z".to_string();
    let row = serde_json::to_value(OverviewIssue::from_issue(issue)).unwrap();
    assert_eq!(
        row,
        serde_json::json!({
            "planned": true,
            "title": "Issue",
            "status": "open",
            "severity": "high",
            "occurrence_keys": ["occ-7x0", "occ-7x1"],
            "decision_updated": "2026-08-02T00:00:00Z",
            "has_note": true,
        })
    );
    // The note itself and occurrence histories stay with the ledger.
    let undecided =
        serde_json::to_value(OverviewIssue::from_issue(issue_with(8, false, "", 1))).unwrap();
    assert_eq!(undecided["has_note"], false);
    assert!(undecided.get("decision_updated").is_none());
    assert!(undecided.get("note").is_none());
    assert!(undecided.get("occurrences").is_none());
}

#[test]
fn the_newest_review_is_the_latest_instant_not_the_latest_text() {
    let mut west = occurrence("occ-west", "run_1", "Latest title", "Results", "document");
    west.observed_at = "2026-08-09T23:00:00-07:00".into();
    let mut east = occurrence("occ-east", "run_2", "First title", "Results", "document");
    east.observed_at = "2026-08-10T01:30:00-04:00".into();
    // 23:00 in the west is 06:00 UTC, half an hour after the other.
    let ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![west, east],
        Vec::new(),
        &Unscanned::default(),
    );
    let titles: Vec<_> = ledger.issues[0]
        .occurrences
        .iter()
        .map(|occurrence| occurrence.title.as_str())
        .collect();
    assert_eq!(titles, ["First title", "Latest title"]);
    assert_eq!(ledger.issues[0].title, "Latest title");
}
