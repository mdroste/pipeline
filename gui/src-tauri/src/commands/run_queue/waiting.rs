//! A small record of the reviews that no run folder holds yet: those waiting
//! their turn and those still reading their document. The queue itself is in
//! memory, so quitting or a crash would drop them without a trace; the next
//! launch reads this record and offers to set each one up again. A review
//! leaves the list once it has a folder, where Review history finds it.
//!
//! Every open Pipeline keeps a list of its own in `~/.pipeline/waiting-reviews/`
//! and holds the lock beside it. The operating system lets go of the lock even
//! after a crash, which tells a closed Pipeline's list from one still in use.
//!
//! A list says what to set up again and nothing more. Settings, run options,
//! notes, and credentials never go in it, and nothing here starts a review.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{ErrorKind, Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

const FOLDER: &str = "waiting-reviews";
/// The extension of a list still being written.
const UNFINISHED: &str = "tmp";
/// The reader and writer share this ceiling, including for older pretty-printed lists.
const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// How long a list that holds nothing readable is kept.
const KEEP_DAMAGED: Duration = Duration::from_secs(30 * 24 * 60 * 60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingReview {
    /// The review's key in the queue it waited in.
    pub key: String,
    pub title: String,
    pub input_path: String,
    /// How the input was to be read, such as `document` or `latex_project`.
    #[serde(default)]
    pub input_interpretation: Option<String>,
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub profile_name: String,
    pub queued_at: u64,
    /// The earlier review a re-run repeats.
    #[serde(default)]
    pub run_id: Option<String>,
    /// Ties a review started from a project to that project's document.
    #[serde(default)]
    pub review_handoff_id: Option<String>,
    /// It had started, but had no folder yet: it was still reading its
    /// document. Lists from before started reviews were kept lack this.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub started: bool,
}

/// A review that was on the list when its Pipeline closed.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LeftReview {
    #[serde(flatten)]
    review: WaitingReview,
    /// The document has been moved or deleted since.
    input_missing: bool,
}

/// This Pipeline's list. It has a file only while something waits.
#[derive(Default)]
struct Record {
    file: Option<(PathBuf, fs::File)>,
    saved: Vec<WaitingReview>,
    /// Pipeline is closing: what waits now is what the next launch offers.
    closing: bool,
}

static RECORD: LazyLock<Mutex<Record>> = LazyLock::new(Mutex::default);

fn lock_record() -> MutexGuard<'static, Record> {
    RECORD.lock().unwrap_or_else(|e| e.into_inner())
}

fn folder() -> Result<PathBuf, String> {
    Ok(crate::storage::local_root()?.join(FOLDER))
}

/// Admission and publication always take the record lock before the queue lock.
/// Persist the combined waiting list before exposing the new work. A concurrent
/// completion or cancellation will publish its smaller list under this same lock.
pub(super) fn admit(bus: crate::emit::EventBus, entries: Vec<super::Entry>) -> Result<(), String> {
    let mut record = lock_record();
    if record.closing {
        return Err("Pipeline is closing. Open it again to queue reviews.".into());
    }
    let mut rows = super::waiting_reviews(&super::lock_queue());
    rows.extend(super::waiting_rows(&entries));
    record.save(&folder()?, rows).map_err(|e| {
        format!("Could not queue reviews. The waiting list could not be saved: {e}")
    })?;
    let mut queue = super::lock_queue();
    queue.bus = Some(bus);
    queue.entries.extend(entries);
    Ok(())
}

/// Bring the list up to date after the queue changed.
pub(super) fn update() {
    follow_queue(&mut lock_record());
}

/// The queue is read under the record's lock, so an older view of it never
/// replaces a newer one. A list that could not be saved is tried again at the
/// next change.
fn follow_queue(record: &mut Record) {
    if record.closing {
        return;
    }
    let waiting = super::waiting_reviews(&super::lock_queue());
    // Most queue changes are progress in a running review.
    if waiting == record.saved {
        return;
    }
    let result = folder().and_then(|dir| record.save(&dir, waiting));
    if let Err(error) = result {
        eprintln!("Could not record the waiting reviews: {error}");
    }
}

/// Create the folder of the run in the current scope and take its review off
/// the list as one step. `create` also gives the scope its run ID. Once the
/// list was handed to the next launch, a review on it gets no folder: Review
/// history would show a review that the next launch also offers as unread.
pub(in crate::commands) fn leaving_for_folder<T>(
    create: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let mut record = lock_record();
    let owned = super::owns(&super::lock_queue(), &crate::run_scope::current());
    record.may_have_folder(owned)?;
    let created = create()?;
    follow_queue(&mut record);
    Ok(created)
}

/// Pipeline is closing. Keep the list as it stands while the queue empties.
pub(crate) fn keep_for_next_launch() {
    let mut record = lock_record();
    let rows = super::waiting_reviews(&super::lock_queue());
    if !record.closing && rows != record.saved {
        if let Err(error) = folder().and_then(|dir| record.save(&dir, rows)) {
            eprintln!("Could not save waiting reviews at shutdown: {error}");
        }
    }
    record.keep();
}

/// Whether the list was handed to the next launch, so nothing on it may start.
pub(super) fn closing() -> bool {
    lock_record().closing
}

/// Shutdown copies the waiting list with these same two locks in this order.
/// Hand the queue to the scheduler only while it is still open. The caller
/// releases it after selecting one row, before any publication or I/O.
pub(super) fn for_start() -> Option<MutexGuard<'static, super::Queue>> {
    let record = lock_record();
    (!record.closing).then(super::lock_queue)
}

impl Record {
    fn save(&mut self, dir: &Path, waiting: Vec<WaitingReview>) -> Result<(), String> {
        if waiting.is_empty() {
            if let Some((path, _)) = &self.file {
                match fs::remove_file(path) {
                    Ok(()) => {}
                    Err(e) if e.kind() == ErrorKind::NotFound => {}
                    Err(e) => return Err(e.to_string()),
                }
            }
            if let Some((path, lock)) = self.file.take() {
                drop(lock);
                let _ = fs::remove_file(path.with_extension("lock"));
            }
        } else if let Some((path, _)) = &self.file {
            write(path, &waiting)?;
        } else {
            let (path, lock) = claim(dir)?;
            if let Err(error) = write(&path, &waiting) {
                drop(lock);
                let _ = fs::remove_file(path.with_extension("lock"));
                return Err(error);
            }
            self.file = Some((path, lock));
        }
        self.saved = waiting;
        Ok(())
    }

    fn may_have_folder(&self, owned: bool) -> Result<(), String> {
        if self.closing && owned {
            return Err("Pipeline cancelled".into());
        }
        Ok(())
    }

    fn keep(&mut self) {
        self.closing = true;
        // A restart can look for the list before this process has ended.
        self.file = None;
    }
}

/// A new list's path, with its lock held.
fn claim(dir: &Path) -> Result<(PathBuf, fs::File), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = dir.join(format!("{}.json", super::next_run_key()));
    let lock = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path.with_extension("lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| e.to_string())?;
    Ok((path, lock))
}

fn write(path: &Path, waiting: &[WaitingReview]) -> Result<(), String> {
    let dir = path.parent().ok_or("the list has no folder")?;
    // Named after its list, so a crash here leaves a file whose owner is known.
    let list = path.file_stem().unwrap_or_default().to_string_lossy();
    let mut file = tempfile::Builder::new()
        .prefix(&format!("{list}."))
        .suffix(&format!(".{UNFINISHED}"))
        .tempfile_in(dir)
        .map_err(|e| e.to_string())?;
    write_rows(file.as_file_mut(), waiting, MAX_BYTES)?;
    crate::safety::persist_file(file, path).map_err(|e| e.to_string())?;
    Ok(())
}

/// A failed or oversized write only touches the temporary file.
fn write_rows(out: impl std::io::Write, rows: &[WaitingReview], limit: u64) -> Result<(), String> {
    let mut out = std::io::BufWriter::new(out);
    let mut left = limit;
    let mut write = |bytes: &[u8]| -> Result<(), String> {
        left = left
            .checked_sub(bytes.len() as u64)
            .ok_or("Too many waiting reviews. Try a smaller batch.")?;
        out.write_all(bytes).map_err(|e| e.to_string())
    };
    write(b"[")?;
    for (i, row) in rows.iter().enumerate() {
        if i != 0 {
            write(b",")?;
        }
        write(&serde_json::to_vec(row).map_err(|e| e.to_string())?)?;
    }
    write(b"]")?;
    out.flush().map_err(|e| e.to_string())
}

/// Clear what a crash left of a write: the unfinished copy and, when that was
/// the list's first write, its lock.
fn remove_unfinished(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for copy in entries.flatten().map(|entry| entry.path()) {
        let name = copy
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let Some((list, rest)) = name.split_once('.') else {
            continue;
        };
        if !rest.ends_with(UNFINISHED) {
            continue;
        }
        let list = dir.join(format!("{list}.json"));
        if let Some(lock) = closed(&list) {
            let _ = fs::remove_file(&copy);
            // Windows can't remove a file that is open.
            drop(lock);
            if !list.exists() {
                remove(&list);
            }
        }
    }
}

fn remove(path: &Path) {
    let _ = fs::remove_file(path);
    let _ = fs::remove_file(path.with_extension("lock"));
}

/// `InvalidData` when the file was read but holds no list this Pipeline knows.
fn read(path: &Path) -> std::io::Result<Vec<WaitingReview>> {
    let mut json = String::new();
    crate::safety::open_regular_file(path)
        .map_err(std::io::Error::other)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut json)?;
    if json.len() as u64 > MAX_BYTES {
        return Err(std::io::Error::new(
            ErrorKind::InvalidData,
            "the list is too large",
        ));
    }
    serde_json::from_str(&json).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))
}

/// A closed Pipeline's list, with its lock held while it is in use here.
struct ClosedList {
    path: PathBuf,
    lock: Option<fs::File>,
    waiting: Vec<WaitingReview>,
}

impl ClosedList {
    fn forget(mut self, gone: impl Fn(&WaitingReview) -> bool) -> Result<(), String> {
        let before = self.waiting.len();
        self.waiting.retain(|review| !gone(review));
        if self.waiting.is_empty() {
            drop(self.lock);
            remove(&self.path);
        } else if self.waiting.len() < before {
            write(&self.path, &self.waiting)?;
        }
        Ok(())
    }
}

fn modified(path: &Path) -> std::io::Result<SystemTime> {
    fs::metadata(path)?.modified()
}

/// Leave an unreadable list in place, since a later launch may be able to read
/// it. One whose contents still make no sense after a month never will.
fn closed_lists(dir: &Path) -> Vec<ClosedList> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|kind| kind == "json"))
        .filter_map(|path| {
            let lock = closed(&path)?;
            match read(&path) {
                Ok(waiting) => Some(ClosedList {
                    path,
                    lock,
                    waiting,
                }),
                Err(error) => {
                    eprintln!("Could not read a list of waiting reviews: {error}");
                    let old = modified(&path)
                        .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > KEEP_DAMAGED));
                    if error.kind() == ErrorKind::InvalidData && old {
                        drop(lock);
                        remove(&path);
                    }
                    None
                }
            }
        })
        .collect()
}

/// The lock of a list whose Pipeline has ended: `Some(None)` when its lock file
/// is gone. Anything but a clear answer counts as still open, and returns
/// `None`: that Pipeline's own next launch will offer the list.
fn closed(path: &Path) -> Option<Option<fs::File>> {
    match fs::OpenOptions::new()
        .write(true)
        .open(path.with_extension("lock"))
    {
        Ok(lock) => lock.try_lock().is_ok().then_some(Some(lock)),
        Err(error) => (error.kind() == ErrorKind::NotFound).then_some(None),
    }
}

/// What tells a review in Review history apart from one on a list.
struct SavedRun {
    input_path: String,
    profile_name: String,
    created: SystemTime,
}

fn saved_runs() -> Result<Vec<SavedRun>, String> {
    let runs = crate::runs::list_runs()?.into_iter();
    Ok(runs
        .filter_map(|run| {
            let created = chrono::DateTime::parse_from_rfc3339(&run.created).ok()?;
            Some(SavedRun {
                input_path: run.input_path,
                profile_name: run.profile_name,
                created: created.into(),
            })
        })
        .collect())
}

/// The listed reviews that Review history has. A folder and its list are two
/// files, so a crash between the two writes, or a list that could not be
/// written, leaves a review in both. Its folder is then newer than the list.
fn in_history(waiting: &[WaitingReview], listed: SystemTime, history: &[SavedRun]) -> Vec<String> {
    let mut keys: Vec<String> = Vec::new();
    for run in history.iter().filter(|run| run.created >= listed) {
        // One document can be on the list twice, and one folder is one review:
        // the one that had started, or else the first in line.
        let review = waiting
            .iter()
            .filter(|review| !keys.contains(&review.key))
            .filter(|review| {
                run.input_path == review.input_path && run.profile_name == review.profile_name
            })
            .min_by_key(|review| !review.started);
        if let Some(review) = review {
            keys.push(review.key.clone());
        }
    }
    keys
}

/// Take the reviews that Review history already has off the lists.
fn forget_saved(
    dir: &Path,
    history: impl FnOnce() -> Result<Vec<SavedRun>, String>,
) -> Result<(), String> {
    // Most launches find no list, and need not read the history for one.
    if closed_lists(dir).is_empty() {
        return Ok(());
    }
    // Read before the lists are locked again: a long history takes a while.
    let history = history()?;
    for list in closed_lists(dir) {
        if let Ok(listed) = modified(&list.path) {
            let saved = in_history(&list.waiting, listed, &history);
            list.forget(|review| saved.contains(&review.key))?;
        }
    }
    Ok(())
}

fn left(dir: &Path) -> Vec<LeftReview> {
    let mut left: Vec<LeftReview> = closed_lists(dir)
        .into_iter()
        .flat_map(|list| list.waiting)
        .map(|review| LeftReview {
            input_missing: !review.input_path.is_empty()
                && matches!(Path::new(&review.input_path).try_exists(), Ok(false)),
            review,
        })
        .collect();
    left.sort_by(|a, b| {
        (a.review.queued_at, &a.review.key).cmp(&(b.review.queued_at, &b.review.key))
    });
    left
}

fn dismiss(dir: &Path, keys: Option<&[String]>) -> Result<(), String> {
    for list in closed_lists(dir) {
        list.forget(|review| keys.is_none_or(|keys| keys.contains(&review.key)))?;
    }
    Ok(())
}

/// Reviews that were waiting, or still reading, when an earlier Pipeline closed.
#[tauri::command]
pub async fn list_left_reviews() -> Result<Vec<LeftReview>, String> {
    tokio::task::spawn_blocking(|| {
        let dir = folder()?;
        remove_unfinished(&dir);
        if let Err(error) = forget_saved(&dir, saved_runs) {
            eprintln!("Could not compare the reviews left waiting with Review history: {error}");
        }
        Ok(left(&dir))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Forget some of those reviews, or, without keys, all of them.
#[tauri::command]
pub async fn dismiss_left_reviews(keys: Option<Vec<String>>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || dismiss(&folder()?, keys.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::super::{lock_queue, tests::finished, waiting_rows, QueuedRunStatus};
    use super::*;

    fn review(key: &str, queued_at: u64) -> WaitingReview {
        WaitingReview {
            key: key.into(),
            title: format!("{key}.pdf"),
            input_path: String::new(),
            input_interpretation: Some("document".into()),
            profile_id: "auto-paper-review".into(),
            profile_name: "Paper Review".into(),
            queued_at,
            run_id: None,
            review_handoff_id: None,
            started: false,
        }
    }

    fn keys(dir: &Path) -> Vec<String> {
        left(dir).into_iter().map(|left| left.review.key).collect()
    }

    fn files(dir: &Path) -> usize {
        fs::read_dir(dir).map_or(0, Iterator::count)
    }

    #[test]
    fn a_closed_pipeline_leaves_its_waiting_reviews_and_an_open_one_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().join(FOLDER);
        let mut first = Record::default();
        first
            .save(&dir, vec![review("b", 2), review("a", 1)])
            .unwrap();
        let mut second = Record::default();
        second.save(&dir, vec![review("c", 3)]).unwrap();
        assert!(keys(&dir).is_empty(), "both are still open");
        // A crash drops the handle and nothing else.
        drop(first);
        assert_eq!(keys(&dir), ["a", "b"]);
        // The other Pipeline's list is not touched by dismissing these.
        dismiss(&dir, None).unwrap();
        drop(second);
        assert_eq!(keys(&dir), ["c"]);
    }

    #[test]
    fn started_and_removed_reviews_leave_the_list_and_an_empty_queue_leaves_no_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut record = Record::default();
        record
            .save(dir.path(), vec![review("a", 1), review("b", 2)])
            .unwrap();
        record.save(dir.path(), vec![review("b", 2)]).unwrap();
        drop(record);
        assert_eq!(keys(dir.path()), ["b"]);
        dismiss(dir.path(), None).unwrap();

        let mut record = Record::default();
        record.save(dir.path(), vec![review("a", 1)]).unwrap();
        record.save(dir.path(), Vec::new()).unwrap();
        assert_eq!(files(dir.path()), 0);
    }

    #[test]
    fn closing_keeps_the_list_and_hands_it_over_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut record = Record::default();
        record.save(dir.path(), vec![review("a", 1)]).unwrap();
        record.keep();
        assert!(record.closing);
        // The process is still ending when the restarted one looks.
        assert_eq!(keys(dir.path()), ["a"]);
    }

    #[test]
    fn a_review_still_reading_when_pipeline_closes_is_offered_and_gets_no_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut reading = finished("reading", 1, false);
        reading.info.status = QueuedRunStatus::Running;
        reading.run = Some(crate::run_scope::ActiveScope::begin("reading-at-close"));
        let mut record = Record::default();
        record.may_have_folder(true).unwrap();
        record
            .save(dir.path(), waiting_rows(std::slice::from_ref(&reading)))
            .unwrap();
        record.keep();
        let left = left(dir.path());
        assert_eq!(left.len(), 1);
        assert_eq!(left[0].review.key, "reading");
        assert!(left[0].review.started);
        // Its text can still arrive before its worker is stopped.
        assert!(record.may_have_folder(true).is_err());
        record.may_have_folder(false).unwrap();
    }

    #[test]
    fn a_started_review_leaves_the_list_as_its_folder_is_created() {
        let key = "leaves-with-its-folder";
        let mut entry = finished(key, 1, false);
        entry.info.status = QueuedRunStatus::Running;
        let run = crate::run_scope::ActiveScope::begin(key);
        let scope = run.scope().clone();
        entry.run = Some(run);
        lock_queue().entries.push(entry);
        update();
        let listed = || lock_record().saved.iter().any(|review| review.key == key);
        assert!(listed(), "nothing else records a review that is reading");

        let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let created = crate::run_scope::enter_blocking(scope.clone(), || {
            crate::commands::create_run_workspace(
                &bus,
                "0123456789abcdef",
                Default::default(),
                None,
            )
        });
        assert!(scope.run_id().is_some());
        assert!(!listed(), "Review history has it from here on");
        let (writer, _) = created.unwrap();
        let folder = writer.dir().to_path_buf();
        drop(writer);
        let _ = fs::remove_dir_all(folder);
        lock_queue().entries.retain(|entry| entry.info.key != key);
        update();
    }

    #[test]
    fn a_review_that_history_already_has_is_not_offered() {
        let dir = tempfile::tempdir().unwrap();
        let of = |key: &str, started: bool| {
            let mut review = review(key, 1);
            review.input_path = format!("/papers/{key}.pdf");
            review.started = started;
            review
        };
        let mut record = Record::default();
        record
            .save(
                dir.path(),
                vec![of("saved", true), of("reading", true), of("waiting", false)],
            )
            .unwrap();
        let listed = modified(&record.file.as_ref().unwrap().0).unwrap();
        drop(record);
        let run = |key: &str, created: SystemTime| SavedRun {
            input_path: format!("/papers/{key}.pdf"),
            profile_name: "Paper Review".into(),
            created,
        };
        let second = Duration::from_secs(1);
        let history = vec![
            run("saved", listed + second),
            // An earlier review of the same document says nothing about this one.
            run("reading", listed - second),
        ];
        forget_saved(dir.path(), || Ok(history)).unwrap();
        assert_eq!(keys(dir.path()), ["reading", "waiting"]);
        // Without a list there is no reason to read the history.
        dismiss(dir.path(), None).unwrap();
        forget_saved(dir.path(), || panic!("the history was read")).unwrap();
    }

    #[test]
    fn one_folder_accounts_for_one_of_two_reviews_of_a_document() {
        let listed = SystemTime::now();
        let run = || SavedRun {
            input_path: String::new(),
            profile_name: "Paper Review".into(),
            created: listed + Duration::from_secs(1),
        };
        let mut started = review("started", 2);
        started.started = true;
        let waiting = [review("first", 1), started, review("last", 3)];
        assert_eq!(in_history(&waiting, listed, &[run()]), ["started"]);
        assert_eq!(
            in_history(&waiting, listed, &[run(), run()]),
            ["started", "first"]
        );
        let four = [run(), run(), run(), run()];
        assert_eq!(in_history(&waiting, listed, &four).len(), 3);
    }

    #[test]
    fn a_damaged_list_is_cleared_after_a_month() {
        let dir = tempfile::tempdir().unwrap();
        let damaged = dir.path().join("damaged.json");
        fs::write(&damaged, "[{\"key\":").unwrap();
        assert!(keys(dir.path()).is_empty());
        assert!(damaged.exists());
        let age = |by: Duration| {
            fs::File::options()
                .write(true)
                .open(&damaged)
                .unwrap()
                .set_modified(SystemTime::now() - by)
                .unwrap();
        };
        age(KEEP_DAMAGED - Duration::from_secs(60));
        assert!(keys(dir.path()).is_empty());
        assert!(damaged.exists());
        age(KEEP_DAMAGED + Duration::from_secs(60));
        assert!(keys(dir.path()).is_empty());
        assert!(!damaged.exists());
    }

    #[test]
    fn dismissing_some_reviews_keeps_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let mut record = Record::default();
        record
            .save(dir.path(), vec![review("a", 1), review("b", 2)])
            .unwrap();
        drop(record);
        dismiss(dir.path(), Some(&["a".into(), "gone".into()])).unwrap();
        assert_eq!(keys(dir.path()), ["b"]);
        dismiss(dir.path(), Some(&["b".into()])).unwrap();
        assert_eq!(files(dir.path()), 0);
    }

    #[test]
    fn damaged_lists_survive_and_missing_documents_are_named() {
        let dir = tempfile::tempdir().unwrap();
        assert!(keys(&dir.path().join("never-created")).is_empty());
        fs::write(dir.path().join("damaged.json"), "[{\"key\":").unwrap();
        let paper = dir.path().join("paper.pdf");
        fs::write(&paper, "x").unwrap();
        let mut here = review("here", 1);
        here.input_path = paper.to_string_lossy().into_owned();
        let mut moved = review("moved", 2);
        moved.input_path = dir.path().join("moved.pdf").to_string_lossy().into_owned();
        let mut record = Record::default();
        record
            .save(dir.path(), vec![here, moved, review("no input", 3)])
            .unwrap();
        drop(record);
        let missing: Vec<bool> = left(dir.path())
            .iter()
            .map(|left| left.input_missing)
            .collect();
        assert_eq!(missing, [false, true, false]);
        assert!(dir.path().join("damaged.json").exists());
    }

    #[test]
    fn an_unfinished_write_is_cleared_once_its_pipeline_has_ended() {
        let dir = tempfile::tempdir().unwrap();
        let unfinished = |list: &Path| {
            let copy = list.with_extension("a1b2c3.tmp");
            fs::write(&copy, "[").unwrap();
            copy
        };
        let mut open = Record::default();
        open.save(dir.path(), vec![review("a", 1)]).unwrap();
        let in_use = unfinished(&open.file.as_ref().unwrap().0);
        // A crash in a list's first write leaves its lock and no list.
        let (first, lock) = claim(dir.path()).unwrap();
        let abandoned = unfinished(&first);
        drop(lock);
        remove_unfinished(dir.path());
        assert!(in_use.exists(), "an open Pipeline may still be writing it");
        assert!(!abandoned.exists());
        assert!(!first.with_extension("lock").exists());
        drop(open);
        remove_unfinished(dir.path());
        assert!(!in_use.exists());
        assert_eq!(keys(dir.path()), ["a"]);
        dismiss(dir.path(), None).unwrap();
        assert_eq!(files(dir.path()), 0);
    }

    #[test]
    fn large_waiting_lists_round_trip_and_the_writer_checks_the_exact_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let mut record = Record::default();
        let rows: Vec<_> = (0..15_000)
            .map(|n| {
                let mut r = review(&format!("review-{n}"), n);
                r.input_path = format!("/papers/{}/paper-{n}.tex", "a".repeat(150));
                r
            })
            .collect();
        record.save(dir.path(), rows.clone()).unwrap();
        let path = record.file.as_ref().unwrap().0.clone();
        assert!(path.metadata().unwrap().len() > 4 * 1024 * 1024);
        drop(record);
        assert_eq!(read(&path).unwrap(), rows);
        let data = &rows[..2];
        let length = serde_json::to_vec(data).unwrap().len() as u64;
        assert!(write_rows(Vec::new(), data, length - 1).is_err());
        write_rows(Vec::new(), data, length).unwrap();
        write_rows(Vec::new(), data, length + 1).unwrap();
    }

    #[test]
    fn failed_commit_is_retried_and_unreadable_lists_can_recover() {
        let dir = tempfile::tempdir().unwrap();
        let blocked = dir.path().join("blocked");
        fs::write(&blocked, "no directory").unwrap();
        let mut record = Record::default();
        let rows = vec![review("again", 1)];
        assert!(record.save(&blocked, rows.clone()).is_err());
        assert!(record.saved.is_empty());
        record.save(dir.path(), rows.clone()).unwrap();
        let path = record.file.as_ref().unwrap().0.clone();
        drop(record);
        fs::write(&path, "[").unwrap();
        assert!(left(dir.path()).is_empty());
        assert!(path.is_file());
        write(&path, &rows).unwrap();
        assert_eq!(keys(dir.path()), ["again"]);
    }

    #[test]
    fn a_list_from_before_project_links_and_started_reviews_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let json = r#"[{"key":"old","title":"old.pdf","inputPath":"","queuedAt":1}]"#;
        fs::write(dir.path().join("list.json"), json).unwrap();
        let left = left(dir.path());
        assert_eq!(left[0].review.review_handoff_id, None);
        assert!(!left[0].review.started);
    }
}
