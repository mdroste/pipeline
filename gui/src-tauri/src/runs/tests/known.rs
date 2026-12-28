//! What a second look at History reads again, and what it doesn't.
use super::*;
use crate::runs::known::Known;
use crate::runs::RunWriter;
use std::time::{Duration, SystemTime};

/// A saved run whose files were written long enough ago to be relied on.
fn saved(runs: &Path, id: &str, status: &str) -> PathBuf {
    let mut writer = RunWriter::create_in(runs, id).unwrap();
    writer
        .add_text(
            super::super::DOCUMENT_TEXT_PATH,
            "Document",
            "document",
            "body",
        )
        .unwrap();
    writer
        .add_text("report.json", "Report data", "context", "{}")
        .unwrap();
    writer
        .add_text("report.md", "Report", "report", "Delivered")
        .unwrap();
    let mut manifest = writer.current_manifest();
    manifest.status = status.into();
    manifest.title = "First".into();
    let dir = writer.dir().to_owned();
    std::mem::forget(writer);
    write_manifest(&dir, &manifest).unwrap();
    settle(&dir);
    dir
}

fn settle(dir: &Path) {
    set_time(&dir.join("manifest.json"), hour_ago());
}

fn hour_ago() -> SystemTime {
    SystemTime::now() - Duration::from_secs(3_600)
}

fn set_time(path: &Path, time: SystemTime) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(time)
        .unwrap();
}

fn rename(dir: &Path, title: &str) {
    let json = fs::read_to_string(dir.join("manifest.json")).unwrap();
    let mut manifest: RunManifest = serde_json::from_str(&json).unwrap();
    manifest.title = title.into();
    write_manifest(dir, &manifest).unwrap();
}

struct History {
    runs: tempfile::TempDir,
    known: Known,
}

impl History {
    fn new() -> Self {
        Self {
            runs: tempfile::tempdir().unwrap(),
            known: Known::default(),
        }
    }

    fn titles(&self, recover: bool) -> Vec<(String, String)> {
        let mut titles: Vec<_> = self
            .list(recover)
            .into_iter()
            .map(|run| (run.run_id, run.title))
            .collect();
        titles.sort();
        titles
    }

    fn list(&self, recover: bool) -> Vec<RunSummary> {
        let runs = list_runs_impl(self.runs.path(), listing_walk(), recover, &self.known).unwrap();
        // Whatever was kept, the answer is what a first look would give.
        let first = list_runs_impl(self.runs.path(), listing_walk(), false, &Known::default());
        let same = |runs: &[RunSummary]| {
            let mut rows: Vec<_> = runs
                .iter()
                .map(|run| serde_json::to_string(run).unwrap())
                .collect();
            rows.sort();
            rows
        };
        assert_eq!(same(&runs), same(&first.unwrap()));
        runs
    }

    /// Whether listing again uses what was already read for this run.
    fn reuses(&self, id: &str, recover: bool) -> bool {
        let row = || {
            self.known
                .rows(self.runs.path())
                .get(std::ffi::OsStr::new(id))
                .cloned()
        };
        let before = row();
        self.list(recover);
        matches!((before, row()), (Some(before), Some(after)) if Arc::ptr_eq(&before, &after))
    }
}

#[test]
fn only_a_changed_run_is_read_again() {
    let history = History::new();
    let first = saved(history.runs.path(), "first", "done");
    saved(history.runs.path(), "second", "done");
    history.list(true);
    assert!(history.reuses("first", true));
    assert!(history.reuses("second", true));
    // A plain listing can use rows recovery has already checked, not the
    // other way round.
    assert!(history.reuses("first", false));

    rename(&first, "Renamed");
    assert!(!history.reuses("first", true));
    assert!(history.reuses("second", true));
    assert_eq!(history.titles(true)[0].1, "Renamed");
    // Just written, so it is read each time until it has settled.
    assert!(!history.reuses("first", true));
    settle(&first);
    history.list(true);
    assert!(history.reuses("first", true));
}

#[test]
fn deleted_restored_and_copied_runs_show_at_once() {
    let history = History::new();
    let first = saved(history.runs.path(), "first", "done");
    saved(history.runs.path(), "second", "done");
    assert_eq!(history.titles(true).len(), 2);

    let trash = tempfile::tempdir().unwrap();
    let trashed = trash.path().join("first");
    fs::rename(&first, &trashed).unwrap();
    assert_eq!(history.titles(true).len(), 1);
    rename(&trashed, "Changed in Trash");
    settle(&trashed);
    fs::rename(&trashed, &first).unwrap();
    assert_eq!(history.titles(true)[0].1, "Changed in Trash");

    // A copy made outside the app keeps its files' times.
    let copy = history.runs.path().join("third");
    fs::create_dir(&copy).unwrap();
    for name in ["manifest.json", "report.json", "report.md"] {
        fs::copy(first.join(name), copy.join(name)).unwrap();
    }
    settle(&copy);
    assert_eq!(history.titles(true).len(), 3);
}

#[cfg(unix)]
#[test]
fn a_write_that_keeps_the_size_and_time_is_still_noticed() {
    use std::os::unix::fs::MetadataExt as _;
    let history = History::new();
    let run = saved(history.runs.path(), "first", "done");
    let path = run.join("manifest.json");
    let changed = || {
        let metadata = fs::metadata(&path).unwrap();
        (metadata.ctime(), metadata.ctime_nsec())
    };
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    let before = changed();
    history.list(true);
    let json = fs::read_to_string(&path).unwrap();
    // Linux takes the time of a change from a clock that moves only every few
    // milliseconds, so a write straight after the first can carry its time.
    while changed() == before {
        fs::write(&path, json.replace("First", "Other")).unwrap();
        set_time(&path, time);
    }
    assert_eq!(history.titles(true)[0].1, "Other");
}

#[test]
fn a_damaged_manifest_is_recovered_even_when_its_row_was_kept() {
    let history = History::new();
    let run = saved(history.runs.path(), "first", "done");
    history.list(true);
    assert!(history.reuses("first", true));
    fs::write(run.join("manifest.json"), "{ not json").unwrap();
    set_time(&run.join("manifest.json"), hour_ago());
    let listed = history.list(true);
    assert_ne!(listed[0].status, "done");
}

#[test]
fn files_beside_the_manifest_are_still_looked_at() {
    let history = History::new();
    let stopped = saved(history.runs.path(), "stopped", "partial");
    let done = saved(history.runs.path(), "done", "done");
    let resumable = |history: &History| {
        let runs = history.list(true);
        runs.iter()
            .find(|run| run.run_id == "stopped")
            .unwrap()
            .resumable
    };
    assert!(resumable(&history));
    assert!(history.reuses("stopped", true));

    // A reply that was saved but never listed is added when it turns up.
    let replies = done.join("artifacts/agent-responses");
    fs::create_dir_all(&replies).unwrap();
    fs::write(replies.join("late.md"), "Late reply").unwrap();
    history.list(true);
    let manifest = fs::read_to_string(done.join("manifest.json")).unwrap();
    assert!(manifest.contains("agent-responses/late.md"));

    // Recovery rebuilds a stopped run's missing report.
    fs::remove_file(stopped.join("report.json")).unwrap();
    assert!(resumable(&history));
    assert!(stopped.join("report.json").is_file());
    settle(&stopped);
    history.list(true);
    assert!(history.reuses("stopped", true));
    // Without its document it can't be resumed, though its manifest is the same.
    fs::remove_file(stopped.join(super::super::DOCUMENT_TEXT_PATH)).unwrap();
    assert!(!resumable(&history));
}
