//! Models Pipeline downloads: a queue that survives a restart, and a record of
//! which files are its own.
//!
//! Files go in the folder Hugging Face tools share, in its layout, so other
//! programs can use them and nothing is downloaded twice. That folder belongs
//! to everyone, so Pipeline removes only what its own record says it
//! downloaded, and copes when another program has removed a file first.

use super::download::{fetch, partial, File, Handle, STOPPED};
use super::hub::{self, versions::Piece, Version};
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
}

impl Item {
    pub fn bytes(&self) -> u64 {
        self.pieces.iter().map(|piece| piece.bytes).sum()
    }
    fn is(&self, model: &str, label: &str) -> bool {
        self.model == model && self.label == label
    }
}

/// An item with how far it is, for the screen.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shown {
    #[serde(flatten)]
    pub item: Item,
    pub bytes: u64,
    pub received: u64,
}

struct Running {
    model: String,
    label: String,
    /// Bytes of the pieces already finished.
    before: u64,
    handle: Handle,
}

static ITEMS: Mutex<Option<Vec<Item>>> = Mutex::new(None);
static RUNNING: Mutex<Option<Running>> = Mutex::new(None);

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|e| e.into_inner())
}

fn record() -> Option<PathBuf> {
    Some(super::engine::install::root()?.join("library.json"))
}

/// The shared folder, which is made if no program has yet.
fn shared() -> Result<PathBuf, String> {
    #[cfg(test)]
    let place = super::engine::install::root().map(|root| root.join("hub"));
    #[cfg(not(test))]
    let place = super::discover::shared_folder();
    let place = place.ok_or("Pipeline couldn’t find the Hugging Face folder.")?;
    std::fs::create_dir_all(&place)
        .map_err(|error| format!("Couldn’t create {}: {error}", place.display()))?;
    Ok(place)
}

/// Reads the record once. A download the last session didn't finish is paused,
/// so nothing large starts without being asked for.
fn items<T>(work: impl FnOnce(&mut Vec<Item>) -> T) -> T {
    let mut items = lock(&ITEMS);
    let list = items.get_or_insert_with(|| {
        let saved = record().and_then(|path| std::fs::read(path).ok());
        let saved = saved.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        let mut list: Vec<Item> = saved.unwrap_or_default();
        for item in &mut list {
            if matches!(item.state, State::Waiting | State::Downloading) {
                item.state = State::Paused;
            }
        }
        list
    });
    let before = list.clone();
    let result = work(list);
    if *list != before {
        save(list);
    }
    result
}

fn save(list: &[Item]) {
    let Some(path) = record() else { return };
    let _ = (|| {
        let folder = path.parent()?;
        std::fs::create_dir_all(folder).ok()?;
        let file = tempfile::NamedTempFile::new_in(folder).ok()?;
        serde_json::to_writer_pretty(&file, list).ok()?;
        crate::safety::persist_file(file, path).ok()
    })();
}

pub fn list() -> Vec<Shown> {
    let running = lock(&RUNNING);
    let now = running.as_ref().map(|own| {
        (
            own.model.clone(),
            own.label.clone(),
            own.before + own.handle.received(),
        )
    });
    drop(running);
    items(|list| list.clone())
        .into_iter()
        .map(|item| {
            let received = match &now {
                Some((model, label, received)) if item.is(model, label) => *received,
                _ if item.state == State::Done => item.bytes(),
                _ => on_disk(&item),
            };
            Shown {
                bytes: item.bytes(),
                received,
                item,
            }
        })
        .collect()
}

fn on_disk(item: &Item) -> u64 {
    let Ok(folder) = shared().map(|root| home(&root, &item.model)) else {
        return 0;
    };
    let size = |path: &Path| std::fs::metadata(path).map_or(0, |about| about.len());
    let kept = |piece: &Piece| {
        let blob = folder.join("blobs").join(&piece.sha256);
        size(&blob).max(size(&partial(&blob)))
    };
    item.pieces.iter().map(kept).sum()
}

/// Adds a version to the queue. Its files come from the publisher's own list
/// and never from the caller, so nothing else can be fetched or placed.
pub fn add(model: &str, revision: &str, version: &Version) {
    items(|list| {
        list.retain(|item| !(item.is(model, &version.label) && item.state != State::Done));
        let already = list
            .iter()
            .any(|item| item.is(model, &version.label) && item.revision == revision);
        if !already {
            list.push(Item {
                model: model.to_owned(),
                label: version.label.clone(),
                revision: revision.to_owned(),
                pieces: version.pieces.clone(),
                state: State::Waiting,
                problem: None,
                update: false,
            });
        }
    });
    work();
}

pub fn resume(model: &str, label: &str) {
    items(|list| {
        for item in list.iter_mut().filter(|item| item.is(model, label)) {
            if matches!(item.state, State::Paused | State::Failed) {
                item.state = State::Waiting;
                item.problem = None;
            }
        }
    });
    work();
}

pub fn pause(model: &str, label: &str) {
    items(|list| {
        for item in list.iter_mut().filter(|item| item.is(model, label)) {
            if matches!(item.state, State::Waiting | State::Downloading) {
                item.state = State::Paused;
            }
        }
    });
    stop_running(model, label);
}

fn stop_running(model: &str, label: &str) {
    if let Some(own) = lock(&RUNNING).as_ref() {
        if own.model == model && own.label == label {
            own.handle.stop();
        }
    }
}

/// Works through the queue, one download at a time.
fn work() {
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return;
    };
    let mut running = lock(&RUNNING);
    if running.is_some() {
        return;
    }
    let next = items(|list| {
        let item = list.iter_mut().find(|item| item.state == State::Waiting)?;
        item.state = State::Downloading;
        Some(item.clone())
    });
    let Some(item) = next else { return };
    let handle = Handle::default();
    *running = Some(Running {
        model: item.model.clone(),
        label: item.label.clone(),
        before: 0,
        handle: handle.clone(),
    });
    drop(running);
    runtime.spawn(async move {
        let result = download(&item, &handle).await;
        *lock(&RUNNING) = None;
        finish(&item, result);
        work();
    });
}

fn finish(done: &Item, result: Result<(), String>) {
    let mut replaced = Vec::new();
    items(|list| {
        let Some(item) = list
            .iter_mut()
            .find(|item| item.is(&done.model, &done.label) && item.revision == done.revision)
        else {
            return; // Removed while it ran.
        };
        match result {
            Ok(()) => {
                item.state = State::Done;
                item.problem = None;
                // The copy this one updates goes only now that it is complete.
                let older = |item: &Item| {
                    item.is(&done.model, &done.label)
                        && item.revision != done.revision
                        && item.state == State::Done
                };
                replaced = list.iter().filter(|item| older(item)).cloned().collect();
                list.retain(|item| !older(item));
            }
            // Paused by the researcher, which already changed its state.
            Err(reason) if reason == STOPPED => item.state = State::Paused,
            Err(reason) => {
                item.state = State::Failed;
                item.problem = Some(reason);
            }
        }
    });
    for item in &replaced {
        delete(item);
    }
}

async fn download(item: &Item, handle: &Handle) -> Result<(), String> {
    let root = shared()?;
    let folder = home(&root, &item.model);
    let token = token().unwrap_or_default();
    let mut before = 0;
    for piece in &item.pieces {
        if let Some(own) = lock(&RUNNING).as_mut() {
            own.before = before;
        }
        let blob = folder.join("blobs").join(&piece.sha256);
        let complete = std::fs::metadata(&blob).is_ok_and(|about| about.len() == piece.bytes);
        if !complete {
            let url = hub::file_address(&item.model, &item.revision, &piece.name);
            let file = File {
                url: &url,
                token: &token,
                bytes: piece.bytes,
                sha256: &piece.sha256,
                to: &blob,
            };
            fetch(&file, handle).await?;
        }
        place(&folder, &item.revision, piece, &blob)?;
        before += piece.bytes;
    }
    // Other tools look here for the version to use. Theirs is left as it is.
    let named = folder.join("refs").join("main");
    if !named.exists() {
        let _ = std::fs::create_dir_all(folder.join("refs"));
        let _ = std::fs::write(named, &item.revision);
    }
    Ok(())
}

fn home(root: &Path, model: &str) -> PathBuf {
    root.join(format!("models--{}", model.replace('/', "--")))
}

/// Gives a stored file its name in the version's folder, as a link.
fn place(folder: &Path, revision: &str, piece: &Piece, blob: &Path) -> Result<(), String> {
    let link = folder.join("snapshots").join(revision).join(&piece.name);
    let problem = |error: std::io::Error| format!("Couldn’t finish the download: {error}");
    let parent = link.parent().ok_or("Nowhere to put the model.")?;
    std::fs::create_dir_all(parent).map_err(problem)?;
    match std::fs::symlink_metadata(&link) {
        Ok(_) => std::fs::remove_file(&link).map_err(problem)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => (),
        Err(error) => return Err(problem(error)),
    }
    #[cfg(unix)]
    {
        // Up from the version's folder, and from any folder in the file's name.
        let up = "../".repeat(2 + piece.name.matches('/').count());
        let _ = blob;
        std::os::unix::fs::symlink(format!("{up}blobs/{}", piece.sha256), &link).map_err(problem)
    }
    #[cfg(not(unix))]
    std::fs::hard_link(blob, &link)
        .or_else(|_| std::fs::copy(blob, &link).map(|_| ()))
        .map_err(problem)
}

/// Removes a version Pipeline downloaded, or gives up on one it was downloading.
pub fn remove(model: &str, label: &str) -> Result<(), String> {
    stop_running(model, label);
    let gone = items(|list| {
        let (gone, kept) = list.drain(..).partition(|item| item.is(model, label));
        *list = kept;
        gone
    });
    let gone: Vec<Item> = gone;
    if gone.is_empty() {
        return Err("Pipeline didn’t download this model, so it won’t remove it.".into());
    }
    for item in &gone {
        delete(item);
    }
    Ok(())
}

/// Deletes an item's links, and each stored file that nothing else links to.
fn delete(item: &Item) {
    let Ok(folder) = shared().map(|root| home(&root, &item.model)) else {
        return;
    };
    let version = folder.join("snapshots").join(&item.revision);
    // The same file may belong to another version Pipeline downloaded.
    let wanted: Vec<Piece> = items(|list| {
        let same = list.iter().filter(|other| other.model == item.model);
        same.flat_map(|other| other.pieces.clone()).collect()
    });
    let shares = |piece: &Piece| wanted.iter().any(|other| other.sha256 == piece.sha256);
    for piece in &item.pieces {
        if shares(piece) {
            continue;
        }
        let _ = std::fs::remove_file(version.join(&piece.name));
        let blob = folder.join("blobs").join(&piece.sha256);
        let _ = std::fs::remove_file(partial(&blob));
        if !linked(&folder.join("snapshots"), &blob, 5) {
            let _ = std::fs::remove_file(&blob);
        }
    }
    // Only folders that are now empty go.
    for piece in &item.pieces {
        let mut folder = version.join(&piece.name);
        while folder.pop() && folder.starts_with(&version) {
            if std::fs::remove_dir(&folder).is_err() {
                break;
            }
        }
    }
    if std::fs::read_dir(folder.join("snapshots")).is_ok_and(|mut all| all.next().is_none()) {
        let _ = std::fs::remove_file(folder.join("refs").join("main"));
        for empty in ["snapshots", "blobs", "refs", "."] {
            let _ = std::fs::remove_dir(folder.join(empty));
        }
        let _ = std::fs::remove_dir(&folder);
    }
}

/// Whether any name under `folder` leads to `blob`.
fn linked(folder: &Path, blob: &Path, depth: u32) -> bool {
    let Ok(real) = std::fs::canonicalize(blob) else {
        return false;
    };
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    for entry in entries {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            if depth > 0 && linked(&path, blob, depth - 1) {
                return true;
            }
        } else if std::fs::canonicalize(&path).is_ok_and(|target| target == real) {
            return true;
        }
    }
    false
}

/// Asks the publisher about each finished download, and marks the ones with
/// newer files. Runs only when the researcher asks.
pub async fn look_for_updates() -> Result<(), String> {
    let token = token().unwrap_or_default();
    let mut models: Vec<String> = items(|list| {
        let done = list.iter().filter(|item| item.state == State::Done);
        done.map(|item| item.model.clone()).collect()
    });
    models.sort();
    models.dedup();
    for model in models {
        let page = hub::page(&model, &token).await?;
        items(|list| {
            for item in list.iter_mut().filter(|item| item.model == model) {
                let now = page.versions.iter().find(|one| one.label == item.label);
                item.update = now.is_some_and(|now| changed(&item.pieces, &now.pieces));
            }
        });
    }
    Ok(())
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
    let key = crate::settings::load_or_create_key().ok()?;
    crate::settings::decrypt_string(stored.trim(), &key).ok()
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
    let key = crate::settings::load_or_create_key()?;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
    }
    crate::settings::atomic_write(&path, &crate::settings::encrypt_string(token, &key)?)
}

#[cfg(test)]
mod tests {
    use super::super::download::tests::host;
    use super::super::engine::tests::Bench;
    use super::super::hub::tests::SITE_FOR_TEST;
    use super::*;
    use sha2::{Digest as _, Sha256};
    use std::time::Duration;

    fn version(label: &str, body: &[u8]) -> Version {
        let piece = Piece {
            name: format!("Q/Toy-{label}.gguf"),
            bytes: body.len() as u64,
            sha256: format!("{:x}", Sha256::digest(body)),
        };
        Version {
            label: label.into(),
            bytes: piece.bytes,
            pieces: vec![piece],
            images: false,
            quality: hub::versions::Quality::Good,
        }
    }

    async fn settled(wanted: State) -> Shown {
        for _ in 0..400 {
            let list = list();
            if list.iter().any(|one| one.item.state == wanted) && lock(&RUNNING).is_none() {
                return list
                    .into_iter()
                    .find(|one| one.item.state == wanted)
                    .unwrap();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("never {wanted:?}: {:?}", list());
    }

    #[tokio::test]
    async fn a_download_lands_in_the_shared_folder_and_only_pipelines_own_are_removed() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        *lock(&ITEMS) = None;
        let body = b"a small model".to_vec();
        let (url, _) = host(body.clone(), None);
        let site = url.trim_end_matches("/model.gguf").to_owned();
        // The queue's own task needs the stand-in's address too.
        let revision = "a".repeat(40);
        let one = version("Q4_K_M", &body);
        let folder = home(&shared().unwrap(), "pub/Toy-GGUF");
        let item = SITE_FOR_TEST
            .scope(site, async {
                let item = Item {
                    model: "pub/Toy-GGUF".into(),
                    label: one.label.clone(),
                    revision: revision.clone(),
                    pieces: one.pieces.clone(),
                    state: State::Downloading,
                    problem: None,
                    update: false,
                };
                items(|list| list.push(item.clone()));
                let result = download(&item, &Handle::default()).await;
                finish(&item, result);
                item
            })
            .await;
        let shown = settled(State::Done).await;
        assert_eq!((shown.bytes, shown.received), (13, 13));
        let link = folder
            .join("snapshots")
            .join(&revision)
            .join("Q/Toy-Q4_K_M.gguf");
        assert_eq!(std::fs::read(&link).unwrap(), body);
        assert_eq!(
            std::fs::read_to_string(folder.join("refs/main")).unwrap(),
            revision
        );
        // Another program's version of the model links to the same file.
        let theirs = folder.join("snapshots").join("b".repeat(40));
        std::fs::create_dir_all(&theirs).unwrap();
        let blob = folder.join("blobs").join(&item.pieces[0].sha256);
        #[cfg(unix)]
        std::os::unix::fs::symlink(&blob, theirs.join("Toy.gguf")).unwrap();
        remove("pub/Toy-GGUF", "Q4_K_M").unwrap();
        assert!(!link.exists());
        if cfg!(unix) {
            assert!(theirs.join("Toy.gguf").exists() && blob.exists());
        }
        assert!(remove("pub/Toy-GGUF", "Q4_K_M").is_err());
        assert!(list().is_empty());
        *lock(&ITEMS) = None;
    }

    #[tokio::test]
    async fn an_unfinished_download_is_paused_after_a_restart_and_failures_are_kept() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        *lock(&ITEMS) = None;
        // No stand-in answers here, so the queue's download fails.
        add(
            "pub/Toy-GGUF",
            &"a".repeat(40),
            &version("Q4_K_M", b"model"),
        );
        let failed = settled(State::Failed).await;
        assert!(failed.item.problem.is_some());
        items(|list| list[0].state = State::Downloading);
        *lock(&ITEMS) = None; // Pipeline starts again.
        assert_eq!(list()[0].item.state, State::Paused);
        remove("pub/Toy-GGUF", "Q4_K_M").unwrap();
        *lock(&ITEMS) = None;
    }

    #[test]
    fn an_update_is_a_change_in_the_files_themselves() {
        let (old, new) = (version("Q4_K_M", b"old"), version("Q4_K_M", b"new"));
        assert!(changed(&old.pieces, &new.pieces));
        assert!(!changed(&old.pieces, &old.pieces));
    }
}
