use super::*;
use std::collections::BTreeMap;

fn event_schedule(id: &str, on: EventMatch) -> Schedule {
    Schedule {
        id: id.into(),
        revision: 0,
        name: "After a build".into(),
        enabled: true,
        chain: chain(vec![delay("x")]),
        scope: Scope {
            workspace_id: Some("ws".into()),
            ..Scope::default()
        },
        inputs: json!({"topic": "tables"}),
        trigger: Trigger::Event {
            on,
            settle_seconds: 60,
        },
        next_due_at: None,
        created_at: 0,
        tzdb_version: chrono_tz::IANA_TZDB_VERSION.into(),
        pending_event: None,
        waiting_since: None,
        after_failure: Default::default(),
    }
}

fn notice(kind: EventKind, summary: &str, at: i64) -> ProjectNotice {
    ProjectNotice {
        kind,
        workspace_id: "ws".into(),
        summary: summary.into(),
        paths: Vec::new(),
        modified_ms: BTreeMap::new(),
        scan_from_ms: None,
        ids: vec![format!("id-{at}")],
        succeeded: matches!(kind, EventKind::Build | EventKind::Run).then_some(true),
        profile_id: Some("profile_a".into()),
        session_id: None,
        at,
    }
}

fn any_build() -> EventMatch {
    EventMatch::Build {
        outcome: Outcome::Any,
    }
}

fn saved(s: &Store, id: &str) -> Schedule {
    s.schedules()
        .unwrap()
        .into_iter()
        .find(|schedule| schedule.id == id)
        .unwrap()
}

fn runs_of(s: &Store, id: &str) -> Vec<TaskRun> {
    let c = s.connection().unwrap();
    let mut q = c
        .prepare("SELECT id FROM runs WHERE schedule_id=?1 ORDER BY rowid")
        .unwrap();
    let ids = q
        .query_map([id], |r| r.get::<_, String>(0))
        .unwrap()
        .collect::<std::result::Result<Vec<_>, _>>()
        .unwrap();
    ids.iter().map(|id| s.get(id).unwrap()).collect()
}

fn end(s: &Store, run: &TaskRun, at: i64) {
    let mut run = s.get(&run.id).unwrap();
    run.state = "finished".into();
    run.updated_at = at;
    s.save(&mut run, "finished", "Done").unwrap();
    s.connection()
        .unwrap()
        .execute(
            "UPDATE runs SET updated_at=?2 WHERE id=?1",
            rusqlite::params![run.id, at],
        )
        .unwrap();
}

#[test]
fn event_timing_reads_and_writes_as_saved_and_old_timing_still_reads() {
    let trigger = Trigger::Event {
        on: EventMatch::Run {
            profile_id: Some("profile_a".into()),
            profile_name: Some("Main tables".into()),
            outcome: Outcome::Failed,
        },
        settle_seconds: 30,
    };
    let saved = serde_json::to_value(&trigger).unwrap();
    assert_eq!(
        saved,
        json!({
            "kind": "event",
            "on": {
                "event": "run",
                "profileId": "profile_a",
                "profileName": "Main tables",
                "outcome": "failed",
            },
            "settleSeconds": 30,
        })
    );
    assert_eq!(serde_json::from_value::<Trigger>(saved).unwrap(), trigger);
    // The wait and the outcome have defaults.
    assert_eq!(
        serde_json::from_value::<Trigger>(json!({"kind": "event", "on": {"event": "build"}}))
            .unwrap(),
        Trigger::Event {
            on: any_build(),
            settle_seconds: DEFAULT_SETTLE_SECONDS,
        }
    );
    // Timing saved before events existed still reads.
    for old in [
        json!({"kind": "now"}),
        json!({"kind": "once", "at": 100}),
        json!({"kind": "interval", "seconds": 3600, "anchor": 0}),
        json!({"kind": "calendar", "timezone": "UTC", "hour": 9, "minute": 0, "weekdays": [0, 2]}),
    ] {
        serde_json::from_value::<Trigger>(old).unwrap();
    }
    // Unknown fields are refused, in the timing and in what it waits for.
    for refused in [
        json!({"kind": "event", "on": {"event": "commits"}, "settleSeconds": 60, "extra": 1}),
        json!({"kind": "event", "on": {"event": "commits", "pattern": "output/**"}}),
        json!({"kind": "event", "on": {"event": "files"}}),
        json!({"kind": "event", "on": {"event": "checks"}}),
        json!({"kind": "interval", "seconds": 60, "anchor": 0, "on": {"event": "build"}}),
    ] {
        assert!(
            serde_json::from_value::<Trigger>(refused.clone()).is_err(),
            "{refused}"
        );
    }
}

#[test]
fn event_timing_is_checked_before_it_is_saved() {
    let files = |pattern: &str, settle_seconds| Trigger::Event {
        on: EventMatch::Files {
            pattern: pattern.into(),
        },
        settle_seconds,
    };
    assert!(files("output/**", 60).validate().is_ok());
    assert!(files("output/**", 10).validate().is_ok());
    assert!(files("output/**", 3600).validate().is_ok());
    assert!(files("output/**", 9).validate().is_err());
    assert!(files("output/**", 3601).validate().is_err());
    assert!(files("../output/**", 60).validate().is_err());
    let trigger = files("output/**", 60);
    assert!(trigger.recurring());
    assert_eq!(trigger.next(0).unwrap(), None);
    // An event schedule needs a project to watch.
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let mut schedule = event_schedule("outside", any_build());
    schedule.scope.workspace_id = None;
    assert!(s.save_schedule(schedule, None).is_err());
}

#[test]
fn events_within_the_wait_start_one_run_that_gets_what_happened() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(event_schedule("builds", any_build()), None)
        .unwrap();
    assert_eq!(
        s.take_project_event(
            &notice(EventKind::Build, "The build “Paper” succeeded", 100),
            100
        )
        .unwrap(),
        1
    );
    let waiting = saved(&s, "builds");
    assert_eq!(waiting.next_due_at, Some(160));
    assert_eq!(waiting.pending_event.as_ref().unwrap().count, 1);
    s.fire_schedules(150).unwrap();
    assert!(runs_of(&s, "builds").is_empty());
    let mut failed = notice(EventKind::Build, "The build “Paper” failed", 130);
    failed.succeeded = Some(false);
    assert_eq!(s.take_project_event(&failed, 130).unwrap(), 1);
    // A later event joins the wait without extending it.
    assert_eq!(saved(&s, "builds").next_due_at, Some(160));
    s.fire_schedules(160).unwrap();
    let runs = runs_of(&s, "builds");
    assert_eq!(runs.len(), 1);
    let event = &runs[0].inputs["event"];
    assert_eq!(event["kind"], "build");
    assert_eq!(event["count"], 2);
    assert_eq!(event["summary"], "The build “Paper” failed");
    assert_eq!(event["outcome"], "failed");
    assert_eq!(event["ids"], json!(["id-100", "id-130"]));
    assert_eq!(runs[0].inputs["topic"], "tables");
    let detail: String = s
        .connection()
        .unwrap()
        .query_row(
            "SELECT detail FROM events WHERE run_id=?1 AND kind='event'",
            [&runs[0].id],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(detail, "The build “Paper” failed");
    let after = saved(&s, "builds");
    assert_eq!((after.next_due_at, after.pending_event), (None, None));
    s.fire_schedules(10_000).unwrap();
    assert_eq!(runs_of(&s, "builds").len(), 1);
}

#[test]
fn events_during_a_run_wait_for_it_to_end() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(event_schedule("commits", EventMatch::Commits {}), None)
        .unwrap();
    s.take_project_event(&notice(EventKind::Commits, "1 new commit", 100), 100)
        .unwrap();
    s.fire_schedules(160).unwrap();
    let first = runs_of(&s, "commits").remove(0);
    s.take_project_event(&notice(EventKind::Commits, "2 new commits", 200), 200)
        .unwrap();
    s.take_project_event(&notice(EventKind::Commits, "3 new commits", 300), 300)
        .unwrap();
    s.fire_schedules(400).unwrap();
    assert_eq!(runs_of(&s, "commits").len(), 1);
    let view = s
        .schedule_views()
        .unwrap()
        .into_iter()
        .find(|v| v.schedule.id == "commits")
        .unwrap();
    assert_eq!(view.blocking_run.unwrap().id, first.id);
    assert_eq!(view.schedule.pending_event.unwrap().count, 2);
    end(&s, &first, 401);
    s.fire_schedules(402).unwrap();
    let runs = runs_of(&s, "commits");
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1].inputs["event"]["count"], 2);
    assert_eq!(runs[1].inputs["event"]["summary"], "3 new commits");
}

#[test]
fn a_schedule_takes_only_what_it_waits_for() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(
        event_schedule(
            "failed-runs",
            EventMatch::Run {
                profile_id: Some("profile_a".into()),
                profile_name: None,
                outcome: Outcome::Failed,
            },
        ),
        None,
    )
    .unwrap();
    let mut paused = event_schedule("paused", any_build());
    paused.enabled = false;
    s.save_schedule(paused, None).unwrap();
    let mut failed = notice(EventKind::Run, "“Main tables” failed", 100);
    failed.succeeded = Some(false);
    let succeeded = notice(EventKind::Run, "“Main tables” ran and succeeded", 100);
    let other_profile = ProjectNotice {
        profile_id: Some("profile_b".into()),
        ..failed.clone()
    };
    let other_project = ProjectNotice {
        workspace_id: "elsewhere".into(),
        ..failed.clone()
    };
    for ignored in [
        &succeeded,
        &other_profile,
        &other_project,
        &notice(EventKind::Build, "The build “Paper” succeeded", 100),
    ] {
        assert_eq!(s.take_project_event(ignored, 100).unwrap(), 0);
    }
    assert!(saved(&s, "paused").pending_event.is_none());
    assert_eq!(s.take_project_event(&failed, 100).unwrap(), 1);
}

#[test]
fn what_a_schedule_s_own_runs_do_does_not_start_it_again() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(event_schedule("builds", any_build()), None)
        .unwrap();
    s.save_schedule(
        event_schedule(
            "outputs",
            EventMatch::Files {
                pattern: "output/**".into(),
            },
        ),
        None,
    )
    .unwrap();
    s.take_project_event(&notice(EventKind::Build, "Built", 100), 100)
        .unwrap();
    let mut files = notice(EventKind::Files, "", 100);
    files.paths = vec!["output/a.tex".into()];
    s.take_project_event(&files, 100).unwrap();
    s.fire_schedules(1_000).unwrap();
    let build_run = runs_of(&s, "builds").remove(0);
    let files_run = runs_of(&s, "outputs").remove(0);
    // Each run works in a conversation made for it.
    for (run, conversation) in [(&build_run, "occurrence-1"), (&files_run, "occurrence-2")] {
        let mut run = s.get(&run.id).unwrap();
        run.progress.occurrence_session = Some(conversation.into());
        s.save(&mut run, "conversation", "Made").unwrap();
    }
    let own_build = ProjectNotice {
        session_id: Some("occurrence-1".into()),
        ..notice(EventKind::Build, "Built", 1_010)
    };
    assert_eq!(s.take_project_event(&own_build, 1_010).unwrap(), 0);
    let researcher_build = ProjectNotice {
        session_id: Some("the-researcher".into()),
        ..notice(EventKind::Build, "Built", 1_010)
    };
    assert_eq!(s.take_project_event(&researcher_build, 1_010).unwrap(), 1);
    // Files written while the run is in progress are its own.
    let written = |path: &str, ms: u64| ProjectNotice {
        paths: vec![path.into()],
        modified_ms: BTreeMap::from([(path.to_string(), ms)]),
        ..notice(EventKind::Files, "", 1_020)
    };
    assert_eq!(
        s.take_project_event(&written("output/b.tex", 1_000_500), 1_020)
            .unwrap(),
        0
    );
    end(&s, &files_run, 1_030);
    assert_eq!(
        s.take_project_event(&written("output/c.tex", 1_030_400), 1_040)
            .unwrap(),
        0
    );
    // Before the run, after it ended, or a file now gone: the researcher's.
    assert_eq!(
        s.take_project_event(&written("output/d.tex", 999_000), 1_040)
            .unwrap(),
        1
    );
    assert_eq!(
        s.take_project_event(&written("output/e.tex", 1_031_000), 1_041)
            .unwrap(),
        1
    );
    // Deleting the run leaves what it wrote its own.
    let deleted = s
        .connection()
        .unwrap()
        .execute(
            "UPDATE occurrences SET run_id=NULL,disposition=?2 WHERE run_id=?1",
            rusqlite::params![files_run.id, json!({"ran":[1_000, 1_030]}).to_string()],
        )
        .unwrap();
    assert_eq!(deleted, 1);
    s.connection()
        .unwrap()
        .execute("DELETE FROM runs WHERE id=?1", [&files_run.id])
        .unwrap();
    assert_eq!(
        s.take_project_event(&written("output/c.tex", 1_030_400), 1_041)
            .unwrap(),
        0
    );
    let gone = ProjectNotice {
        paths: vec!["output/b.tex".into()],
        ..notice(EventKind::Files, "", 1_042)
    };
    assert_eq!(s.take_project_event(&gone, 1_042).unwrap(), 1);
    assert_eq!(
        saved(&s, "outputs").pending_event.unwrap().paths,
        ["output/d.tex", "output/e.tex", "output/b.tex"]
    );
}

#[tokio::test]
async fn pausing_or_new_timing_lets_go_of_a_waiting_event() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(event_schedule("builds", any_build()), None)
        .unwrap();
    s.take_project_event(&notice(EventKind::Build, "Built", 100), 100)
        .unwrap();
    let mut schedule = saved(&s, "builds");
    commands::update_schedule_timing(&mut schedule, false, None, 110).unwrap();
    assert_eq!(
        (schedule.next_due_at, &schedule.pending_event),
        (None, &None)
    );
    commands::update_schedule_timing(&mut schedule, true, None, 120).unwrap();
    assert_eq!(
        (schedule.next_due_at, &schedule.pending_event),
        (None, &None)
    );
    let waiting = s.save_schedule(schedule, Some(0)).unwrap();
    s.take_project_event(&notice(EventKind::Build, "Built", 130), 130)
        .unwrap();
    let mut schedule = saved(&s, "builds");
    assert_eq!(schedule.revision, waiting.revision);
    assert!(schedule.pending_event.is_some());
    // Timing that changes drops what the old timing was waiting for.
    commands::update_schedule_timing(
        &mut schedule,
        true,
        Some(Trigger::Interval {
            seconds: 3600,
            anchor: 0,
        }),
        140,
    )
    .unwrap();
    assert_eq!(schedule.pending_event, None);
    assert_eq!(schedule.next_due_at, Some(3600));
    // The same timing keeps it.
    let mut schedule = saved(&s, "builds");
    let same = schedule.trigger.clone();
    commands::update_schedule_timing(&mut schedule, true, Some(same), 150).unwrap();
    assert!(schedule.pending_event.is_some());
    assert_eq!(schedule.next_due_at, Some(190));
}

#[test]
fn the_first_scan_does_not_replay_closed_time_edits() {
    let temp = tempfile::tempdir().unwrap();
    {
        let s = Store::open(temp.path()).unwrap();
        s.save_schedule(
            event_schedule(
                "outputs",
                EventMatch::Files {
                    pattern: "output/**".into(),
                },
            ),
            None,
        )
        .unwrap();
    }
    let s = Store::open(temp.path()).unwrap();
    // Anchor the simulated edits after reopening, even on a slow filesystem.
    let t = chrono::Utc::now().timestamp();
    // The persisted inventory supplies a hash difference at the first refresh.
    // Simulate the resulting notice, including a pre-launch modification time.
    let mut changed = notice(EventKind::Files, "", t);
    changed.paths = vec!["output/t.tex".into(), "output/deleted.tex".into()];
    changed.scan_from_ms = Some(((t - 180) as u64) * 1000);
    changed
        .modified_ms
        .insert("output/t.tex".into(), ((t - 120) as u64) * 1000);
    let taken = s.take_project_event(&changed, t).unwrap();
    s.fire_schedules(t + 61).unwrap();
    assert_eq!(taken, 0);
    assert!(runs_of(&s, "outputs").is_empty());
    changed
        .modified_ms
        .insert("output/t.tex".into(), ((t + 1) as u64) * 1000);
    assert_eq!(s.take_project_event(&changed, t + 62).unwrap(), 1);
    assert_eq!(
        saved(&s, "outputs").pending_event.unwrap().paths,
        ["output/t.tex"]
    );
}
#[test]
fn deletion_during_own_run_does_not_trigger_another_run() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(
        event_schedule(
            "outputs",
            EventMatch::Files {
                pattern: "output/**".into(),
            },
        ),
        None,
    )
    .unwrap();
    let mut changed = notice(EventKind::Files, "", 100);
    changed.paths = vec!["output/a.tex".into()];
    s.take_project_event(&changed, 100).unwrap();
    s.fire_schedules(1_000).unwrap();
    let files_run = runs_of(&s, "outputs").remove(0);
    // A file removed by that run is reported with no stored mtime.
    let mut gone = notice(EventKind::Files, "", 1_020);
    gone.paths = vec!["output/b.tex".into()];
    let taken = s.take_project_event(&gone, 1_020).unwrap();
    end(&s, &files_run, 1_030);
    s.fire_schedules(1_081).unwrap();
    assert_eq!(taken, 0);
    assert_eq!(runs_of(&s, "outputs").len(), 1);
}

/// The next run can start within a second of the previous one ending, so a
/// folder check first sees the previous run's last writes after its successor
/// has started. Those writes and deletions are still the schedule's own.
#[test]
fn an_earlier_run_s_last_writes_do_not_start_the_schedule_again() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    s.save_schedule(
        event_schedule(
            "outputs",
            EventMatch::Files {
                pattern: "output/**".into(),
            },
        ),
        None,
    )
    .unwrap();
    // Every check here follows one made after the store opened, so no
    // first-scan rule applies. Times are seconds after `t`.
    let t = chrono::Utc::now().timestamp() + 100;
    let ms = |seconds: i64| ((t + seconds) * 1000) as u64;
    let changed = |path: &str, modified: Option<u64>, scan_from: u64, at: i64| ProjectNotice {
        paths: vec![path.into()],
        modified_ms: modified
            .map(|ms| BTreeMap::from([(path.to_string(), ms)]))
            .unwrap_or_default(),
        scan_from_ms: Some(scan_from),
        ..notice(EventKind::Files, "", t + at)
    };
    let take = |notice: &ProjectNotice, at: i64| s.take_project_event(notice, t + at).unwrap();
    assert_eq!(
        take(&changed("output/a.tex", Some(ms(0)), ms(-10), 0), 0),
        1
    );
    s.fire_schedules(t + 60).unwrap();
    let first = runs_of(&s, "outputs").remove(0);
    // The researcher saved a file just before the first run started. A check
    // during that run sees it, and it waits for the next run.
    let notes = changed("output/notes.tex", Some(ms(59)), ms(50), 70);
    assert_eq!(take(&notes, 70), 1);
    end(&s, &first, t + 90);
    s.fire_schedules(t + 131).unwrap();
    assert_eq!(runs_of(&s, "outputs").len(), 2);
    assert!(saved(&s, "outputs").pending_event.is_none());
    // The first run's last write, first seen while the second run works.
    let last_write = changed("output/r1.tex", Some(ms(85)), ms(70), 140);
    assert_eq!(take(&last_write, 140), 0);
    // A deletion seen just after the first run ended, reported once the
    // second had started.
    let deleted = changed("output/old.tex", None, ms(70), 95);
    assert_eq!(take(&deleted, 140), 0);
    assert!(saved(&s, "outputs").pending_event.is_none());
    // Between the two runs, a change is the researcher's.
    let between = changed("output/between.tex", Some(ms(110)), ms(70), 140);
    assert_eq!(take(&between, 140), 1);
    assert_eq!(
        saved(&s, "outputs").pending_event.unwrap().paths,
        ["output/between.tex"]
    );
    s.fire_schedules(t + 300).unwrap();
    assert_eq!(runs_of(&s, "outputs").len(), 2);
}

#[test]
fn only_projects_with_an_enabled_file_schedule_are_watched() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let files = || EventMatch::Files {
        pattern: "output/**".into(),
    };
    let add = |id: &str, project: &str, on, enabled| {
        let mut schedule = event_schedule(id, on);
        schedule.scope.workspace_id = Some(project.into());
        schedule.enabled = enabled;
        s.save_schedule(schedule, None).unwrap();
    };
    add("a", "ws-files", files(), true);
    add("b", "ws-files", files(), true);
    add("c", "ws-paused", files(), false);
    add("d", "ws-builds", any_build(), true);
    assert_eq!(s.watched_projects().unwrap(), ["ws-files"]);
}

#[test]
fn files_saved_before_a_schedule_began_to_wait_do_not_start_it() {
    let temp = tempfile::tempdir().unwrap();
    let mut s = Store::open(temp.path()).unwrap();
    s.opened_ms = 0;
    let mut schedule = event_schedule(
        "outputs",
        EventMatch::Files {
            pattern: "output/**".into(),
        },
    );
    // Resumed at second 1,000, long after the folder was last read.
    schedule.enabled = false;
    commands::update_schedule_timing(&mut schedule, true, None, 1_000).unwrap();
    s.save_schedule(schedule, None).unwrap();
    let changed = |scanned: u64, at: u64| ProjectNotice {
        paths: vec!["output/a.tex".into()],
        modified_ms: [("output/a.tex".to_string(), at)].into(),
        scan_from_ms: Some(scanned),
        ..notice(EventKind::Files, "", 1_100)
    };
    assert_eq!(
        s.take_project_event(&changed(5_000, 900_000), 1_100)
            .unwrap(),
        0
    );
    assert_eq!(
        s.take_project_event(&changed(5_000, 1_050_000), 1_100)
            .unwrap(),
        1
    );
}

#[test]
fn a_paused_run_is_at_work_until_its_step_ends() {
    let temp = tempfile::tempdir().unwrap();
    let s = Store::open(temp.path()).unwrap();
    let files = EventMatch::Files {
        pattern: "output/**".into(),
    };
    s.save_schedule(event_schedule("outputs", files), None)
        .unwrap();
    let written = |path: &str, ms: u64| ProjectNotice {
        paths: vec![path.into()],
        modified_ms: BTreeMap::from([(path.to_string(), ms)]),
        ..notice(EventKind::Files, "", 1_100)
    };
    s.take_project_event(&written("output/a.tex", 900_000), 900)
        .unwrap();
    s.fire_schedules(1_000).unwrap();
    let mut run = runs_of(&s, "outputs").remove(0);
    let Advance::Ready(ready) = state::advance(&run.chain, &mut run.progress, &run.inputs) else {
        panic!()
    };
    done(&mut run.progress, &ready[0], json!({}));
    let step = ready[0].address.clone();
    run.progress.receipts.get_mut(&step).unwrap().state = "running".into();
    run.state = "paused".into();
    s.save(&mut run, "pause", "Paused").unwrap();
    let ended_at = |at: i64| {
        s.connection()
            .unwrap()
            .execute(
                "UPDATE runs SET updated_at=?2 WHERE id=?1",
                rusqlite::params![run.id, at],
            )
            .unwrap();
    };
    ended_at(1_010);
    // Written after Pause, by the step that is still going.
    let late = written("output/b.tex", 1_050_000);
    assert_eq!(s.take_project_event(&late, 1_100).unwrap(), 0);
    let mut run = s.get(&run.id).unwrap();
    run.progress.receipts.get_mut(&step).unwrap().state = "completed".into();
    s.save(&mut run, "stepCompleted", "Done").unwrap();
    ended_at(1_060);
    assert_eq!(s.take_project_event(&late, 1_100).unwrap(), 0);
    let later = written("output/c.tex", 1_070_000);
    assert_eq!(s.take_project_event(&later, 1_100).unwrap(), 1);
}

#[test]
fn a_run_s_own_file_that_only_a_later_check_could_read_does_not_start_it_again() {
    let temp = tempfile::tempdir().unwrap();
    let mut s = Store::open(temp.path()).unwrap();
    s.opened_ms = 0;
    let files = EventMatch::Files {
        pattern: "output/**".into(),
    };
    s.save_schedule(event_schedule("outputs", files), None)
        .unwrap();
    // The run wrote it at 1,005, and the check at 1,100 could not read it.
    let written = |ms: u64| ProjectNotice {
        paths: vec!["output/a.tex".into()],
        modified_ms: BTreeMap::from([("output/a.tex".to_string(), ms)]),
        scan_from_ms: Some(1_100_000),
        ..notice(EventKind::Files, "", 1_130)
    };
    s.take_project_event(&written(900_000), 900).unwrap();
    s.fire_schedules(1_000).unwrap();
    let mut run = runs_of(&s, "outputs").remove(0);
    run.state = "finished".into();
    s.save(&mut run, "finished", "Done").unwrap();
    s.connection()
        .unwrap()
        .execute(
            "UPDATE runs SET updated_at=1010,body=json_set(body,'$.createdAt',1000) WHERE id=?1",
            [&run.id],
        )
        .unwrap();
    assert_eq!(s.take_project_event(&written(1_005_000), 1_130).unwrap(), 0);
    assert_eq!(s.take_project_event(&written(1_050_000), 1_130).unwrap(), 1);
}
