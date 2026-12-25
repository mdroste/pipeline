//! Unpacks the archives the engines arrive in. A path or link that would leave the
//! destination is refused, and each archive has its own limits.
use super::{
    exe, find_file_named, standalone_python, MAX_LAYOUT_MODEL_EXTRACTED_BYTES,
    MAX_LLAMA_ARCHIVE_ENTRIES, MAX_LLAMA_EXTRACTED_BYTES, MAX_PYTHON_ARCHIVE_ENTRIES,
    MAX_PYTHON_EXTRACTED_BYTES, MAX_UV_EXTRACTED_BYTES,
};
use std::io::Write;
use std::path::{Path, PathBuf};

pub(super) fn safe_archive_path(path: &Path) -> bool {
    !path.as_os_str().is_empty()
        && path.components().all(|component| {
            matches!(
                component,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
}

pub(super) fn archive_link_stays_within_root(entry_path: &Path, link_name: &Path) -> bool {
    if link_name.is_absolute() {
        return false;
    }
    let mut depth = entry_path
        .parent()
        .into_iter()
        .flat_map(Path::components)
        .filter(|component| matches!(component, std::path::Component::Normal(_)))
        .count();
    for component in link_name.components() {
        match component {
            std::path::Component::Normal(_) => depth += 1,
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir if depth > 0 => depth -= 1,
            std::path::Component::ParentDir
            | std::path::Component::RootDir
            | std::path::Component::Prefix(_) => return false,
        }
    }
    true
}

/// True when the link at `link`, inside `root`, reaches its target
/// `link_name` through another symlink, or climbs above `root`. A `..` after a
/// link climbs from the link's target, not from where the link sits, so
/// [`archive_link_stays_within_root`] cannot follow it. The final component
/// may itself be a link, as in `python -> python3 -> python3.12`, because each
/// link is checked on its own. Run it once every link of the archive exists.
#[cfg(unix)]
pub(super) fn archive_link_traverses_symlink(root: &Path, link: &Path, link_name: &Path) -> bool {
    let Ok(relative) = link.strip_prefix(root) else {
        return true;
    };
    let mut current = root.to_path_buf();
    let mut depth = 0usize;
    for component in relative.parent().into_iter().flat_map(Path::components) {
        match component {
            std::path::Component::Normal(part) => {
                current.push(part);
                depth += 1;
            }
            std::path::Component::CurDir => {}
            _ => return true,
        }
    }
    let is_link = |path: &Path| {
        std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.file_type().is_symlink())
    };
    for component in link_name.components() {
        match component {
            std::path::Component::Normal(part) => {
                if depth > 0 && is_link(&current) {
                    return true;
                }
                current.push(part);
                depth += 1;
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if depth == 0 || is_link(&current) {
                    return true;
                }
                current.pop();
                depth -= 1;
            }
            std::path::Component::RootDir | std::path::Component::Prefix(_) => return true,
        }
    }
    false
}

pub(super) fn path_has_symlink_component(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return true;
    };
    let mut current = root.to_path_buf();
    for component in relative.components() {
        if let std::path::Component::Normal(part) = component {
            current.push(part);
            if std::fs::symlink_metadata(&current)
                .is_ok_and(|metadata| metadata.file_type().is_symlink())
            {
                return true;
            }
        }
    }
    false
}

pub(super) fn unpack_python_archive(
    archive_path: &Path,
    destination: &Path,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(destination)
        .map_err(|error| format!("Failed to create Python staging directory: {error}"))?;
    let file = crate::safety::open_regular_file(archive_path)
        .map_err(|error| format!("Failed to open Python archive: {error}"))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut archive = tar::Archive::new(decoder);
    let mut total = 0u64;
    let mut entries_seen = 0usize;
    #[cfg(unix)]
    let mut symlinks = Vec::new();
    for entry in archive
        .entries()
        .map_err(|error| format!("Invalid Python archive: {error}"))?
    {
        entries_seen += 1;
        if entries_seen > MAX_PYTHON_ARCHIVE_ENTRIES {
            return Err("Python archive exceeds its entry limit".to_string());
        }
        let mut entry = entry.map_err(|error| format!("Invalid Python archive entry: {error}"))?;
        let kind = entry.header().entry_type();
        let relative = entry
            .path()
            .map_err(|error| format!("Invalid Python archive path: {error}"))?
            .into_owned();
        if !safe_archive_path(&relative) {
            return Err("Unsafe path in Python archive".to_string());
        }
        let target = destination.join(&relative);
        if kind.is_symlink() {
            let link_name = entry
                .link_name()
                .map_err(|error| format!("Invalid Python symlink: {error}"))?
                .ok_or("Python symlink has no target")?
                .into_owned();
            if !archive_link_stays_within_root(&relative, &link_name) {
                return Err("Unsafe symlink target in Python archive".to_string());
            }
            #[cfg(unix)]
            {
                symlinks.push((target, link_name));
                continue;
            }
            #[cfg(not(unix))]
            return Err("Unexpected symlink in Windows Python archive".to_string());
        }
        if kind.is_dir() {
            std::fs::create_dir_all(&target)
                .map_err(|error| format!("Failed to extract Python: {error}"))?;
            continue;
        }
        if !kind.is_file() {
            return Err("Unsupported entry type in Python archive".to_string());
        }
        total = total
            .checked_add(entry.size())
            .ok_or("Python extracted size overflow")?;
        if total > MAX_PYTHON_EXTRACTED_BYTES {
            return Err("Python archive exceeds its extraction limit".to_string());
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("Failed to extract Python: {error}"))?;
        }
        let mut output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&target)
            .map_err(|error| format!("Failed to extract Python: {error}"))?;
        std::io::copy(&mut entry, &mut output)
            .map_err(|error| format!("Failed to extract Python: {error}"))?;
        #[cfg(unix)]
        if let Ok(mode) = entry.header().mode() {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode))
                .map_err(|error| format!("Failed to set Python permissions: {error}"))?;
        }
    }
    #[cfg(unix)]
    for (target, link_name) in &symlinks {
        if let Some(parent) = target.parent() {
            if path_has_symlink_component(destination, parent) {
                return Err("Python archive nests content beneath a symlink".to_string());
            }
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("Failed to extract Python symlink: {error}"))?;
        }
        if std::fs::symlink_metadata(target).is_ok() {
            return Err("Python archive contains a duplicate symlink path".to_string());
        }
        std::os::unix::fs::symlink(link_name, target)
            .map_err(|error| format!("Failed to extract Python symlink: {error}"))?;
    }
    // The lexical check above cannot see a target that passes through another
    // link, so check each target again once every link exists.
    #[cfg(unix)]
    for (target, link_name) in &symlinks {
        if archive_link_traverses_symlink(destination, target, link_name) {
            return Err("Unsafe symlink target in Python archive".to_string());
        }
    }
    let python = standalone_python(destination);
    if !python.is_file() {
        return Err("Python interpreter was not found in its release archive".to_string());
    }
    Ok(python)
}

pub(super) fn unpack_layout_model_archive(
    archive_path: &Path,
    destination: &Path,
) -> Result<PathBuf, String> {
    std::fs::create_dir_all(destination)
        .map_err(|error| format!("Failed to create layout-model directory: {error}"))?;
    let file = crate::safety::open_regular_file(archive_path)
        .map_err(|error| format!("Failed to open layout-model archive: {error}"))?;
    let mut archive = tar::Archive::new(file);
    let mut total = 0u64;
    let mut entries_seen = 0usize;
    for entry in archive
        .entries()
        .map_err(|error| format!("Invalid layout-model archive: {error}"))?
    {
        entries_seen += 1;
        if entries_seen > 32 {
            return Err("Layout-model archive exceeds its entry limit".to_string());
        }
        let mut entry =
            entry.map_err(|error| format!("Invalid layout-model archive entry: {error}"))?;
        let kind = entry.header().entry_type();
        let relative = entry
            .path()
            .map_err(|error| format!("Invalid layout-model archive path: {error}"))?
            .into_owned();
        if !safe_archive_path(&relative) {
            return Err("Unsafe path in layout-model archive".to_string());
        }
        let target = destination.join(relative);
        if kind.is_dir() {
            std::fs::create_dir_all(&target)
                .map_err(|error| format!("Failed to extract layout model: {error}"))?;
            continue;
        }
        if !kind.is_file() {
            return Err("Unsupported entry type in layout-model archive".to_string());
        }
        total = total
            .checked_add(entry.size())
            .ok_or("Layout-model extracted size overflow")?;
        if total > MAX_LAYOUT_MODEL_EXTRACTED_BYTES {
            return Err("Layout-model archive exceeds its extraction limit".to_string());
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| format!("Failed to extract layout model: {error}"))?;
        }
        let mut output = std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&target)
            .map_err(|error| format!("Failed to extract layout model: {error}"))?;
        std::io::copy(&mut entry, &mut output)
            .map_err(|error| format!("Failed to extract layout model: {error}"))?;
    }
    let model = destination.join("PP-DocLayoutV4_infer");
    for required in ["inference.json", "inference.yml", "inference.pdiparams"] {
        if !model.join(required).is_file() {
            return Err(format!("Layout-model archive is missing {required}"));
        }
    }
    Ok(model)
}

pub(crate) fn unpack_llama_archive(
    archive_path: &Path,
    destination: &Path,
    zip_archive: bool,
) -> Result<(), String> {
    std::fs::create_dir_all(destination)
        .map_err(|error| format!("Failed to create runtime staging directory: {error}"))?;
    if zip_archive {
        let file = crate::safety::open_regular_file(archive_path)
            .map_err(|error| format!("Failed to open llama.cpp archive: {error}"))?;
        let mut archive = zip::ZipArchive::new(file)
            .map_err(|error| format!("Invalid llama.cpp zip: {error}"))?;
        ensure_llama_archive_entry_count(archive.len())?;
        let mut total = 0u64;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| format!("Invalid llama.cpp zip entry: {error}"))?;
            if entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
            {
                return Err("Symlinks are not allowed in a llama.cpp zip archive".to_string());
            }
            let relative = entry
                .enclosed_name()
                .ok_or("Unsafe path in llama.cpp archive")?
                .to_path_buf();
            if !safe_archive_path(&relative) {
                return Err("Unsafe path in llama.cpp archive".to_string());
            }
            let target = destination.join(relative);
            if entry.is_dir() {
                std::fs::create_dir_all(&target)
                    .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
                continue;
            }
            total = total
                .checked_add(entry.size())
                .ok_or("llama.cpp extracted size overflow")?;
            if total > MAX_LLAMA_EXTRACTED_BYTES {
                return Err("llama.cpp archive exceeds its extraction limit".to_string());
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
            }
            let mut output = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
                .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
            std::io::copy(&mut entry, &mut output)
                .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
        }
    } else {
        let file = crate::safety::open_regular_file(archive_path)
            .map_err(|error| format!("Failed to open llama.cpp archive: {error}"))?;
        let decoder = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(decoder);
        let mut total = 0u64;
        let mut entries_seen = 0usize;
        for entry in archive
            .entries()
            .map_err(|error| format!("Invalid llama.cpp archive: {error}"))?
        {
            entries_seen = entries_seen
                .checked_add(1)
                .ok_or("llama.cpp archive entry count overflow")?;
            ensure_llama_archive_entry_count(entries_seen)?;
            let mut entry =
                entry.map_err(|error| format!("Invalid llama.cpp archive entry: {error}"))?;
            let kind = entry.header().entry_type();
            let relative = entry
                .path()
                .map_err(|error| format!("Invalid llama.cpp archive path: {error}"))?
                .into_owned();
            if !safe_archive_path(&relative) {
                return Err("Unsafe path in llama.cpp archive".to_string());
            }
            let target = destination.join(relative);
            if kind.is_symlink() {
                let link_name = entry
                    .link_name()
                    .map_err(|error| format!("Invalid llama.cpp symlink: {error}"))?
                    .ok_or("llama.cpp symlink has no target")?
                    .into_owned();
                // Release-library links are simple relative filenames. Reject
                // absolute and parent-traversing targets rather than relying
                // on platform-specific symlink normalization.
                if !safe_archive_path(&link_name) {
                    return Err("Unsafe symlink target in llama.cpp archive".to_string());
                }
                if let Some(parent) = target.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
                }
                #[cfg(unix)]
                {
                    std::os::unix::fs::symlink(&link_name, &target)
                        .map_err(|error| format!("Failed to extract llama.cpp symlink: {error}"))?;
                    continue;
                }
                #[cfg(not(unix))]
                return Err("Unexpected symlink in llama.cpp archive".to_string());
            }
            if !kind.is_file() && !kind.is_dir() {
                continue;
            }
            if kind.is_dir() {
                std::fs::create_dir_all(&target)
                    .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
                continue;
            }
            total = total
                .checked_add(entry.size())
                .ok_or("llama.cpp extracted size overflow")?;
            if total > MAX_LLAMA_EXTRACTED_BYTES {
                return Err("llama.cpp archive exceeds its extraction limit".to_string());
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
            }
            let mut output = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&target)
                .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
            std::io::copy(&mut entry, &mut output)
                .map_err(|error| format!("Failed to extract llama.cpp: {error}"))?;
            #[cfg(unix)]
            if let Ok(mode) = entry.header().mode() {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode))
                    .map_err(|error| format!("Failed to set runtime permissions: {error}"))?;
            }
        }
    }

    if find_file_named(destination, &exe("llama-server")).is_none() {
        return Err("llama-server was not found in the downloaded runtime".to_string());
    }
    Ok(())
}

pub(super) fn ensure_llama_archive_entry_count(entries: usize) -> Result<(), String> {
    if entries > MAX_LLAMA_ARCHIVE_ENTRIES {
        Err("llama.cpp archive exceeds its entry limit".to_string())
    } else {
        Ok(())
    }
}

pub(super) fn unpack_uv_archive(
    archive_path: &Path,
    destination: &Path,
    zip_archive: bool,
) -> Result<(), String> {
    if zip_archive {
        let file = crate::safety::open_regular_file(archive_path)
            .map_err(|error| format!("Failed to open uv archive: {error}"))?;
        let mut archive =
            zip::ZipArchive::new(file).map_err(|error| format!("Invalid uv zip: {error}"))?;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| format!("Invalid uv zip entry: {error}"))?;
            if entry
                .name()
                .map_err(|error| format!("Invalid uv zip entry name: {error}"))?
                .replace('\\', "/")
                .rsplit('/')
                .next()
                != Some("uv.exe")
            {
                continue;
            }
            if entry.size() > MAX_UV_EXTRACTED_BYTES {
                return Err("uv binary exceeds its extraction limit".to_string());
            }
            let mut output = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(destination)
                .map_err(|error| format!("Failed to stage uv.exe: {error}"))?;
            std::io::copy(&mut entry, &mut output)
                .map_err(|error| format!("Failed to extract uv.exe: {error}"))?;
            crate::safety::sync_file(&output)
                .map_err(|error| format!("Failed to sync uv.exe: {error}"))?;
            return Ok(());
        }
    } else {
        use std::io::Read as _;
        let file = crate::safety::open_regular_file(archive_path)
            .map_err(|error| format!("Failed to open uv archive: {error}"))?;
        let decoder = flate2::read::GzDecoder::new(file);
        let mut archive = tar::Archive::new(decoder);
        for entry in archive
            .entries()
            .map_err(|error| format!("Invalid uv archive: {error}"))?
        {
            let entry = entry.map_err(|error| format!("Invalid uv entry: {error}"))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let path = entry
                .path()
                .map_err(|error| format!("Invalid uv archive path: {error}"))?;
            if path.file_name().and_then(|name| name.to_str()) != Some("uv") {
                continue;
            }
            if entry.size() > MAX_UV_EXTRACTED_BYTES {
                return Err("uv binary exceeds its extraction limit".to_string());
            }
            let mut bytes = Vec::new();
            entry
                .take(MAX_UV_EXTRACTED_BYTES + 1)
                .read_to_end(&mut bytes)
                .map_err(|error| format!("Failed to extract uv: {error}"))?;
            if bytes.len() as u64 > MAX_UV_EXTRACTED_BYTES {
                return Err("uv binary exceeds its extraction limit".to_string());
            }
            let mut output = std::fs::OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(destination)
                .map_err(|error| format!("Failed to stage uv: {error}"))?;
            output
                .write_all(&bytes)
                .map_err(|error| format!("Failed to write uv: {error}"))?;
            crate::safety::sync_file(&output)
                .map_err(|error| format!("Failed to sync uv: {error}"))?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                std::fs::set_permissions(destination, std::fs::Permissions::from_mode(0o755))
                    .map_err(|error| format!("Failed to set uv permissions: {error}"))?;
            }
            return Ok(());
        }
    }
    Err("uv binary was not found in its release archive".to_string())
}

#[cfg(all(test, unix))]
mod tests;
