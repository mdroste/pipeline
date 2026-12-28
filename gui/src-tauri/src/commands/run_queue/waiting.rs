//! A small record of the reviews still waiting their turn. The queue itself is
//! in memory, so quitting or a crash would drop them without a trace; the next
//! launch reads this record and offers to set each one up again.
//!
//! Every open Pipeline keeps a list of its own in `~/.pipeline/waiting-reviews/`
//! and holds the lock beside it. The operating system lets go of the lock even
//! after a crash, which tells a closed Pipeline's list from one still in use.
//!
//! A list says what to set up again and nothing more. Settings, run options,
//! notes, and credentials never go in it, and nothing here starts a review.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex, MutexGuard};

const FOLDER: &str = "waiting-reviews";
/// The extension of a list still being written.
const UNFINISHED: &str = "tmp";
/// The reader and writer share this ceiling, including for older pretty-printed lists.
const MAX_BYTES: u64 = 64 * 1024 * 1024;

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
}

/// A review that was waiting when its Pipeline closed.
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

/// Bring the list up to date after the queue changed. `waiting` is read under
/// the record's lock, so an older view of the queue never replaces a newer one.
pub(super) fn update(waiting: impl FnOnce() -> Vec<WaitingReview>) {
    let mut record = lock_record();
    if record.closing {
        return;
    }
    let waiting = waiting();
    // Most queue changes are progress in a running review.
    if waiting == record.saved {
        return;
    }
    let result = folder().and_then(|dir| record.save(&dir, waiting));
    if let Err(error) = result {
        eprintln!("Could not record the waiting reviews: {error}");
    }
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
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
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

fn read(path: &Path) -> Result<Vec<WaitingReview>, String> {
    let mut json = String::new();
    crate::safety::open_regular_file(path)?
        .take(MAX_BYTES + 1)
        .read_to_string(&mut json)
        .map_err(|e| e.to_string())?;
    if json.len() as u64 > MAX_BYTES {
        return Err("the list is too large".into());
    }
    serde_json::from_str(&json).map_err(|e| e.to_string())
}

/// A closed Pipeline's list, with its lock held while it is in use here.
struct ClosedList {
    path: PathBuf,
    lock: Option<fs::File>,
    waiting: Vec<WaitingReview>,
}

/// Leave unreadable lists in place. A later launch may be able to read them.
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
        Err(error) => (error.kind() == std::io::ErrorKind::NotFound).then_some(None),
    }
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
    for mut list in closed_lists(dir) {
        let before = list.waiting.len();
        list.waiting
            .retain(|review| keys.is_some_and(|keys| !keys.contains(&review.key)));
        if list.waiting.is_empty() {
            drop(list.lock);
            remove(&list.path);
        } else if list.waiting.len() < before {
            write(&list.path, &list.waiting)?;
        }
    }
    Ok(())
}

/// Reviews that were waiting when an earlier Pipeline closed.
#[tauri::command]
pub async fn list_left_reviews() -> Result<Vec<LeftReview>, String> {
    tokio::task::spawn_blocking(|| {
        let dir = folder()?;
        remove_unfinished(&dir);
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
    fn a_list_from_before_project_links_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let json = r#"[{"key":"old","title":"old.pdf","inputPath":"","queuedAt":1}]"#;
        fs::write(dir.path().join("list.json"), json).unwrap();
        assert_eq!(left(dir.path())[0].review.review_handoff_id, None);
    }
}
