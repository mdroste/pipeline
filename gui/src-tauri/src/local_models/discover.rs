//! Finds models other apps have downloaded, by looking in their folders.
//!
//! Only known folders are read, and only the description at the start of each
//! file. Nothing is written, moved or deleted. An app that is running lists its
//! own models, so this answers when it isn't, and for folders no app owns.

mod hugging_face;
mod lm_studio;
mod ollama;

use super::gguf::{self, Header};
use crate::local_models::app_routes::LocalApp;
use crate::local_models::facts::Facts;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;

/// Folders and files looked at in one app's folder. A real library has hundreds.
const MOST_ENTRIES: usize = 20_000;
/// Model folders sit at most this far down: publisher, model, version, part.
const DEEPEST: usize = 4;
/// `tokenizer_config.json` of a large model runs to several megabytes.
const LONGEST_JSON: u64 = 32 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    /// What its app calls it, where the folder says so.
    pub name: String,
    pub facts: Facts,
    /// The GGUF file, or the first part of a split one, that a llama.cpp engine
    /// can open. None for other formats and for Ollama's own files.
    pub file: Option<PathBuf>,
    /// The file beside it that lets the model see images.
    pub eyes: Option<PathBuf>,
    /// Tells copies of one file apart from different models.
    pub(super) fingerprints: Vec<u64>,
}

/// The models in an app's own folder.
pub fn app(app: LocalApp) -> Vec<Found> {
    match app {
        LocalApp::Ollama => ollama::folder().map(|folder| ollama::scan(&folder)),
        LocalApp::LmStudio => lm_studio::folder().map(|folder| lm_studio::scan(&folder)),
        LocalApp::Pipeline => None,
    }
    .unwrap_or_default()
}

/// The models in the folder Hugging Face tools share, leaving out any that is
/// also in `elsewhere`, where an app can already run it.
pub fn hugging_face(elsewhere: &[Found]) -> Vec<Found> {
    shared_models(elsewhere, &HashSet::new())
}

pub(super) fn shared_models(elsewhere: &[Found], preferred: &HashSet<PathBuf>) -> Vec<Found> {
    let known: HashSet<u64> = elsewhere
        .iter()
        .flat_map(|found| found.fingerprints.iter().copied())
        .collect();
    let mut found = hugging_face::folder()
        .map(|folder| hugging_face::scan(&folder, preferred))
        .unwrap_or_default();
    found.retain(|found| {
        found
            .file
            .as_ref()
            .is_some_and(|path| preferred.contains(path))
            || !found.fingerprints.iter().any(|one| known.contains(one))
    });
    found
}

/// Where Hugging Face tools keep what they download, whether or not any has
/// made the folder yet.
pub fn shared_folder() -> Option<PathBuf> {
    hugging_face::place()
}

/// The folders and files directly inside `folder`, in name order. Links are
/// followed, because these apps link to models kept on another disk.
fn inside(folder: &Path, left: &mut usize) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let (mut folders, mut files) = (Vec::new(), Vec::new());
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Some(rest) = left.checked_sub(1) else {
            break;
        };
        *left = rest;
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.') {
            continue;
        }
        match fs::metadata(&path) {
            Ok(about) if about.is_dir() => folders.push(path),
            Ok(about) if about.is_file() => files.push(path),
            _ => (),
        }
    }
    folders.sort();
    files.sort();
    (folders, files)
}

/// Every folder with files in it, up to [`DEEPEST`] below `root`.
fn folders_with_files(root: &Path) -> Vec<(PathBuf, Vec<PathBuf>)> {
    let mut left = MOST_ENTRIES;
    let mut seen = HashSet::new();
    let mut waiting = vec![(root.to_path_buf(), 0)];
    let mut found = Vec::new();
    while let Some((folder, depth)) = waiting.pop() {
        // Two links to one folder, or a link back up, are looked at once.
        if !fs::canonicalize(&folder).is_ok_and(|real| seen.insert(real)) {
            continue;
        }
        let (folders, files) = inside(&folder, &mut left);
        if depth < DEEPEST {
            waiting.extend(folders.into_iter().rev().map(|next| (next, depth + 1)));
        }
        if !files.is_empty() {
            found.push((folder, files));
        }
    }
    found
}

/// A file's header, remembered until the file changes.
fn header(path: &Path) -> Option<(Header, u64)> {
    type Known = HashMap<PathBuf, (u64, Option<SystemTime>, Option<Header>)>;
    static KNOWN: LazyLock<Mutex<Known>> = LazyLock::new(Default::default);
    let real = fs::canonicalize(path).ok()?;
    let file = crate::safety::open_regular_file(&real).ok()?;
    let about = file.metadata().ok()?;
    let (size, changed) = (about.len(), about.modified().ok());
    let known = |all: &Known| {
        let (old_size, old_changed, header) = all.get(&real)?;
        (*old_size == size && *old_changed == changed).then(|| header.clone())
    };
    let remembered = known(&KNOWN.lock().unwrap_or_else(|e| e.into_inner()));
    let header = match remembered {
        Some(header) => header,
        None => {
            let header = gguf::read(file, size).ok();
            let mut all = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
            if all.len() > 5_000 {
                all.clear();
            }
            all.insert(real, (size, changed, header.clone()));
            header
        }
    };
    Some((header?, size))
}

fn json(path: &Path) -> Option<Value> {
    use std::io::Read as _;
    let real = fs::canonicalize(path).ok()?;
    let file = crate::safety::open_regular_file(&real).ok()?;
    let mut bytes = Vec::new();
    file.take(LONGEST_JSON).read_to_end(&mut bytes).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// `model-00002-of-00005` as its shared name, its number, and how many.
pub(super) fn part(stem: &str) -> Option<(&str, u64, u64)> {
    let (rest, all) = stem.rsplit_once("-of-")?;
    let (name, number) = rest.rsplit_once('-')?;
    let digits = |text: &str| text.len() == 5 && text.bytes().all(|b| b.is_ascii_digit());
    (digits(number) && digits(all)).then_some(())?;
    Some((name, number.parse().ok()?, all.parse().ok()?))
}

fn stem(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

/// The chat models among the GGUF files of one folder. A file that reads images
/// belongs to the models beside it, and the parts of a split model are one.
fn gguf_models(folder_name: &str, files: &[PathBuf]) -> Vec<Found> {
    let mut models = Vec::new();
    let mut eyes = None;
    let ggufs = files.iter().filter(|path| {
        path.extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("gguf"))
    });
    let mut parts: HashMap<String, Vec<(u64, u64)>> = HashMap::new();
    let mut firsts = Vec::new();
    for path in ggufs {
        let stem = stem(path);
        match part(&stem) {
            Some((name, number, _)) => {
                let size = fs::metadata(path).map_or(0, |about| about.len());
                let all = parts.entry(name.to_owned()).or_default();
                all.push((number, size));
                if number == 1 {
                    firsts.push((name.to_owned(), path));
                }
            }
            None => firsts.push((stem, path)),
        }
    }
    for (name, path) in firsts {
        let Some((header, size)) = header(path) else {
            continue;
        };
        if header.architecture == "clip" || header.kind == "mmproj" {
            if header.vision {
                eyes = Some(path.clone());
            }
            continue;
        }
        if !header.chats() {
            continue;
        }
        let mut bytes = size;
        if let Some(all) = parts.get(&name) {
            let expected = part(&stem(path)).map_or(0, |(_, _, all)| all);
            let mut numbers: Vec<u64> = all.iter().map(|(number, _)| *number).collect();
            numbers.sort_unstable();
            numbers.dedup();
            if numbers.len() as u64 != expected {
                continue; // Still downloading, or a part was removed.
            }
            bytes = all.iter().map(|(_, size)| size).sum();
        }
        models.push((name, header, bytes, path.clone()));
    }
    // A folder is named after its model. Several versions need their own names.
    let single = models.len() == 1;
    models
        .into_iter()
        .map(|(name, header, bytes, file)| Found {
            name: match short(folder_name) {
                folder if single && !folder.is_empty() => folder.to_owned(),
                _ => name,
            },
            fingerprints: vec![header.fingerprint],
            facts: facts(&header, bytes, eyes.is_some()),
            file: Some(file),
            eyes: eyes.clone(),
        })
        .collect()
}

fn facts(header: &Header, bytes: u64, helped_to_see: bool) -> Facts {
    let count = header.parameter_count.filter(|count| *count > 0);
    Facts {
        chats: Some(header.chats()),
        tools: Some(header.tools),
        images: Some(header.vision || helped_to_see),
        longest: header.context_length,
        parameters: Some(header.size_label.clone())
            .filter(|label| !label.is_empty())
            .or_else(|| count.map(|count| format!("{:.1}B", count as f64 / 1e9))),
        bytes: Some(bytes),
        ..Facts::default()
    }
}

/// A model's folder without the format at its end, which the list doesn't need.
fn short(folder: &str) -> &str {
    let cut = folder.len().saturating_sub(5);
    match folder.get(cut..) {
        Some(end) if end.eq_ignore_ascii_case("-gguf") => &folder[..cut],
        _ => folder,
    }
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A folder named by the environment, if it is a full path.
fn from_env(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os(name)?);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests;
