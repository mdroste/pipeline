//! Models Pipeline downloads: a queue that survives a restart, and a record of
//! which files are its own.
//!
//! Files go in the folder Hugging Face tools share, in its layout, so other
//! programs can use them and nothing is downloaded twice. That folder belongs
//! to everyone, so Pipeline removes only what its own record says it
//! downloaded, and copes when another program has removed a file first.
//!
//! A version is known by its file. Its label is what a person calls it, and can
//! change when the publisher adds another version that would share it.

use super::download::{check_room, fetch, partial, File, Handle, STOPPED};
use super::hub::{self, versions, versions::Piece, Version};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Waiting,
    Downloading,
    Paused,
    Failed,
    /// On this computer, checked against its published checksum.
    Done,
}

/// One version of a model that Pipeline downloaded or is downloading.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    /// `publisher/model`.
    pub model: String,
    pub label: String,
    pub revision: String,
    pub pieces: Vec<Piece>,
    pub state: State,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub problem: Option<String>,
    /// A newer copy the publisher has put out since.
    #[serde(default)]
    pub update: bool,
    #[serde(default)]
    pub job: String,
    // A planned piece is not evidence of ownership. Older records have none.
    #[serde(default)]
    owned: std::collections::BTreeMap<String, String>,
}

fn new_job() -> String {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).expect("download identity");
    crate::sha256::hex(bytes)
}
impl Item {
    pub fn bytes(&self) -> u64 {
        self.pieces.iter().map(|piece| piece.bytes).sum()
    }
    fn is(&self, model: &str, label: &str) -> bool {
        self.model == model && self.label == label
    }
    pub fn file(&self) -> String {
        versions::file(&self.pieces)
    }
}

/// The jobs that hold one version of a model: those with its file, or, when
/// the publisher has renamed the file, those with its label.
fn jobs_of(items: &[Item], model: &str, file: &str, label: &str) -> Vec<String> {
    let jobs = |which: &dyn Fn(&Item) -> bool| -> Vec<String> {
        let own = items.iter().filter(|item| item.model == model);
        own.filter(|item| which(item))
            .map(|item| item.job.clone())
            .collect()
    };
    let same_file = jobs(&|item| item.file() == file);
    if same_file.is_empty() {
        jobs(&|item| item.label == label)
    } else {
        same_file
    }
}

/// The version a label names: the one the publisher offers under it now, or
/// the one a download was recorded under it for.
pub fn version_named<'a>(versions: &'a [Version], model: &str, label: &str) -> Option<&'a Version> {
    versions
        .iter()
        .find(|version| version.label == label)
        .or_else(|| {
            let recorded = items(|list| {
                let own = list.iter().find(|item| item.is(model, label));
                own.map(Item::file)
            });
            let file = recorded.ok()??;
            versions.iter().find(|version| version.file() == file)
        })
}

/// An item with how far it is, for the screen.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    #[serde(flatten)]
    pub item: Item,
    pub bytes: u64,
    pub received: u64,
    pub cancelling: bool,
}

struct Running {
    lease: std::fs::File,
    job: String,
    cancelled: bool,
    /// Bytes of the pieces already finished.
    before: u64,
    handle: Handle,
}

static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn record() -> Option<PathBuf> {
    Some(super::engine::install::root()?.join("library.json"))
}

fn shared_root() -> Option<PathBuf> {
    #[cfg(test)]
    let place = super::engine::install::root().map(|root| root.join("hub"));
    #[cfg(not(test))]
    let place = super::discover::shared_folder();
    place
}

/// Only a download or repair should create the shared model cache.
fn shared() -> Result<PathBuf, String> {
    let place = shared_root().ok_or("Pipeline couldn’t find the Hugging Face folder.")?;
    std::fs::create_dir_all(&place)
        .map_err(|error| format!("Couldn’t create {}: {error}", place.display()))?;
    Ok(place)
}

/// The lock file survives replacement of library.json. Every writer reads the
/// latest committed rows under this lock, including background update checks.
fn lock_file(name: &str) -> Result<std::fs::File, String> {
    let root = super::engine::install::root().ok_or("Cannot locate the model library.")?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join(name))
        .map_err(|e| e.to_string())
}

fn items<T>(work: impl FnOnce(&mut Vec<Item>) -> T) -> Result<T, String> {
    let lock = lock_file("library.lock")?;
    lock.lock()
        .map_err(|e| format!("Could not lock the model library: {e}"))?;
    let path = record().ok_or("Cannot locate the model library.")?;
    let mut list: Vec<Item> = match std::fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map_err(|e| format!("Could not read the model library: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(format!("Could not open the model library: {e}")),
    };
    let before = list.clone();
    // Persist legacy identities on first read so later commands address the same job.
    for row in list.iter_mut().filter(|row| row.job.is_empty()) {
        row.job = new_job();
    }
    let result = work(&mut list);
    if list != before {
        let file = tempfile::NamedTempFile::new_in(path.parent().ok_or("Missing library folder")?)
            .map_err(|e| e.to_string())?;
        serde_json::to_writer_pretty(&file, &list).map_err(|e| e.to_string())?;
        crate::safety::persist_file(file, &path)
            .map_err(|e| format!("Could not save the model library: {e}"))?;
    }
    Ok(result)
}

/// The download owner holds this separate lease until its queue drains.
/// Observers can still read the library and merge unrelated updates.
fn lease() -> Result<Option<std::fs::File>, String> {
    let file = lock_file("downloads.lock")?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn own_queue() -> Result<std::fs::File, String> {
    lease()?.ok_or_else(|| {
        "Another Pipeline window or command is managing downloads. Wait for it to finish.".into()
    })
}

fn pause_abandoned(rows: &mut [Item]) {
    for row in rows {
        if matches!(row.state, State::Waiting | State::Downloading) {
            row.state = State::Paused;
        }
    }
}

fn present(root: &Path, item: &Item) -> bool {
    let folder = home(root, &item.model);
    let snapshots = folder.join("snapshots").join(&item.revision);
    !item.pieces.is_empty()
        && item.pieces.iter().all(|piece| {
            let intact = |p: PathBuf| {
                std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.len() == piece.bytes)
            };
            intact(snapshots.join(&piece.name)) && intact(folder.join("blobs").join(&piece.sha256))
        })
}

pub fn list() -> Result<Vec<Shown>, String> {
    let running = lock(&RUNNING);
    let cancelling = running
        .as_ref()
        .filter(|worker| worker.cancelled)
        .map(|worker| worker.job.clone());
    let now = running
        .as_ref()
        .map(|own| (own.job.clone(), own.before + own.handle.received()));
    let idle = if running.is_none() { lease()? } else { None };
    let root = shared_root();
    let rows = items(|list| {
        if idle.is_some() {
            pause_abandoned(list);
        }
        // A different, active download does not vouch for installed versions.
        for item in list.iter_mut().filter(|i| i.state == State::Done) {
            if root.as_deref().is_some_and(|root| !present(root, item)) {
                item.state = State::Failed;
                item.problem = Some(
                    "A model file is missing or incomplete. Resume to repair the download.".into(),
                );
            }
        }
        list.clone()
    })?;
    drop(idle);
    drop(running);
    Ok(rows
        .into_iter()
        .map(|item| {
            let received = match &now {
                Some((job, received)) if item.job == *job => *received,
                _ if item.state == State::Done => item.bytes(),
                _ => on_disk(&item),
            };
            Shown {
                cancelling: cancelling.as_ref() == Some(&item.job),
                bytes: item.bytes(),
                received,
                item,
            }
        })
        .collect())
}

fn on_disk(item: &Item) -> u64 {
    let Some(folder) = shared_root().map(|root| home(&root, &item.model)) else {
        return 0;
    };
    let size = |path: &Path| std::fs::metadata(path).map_or(0, |about| about.len());
    let kept = |piece: &Piece| {
        let blob = folder.join("blobs").join(&piece.sha256);
        size(&blob).max(size(&partial(&stage(&blob, item))))
    };
    item.pieces.iter().map(kept).sum()
}

/// Adds a version to the queue. Its files come from the publisher's own list
/// and never from the caller, so nothing else can be fetched or placed.
pub fn add(model: &str, revision: &str, version: &Version) -> Result<(), String> {
    let root = shared()?;
    change_queue(|list| {
        let jobs = jobs_of(list, model, &version.file(), &version.label);
        if jobs.is_empty() {
            refuse_same_name(list, model, version)?;
        }
        if let Some(pending) = list
            .iter_mut()
            .find(|item| jobs.contains(&item.job) && item.state != State::Done)
        {
            if pending.revision != revision {
                return Err("Another revision of this model is unfinished. Resume or cancel it in Downloads before installing this revision.".into());
            }
            if pending.state != State::Downloading {
                pending.state = State::Waiting;
                pending.problem = None;
            }
            return Ok(());
        }
        if let Some(existing) = list
            .iter_mut()
            .find(|item| jobs.contains(&item.job) && item.revision == revision)
        {
            if !present(&root, existing) {
                // Reuse this job and its receipts. The downloader verifies existing
                // blobs before repairing links and never claims someone else's file.
                existing.state = State::Waiting;
                existing.problem = None;
            }
        } else {
            list.push(Item {
                model: model.to_owned(),
                label: version.label.clone(),
                revision: revision.to_owned(),
                pieces: version.pieces.clone(),
                state: State::Waiting,
                problem: None,
                update: false,
                job: new_job(),
                owned: Default::default(),
            });
        }
        Ok(())
    })
}

/// A model is listed and chosen by its file's name without the folder, so the
/// second of two files with one name would arrive and never be seen.
fn refuse_same_name(list: &[Item], model: &str, version: &Version) -> Result<(), String> {
    fn name(pieces: &[Piece]) -> Option<&str> {
        pieces.first()?.name.rsplit('/').next()
    }
    let same = |item: &&Item| item.model == model && name(&item.pieces) == name(&version.pieces);
    match list.iter().find(same) {
        Some(other) => Err(format!(
            "This version’s file has the same name as the one in {0}, so Pipeline couldn’t tell them apart. Remove {0} first.",
            other.label
        )),
        None => Ok(()),
    }
}

pub fn resume(job: &str) -> Result<(), String> {
    change_queue(|list| {
        for item in list.iter_mut().filter(|item| item.job == job) {
            if matches!(item.state, State::Paused | State::Failed) {
                item.state = State::Waiting;
                item.problem = None;
            }
        }
        Ok(())
    })
}

pub fn pause(job: &str) -> Result<(), String> {
    let running = lock(&RUNNING);
    let _idle = running.is_none().then(own_queue).transpose()?;
    items(|list| {
        if let Some(item) = list
            .iter_mut()
            .find(|i| i.job == job && matches!(i.state, State::Waiting | State::Downloading))
        {
            item.state = State::Paused;
        }
    })?;
    if let Some(own) = running.as_ref().filter(|r| r.job == job) {
        own.handle.stop();
    }
    Ok(())
}

fn change_queue(change: impl FnOnce(&mut Vec<Item>) -> Result<(), String>) -> Result<(), String> {
    let mut running = lock(&RUNNING);
    let acquired = running.is_none().then(own_queue).transpose()?;
    items(|list| {
        if acquired.is_some() {
            pause_abandoned(list);
        }
        change(list)
    })??;
    if let Some(lease) = acquired {
        work(&mut running, lease)?;
    }
    Ok(())
}

/// Keep the same lease while handing the next waiting job to the worker.
fn work(running: &mut Option<Running>, lease: std::fs::File) -> Result<(), String> {
    let runtime = tokio::runtime::Handle::try_current().map_err(|e| e.to_string())?;
    let next = items(|list| {
        let item = list.iter_mut().find(|item| item.state == State::Waiting)?;
        item.state = State::Downloading;
        Some(item.clone())
    })?;
    let Some(item) = next else { return Ok(()) };
    let handle = Handle::default();
    *running = Some(Running {
        lease,
        job: item.job.clone(),
        cancelled: false,
        before: 0,
        handle: handle.clone(),
    });
    runtime.spawn(async move {
        let result = download(&item, &handle).await;
        if let Err(error) = complete_worker(&item, result) {
            eprintln!("Could not finish the model download: {error}");
        }
    });
    Ok(())
}

fn complete_worker(item: &Item, result: Result<(), String>) -> Result<(), String> {
    let mut running = lock(&RUNNING);
    let Some(worker) = running.take() else {
        return Ok(());
    };
    if worker.cancelled {
        forget(&item.job)?;
    } else {
        finish(item, result)?;
    }
    work(&mut running, worker.lease)
}

fn finish(done: &Item, result: Result<(), String>) -> Result<(), String> {
    let mut replaced = Vec::new();
    items(|list| {
        let Some(item) = list
            .iter_mut()
            .find(|item| item.job == done.job && item.state == State::Downloading)
        else {
            return; // Removed while it ran.
        };
        match result {
            Ok(()) => {
                item.state = State::Done;
                item.problem = None;
                // The copy this one updates goes only now that it is complete.
                let others: Vec<Item> = list
                    .iter()
                    .filter(|item| item.revision != done.revision && item.state == State::Done)
                    .cloned()
                    .collect();
                let older = jobs_of(&others, &done.model, &done.file(), &done.label);
                replaced = others;
                replaced.retain(|item| older.contains(&item.job));
                list.retain(|item| !older.contains(&item.job));
            }
            // Paused by the researcher, which already changed its state.
            Err(reason) if reason == STOPPED => item.state = State::Paused,
            Err(reason) => {
                item.state = State::Failed;
                item.problem = Some(reason);
            }
        }
    })?;
    for item in &replaced {
        delete(item)?;
    }
    Ok(())
}

async fn download(item: &Item, handle: &Handle) -> Result<(), String> {
    let root = shared()?;
    let folder = home(&root, &item.model);
    let token = token().unwrap_or_default();
    // All of it, before the first file: each file is checked again on its own,
    // which alone would fill the disk with parts of a model that can't fit.
    let missing = missing(&folder, item);
    if missing > 0 {
        check_room(&root, missing)?;
    }
    let mut before = 0;
    for piece in &item.pieces {
        if handle.is_stopped() {
            return Err(STOPPED.into());
        }
        {
            // Together, so the finished file is never counted twice.
            let mut running = lock(&RUNNING);
            handle.next_file();
            if let Some(own) = running.as_mut() {
                own.before = before;
            }
        }
        let blob = folder.join("blobs").join(&piece.sha256);
        let staged = stage(&blob, item);
        if std::fs::symlink_metadata(&blob).is_ok() {
            verify(&blob, piece, handle).await?;
        } else {
            let url = hub::file_address(&item.model, &item.revision, &piece.name);
            let file = File {
                url: &url,
                token: &token,
                bytes: piece.bytes,
                sha256: &piece.sha256,
                to: &staged,
            };
            fetch(&file, handle).await?;
            // Never overwrite another tool's concurrent download.
            let published = std::fs::hard_link(&staged, &blob);
            let _ = std::fs::remove_file(&staged);
            match published {
                Ok(()) => claim(item, &blob)?,
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                    verify(&blob, piece, handle).await?
                }
                Err(e) => return Err(e.to_string()),
            }
        }
        if handle.is_stopped() {
            return Err(STOPPED.into());
        }
        let link = folder
            .join("snapshots")
            .join(&item.revision)
            .join(&piece.name);
        if let Ok(meta) = std::fs::symlink_metadata(&link) {
            if meta.is_symlink() {
                if std::fs::canonicalize(&link).ok() != std::fs::canonicalize(&blob).ok() {
                    return Err("Another program owns this model path.".into());
                }
            } else {
                verify(&link, piece, handle).await?;
            }
        } else {
            place(&folder, &item.revision, piece, &blob)?;
            claim(item, &link)?;
        }
        before += piece.bytes;
    }
    // Other tools look here for the version to use. Theirs is left as it is.
    let named = folder.join("refs").join("main");
    if !named.exists() {
        let _ = std::fs::create_dir_all(folder.join("refs"));
        if let Ok(mut file) = std::fs::File::create_new(&named) {
            use std::io::Write as _;
            let _ = file.write_all(item.revision.as_bytes());
        }
    }
    Ok(())
}

/// Bytes still to come for the pieces that aren't in the shared folder yet.
fn missing(folder: &Path, item: &Item) -> u64 {
    let left = |piece: &Piece| {
        let blob = folder.join("blobs").join(&piece.sha256);
        if std::fs::symlink_metadata(&blob).is_ok() {
            return 0;
        }
        let part = std::fs::metadata(partial(&stage(&blob, item)));
        let have = part.map_or(0, |about| about.len());
        piece.bytes.saturating_sub(have)
    };
    item.pieces.iter().map(left).fold(0, u64::saturating_add)
}

fn home(root: &Path, model: &str) -> PathBuf {
    root.join(format!("models--{}", model.replace('/', "--")))
}

/// Prefer the installed revision even when a shared or legacy copy of an
/// earlier revision must stay on disk. A waiting update has no priority.
pub(super) fn installed_paths(root: &Path) -> std::collections::HashSet<PathBuf> {
    items(|list| {
        let mut paths = std::collections::HashSet::new();
        for item in list.iter().filter(|item| item.state == State::Done) {
            let version = home(root, &item.model)
                .join("snapshots")
                .join(&item.revision);
            paths.extend(item.pieces.iter().map(|piece| version.join(&piece.name)));
        }
        paths
    })
    .unwrap_or_else(|error| {
        eprintln!("Model preference unavailable: {error}");
        Default::default()
    })
}

/// Gives a stored file its name in the version's folder, as a link.
fn place(folder: &Path, revision: &str, piece: &Piece, blob: &Path) -> Result<(), String> {
    let link = folder.join("snapshots").join(revision).join(&piece.name);
    let problem = |error: std::io::Error| format!("Couldn’t finish the download: {error}");
    let parent = link.parent().ok_or("Nowhere to put the model.")?;
    std::fs::create_dir_all(parent).map_err(problem)?;
    #[cfg(unix)]
    {
        // Up from the version's folder, and from any folder in the file's name.
        let up = "../".repeat(2 + piece.name.matches('/').count());
        let _ = blob;
        std::os::unix::fs::symlink(format!("{up}blobs/{}", piece.sha256), &link).map_err(problem)
    }
    #[cfg(not(unix))]
    std::fs::hard_link(blob, &link)
        .or_else(|_| {
            let mut src = std::fs::File::open(blob)?;
            let mut dest = std::fs::File::create_new(&link)?;
            std::io::copy(&mut src, &mut dest).map(|_| ())
        })
        .map_err(problem)
}

// Use a job-private partial name even when the target blob is shared.
fn stage(blob: &Path, item: &Item) -> PathBuf {
    blob.with_extension(format!("pipeline-{}", item.job))
}

async fn verify(path: &Path, piece: &Piece, handle: &Handle) -> Result<(), String> {
    let path = path.to_owned();
    let stop = handle.clone();
    let expected = piece.bytes;
    let actual = crate::run_scope::blocking(move || -> Result<String, String> {
        use std::io::Read as _;
        let mut file = crate::safety::open_regular_file(&path).map_err(|e| e.to_string())?;
        if file.metadata().map_err(|e| e.to_string())?.len() != expected {
            return Err("An existing model file has a different size.".into());
        }
        let mut hash = crate::sha256::Hasher::new();
        let mut bytes = vec![0; 1024 * 1024];
        loop {
            if stop.is_stopped() {
                return Err(STOPPED.into());
            }
            let n = file.read(&mut bytes).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&bytes[..n]);
        }
        Ok(hash.hex())
    })
    .await?;
    if actual != piece.sha256 {
        return Err("An existing model file differs from the publisher’s checksum.".into());
    }
    Ok(())
}

fn stamp(path: &Path) -> Option<String> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    #[cfg(unix)]
    let identity = {
        use std::os::unix::fs::MetadataExt;
        (meta.dev(), meta.ino())
    };
    #[cfg(not(unix))]
    let identity = meta.created().ok()?;
    Some(format!(
        "{identity:?}-{:?}-{}",
        meta.modified().ok()?,
        meta.len()
    ))
}

fn claim(item: &Item, path: &Path) -> Result<(), String> {
    if let Some(stamp) = stamp(path) {
        items(|list| {
            if let Some(record) = list.iter_mut().find(|i| i.job == item.job) {
                record
                    .owned
                    .insert(path.to_string_lossy().into_owned(), stamp);
            }
        })?;
    }
    Ok(())
}

/// The CLI has only a label. Refuse ambiguous removals.
pub fn remove(model: &str, label: &str) -> Result<(), String> {
    let matches: Vec<_> = items(|list| {
        list.iter()
            .filter(|i| i.is(model, label))
            .map(|i| (i.job.clone(), i.state == State::Done))
            .collect()
    })?;
    let [(job, installed)] = matches.as_slice() else {
        return Err(
            "Choose a single installed model or cancel its pending update in Downloads.".into(),
        );
    };
    remove_job(job, *installed)
}

pub fn remove_job(job: &str, installed: bool) -> Result<(), String> {
    let mut running = lock(&RUNNING);
    let _idle = running.is_none().then(own_queue).transpose()?;
    if !items(|list| {
        list.iter()
            .any(|i| i.job == job && (i.state == State::Done) == installed)
    })? {
        return Err("This download changed. Refresh the list and try again.".into());
    }
    if let Some(worker) = running.as_mut().filter(|r| r.job == job) {
        worker.cancelled = true;
        worker.handle.stop();
    } else {
        forget(job)?;
    }
    Ok(())
}
fn forget(job: &str) -> Result<(), String> {
    let gone = items(|list| {
        list.iter()
            .position(|i| i.job == job)
            .map(|i| list.remove(i))
    })?;
    if let Some(item) = gone {
        delete(&item)?;
    }
    Ok(())
}

fn delete(item: &Item) -> Result<(), String> {
    let folder = home(&shared()?, &item.model);
    let version = folder.join("snapshots").join(&item.revision);
    let snapshots = folder.join("snapshots");
    for piece in &item.pieces {
        let link = version.join(&piece.name);
        let blob = folder.join("blobs").join(&piece.sha256);
        for path in [partial(&stage(&blob, item)), stage(&blob, item)] {
            let _ = std::fs::remove_file(path);
        }
        for path in [&link, &blob] {
            let key = path.to_string_lossy();
            let Some(expected) = item.owned.get(key.as_ref()) else {
                continue;
            };
            if stamp(path).as_ref() != Some(expected) {
                continue;
            }
            let shared = items(|list| {
                if let Some(next) = list.iter_mut().find(|next| {
                    next.model == item.model
                        && next.pieces.iter().any(|p| {
                            p.sha256 == piece.sha256
                                && (path == &blob
                                    || (next.revision == item.revision && piece.name == p.name))
                        })
                }) {
                    next.owned.insert(key.to_string(), expected.clone());
                    true
                } else {
                    false
                }
            })?;
            if !shared && (path == &link || !linked(&snapshots, &blob, 5)) {
                let _ = std::fs::remove_file(path);
            }
        }
    }
    Ok(())
}

/// An incomplete scan cannot establish that a shared blob is unused.
fn linked(folder: &Path, blob: &Path, depth: u32) -> bool {
    let (Ok(real), Ok(entries)) = (std::fs::canonicalize(blob), std::fs::read_dir(folder)) else {
        return true;
    };
    for entry in entries {
        let Ok(entry) = entry else {
            return true;
        };
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            return true;
        };
        if kind.is_dir() {
            if depth == 0 || linked(&path, blob, depth - 1) {
                return true;
            }
        } else if std::fs::canonicalize(path).map_or(true, |target| target == real) {
            return true;
        }
    }
    false
}

/// Asks the publisher about each finished download, and marks the ones with
/// newer files. Runs only when the researcher asks. A model that can't be
/// checked is named at the end and doesn't keep the others from being checked.
pub async fn look_for_updates() -> Result<(), String> {
    let token = token().unwrap_or_default();
    let mut models: Vec<String> = items(|list| {
        let done = list.iter().filter(|item| item.state == State::Done);
        done.map(|item| item.model.clone()).collect()
    })?;
    models.sort();
    models.dedup();
    let mut problems = Vec::new();
    for model in models {
        let page = match hub::page(&model, &token).await {
            Ok(page) => page,
            // The next model would get the same answer, perhaps after a wait.
            Err(reason) if [hub::UNREACHABLE, hub::TOO_MANY].contains(&reason.as_str()) => {
                problems.push(reason);
                break;
            }
            Err(reason) => {
                problems.push(format!("Couldn’t check {model}. {reason}"));
                continue;
            }
        };
        items(|list| {
            for item in list.iter_mut().filter(|item| item.model == model) {
                let file = item.file();
                let mut offered = page.versions.iter();
                let now = offered
                    .clone()
                    .find(|one| one.file() == file)
                    .or_else(|| offered.find(|one| one.label == item.label));
                item.update = now.is_some_and(|now| changed(&item.pieces, &now.pieces));
            }
        })?;
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join(" "))
    }
}

fn changed(own: &[Piece], now: &[Piece]) -> bool {
    let files = |pieces: &[Piece]| -> std::collections::BTreeSet<String> {
        pieces.iter().map(|piece| piece.sha256.clone()).collect()
    };
    files(own) != files(now)
}

fn token_file() -> Option<PathBuf> {
    Some(super::engine::install::root()?.join("huggingface-token"))
}

/// The read token for models whose publisher asks people to accept terms.
pub fn token() -> Option<String> {
    let stored = std::fs::read_to_string(token_file()?).ok()?;
    // Anything else would come back unchanged, as if it were a token.
    stored.starts_with("enc:").then_some(())?;
    let key = crate::device_key::load_or_create_key().ok()?;
    crate::device_key::decrypt_string(stored.trim(), &key).ok()
}

pub fn save_token(token: &str) -> Result<(), String> {
    let path = token_file().ok_or("Pipeline couldn’t find its data folder.")?;
    let token = token.trim();
    if token.is_empty() {
        let _ = std::fs::remove_file(path);
        return Ok(());
    }
    let plain = token.starts_with("hf_")
        && token.len() <= 200
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_');
    if !plain {
        return Err("A Hugging Face token starts with hf_. Copy it again from your account’s Access Tokens page.".into());
    }
    let key = crate::device_key::load_or_create_key()?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    crate::device_key::atomic_write(&path, &crate::device_key::encrypt_string(token, &key)?)
}

#[cfg(test)]
mod tests;
