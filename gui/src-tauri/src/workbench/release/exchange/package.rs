//! Bounded selective-package reading and inspection.
use super::types::{
    ExchangeInspection, ExchangeManifest, EXCHANGE_FORMAT, EXCHANGE_FORMAT_VERSION, MAX_ENTRIES,
    MAX_ENTRY_BYTES, MAX_OBJECTS, MAX_PACKAGE_BYTES,
};
use super::{err, hash_file, instance_id, safe_archive_name, validate_path};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult, CURRENT_SCHEMA_VERSION};
use rusqlite::params;
use serde_json::Value;
use sha2::{Digest as _, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read as _, Write as _};
use std::path::Path;

/// Bounds the manifest and object records together, which are read into memory.
const MAX_RECORD_BYTES: u64 = 512 * 1024 * 1024;

/// A checked package. Records are held in memory and blobs only hashed, so
/// inspecting or previewing a package writes nothing to disk.
pub(super) struct Extracted {
    pub(super) manifest: ExchangeManifest,
    pub(super) package_hash: String,
    /// Object records by entry name.
    objects: HashMap<String, Vec<u8>>,
    /// Each checked blob by entry name, written beside the store's blobs and
    /// closed, and deleted when dropped. Filled only by `extract_blobs_into`.
    pub(super) staged: HashMap<String, tempfile::TempPath>,
}

impl Extracted {
    /// Include the actual records we parsed, even if a sync client replaced
    /// the archive between hashing the path and opening the zip.
    pub(super) fn contents(&self) -> BTreeMap<&str, String> {
        self.objects
            .iter()
            .map(|(k, v)| (k.as_str(), super::hex(v)))
            .collect()
    }

    pub(super) fn object(&self, kind: &str, id: &str) -> WorkbenchResult<Value> {
        let bytes = self
            .objects
            .get(&format!("objects/{kind}/{id}.json"))
            .ok_or_else(|| {
                WorkbenchError::invalid(format!("Package is missing object {kind}/{id}"))
            })?;
        serde_json::from_slice(bytes)
            .map_err(|e| WorkbenchError::invalid(format!("Invalid object {id}: {e}")))
    }
}

/// Reads one entry whole, holding it to the size its header declares.
fn read_entry(entry: &mut zip::read::ZipFile<'_, File>) -> WorkbenchResult<Vec<u8>> {
    let declared = entry.size();
    let mut bytes = Vec::with_capacity(declared.min(1024 * 1024) as usize);
    entry
        .take(declared + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| WorkbenchError::storage("Failed to extract archive entry", error))?;
    if bytes.len() as u64 != declared {
        return Err(WorkbenchError::invalid(
            "Archive entry size does not match its header",
        ));
    }
    Ok(bytes)
}

/// Hashes one entry as it streams, copying it to `sink` when there is one.
fn hash_entry(
    entry: &mut zip::read::ZipFile<'_, File>,
    mut sink: Option<&mut File>,
) -> WorkbenchResult<(String, u64)> {
    let declared = entry.size();
    let mut limited = entry.take(declared + 1);
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let read = limited
            .read(&mut buffer)
            .map_err(|error| WorkbenchError::storage("Failed to extract archive entry", error))?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
        if let Some(sink) = sink.as_mut() {
            sink.write_all(&buffer[..read]).map_err(err)?;
        }
        total += read as u64;
    }
    if total != declared {
        return Err(WorkbenchError::invalid(
            "Archive entry size does not match its header",
        ));
    }
    Ok((format!("{:x}", hasher.finalize()), total))
}

/// Reads and checks a package without writing any of it to disk.
pub(super) fn extract(path: &str) -> WorkbenchResult<Extracted> {
    read_package(path, None)
}

/// `extract`, also writing each blob to a temporary file in `blob_dir`, for an
/// import to keep once the package passes every check.
pub(super) fn extract_blobs_into(path: &str, blob_dir: &Path) -> WorkbenchResult<Extracted> {
    read_package(path, Some(blob_dir))
}

fn read_package(path: &str, blob_dir: Option<&Path>) -> WorkbenchResult<Extracted> {
    let source = validate_path(path, "pwex")?;
    // Before hashing: a file past the limit is refused without being read.
    if fs::metadata(&source).map_err(err)?.len() > MAX_PACKAGE_BYTES {
        return Err(WorkbenchError::invalid("Package exceeds 2 GiB"));
    }
    let (package_hash, size) = hash_file(&source)?;
    if size > MAX_PACKAGE_BYTES {
        return Err(WorkbenchError::invalid("Package exceeds 2 GiB"));
    }
    let mut archive = zip::ZipArchive::new(File::open(&source).map_err(err)?)
        .map_err(|e| WorkbenchError::invalid(format!("Invalid exchange package: {e}")))?;
    if archive.len() > MAX_ENTRIES {
        return Err(WorkbenchError::invalid("Package contains too many entries"));
    }
    super::archive::validate_entry_paths(&mut archive)?;
    let mut total = 0u64;
    let mut records = 0u64;
    let mut names = HashSet::new();
    let mut manifest = None;
    let mut objects = HashMap::new();
    let mut blobs = HashMap::new();
    let mut staged = HashMap::new();
    for index in 0..archive.len() {
        let mut entry = archive
            .by_index(index)
            .map_err(|e| WorkbenchError::invalid(format!("Invalid package entry: {e}")))?;
        let name = entry
            .name()
            .map_err(|error| {
                WorkbenchError::invalid(format!("Invalid package entry name: {error}"))
            })?
            .into_owned();
        if !safe_archive_name(&name)
            || entry.is_dir()
            || entry
                .unix_mode()
                .is_some_and(|mode| mode & 0o170000 == 0o120000)
        {
            return Err(WorkbenchError::invalid(
                "Package contains a traversal, directory, or symbolic-link entry",
            ));
        }
        if !names.insert(name.clone()) {
            return Err(WorkbenchError::invalid(
                "Package contains duplicate entries",
            ));
        }
        if entry.size() > MAX_ENTRY_BYTES {
            return Err(WorkbenchError::invalid("Package entry exceeds 256 MiB"));
        }
        total = total.saturating_add(entry.size());
        if total > MAX_PACKAGE_BYTES {
            return Err(WorkbenchError::invalid("Expanded package exceeds 2 GiB"));
        }
        let record = name == "manifest.json" || name.starts_with("objects/");
        if record {
            records = records.saturating_add(entry.size());
            if records > MAX_RECORD_BYTES {
                return Err(WorkbenchError::invalid("Package records exceed 512 MiB"));
            }
        }
        if name == "manifest.json" {
            manifest = Some(read_entry(&mut entry)?);
        } else if record {
            objects.insert(name, read_entry(&mut entry)?);
        } else if name.starts_with("blobs/") {
            let mut sink = match blob_dir {
                Some(dir) => Some(tempfile::NamedTempFile::new_in(dir).map_err(err)?),
                None => None,
            };
            let checked = hash_entry(&mut entry, sink.as_mut().map(|file| file.as_file_mut()))?;
            if let Some(sink) = sink {
                // Closed now: a package can hold thousands of blobs, and one
                // open file each runs past the open-file limit of macOS and Linux.
                staged.insert(name.clone(), sink.into_temp_path());
            }
            blobs.insert(name, checked);
        }
        // README.md and anything else is for people; nothing here reads it.
    }
    let manifest: ExchangeManifest = serde_json::from_slice(
        &manifest.ok_or_else(|| WorkbenchError::invalid("Package manifest is missing"))?,
    )
    .map_err(|e| WorkbenchError::invalid(format!("Invalid package manifest: {e}")))?;
    if manifest.format != EXCHANGE_FORMAT || manifest.format_version != EXCHANGE_FORMAT_VERSION {
        return Err(WorkbenchError::invalid(
            "This is not a supported project exchange package",
        ));
    }
    if manifest.store_schema_version > CURRENT_SCHEMA_VERSION {
        return Err(WorkbenchError::invalid(
            "Package was written by a newer Pipeline; update before importing",
        ));
    }
    if manifest.objects.len() > MAX_OBJECTS {
        return Err(WorkbenchError::invalid("Package lists too many objects"));
    }
    let mut seen = HashSet::new();
    for o in &manifest.objects {
        if !safe_archive_name(&o.id) || !seen.insert((o.kind.clone(), o.id.clone())) {
            return Err(WorkbenchError::invalid(
                "Package manifest lists unsafe or duplicate objects",
            ));
        }
        if !objects.contains_key(&format!("objects/{}/{}.json", o.kind, o.id)) {
            return Err(WorkbenchError::invalid(format!(
                "Package is missing object {}/{}",
                o.kind, o.id
            )));
        }
    }
    if objects.len() != manifest.objects.len() {
        return Err(WorkbenchError::invalid(
            "Package contains objects absent from its manifest",
        ));
    }
    for b in &manifest.blobs {
        if !safe_archive_name(&b.archive_path) || !b.archive_path.starts_with("blobs/") {
            return Err(WorkbenchError::invalid("Package blob path is unsafe"));
        }
        let Some((hash, size)) = blobs.get(&b.archive_path) else {
            return Err(WorkbenchError::invalid(format!(
                "Package is missing blob {}",
                b.archive_path
            )));
        };
        if *hash != b.sha256 || *size != b.size_bytes {
            return Err(WorkbenchError::invalid(format!(
                "Blob {} failed its hash check",
                b.archive_path
            )));
        }
    }
    if blobs.len() != manifest.blobs.len() {
        return Err(WorkbenchError::invalid(
            "Package contains blobs absent from its manifest",
        ));
    }
    Ok(Extracted {
        manifest,
        package_hash,
        objects,
        staged,
    })
}

pub fn inspect_exchange(store: &Store, path: &str) -> WorkbenchResult<ExchangeInspection> {
    let x = extract(path)?;
    let mut counts = BTreeMap::new();
    for o in &x.manifest.objects {
        *counts.entry(o.kind.clone()).or_insert(0) += 1;
    }
    let own = x
        .manifest
        .source_namespace
        .starts_with(&format!("{}:", instance_id(store)?));
    // An archived project takes no import until it is restored.
    let conn = store.connection()?;
    let mut statement = conn
        .prepare("SELECT DISTINCT i.workspace_id FROM exchange_imports i JOIN workspaces w ON w.id=i.workspace_id WHERE i.source_namespace=?1 AND w.archived_at IS NULL ORDER BY i.workspace_id")
        .map_err(err)?;
    let imported_into = statement
        .query_map([&x.manifest.source_namespace], |r| r.get(0))
        .map_err(err)?
        .collect::<Result<Vec<String>, _>>()
        .map_err(err)?;
    // A namespace is `<computer>:<project>`. The project part is the same on
    // each of a researcher's synced computers and after a restore.
    let same_project_into = match x.manifest.source_namespace.split_once(':') {
        Some((_, project)) if !project.is_empty() => conn
            .prepare("SELECT DISTINCT i.workspace_id FROM exchange_imports i JOIN workspaces w ON w.id=i.workspace_id WHERE i.source_namespace<>?1 AND substr(i.source_namespace,instr(i.source_namespace,':')+1)=?2 AND w.archived_at IS NULL ORDER BY i.workspace_id")
            .map_err(err)?
            .query_map(params![x.manifest.source_namespace, project], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<Vec<String>, _>>()
            .map_err(err)?
            .into_iter()
            .filter(|ws| !imported_into.contains(ws))
            .collect(),
        _ => Vec::new(),
    };
    Ok(ExchangeInspection {
        path: path.into(),
        package_hash: x.package_hash,
        workspace_name: x.manifest.workspace_name,
        source_namespace: x.manifest.source_namespace,
        created_at: x.manifest.created_at,
        workspace_root: x.manifest.workspace_root,
        counts,
        blob_count: x.manifest.blobs.len(),
        blob_bytes: x.manifest.blobs.iter().map(|b| b.size_bytes).sum(),
        exclusions: x.manifest.exclusions,
        external_references: x.manifest.external_references.len(),
        limitations: x.manifest.limitations,
        own_export: own,
        imported_into,
        same_project_into,
    })
}
