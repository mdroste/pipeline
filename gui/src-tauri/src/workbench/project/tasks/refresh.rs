//! What a conversation's own copy holds, and bringing that same copy up to date
//! with the project folder before each message.
//!
//! The copy stays the one the conversation already has: a new one would start a
//! new ChatGPT thread. A file the edit left alone takes the folder's version,
//! and the edit's base with it, so the update never reads as a change of the
//! assistant's. A file both sides changed keeps the edit's version and is named.
//! A file whose size and times are those it had when it was last read is not
//! read again.
//! A name that differs only in case is the same file where the disk says so, and
//! the copy keeps the spelling it has.
//! Files land one at a time through the copy's own save records, and the edit's
//! record is saved last. If Pipeline stops in between, those records take the
//! files back before the copy is used again.
//! Callers hold the project lock. The project folder is only read.

use super::{application::changed, copies::task_root_path, saves, Checkpoint, LeftOut};
use crate::workbench::project::{
    blob, capture_budget, decode, err, files, hash, inventory::ONLINE_ONLY, listing_at, record,
    records::put_checked, root, scan_limited, FileEntry, MAX_FILE, MAX_FILES,
};
use crate::workbench::{
    research,
    store::{Store, WorkbenchError, WorkbenchResult},
};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};

impl LeftOut {
    fn new(path: impl Into<String>, reason: &str) -> Self {
        Self {
            path: path.into(),
            reason: reason.into(),
        }
    }
    pub(super) fn unreadable(path: impl Into<String>) -> Self {
        Self::new(path, "unreadable")
    }
    /// Whether this is `path`, or a folder it is in.
    pub(crate) fn covers(&self, path: &str) -> bool {
        path.strip_prefix(self.path.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

/// The files of a folder that a copy takes, by name and size, and those it
/// leaves out.
pub(in crate::workbench::project) struct Contents {
    pub files: Vec<FileEntry>,
    pub left_out: Vec<LeftOut>,
    /// The folder has more files than one copy may hold, so some aren't listed.
    pub incomplete: bool,
}

pub(in crate::workbench::project) fn contents(
    folder: &Path,
    ignored: &[String],
) -> WorkbenchResult<Contents> {
    let listing = listing_at(folder, ignored, false)?;
    let incomplete = scan_limited(&listing);
    let mut left_out = Vec::new();
    let mut files = Vec::new();
    for file in listing.files {
        match file.status.as_str() {
            "unsupported" => left_out.push(LeftOut::new(file.path, "link")),
            "unavailable" => left_out.push(LeftOut::unreadable(file.path)),
            ONLINE_ONLY => left_out.push(LeftOut::new(file.path, "online")),
            _ if file.size > MAX_FILE => left_out.push(LeftOut::new(file.path, "large")),
            _ => files.push(file),
        }
    }
    // The largest files give way, so a few of them can't push out the text.
    files.sort_by(|a, b| (a.size, &a.path).cmp(&(b.size, &b.path)));
    let mut total: u64 = files.iter().map(|file| file.size).sum();
    while total > capture_budget() {
        let Some(file) = files.pop() else { break };
        total -= file.size;
        left_out.push(LeftOut::new(file.path, "space"));
    }
    left_out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(Contents {
        files,
        left_out,
        incomplete,
    })
}

/// A file's content and executable bit, as a base, a proposal, the folder and
/// the copy each have it. `None` is no file.
type Version = Option<(String, bool)>;

fn recorded(file: Option<&FileEntry>) -> Version {
    file.and_then(|f| f.hash.clone().map(|hash| (hash, f.executable)))
}

/// The version of `path` in a folder, with its bytes.
fn read(safe: &files::SafeRoot, path: &str) -> WorkbenchResult<(Version, Vec<u8>)> {
    let Some(bytes) = safe.optional_read(path)? else {
        return Ok((None, Vec::new()));
    };
    let version = (hash(&bytes), safe.executable(path)?);
    Ok((Some(version), bytes))
}

/// Whether nothing but a folder is at `path`, or one of its folders is now a
/// file. Any other failure to read it leaves the question open.
fn gone(path: &Path) -> bool {
    match fs::symlink_metadata(path) {
        Ok(found) => found.is_dir(),
        Err(error) => matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory),
    }
}

/// The name of the file at `path` in `folder`, itself so spelled, when the disk
/// spells it another way, as after a rename that changed only its case on a Mac.
fn other_spelling(folder: &Path, path: &str) -> Option<String> {
    let actual = folder.join(path).canonicalize().ok()?;
    let actual = actual.strip_prefix(folder).ok()?;
    let parts: Option<Vec<_>> = actual.iter().map(|part| part.to_str()).collect();
    let actual = parts?.join("/");
    (actual != path).then_some(actual)
}

/// What the disk says about a file. On a Mac and Linux the time of its last
/// change of any kind is part of it, so a program that puts a file's modified
/// time back is still noticed.
type Stamp = (u64, SystemTime, [i64; 4]);

/// The stamp of the file at `path`, unless it changed so recently that another
/// change could leave the same one.
fn stamp(path: &Path) -> Option<Stamp> {
    let found = fs::symlink_metadata(path).ok()?;
    let modified = found.modified().ok()?;
    #[cfg(unix)]
    let (changed, more) = {
        use std::os::unix::fs::MetadataExt;
        let nanoseconds = u32::try_from(found.ctime_nsec()).ok()?;
        let since = Duration::new(u64::try_from(found.ctime()).ok()?, nanoseconds);
        let id = found.ino() as i64;
        let more = [
            id,
            i64::from(found.mode()),
            found.ctime(),
            found.ctime_nsec(),
        ];
        (SystemTime::UNIX_EPOCH + since, more)
    };
    #[cfg(not(unix))]
    let (changed, more) = (modified, [0; 4]);
    let settled = |time| {
        SystemTime::now()
            .duration_since(time)
            .is_ok_and(|age| age > Duration::from_secs(3))
    };
    (settled(modified) && settled(changed)).then_some((found.len(), modified, more))
}

/// The files of a copy's project folder as they were last read.
type Seen = HashMap<String, (Stamp, (String, bool))>;

/// By copy, while its files remain in the base and the copy is in use.
static SEEN: LazyLock<Mutex<HashMap<String, Seen>>> = LazyLock::new(Mutex::default);
/// Copies whose files are remembered at once.
const REMEMBERED: usize = 20;

fn seen() -> MutexGuard<'static, HashMap<String, Seen>> {
    SEEN.lock().unwrap_or_else(PoisonError::into_inner)
}

pub(super) fn forget(checkpoint_id: &str) {
    seen().remove(checkpoint_id);
}

// Only a cached version equal to the base can skip a read on the next
// refresh. A long-lived copy can see many generations of temporary files.
fn retain_current(read: &mut Seen, checkpoint: &Checkpoint) {
    read.retain(|path, (_, (hash, executable))| {
        checkpoint.base.get(path).is_some_and(|entry| {
            entry.hash.as_ref() == Some(hash) && entry.executable == *executable
        })
    });
    if read.len() > MAX_FILES {
        read.clear();
    }
}

/// One pass over a copy: its record as it will be saved, and what it holds.
struct Pass<'a> {
    store: &'a Store,
    ws: &'a str,
    checkpoint_id: &'a str,
    /// The project folder and the copy, as the disk spells them.
    source: &'a Path,
    task_root: &'a Path,
    folder: files::SafeRoot,
    copy: files::SafeRoot,
    c: Checkpoint,
    /// Until the first capture there is no proposal, and the base stands for it.
    captured: bool,
    total: u64,
    left_out: Vec<LeftOut>,
    newer: Vec<String>,
    seen: Seen,
}

impl Pass<'_> {
    fn held(&self) -> &std::collections::BTreeMap<String, FileEntry> {
        if self.captured {
            &self.c.proposed
        } else {
            &self.c.base
        }
    }

    fn file(&mut self, path: String) -> WorkbenchResult<()> {
        let base = recorded(self.c.base.get(&path));
        let stamp = stamp(&self.source.join(&path));
        // What was left out for space stays while the copy still has room.
        let out = self
            .left_out
            .iter()
            .find(|out| out.covers(&path) && out.reason != "space");
        let (theirs, bytes) = match out.map(|out| out.reason.as_str()) {
            // Not knowing is not the same as the file being gone.
            Some("unreadable" | "online") => return Ok(()),
            Some(_) => (None, Vec::new()),
            None if stamp
                .zip(base.clone())
                .is_some_and(|now| self.seen.get(&path) == Some(&now)) =>
            {
                return Ok(());
            }
            None => match read(&self.folder, &path) {
                Ok(found) => found,
                Err(_) if gone(&self.source.join(&path)) => (None, Vec::new()),
                Err(_) => {
                    if base.is_none() {
                        self.left_out.push(LeftOut::unreadable(path));
                    }
                    return Ok(());
                }
            },
        };
        if let Some(read) = stamp.zip(theirs.clone()) {
            self.seen.insert(path.clone(), read);
        }
        if theirs == base {
            return Ok(());
        }
        let Ok((mine, _)) = read(&self.copy, &path) else {
            self.newer.push(path);
            return Ok(());
        };
        // The copy already holds the folder's version when an earlier pass
        // stopped before its record was saved, or the edit made the same change.
        if mine == theirs {
            return self.take(path, theirs, &bytes);
        }
        if mine != base || recorded(self.held().get(&path)) != base {
            self.newer.push(path);
            return Ok(());
        }
        let before = self.held().get(&path).map_or(0, |file| file.size);
        // A capture reads twice what a new copy holds, so a file here can grow and
        // a new one fits, even in a copy that was full when it was made.
        let full = theirs.is_some()
            && (self.total.saturating_sub(before) + bytes.len() as u64 > 2 * capture_budget()
                || (base.is_none() && self.held().len() >= MAX_FILES));
        if full {
            self.left_out.push(LeftOut::new(path.clone(), "space"));
        }
        let theirs = theirs.filter(|_| !full);
        if mine != theirs {
            let placed = saves::update_in_copy(
                self.store,
                self.ws,
                self.checkpoint_id,
                &self.copy,
                &path,
                mine.as_ref(),
                theirs
                    .as_ref()
                    .map(|(_, executable)| (bytes.as_slice(), *executable)),
            )?;
            if !placed {
                self.newer.push(path);
                return Ok(());
            }
            if theirs.is_none() {
                self.remove_empty_folders(&path);
            }
        }
        self.take(path, theirs, &bytes)
    }

    /// Removes the folders a removed file was in, if they hold nothing now and
    /// the project has none of that name, so a file can take the name.
    fn remove_empty_folders(&self, path: &str) {
        for folder in Path::new(path).ancestors().skip(1) {
            if folder.as_os_str().is_empty()
                || self.source.join(folder).is_dir()
                || fs::remove_dir(self.task_root.join(folder)).is_err()
            {
                break;
            }
        }
    }

    /// Records that the edit starts from the folder's version of a file.
    fn take(&mut self, mut path: String, theirs: Version, bytes: &[u8]) -> WorkbenchResult<()> {
        // A capture finds a new file under the copy's own spelling of its folders.
        if theirs.is_some() && !self.c.base.contains_key(&path) {
            path = other_spelling(self.task_root, &path).unwrap_or(path);
        }
        let before = self.held().get(&path).map_or(0, |file| file.size);
        self.total = self.total.saturating_sub(before);
        let Some((_, executable)) = theirs else {
            self.c.base.remove(&path);
            self.c.proposed.remove(&path);
            return Ok(());
        };
        let file = FileEntry {
            path: path.clone(),
            hash: Some(blob(self.store, self.ws, bytes, self.checkpoint_id)?),
            size: bytes.len() as u64,
            status: "captured".into(),
            executable,
        };
        self.total += file.size;
        if self.captured {
            self.c.proposed.insert(path.clone(), file.clone());
        }
        self.c.base.insert(path, file);
        Ok(())
    }
}

// Ends the next update before its edit is saved, as if Pipeline stopped there.
#[cfg(test)]
thread_local! {
    pub(in crate::workbench::project) static STOP_BEFORE_SAVING: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

pub(in crate::workbench::project) fn refresh_copy(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    ignored: &[String],
) -> WorkbenchResult<()> {
    let r = record(store, ws, checkpoint_id, "checkpoint")?;
    let c: Checkpoint = decode(&r)?;
    if !["isolated", "review"].contains(&c.state.as_str()) {
        return Err(WorkbenchError::invalid(
            "Only an edit still open can be brought up to date",
        ));
    }
    let task_root = task_root_path(store, ws, checkpoint_id, &c)?;
    research::jobs::ensure_copy_free(ws, &task_root)?;
    let canonical = |path: PathBuf| path.canonicalize().unwrap_or(path);
    let source = canonical(root(store, ws)?);
    let task_root = canonical(task_root);
    let listing = contents(&source, ignored)?;
    let named: HashSet<&str> = listing
        .files
        .iter()
        .map(|file| file.path.as_str())
        .chain(listing.left_out.iter().map(|out| out.path.as_str()))
        .collect();
    let respelled: HashSet<String> = c
        .base
        .keys()
        .filter(|path| {
            !named.contains(path.as_str()) && !listing.left_out.iter().any(|out| out.covers(path))
        })
        .filter_map(|path| other_spelling(&source, path))
        .collect();
    // Files of the copy come first, so one that left the folder makes way for a
    // folder of its name.
    let mut paths: Vec<String> = c.base.keys().cloned().collect();
    let added = listing.files.into_iter().map(|file| file.path);
    paths.extend(added.filter(|path| !c.base.contains_key(path) && !respelled.contains(path)));
    let captured = c.state == "review" || !c.proposed.is_empty();
    let held = if captured { &c.proposed } else { &c.base };
    let mut pass = Pass {
        store,
        ws,
        checkpoint_id,
        source: &source,
        task_root: &task_root,
        folder: files::SafeRoot::open(&source)?,
        copy: files::SafeRoot::open(&task_root)?,
        captured,
        total: held.values().map(|file| file.size).sum(),
        left_out: listing.left_out,
        newer: Vec::new(),
        seen: seen().remove(checkpoint_id).unwrap_or_default(),
        c,
    };
    for path in paths {
        // A copy from an earlier build can list a file nothing here can read.
        if !path.split('/').any(files::reserved_component) {
            pass.file(path)?;
        }
    }
    #[cfg(test)]
    if STOP_BEFORE_SAVING.with(|stop| stop.replace(false)) {
        return Err(WorkbenchError::storage("The update stopped", "test"));
    }
    let Pass {
        mut c,
        mut left_out,
        mut newer,
        seen: mut read,
        ..
    } = pass;
    left_out.retain(|out| !c.base.contains_key(&out.path));
    left_out.sort_by(|a, b| a.path.cmp(&b.path));
    left_out.dedup();
    newer.sort();
    c.left_out = left_out;
    c.newer_in_folder = newer;
    if captured {
        c.state = if changed(&c).is_empty() {
            "isolated"
        } else {
            "review"
        }
        .into();
    }
    if serde_json::to_value(&c).map_err(err)? != r.body {
        put_checked(
            store,
            ws,
            checkpoint_id,
            "checkpoint",
            r.revision,
            &c,
            |tx| saves::forget_updates(tx, ws, checkpoint_id),
        )?;
    }
    retain_current(&mut read, &c);
    let mut copies = seen();
    if copies.len() >= REMEMBERED {
        copies.clear();
    }
    copies.insert(checkpoint_id.into(), read);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::project::test_support::{copy, fixture};

    #[test]
    fn refresh_keeps_only_the_current_generation_and_releases_retired_copies() {
        let f = fixture();
        fs::write(f.root.join("paper.tex"), "paper").unwrap();
        let c = copy(&f, &["paper.tex"]);
        let mut read = Seen::new();
        // Model settled timestamps without a delay or a filesystem-specific
        // change time. All paths and hashes come from real refresh passes.
        for n in 0..4 {
            if n > 0 {
                fs::remove_file(f.root.join(format!("generated-{}.tex", n - 1))).unwrap();
            }
            let path = format!("generated-{n}.tex");
            fs::write(f.root.join(&path), "table").unwrap();
            refresh_copy(&f.store, &f.ws, &c.id, &[]).unwrap();
            let checkpoint: Checkpoint =
                decode(&record(&f.store, &f.ws, &c.id, "checkpoint").unwrap()).unwrap();
            for (path, file) in &checkpoint.base {
                read.insert(
                    path.clone(),
                    (
                        (file.size, SystemTime::UNIX_EPOCH, [0; 4]),
                        recorded(Some(file)).unwrap(),
                    ),
                );
            }
            retain_current(&mut read, &checkpoint);
            assert_eq!(read.len(), 2);
            assert!(read.contains_key("paper.tex") && read.contains_key(&path));
        }
        seen().insert(c.id.clone(), read);
        super::super::copies::discard_copy(&f.store, &f.ws, &c.id).unwrap();
        assert!(!seen().contains_key(&c.id));
    }
}
