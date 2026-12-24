//! Which clock says whether a result is as new as what it is made from.

use super::*;

fn committed(pairs: &[(&str, u64, Option<u64>)]) -> Context {
    Context {
        changed: pairs
            .iter()
            .map(|(path, file, commit)| {
                let changed = Changed {
                    file_ms: file * 60_000,
                    commit_ms: commit.map(|minutes| minutes * 60_000),
                    ..Changed::default()
                };
                ((*path).to_owned(), changed)
            })
            .collect(),
        ..Context::default()
    }
}

#[test]
fn after_a_checkout_commit_times_decide() {
    let memory = memory(&project());
    // Every file was written by the same checkout, at minute 500.
    let context = committed(&[
        ("code/03_regressions.do", 500, Some(30)),
        ("output/tables/t3_size.tex", 500, Some(60)),
        ("output/figures/event_study.pdf", 500, Some(40)),
        ("code/05_event_study.R", 500, Some(70)),
    ]);
    let (map, _) = read_with(&memory, &context);
    assert_eq!(exhibit(&map, "tab:size").state.state, "current");
    assert_eq!(
        exhibit(&map, "tab:size").state.basis.as_deref(),
        Some("git")
    );
    // Its script was committed later. Whether the script was run again and
    // drew the same figure is not in the dates.
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "unknown");
    assert_eq!(
        event.state.because.as_deref(),
        Some("code/05_event_study.R")
    );
    assert_eq!(event.state.because_ms, Some(70 * 60_000));
    assert_eq!(event.state.written_ms, Some(40 * 60_000));
    assert_eq!(event.state.basis.as_deref(), Some("git"));
    let found = checks::from_map(&map);
    let behind = found.iter().find(|check| check.id == "behind").unwrap();
    assert_eq!(behind.status, "pass");
    assert!(
        behind.detail.ends_with(" could not be compared."),
        "{}",
        behind.detail
    );
}

#[test]
fn a_shallow_clone_dates_nothing_older_than_itself() {
    let memory = memory(&project());
    let mut context = committed(&[
        ("code/03_regressions.do", 500, Some(60)),
        ("output/tables/t3_size.tex", 500, Some(60)),
    ]);
    for changed in context.changed.values_mut() {
        changed.undated = true;
    }
    let (map, _) = read_with(&memory, &context);
    let table = exhibit(&map, "tab:size");
    assert_eq!(table.state.state, "unknown");
    assert_eq!(table.state.because, None);
}

#[test]
fn a_result_rewritten_after_an_edit_is_current_whatever_its_commit() {
    let memory = memory(&project());
    // The script is being edited; the figure was drawn again afterwards and
    // came out the same, so Git still counts it as its old commit.
    let context = committed(&[
        ("code/05_event_study.R", 600, None),
        ("output/figures/event_study.pdf", 610, Some(40)),
    ]);
    let (map, _) = read_with(&memory, &context);
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "current");
    assert_eq!(event.state.basis.as_deref(), Some("file_times"));
    assert_eq!(event.state.written_ms, Some(610 * 60_000));
    assert_eq!(event.files[0].changed_ms, Some(610 * 60_000));

    // Committing the script changes nothing.
    let context = committed(&[
        ("code/05_event_study.R", 600, Some(630)),
        ("output/figures/event_study.pdf", 610, Some(40)),
    ]);
    let (map, _) = read_with(&memory, &context);
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "current");
    assert_eq!(event.state.written_ms, Some(610 * 60_000));

    // Nor does it hide a figure that was not drawn again.
    let context = committed(&[
        ("code/05_event_study.R", 600, Some(630)),
        ("output/figures/event_study.pdf", 500, Some(40)),
    ]);
    let (map, _) = read_with(&memory, &context);
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "behind_script");
    assert_eq!(event.state.because_ms, Some(600 * 60_000));
    assert_eq!(event.state.written_ms, Some(500 * 60_000));
}

#[test]
fn a_script_pulled_after_a_result_was_written_puts_it_behind() {
    let memory = memory(&project());
    // Committed by a coauthor at 600, before the figure was drawn here at
    // 660 with the old script, and pulled at 720.
    for commit in [None, Some(700)] {
        let context = committed(&[
            ("code/05_event_study.R", 720, Some(600)),
            ("output/figures/event_study.pdf", 660, commit),
        ]);
        let (map, _) = read_with(&memory, &context);
        let event = exhibit(&map, "fig:event");
        assert_eq!(event.state.state, "behind_script");
        assert_eq!(event.state.because_ms, Some(720 * 60_000));
        assert_eq!(event.state.written_ms, Some(660 * 60_000));
    }
}

/// How a script and its result compare, each given as the minute its file was
/// written, and its commit's minute and place.
type Place = (u64, Option<(u64, usize)>);
fn order(script: Place, result: Place) -> fresh::Order {
    // Commit 3 merges 1 and 2, which were both made on top of 0.
    let mut lineage = lineage::Lineage::default();
    lineage.add(vec![vec![], vec![0], vec![0], vec![1, 2]]);
    lineage.add(vec![vec![]]);
    let changed = |(file, commit): Place| Changed {
        file_ms: file * 60_000 + 1,
        commit_ms: commit.map(|(minute, _)| minute * 60_000),
        commit: commit.map(|(_, place)| place),
        undated: false,
    };
    fresh::compare(changed(script), changed(result), &lineage).order
}

#[test]
fn a_result_committed_on_top_of_its_script_is_current_after_any_checkout() {
    use fresh::Order::{Behind, Current};
    // An edit discarded, or a branch switched away and back, at 900.
    assert_eq!(order((900, Some((10, 0))), (500, Some((20, 1)))), Current);
    assert_eq!(order((900, Some((10, 0))), (15, Some((20, 1)))), Current);
    // A clone so slow that the two were written minutes apart.
    assert_eq!(order((507, Some((10, 0))), (500, Some((20, 1)))), Current);
    // An edit that is still there.
    assert_eq!(order((900, None), (500, Some((20, 1)))), Behind);
    // Pulled after the run, before the result was committed.
    assert_eq!(order((18, Some((10, 0))), (15, Some((20, 1)))), Behind);
}

#[test]
fn commits_on_parallel_branches_are_not_dated_against_each_other() {
    use fresh::Order::{Behind, Current, Unknown};
    // The script's change is dated first, and the result was made without it.
    assert_eq!(order((500, Some((10, 1))), (500, Some((20, 2)))), Unknown);
    assert_eq!(order((720, Some((10, 1))), (500, Some((20, 2)))), Behind);
    // Made again since, with the same bytes.
    assert_eq!(order((720, Some((10, 1))), (800, Some((20, 2)))), Current);
    // A rebase gives both commits one time.
    assert_eq!(order((500, Some((30, 1))), (500, Some((30, 0)))), Unknown);
    // Another repository's commits have only their dates.
    assert_eq!(order((500, Some((10, 4))), (500, Some((20, 1)))), Current);
}

#[test]
fn files_an_archive_gave_one_time_are_not_compared() {
    let memory = memory(&project());
    let context = times(&[
        ("code/05_event_study.R", 40),
        ("output/figures/event_study.pdf", 40),
        ("data/derived/panel.dta", 40),
        ("code/01_build_panel.do", 40),
    ]);
    let (map, _) = read_with(&memory, &context);
    let event = exhibit(&map, "fig:event");
    assert_eq!(event.state.state, "unknown");
    assert_eq!(event.state.because, None);
}
