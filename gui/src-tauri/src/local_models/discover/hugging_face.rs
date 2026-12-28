//! The folder Hugging Face tools share. Each model has a folder of downloaded
//! versions, whose files are links to one copy. Only GGUF files are listed:
//! raw weights need a server of their own.

use super::{file_name, folders_with_files, from_env, gguf_models, Found};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The folder and the ways to move it are in the Hub's guide to its cache.
pub fn place() -> Option<PathBuf> {
    from_env("HF_HUB_CACHE")
        .or_else(|| from_env("HUGGINGFACE_HUB_CACHE"))
        .or_else(|| Some(from_env("HF_HOME")?.join("hub")))
        .or_else(|| Some(from_env("XDG_CACHE_HOME")?.join("huggingface").join("hub")))
        .or_else(|| {
            let cache = crate::home::dir()?.join(".cache");
            Some(cache.join("huggingface").join("hub"))
        })
}

pub fn folder() -> Option<PathBuf> {
    place().filter(|folder| folder.is_dir())
}

pub fn scan(root: &Path, preferred: &HashSet<PathBuf>) -> Vec<Found> {
    let mut found = Vec::new();
    let (models, _) = super::inside(root, &mut super::MOST_ENTRIES.clone());
    for model in models {
        let folder = file_name(&model);
        let Some(name) = folder.strip_prefix("models--") else {
            continue;
        };
        let name = name.rsplit("--").next().unwrap_or(name);
        // Two versions usually share their files, so each counts once.
        let mut versions: Vec<_> = folders_with_files(&model.join("snapshots"))
            .into_iter()
            .flat_map(|(_, files)| gguf_models(name, &files))
            .collect();
        // Identical headers can belong to different revisions. Prefer a
        // completed download before the fingerprint filter drops copies.
        versions.sort_by_key(|one| {
            !one.file
                .as_ref()
                .is_some_and(|file| preferred.contains(file))
        });
        let mut seen = HashSet::new();
        versions.retain(|one| one.fingerprints.iter().all(|print| seen.insert(*print)));
        found.extend(versions);
    }
    found
}
