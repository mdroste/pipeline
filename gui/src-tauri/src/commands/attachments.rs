//! Bind the files and folders chosen for one Review before taking its launch
//! fingerprint. Only the host can issue attachment keys. Nothing here adds a
//! slot to a saved workflow or changes the selection of a primary document.

use crate::pipeline::attachments::{key, kind, MAX_ATTACHMENTS};
use std::collections::{HashMap, HashSet};
use std::path::Path;

pub(crate) fn add(named: &mut HashMap<String, String>, paths: Vec<String>) -> Result<(), String> {
    if named.keys().any(|key| kind(key).is_some()) {
        return Err("Choose optional documents separately from workflow inputs.".into());
    }
    if paths.len() > MAX_ATTACHMENTS {
        return Err(format!(
            "Choose up to {MAX_ATTACHMENTS} optional files and folders."
        ));
    }
    let mut seen = HashSet::new();
    let mut selected = Vec::with_capacity(paths.len());
    for (index, path) in paths.into_iter().enumerate() {
        let file = Path::new(&path);
        if !file.is_absolute() || file.file_name().is_none() {
            return Err("Choose an optional file or folder by its full path.".into());
        }
        let meta = inspect(file)?;
        if !seen.insert(
            file.canonicalize()
                .map_err(|e| format!("Cannot locate optional document: {e}"))?,
        ) {
            return Err(format!("You already added '{}'.", super::basename(&path)));
        }
        selected.push((key(index + 1, meta.is_dir()), path));
    }
    named.extend(selected);
    Ok(())
}

pub(super) fn inspect(path: &Path) -> Result<std::fs::Metadata, String> {
    // With a slash at its end, a link is read as the folder it points to.
    let path = path.components().as_path();
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let meta = std::fs::symlink_metadata(path)
        .map_err(|error| format!("Optional document '{name}' is unavailable: {error}"))?;
    if !meta.is_file() && !meta.is_dir() {
        return Err(format!("Choose a regular file or folder for '{name}'. Links and special files cannot be attached."));
    }
    Ok(meta)
}

#[cfg(test)]
mod tests;
