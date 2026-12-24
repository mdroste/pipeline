use super::super::tests::occurrence;
use super::super::{
    empty_ledger, load_ledger_from, merge_project_issues_in, sync_ledger, validate_ledger,
    write_ledger_to, Unscanned,
};
use super::*;

const DECIDED: &str = "2026-08-06T00:00:00Z";
const OLD: &str = "Attrition differs across treatment arms";
const NEW: &str = "Table 4 counts the clusters wrong";
const THIRD: &str = "The welfare weights are never stated";

/// An observation in the run whose ID is `day` characters long, so that a
/// longer ID is a later review.
fn numbered(key: &str, day: usize, id: &str, title: &str) -> ProjectIssueOccurrence {
    let mut item = occurrence(
        &format!("occ-{key}"),
        &"r".repeat(day),
        title,
        &format!("Section of {title}"),
        "document",
    );
    item.issue_id = id.into();
    item
}

/// A ledger as an earlier release saved it: every observation in one entry.
fn mixed(occurrences: Vec<ProjectIssueOccurrence>) -> ProjectIssueLedger {
    let mut ledger = sync_ledger(
        empty_ledger("project"),
        "project",
        vec![occurrences[0].clone()],
        Vec::new(),
        &Unscanned::default(),
    );
    ledger.counters_separated = false;
    ledger.issues[0].occurrences = occurrences;
    refresh_issue(&mut ledger.issues[0], true);
    ledger
}

/// Decides on the entry as the app does. A review after the decision has
/// joined the entry since, which stamps it again.
fn decide(ledger: &mut ProjectIssueLedger, status: &str, note: &str) {
    let issue = &mut ledger.issues[0];
    issue.status = status.into();
    issue.note = note.into();
    issue.decision_updated = DECIDED.into();
    let latest = &issue.occurrences.last().unwrap().observed_at;
    issue.updated = latest.as_str().max(DECIDED).into();
}

fn unknown(_: &str) -> Option<Moment> {
    None
}

/// Title, status, note and number of observations of each finding.
fn shown(ledger: &ProjectIssueLedger) -> Vec<(&str, &str, &str, usize)> {
    let mut rows = ledger
        .issues
        .iter()
        .map(|issue| {
            (
                issue.title.as_str(),
                issue.status.as_str(),
                issue.note.as_str(),
                issue.occurrences.len(),
            )
        })
        .collect::<Vec<_>>();
    rows.sort_unstable();
    rows
}

#[test]
fn a_mixed_entry_gives_the_decision_back_to_the_finding_it_was_about() {
    let first = numbered("a", 1, "confirmed-1", OLD);
    let repeat = numbered("b", 8, "group-2-9", OLD);
    let second = numbered("c", 9, "confirmed-1", NEW);
    let mut ledger = mixed(vec![first.clone(), repeat.clone(), second.clone()]);
    decide(&mut ledger, "dismissed", "Already handled in footnote 4");
    let kept = ledger.issues[0].id.clone();
    assert_eq!(ledger.issues[0].title, NEW);

    separate_counted_findings(&mut ledger, unknown);
    let separated = ledger.clone();
    let ledger = sync_ledger(
        ledger,
        "project",
        vec![first, repeat, second],
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(
        shown(&ledger),
        [
            (OLD, "dismissed", "Already handled in footnote 4", 2),
            (NEW, "open", "", 1),
        ]
    );
    let old = ledger
        .issues
        .iter()
        .find(|issue| issue.title == OLD)
        .unwrap();
    assert_eq!(old.id, kept);
    assert_eq!(old.decision_updated, DECIDED);
    assert!(ledger.issues.iter().all(|issue| !issue.archived));

    // Nothing is left to separate, also when an earlier release saved the
    // ledger since and dropped the mark.
    let mut again = separated.clone();
    separate_counted_findings(&mut again, unknown);
    assert_eq!(again, separated);
    again.counters_separated = false;
    separate_counted_findings(&mut again, unknown);
    assert_eq!(again, separated);
}

/// "Regressed" can be the researcher's own choice in the collection view, and
/// the ledger does not say whose it was.
#[test]
fn a_regressed_entry_stays_regressed() {
    let first = numbered("a", 1, "local-3", OLD);
    let unrelated = numbered("b", 9, "local-3", NEW);
    let mut ledger = mixed(vec![first, unrelated]);
    decide(&mut ledger, "regressed", "Still wrong in the new draft");
    separate_counted_findings(&mut ledger, unknown);
    assert_eq!(
        shown(&ledger),
        [
            (OLD, "regressed", "Still wrong in the new draft", 1),
            (NEW, "open", "", 1),
        ]
    );
}

/// The list on screen can be older than a review that has finished.
#[test]
fn a_decision_stays_with_both_findings_when_either_could_have_been_on_screen() {
    let finished = |run: &str| {
        let time = ["2026-08-01T01:00:00Z", "2026-08-05T23:00:00Z"][usize::from(run.len() == 5)];
        Some(parse(time).unwrap())
    };
    let reviews = || {
        vec![
            numbered("a", 1, "confirmed-1", OLD),
            numbered("b", 5, "confirmed-1", NEW),
        ]
    };
    let entry = || {
        let mut ledger = mixed(reviews());
        decide(&mut ledger, "dismissed", "Footnote 4");
        ledger
    };
    // Nothing changed after the decision, so the newer finding was on screen.
    let mut ledger = entry();
    separate_counted_findings(&mut ledger, finished);
    assert_eq!(
        shown(&ledger),
        [(OLD, "open", "", 1), (NEW, "dismissed", "Footnote 4", 1)]
    );
    // The second review may have joined after the decision, or an upgrade may
    // have read both reviews again. The entry looks the same either way.
    let mut late = entry();
    late.issues[0].updated = "2026-08-06T02:00:00Z".into();
    let again = reviews().into_iter().map(|mut occurrence| {
        occurrence.document_hash = "added by an upgrade".into();
        occurrence
    });
    let upgraded = sync_ledger(
        entry(),
        "project",
        again.collect(),
        Vec::new(),
        &Unscanned::default(),
    );
    for mut ledger in [late, upgraded] {
        let before = ledger.issues.clone();
        assert!(!separate_counted_findings(&mut ledger, finished));
        assert_eq!(ledger.issues, before);
    }
}

/// A review that leaves the project after a decision must not hand the decision
/// to the finding before it.
#[test]
fn removing_a_review_does_not_move_a_decision() {
    const THIRD: &str = "The wage index uses the wrong base year";
    let [a, b, c] = [(1, OLD), (3, NEW), (5, THIRD)]
        .map(|(day, title)| numbered(&format!("{day}"), day, "confirmed-1", title));
    let mut ledger = mixed(vec![a, b.clone(), c.clone()]);
    decide(&mut ledger, "dismissed", "About the third");
    let mut ledger = sync_ledger(
        ledger,
        "project",
        vec![b, c],
        Vec::new(),
        &Unscanned::default(),
    );
    separate_counted_findings(&mut ledger, |_| None);
    let entry = ledger
        .issues
        .iter()
        .find(|issue| issue.status == "dismissed")
        .unwrap();
    assert!(entry.occurrences.iter().any(|item| item.title == THIRD));
}

/// A third review joined after the decision, so nothing says whether the list
/// had taken in the second. Only the third is certainly unrelated.
#[test]
fn findings_that_could_have_been_decided_stay_together_and_the_rest_leave() {
    let mut ledger = mixed(vec![
        numbered("a", 1, "confirmed-1", OLD),
        numbered("b", 5, "confirmed-1", NEW),
        numbered("c", 9, "confirmed-1", THIRD),
    ]);
    decide(&mut ledger, "dismissed", "Footnote 4");
    assert!(separate_counted_findings(&mut ledger, unknown));
    assert_eq!(
        shown(&ledger),
        [(NEW, "dismissed", "Footnote 4", 2), (THIRD, "open", "", 1)]
    );
}

#[test]
fn a_finding_reported_again_stays_reopened() {
    let first = numbered("a", 1, "local-3", OLD);
    let unrelated = numbered("b", 9, "local-3", NEW);

    // A later review that did repeat the finding keeps it reopened.
    let repeat = numbered("c", 8, "local-7", OLD);
    let mut ledger = mixed(vec![first, repeat, unrelated]);
    decide(&mut ledger, "regressed", "Fixed in section 3");
    separate_counted_findings(&mut ledger, unknown);
    assert_eq!(
        shown(&ledger)[0],
        (OLD, "regressed", "Fixed in section 3", 2)
    );
}

#[test]
fn a_decision_made_while_the_next_review_was_running_stays_with_the_earlier_finding() {
    let first = numbered("a", 1, "confirmed-1", OLD);
    let mut second = numbered("b", 9, "confirmed-1", NEW);
    second.observed_at = "2026-08-05T23:30:00Z".into();
    let mut ledger = mixed(vec![first, second]);
    decide(&mut ledger, "dismissed", "");
    separate_counted_findings(&mut ledger, |run| {
        (run.len() == 9).then(|| parse("2026-08-06T00:30:00Z").unwrap())
    });
    assert_eq!(
        shown(&ledger),
        [(OLD, "dismissed", "", 1), (NEW, "open", "", 1)]
    );
}

#[test]
fn undecided_findings_separate_and_the_latest_keeps_the_entry() {
    let mut ledger = mixed(vec![
        numbered("a", 1, "confirmed-2", OLD),
        numbered("b", 2, "confirmed-2", NEW),
        numbered("c", 3, "local-1", NEW),
        numbered("d", 4, "local-1", THIRD),
    ]);
    let kept = ledger.issues[0].id.clone();
    separate_counted_findings(&mut ledger, unknown);
    assert_eq!(
        shown(&ledger),
        [
            (OLD, "open", "", 1),
            (NEW, "open", "", 2),
            (THIRD, "open", "", 1)
        ]
    );
    assert_eq!(
        (&ledger.issues[0].id, ledger.issues[0].title.as_str()),
        (&kept, THIRD)
    );
    validate_ledger(&ledger, "project").unwrap();
}

#[test]
fn entries_the_numbers_do_not_explain_are_left_alone() {
    let unchanged = |mut ledger: ProjectIssueLedger| {
        let before = ledger.issues.clone();
        separate_counted_findings(&mut ledger, unknown);
        assert_eq!(ledger.issues, before);
        assert!(ledger.counters_separated);
    };
    let first = || numbered("a", 1, "confirmed-1", OLD);
    // Combined by hand: the numbers differ.
    unchanged(mixed(vec![first(), numbered("b", 1, "confirmed-2", NEW)]));
    // Combined by hand, and a later review then used both numbers.
    unchanged(mixed(vec![
        first(),
        numbered("b", 1, "confirmed-2", NEW),
        numbered("c", 9, "confirmed-1", THIRD),
        numbered("d", 9, "confirmed-2", "The sample period is not explained"),
    ]));
    // The same number from another step was never a match.
    let mut elsewhere = numbered("b", 9, "confirmed-1", NEW);
    elsewhere.step_id = "methods".into();
    unchanged(mixed(vec![first(), elsewhere]));
    // A descriptive ID is the finding's identity, whatever its title.
    unchanged(mixed(vec![
        numbered("a", 1, "endogeneity", OLD),
        numbered("b", 9, "endogeneity", NEW),
    ]));
    // The same finding, filed under another section.
    let mut moved = numbered("b", 9, "confirmed-1", OLD);
    moved.section = "Appendix".into();
    unchanged(mixed(vec![first(), moved]));

    let counted = || mixed(vec![first(), numbered("b", 9, "confirmed-1", NEW)]);
    // Notes from two findings combined by hand.
    let mut ledger = counted();
    decide(&mut ledger, "open", "One\n\nMerged note: Two");
    unchanged(ledger);
    // A note without a decision does not say which finding it is about.
    let mut ledger = counted();
    ledger.issues[0].note = "Ask Ana".into();
    unchanged(ledger);
    // Decided before any review here reported it.
    let mut ledger = counted();
    decide(&mut ledger, "dismissed", "");
    ledger.issues[0].decision_updated = "2026-01-01T00:00:00Z".into();
    unchanged(ledger);
}

#[test]
fn findings_combined_by_hand_after_the_repair_stay_combined() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let project = crate::projects::create_project_in(dir, "Combined", "").unwrap();
    let id = &project.id;
    let observed = vec![
        numbered("a", 1, "confirmed-1", OLD),
        numbered("b", 2, "confirmed-1", NEW),
    ];
    let mut ledger = sync_ledger(
        empty_ledger(id),
        id,
        observed.clone(),
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(ledger.issues.len(), 2);
    // Saved by an earlier release, which keeps no mark.
    ledger.counters_separated = false;
    write_ledger_to(dir, &ledger).unwrap();
    let copy = before_split_path(dir, id).unwrap();
    let (source, target) = (&ledger.issues[0].id, &ledger.issues[1].id);
    merge_project_issues_in(dir, id, source, target, [None, None]).unwrap();
    // Nothing was split, so there is nothing to keep a copy for.
    assert!(!copy.exists());
    let mut saved = load_ledger_from(dir, id).unwrap();
    separate_counted_findings(&mut saved, unknown);
    let next = sync_ledger(saved, id, observed, Vec::new(), &Unscanned::default());
    assert_eq!(next.issues.len(), 1);
    assert_eq!(next.issues[0].occurrences.len(), 2);
}

#[test]
fn a_refresh_saves_the_repair_once_and_an_unmarked_ledger_still_loads() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let project = crate::projects::create_project_in(dir, "Repaired", "").unwrap();
    let id = &project.id;
    let mut ledger = mixed(vec![
        numbered("a", 1, "confirmed-1", OLD),
        numbered("b", 9, "confirmed-1", NEW),
    ]);
    ledger.project_id = id.clone();
    decide(&mut ledger, "dismissed", "Footnote 4");
    write_ledger_to(dir, &ledger).unwrap();
    let path = super::super::ledger_path(dir, id).unwrap();
    assert!(!std::fs::read_to_string(&path)
        .unwrap()
        .contains("counters_separated"));

    let before = std::fs::read(&path).unwrap();
    let copy = before_split_path(dir, id).unwrap();

    let repaired = super::super::sync_project_issue_ledger_in(dir, id).unwrap();
    assert_eq!(
        shown(&repaired),
        [(OLD, "dismissed", "Footnote 4", 1), (NEW, "open", "", 1)]
    );
    let saved = std::fs::read(&path).unwrap();
    assert_eq!(load_ledger_from(dir, id).unwrap(), repaired);
    super::super::sync_project_issue_ledger_in(dir, id).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), saved);
    // The list as it was stays beside it.
    assert_eq!(std::fs::read(&copy).unwrap(), before);
}

/// A document can adopt a list from before lists were keyed, together with the
/// decisions of its duplicates.
#[test]
fn adopting_an_earlier_list_separates_it_and_keeps_its_copy_too() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    let entry = |id: &str, note: &str| {
        let mut ledger = mixed(vec![
            numbered("a", 1, "confirmed-1", OLD),
            numbered("b", 9, "confirmed-1", NEW),
        ]);
        ledger.project_id = id.into();
        if !note.is_empty() {
            decide(&mut ledger, "dismissed", note);
        }
        write_ledger_to(dir, &ledger).unwrap();
    };
    entry("kept", "");
    entry("other", "Footnote 4");
    let before = std::fs::read(super::super::ledger_path(dir, "kept").unwrap()).unwrap();
    super::super::absorb_ledgers(dir, "kept", &["other".into()]).unwrap();
    assert_eq!(
        shown(&load_ledger_from(dir, "kept").unwrap()),
        [(OLD, "dismissed", "Footnote 4", 1), (NEW, "open", "", 1)]
    );
    let copy = |id: &str| before_split_path(dir, id).unwrap();
    assert_eq!(std::fs::read(copy("kept")).unwrap(), before);
    // The duplicate's own files are never changed.
    assert!(!copy("other").exists());
}

#[test]
fn findings_of_the_reference_check_separate_by_the_work_they_name() {
    let title = |key: &str| format!("Reference 12 ({key}) could not be found in Crossref");
    let mut ledger = mixed(vec![
        numbered("a", 1, "reference-12-not_found", &title("smith2020")),
        numbered("b", 7, "reference-12-not_found", &title("lee2019")),
    ]);
    decide(&mut ledger, "dismissed", "It is a book");
    separate_counted_findings(&mut ledger, unknown);
    // The next review names the entry by its key. It keeps the decision while
    // the entry keeps its place, and by its key from then on.
    let again = numbered(
        "c",
        8,
        "reference-key-smith2020-not_found",
        &title("smith2020"),
    );
    let mut moved = numbered("d", 9, "reference-key-smith2020-not_found", "Reference 14");
    moved.section = "References".into();
    let observed = ledger
        .issues
        .iter()
        .flat_map(|issue| issue.occurrences.clone());
    let observed = observed.chain([again, moved]).collect();
    let next = sync_ledger(
        ledger,
        "project",
        observed,
        Vec::new(),
        &Unscanned::default(),
    );
    assert_eq!(
        shown(&next),
        [
            (title("lee2019").as_str(), "open", "", 1),
            ("Reference 14", "dismissed", "It is a book", 3),
        ]
    );
}
