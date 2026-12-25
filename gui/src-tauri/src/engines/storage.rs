//! What Settings shows about each engine, and clearing up what an unfinished install
//! or removal left.
use super::{
    acquire_engine_guard, cleanup_gpu_runtime_at, current_install_progress, dir_size, exe,
    full_parser_support, gpu_recognition_listed, gpu_recognition_root_at, gpu_recognition_status,
    gpu_recognition_support, gpu_setup_message, gpu_stage_worth_keeping, paddle_full_parser_status,
    paddle_parser_root, parser_runtime_reusable_for_sidecar_refresh, pipeline_home,
    recognition_update_available_at, sweep_gpu_partials_at, ParserRelease, CURRENT, ENGINES,
    ENGINE_GENERATION, ENGINE_OPERATION_RUNNING, GPU_BACKUP_NAME, GPU_RECOGNITION_ID,
    GPU_STAGING_PREFIX, INSTALL_RUNNING, LEGACY, PADDLE_PARSER_RELEASE,
    PADDLE_RUNTIME_UPDATE_DOWNLOAD_MB,
};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::Mutex;

/// Parser output in progress, inside a paper's folder in the parser cache.
pub(crate) const PADDLE_FULL_STAGING_PREFIX: &str = ".full-parser-staging-";

#[derive(Debug, Clone, Serialize)]
pub struct EngineInstallProgress {
    pub engine_id: String,
    pub phases: BTreeMap<String, String>,
    pub log_lines: Vec<String>,
    pub download: Option<EngineDownloadProgress>,
}

/// The artifact being transferred right now.
#[derive(Debug, Clone, Serialize)]
pub struct EngineDownloadProgress {
    pub label: String,
    pub received_bytes: u64,
    /// Absent until the host reports a size, and when it never does.
    pub total_bytes: Option<u64>,
    pub bytes_per_second: u64,
    /// The connection failed and the download is waiting to reconnect.
    pub retrying: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub id: String,
    pub label: String,
    pub description: String,
    pub installed: bool,
    /// Installed once and no longer usable. Automatic PDF reading still
    /// chooses the parser then, so a review stops until it is repaired.
    pub damaged: bool,
    pub version: String,
    pub update_version: Option<String>,
    /// The installed parser works, and a newer page reader can replace the one
    /// it has. `est_download_mb` is then the size of that update alone.
    pub runtime_update: bool,
    pub entry_path: String,
    /// Reserved for status-compatible system engine reporting. Native managed
    /// engines leave this empty.
    pub system_path: String,
    pub est_download_mb: u64,
    pub est_disk_mb: u64,
    /// Size of the whole managed stack (shared across engines), in MB.
    pub managed_stack_mb: u64,
    pub installing: bool,
    pub install_progress: Option<EngineInstallProgress>,
    pub available: bool,
    pub unavailable_reason: String,
    pub setup_message: Option<String>,
}

/// Remove one exact app-owned path without ever following a symlink. Returns
/// false when the path is already absent.
pub(super) fn remove_owned_path(path: &Path) -> Result<bool, String> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(format!("Failed to inspect {}: {error}", path.display())),
    };
    if metadata.file_type().is_symlink() || metadata.is_file() {
        std::fs::remove_file(path)
            .map_err(|error| format!("Failed to remove {}: {error}", path.display()))?;
    } else if metadata.is_dir() {
        std::fs::remove_dir_all(path)
            .map_err(|error| format!("Failed to remove {}: {error}", path.display()))?;
    } else {
        return Err(format!(
            "Refusing to remove unexpected filesystem object {}",
            path.display()
        ));
    }
    Ok(true)
}

pub(super) fn path_present(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok()
}

pub(super) fn restore_owned_directory(backup: &Path, target: &Path) -> Result<bool, String> {
    let metadata = match std::fs::symlink_metadata(backup) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(error) => {
            return Err(format!(
                "Failed to inspect recovery backup {}: {error}",
                backup.display()
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        remove_owned_path(backup)?;
        return Ok(false);
    }
    std::fs::rename(backup, target).map_err(|error| {
        format!(
            "Failed to restore {} from {}: {error}",
            target.display(),
            backup.display()
        )
    })?;
    Ok(true)
}

pub(super) fn remove_children_matching(
    parent: &Path,
    mut matches: impl FnMut(&str) -> bool,
) -> Result<usize, String> {
    let entries = match std::fs::read_dir(parent) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(format!(
                "Failed to inspect managed engine directory {}: {error}",
                parent.display()
            ));
        }
    };
    let mut removed = 0usize;
    let mut errors = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                errors.push(format!(
                    "Failed to inspect an entry under {}: {error}",
                    parent.display()
                ));
                continue;
            }
        };
        let Some(name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        if matches(&name) {
            match remove_owned_path(&entry.path()) {
                Ok(true) => removed += 1,
                Ok(false) => {}
                Err(error) => errors.push(error),
            }
        }
    }
    if errors.is_empty() {
        Ok(removed)
    } else {
        Err(errors.join("; "))
    }
}

pub(super) fn collect_owned_removal(path: &Path, removed: &mut usize, errors: &mut Vec<String>) {
    match remove_owned_path(path) {
        Ok(true) => *removed += 1,
        Ok(false) => {}
        Err(error) => errors.push(error),
    }
}

/// Cheap commit-marker check for startup cleanup. The installer writes this
/// manifest only after the complete runtime and integrity inventory exist;
/// normal engine resolution performs the full cryptographic verification.
pub(super) fn parser_install_committed(parser_root: &Path) -> bool {
    release_committed(parser_root, CURRENT)
}

pub(super) fn release_committed(parser_root: &Path, pins: ParserRelease) -> bool {
    let manifest = parser_root
        .join("versions")
        .join(pins.release)
        .join("install.json");
    match std::fs::symlink_metadata(&manifest) {
        Ok(metadata)
            if metadata.is_file()
                && !metadata.file_type().is_symlink()
                && metadata.len() <= 2 * 1024 * 1024 => {}
        _ => return false,
    }
    std::fs::read(&manifest)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .is_some_and(|value| {
            value.get("engine").and_then(serde_json::Value::as_str) == Some("paddleocr-vl-parser")
                && value.get("release").and_then(serde_json::Value::as_str) == Some(pins.release)
                && value
                    .get("integrity_sha256")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|digest| {
                        digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                    })
        })
}

/// Whether a parser install was finished here, whether or not it still works.
/// The installer writes the parser's `install.json` last and removal deletes
/// the whole folder, so an interrupted first install and a removed parser have
/// none. The recognition folder is no evidence: a first install finishes it
/// before the parser. Any release counts, and so does the copy a repair sets
/// aside until its replacement works.
pub(super) fn parser_was_installed_at(native_root: &Path) -> bool {
    match std::fs::read_dir(native_root.join("paddleocr-parser").join("versions")) {
        Ok(entries) => entries
            .flatten()
            .any(|entry| path_present(&entry.path().join("install.json"))),
        // A folder that can't be read is not a folder that was never there.
        Err(error) => error.kind() != std::io::ErrorKind::NotFound,
    }
}

/// [`parser_was_installed_at`] for this computer. Automatic PDF reading asks
/// this, not whether the parser works, so a damaged one is never passed over.
pub(crate) fn full_parser_was_installed() -> bool {
    pipeline_home().is_ok_and(|home| parser_was_installed_at(&home.join("native")))
}

/// Resolve the global automatic PDF policy without introducing a fallback
/// between extractors. The chosen method remains authoritative for the run.
/// "local" is the same policy for a workflow that must not send the PDF to a
/// model: the Full Parser if it is installed, otherwise the text layer.
///
/// A parser that was installed and no longer works is still the method. The
/// review then stops and asks for a repair, instead of sending the PDF to a
/// model because a file went missing.
pub(crate) fn resolve_pdf_extractor(configured: &str) -> &str {
    if matches!(configured, "auto" | "local") {
        crate::settings::resolve_pdf_extractor_for_parser(configured, full_parser_was_installed())
    } else {
        configured
    }
}

/// Clean only installer-owned disposable paths. The caller must hold the
/// engine lock, which makes every staging and backup name here stale.
pub(super) fn cleanup_managed_engine_storage_at(
    native_root: &Path,
    current_parser_safe_to_keep: bool,
) -> Result<usize, String> {
    let mut removed = 0usize;
    let mut errors = Vec::new();

    // The native recognition stack swaps atomically. If activation was
    // interrupted before the new target appeared, put the old target back.
    match cleanup_gpu_runtime_at(native_root) {
        Ok(count) => removed += count,
        Err(error) => errors.push(error),
    }
    for pins in [CURRENT, LEGACY] {
        let paddle_target = native_root.join(pins.recognition_root);
        let paddle_backup = native_root.join(format!(".{}-backup", pins.recognition_root));
        if path_present(&paddle_backup) {
            if path_present(&paddle_target) {
                collect_owned_removal(&paddle_backup, &mut removed, &mut errors);
            } else {
                match restore_owned_directory(&paddle_backup, &paddle_target) {
                    Ok(true) => {}
                    Ok(false) => removed += 1,
                    Err(error) => errors.push(error),
                }
            }
        }
    }
    let gpu_target = gpu_recognition_root_at(native_root);
    let gpu_backup = native_root.join(GPU_BACKUP_NAME);
    if path_present(&gpu_backup) {
        if path_present(&gpu_target) {
            collect_owned_removal(&gpu_backup, &mut removed, &mut errors);
        } else {
            match restore_owned_directory(&gpu_backup, &gpu_target) {
                Ok(true) => {}
                Ok(false) => removed += 1,
                Err(error) => errors.push(error),
            }
        }
    }
    let now = std::time::SystemTime::now();
    match remove_children_matching(native_root, |name| {
        name.starts_with(".paddleocr-vl-staging-")
            || (name.starts_with(GPU_STAGING_PREFIX)
                && !gpu_stage_worth_keeping(&native_root.join(name), now))
    }) {
        Ok(count) => removed += count,
        Err(error) => errors.push(error),
    }
    match sweep_gpu_partials_at(native_root, now) {
        Ok(count) => removed += count,
        Err(error) => errors.push(error),
    }

    let parser_root = native_root.join("paddleocr-parser");
    let versions = parser_root.join("versions");
    let parser_target = versions.join(PADDLE_PARSER_RELEASE);
    let parser_backup = versions.join(format!(".{PADDLE_PARSER_RELEASE}-backup"));
    if path_present(&parser_backup) {
        if current_parser_safe_to_keep {
            collect_owned_removal(&parser_backup, &mut removed, &mut errors);
        } else {
            collect_owned_removal(&parser_target, &mut removed, &mut errors);
            if !path_present(&parser_target) {
                match restore_owned_directory(&parser_backup, &parser_target) {
                    Ok(_) => {}
                    Err(error) => errors.push(error),
                }
            }
        }
    } else if !current_parser_safe_to_keep && !path_present(&parser_target.join("install.json")) {
        // A current-release directory with neither a manifest nor a rollback
        // copy can only be an interrupted fresh installation. One whose
        // manifest is rejected is a damaged install: it stays until a repair
        // replaces it, or Automatic would take it for never installed.
        collect_owned_removal(&parser_target, &mut removed, &mut errors);
    }

    // A previous build may have stopped between staging a repair and
    // publishing its replacement. Preserve a committed legacy installation.
    let legacy_backup_name = format!(".{}-backup", LEGACY.release);
    let legacy_backup = versions.join(&legacy_backup_name);
    let legacy_target = versions.join(LEGACY.release);
    if path_present(&legacy_backup) && !path_present(&legacy_target) {
        if let Err(error) = restore_owned_directory(&legacy_backup, &legacy_target) {
            errors.push(error);
        }
    }
    // Only remove abandoned installer directories. A different build may
    // own a complete release, even if this build cannot execute it.
    let current_backup_name = format!(".{PADDLE_PARSER_RELEASE}-backup");
    match remove_children_matching(&versions, |name| {
        name != PADDLE_PARSER_RELEASE
            && name != LEGACY.release
            && name != current_backup_name
            && name != legacy_backup_name
            && !path_present(&versions.join(name).join("install.json"))
            && (name.starts_with("paddleocr-")
                || (name.starts_with(".paddleocr-") && name.ends_with("-backup")))
    }) {
        Ok(count) => removed += count,
        Err(error) => errors.push(error),
    }

    // uv's wheel/archive cache and the pre-versioned Python tree are install
    // inputs, not runtime dependencies. They are recreated on demand.
    collect_owned_removal(&parser_root.join("uv-cache"), &mut removed, &mut errors);
    collect_owned_removal(&parser_root.join("python"), &mut removed, &mut errors);

    let uv_runtime = parser_root.join("runtime");
    let uv_target = uv_runtime.join(exe("uv"));
    let uv_backup = uv_runtime.join(format!(".{}-backup", exe("uv")));
    if path_present(&uv_backup) {
        if path_present(&uv_target) {
            collect_owned_removal(&uv_backup, &mut removed, &mut errors);
        } else {
            let backup_is_file = std::fs::symlink_metadata(&uv_backup)
                .is_ok_and(|metadata| metadata.is_file() && !metadata.file_type().is_symlink());
            if backup_is_file {
                if let Err(error) = std::fs::rename(&uv_backup, &uv_target) {
                    errors.push(format!(
                        "Failed to restore {} from {}: {error}",
                        uv_target.display(),
                        uv_backup.display()
                    ));
                }
            } else {
                collect_owned_removal(&uv_backup, &mut removed, &mut errors);
            }
        }
    }
    match remove_children_matching(&uv_runtime, |name| name.starts_with(".uv-staging-")) {
        Ok(count) => removed += count,
        Err(error) => errors.push(error),
    }

    if errors.is_empty() {
        Ok(removed)
    } else {
        Err(errors.join("; "))
    }
}

pub(super) fn cleanup_managed_engine_storage_locked() -> Result<usize, String> {
    let home = pipeline_home()?;
    let native_root = home.join("native");
    let parser_root = native_root.join("paddleocr-parser");
    let parser_backup = parser_root
        .join("versions")
        .join(format!(".{PADDLE_PARSER_RELEASE}-backup"));
    // Only pay for full verification in the rare recovery case where cleanup
    // must choose between a newly activated target and its rollback copy.
    let parser_safe_to_keep = if path_present(&parser_backup) {
        parser_runtime_reusable_for_sidecar_refresh(&parser_root)
    } else {
        parser_install_committed(&parser_root)
    };
    cleanup_managed_engine_storage_at(&native_root, parser_safe_to_keep)
}

/// Startup maintenance for crashes and older releases. Another Pipeline
/// process that is actively installing owns the lock, in which case cleanup is
/// safely deferred to the next startup or install attempt.
pub fn cleanup_stale_managed_engine_storage() -> Result<usize, String> {
    let _guard = acquire_engine_guard(false)?;
    let parser_cache = pipeline_home()?.join("cache").join("paddleocr-vl-full");
    let staging = cleanup_parser_staging_at(&parser_cache);
    let managed = cleanup_managed_engine_storage_locked();
    Ok(managed? + staging?)
}

/// Remove parser output staged by an extraction that never finished, such as
/// one stopped by quitting. Caller must hold the engine guard: every live
/// extraction holds it from before its staging folder exists until after the
/// folder is gone, so a folder found here belongs to nobody.
pub(super) fn cleanup_parser_staging_at(cache_root: &Path) -> Result<usize, String> {
    let entries = match std::fs::read_dir(cache_root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(0),
        Err(error) => {
            return Err(format!(
                "Failed to inspect the parser cache {}: {error}",
                cache_root.display()
            ));
        }
    };
    let mut removed = 0;
    let mut errors = Vec::new();
    for entry in entries.flatten() {
        // Paper folders are real directories; never follow a link out.
        if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            continue;
        }
        match remove_children_matching(&entry.path(), |name| {
            name.starts_with(PADDLE_FULL_STAGING_PREFIX)
        }) {
            Ok(count) => removed += count,
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty() {
        Ok(removed)
    } else {
        Err(errors.join("; "))
    }
}

/// Start best-effort maintenance without extending the application's startup
/// critical path. The engine lock keeps this disjoint from install/uninstall.
pub fn schedule_stale_managed_engine_cleanup() {
    let _ = std::thread::Builder::new()
        .name("managed-engine-cleanup".to_string())
        .spawn(|| {
            if let Err(error) = cleanup_stale_managed_engine_storage() {
                eprintln!("Managed engine cleanup deferred: {error}");
            }
        });
}

/// Status of every registry engine.
pub fn engine_statuses() -> Vec<EngineStatus> {
    let stack_mb = pipeline_home()
        .map(|home| managed_runtime_bytes(&home.join("native")) / 1_000_000)
        .unwrap_or(0);
    let installing = INSTALL_RUNNING.load(Ordering::Acquire);
    let install_progress = if installing {
        current_install_progress()
    } else {
        None
    };

    ENGINES
        .iter()
        .filter(|spec| spec.id != GPU_RECOGNITION_ID || gpu_recognition_listed())
        .map(|spec| {
            let (entry, version, support) = match spec.id {
                "paddleocr-vl-parser" => {
                    let parser_status = paddle_full_parser_status().ok();
                    (
                        parser_status.as_ref().map(|status| status.script.clone()),
                        parser_status
                            .as_ref()
                            .map(|status| status.release.clone())
                            .unwrap_or_default(),
                        full_parser_support(),
                    )
                }
                GPU_RECOGNITION_ID => (
                    gpu_recognition_status(),
                    String::new(),
                    gpu_recognition_support(),
                ),
                _ => (None, String::new(), Err("Unknown engine".to_string())),
            };
            let unavailable_reason = support.as_ref().err().cloned().unwrap_or_default();
            let parser = spec.id == "paddleocr-vl-parser";
            let legacy = parser && (version == LEGACY.release || (entry.is_none()
                && paddle_parser_root().is_ok_and(|root| {
                    !parser_install_committed(&root)
                        && path_present(&root.join("versions").join(LEGACY.release))
                })));
            let runtime_update = parser
                && entry.is_some()
                && pipeline_home()
                    .is_ok_and(|home| recognition_update_available_at(&home.join("native")));
            let label = if legacy {
                "Full Parser 1.6 (older version)"
            } else {
                spec.label
            };
            let description = if legacy && entry.is_none() {
                "This 1.6 installation is incomplete. Update to install PaddleOCR-VL 1.8 with PP-DocLayoutV4, or remove the remaining files."
            } else if legacy {
                "You can keep using this version. Updating installs PaddleOCR-VL 1.8 with PP-DocLayoutV4 and removes 1.6 after verification."
            } else {
                spec.description
            };
            EngineStatus {
                id: spec.id.to_string(),
                label: label.to_string(),
                update_version: legacy.then(|| "1.8.0".into()),
                runtime_update,
                description: description.to_string(),
                installed: entry.is_some(),
                damaged: parser && entry.is_none() && full_parser_was_installed(),
                version,
                entry_path: entry
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
                system_path: String::new(),
                est_download_mb: if runtime_update {
                    PADDLE_RUNTIME_UPDATE_DOWNLOAD_MB
                } else {
                    spec.est_download_mb
                },
                est_disk_mb: spec.est_disk_mb,
                managed_stack_mb: stack_mb,
                installing: installing
                    && install_progress
                        .as_ref()
                        .is_none_or(|progress| progress.engine_id == spec.id),
                install_progress: install_progress
                    .clone()
                    .filter(|progress| progress.engine_id == spec.id),
                available: support.is_ok(),
                unavailable_reason,
                setup_message: if spec.id == GPU_RECOGNITION_ID {
                    gpu_setup_message()
                } else {
                    None
                },
            }
        })
        .collect()
}

// ── Install lifecycle ───────────────────────────────────────────────

/// One measurement of the managed runtime folder and the state it describes.
struct RuntimeSize {
    generation: u64,
    stamp: TreeStamp,
    bytes: u64,
}

static RUNTIME_SIZE: Mutex<Option<RuntimeSize>> = Mutex::new(None);

/// The size of the managed runtime folder. Walking it visits tens of thousands
/// of files, so a measurement is reused until an engine operation finishes or
/// the top two levels of the folder change. While an operation holds the
/// engine guard, every call walks the folder, so a running install still shows
/// its growth.
fn managed_runtime_bytes(native: &Path) -> u64 {
    cached_runtime_bytes(native, &RUNTIME_SIZE, || {
        (
            ENGINE_GENERATION.load(Ordering::SeqCst),
            ENGINE_OPERATION_RUNNING.load(Ordering::SeqCst),
        )
    })
}

/// [`managed_runtime_bytes`] with its cache and engine state supplied.
/// `state` gives the engine generation and whether an operation is running.
fn cached_runtime_bytes(
    native: &Path,
    cache: &Mutex<Option<RuntimeSize>>,
    state: impl Fn() -> (u64, bool),
) -> u64 {
    let lock = || cache.lock().unwrap_or_else(|error| error.into_inner());
    let (generation, busy) = state();
    let stamp = if busy { None } else { tree_stamp(native) };
    if let (Some(stamp), Some(cached)) = (stamp.as_ref(), lock().as_ref()) {
        if cached.generation == generation && &cached.stamp == stamp {
            return cached.bytes;
        }
    }
    let bytes = dir_size(native);
    // Keep only a walk that no engine operation or visible change overlapped.
    if let Some(stamp) = stamp {
        if state() == (generation, false) && tree_stamp(native).as_ref() == Some(&stamp) {
            *lock() = Some(RuntimeSize {
                generation,
                stamp,
                bytes,
            });
        }
    }
    bytes
}

/// Path, size and modification time of the folder and of everything in its
/// top two levels, sorted. Symbolic links are listed but never followed, as
/// in [`dir_size`]. `None` when the levels are too large to compare cheaply.
type TreeStamp = Vec<(PathBuf, u64, Option<std::time::SystemTime>)>;

fn tree_stamp(root: &Path) -> Option<TreeStamp> {
    const MAX_STAMP_ENTRIES: usize = 4096;
    let Ok(metadata) = std::fs::metadata(root) else {
        return Some(Vec::new());
    };
    let mut stamp = vec![(root.to_path_buf(), metadata.len(), metadata.modified().ok())];
    let mut level = vec![root.to_path_buf()];
    for _ in 0..2 {
        let mut next = Vec::new();
        for dir in level {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if metadata.is_dir() {
                    next.push(path.clone());
                }
                stamp.push((path, metadata.len(), metadata.modified().ok()));
                if stamp.len() > MAX_STAMP_ENTRIES {
                    return None;
                }
            }
        }
        level = next;
    }
    stamp.sort();
    Some(stamp)
}

#[cfg(test)]
mod runtime_size_tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64};

    #[test]
    fn the_runtime_size_is_reused_until_an_operation_or_a_visible_change() {
        let root = tempfile::tempdir().unwrap();
        let native = root.path().join("native");
        let deep = native.join("engine/versions/1.8/lib");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(deep.join("a.bin"), vec![0u8; 1000]).unwrap();
        let cache = Mutex::new(None);
        let generation = AtomicU64::new(0);
        let busy = AtomicBool::new(false);
        let measure = || {
            cached_runtime_bytes(&native, &cache, || {
                (
                    generation.load(Ordering::SeqCst),
                    busy.load(Ordering::SeqCst),
                )
            })
        };
        assert_eq!(measure(), 1000);

        // A change below the stamped levels is not seen until an engine
        // operation finishes.
        std::fs::write(deep.join("b.bin"), vec![0u8; 500]).unwrap();
        assert_eq!(measure(), 1000);
        generation.fetch_add(1, Ordering::SeqCst);
        assert_eq!(measure(), 1500);

        // A running operation is measured every time and not cached.
        busy.store(true, Ordering::SeqCst);
        std::fs::write(deep.join("c.bin"), vec![0u8; 250]).unwrap();
        assert_eq!(measure(), 1750);
        busy.store(false, Ordering::SeqCst);
        generation.fetch_add(1, Ordering::SeqCst);
        assert_eq!(measure(), 1750);

        // A file added or rewritten near the top is seen at once.
        std::fs::write(native.join("gpu-setup.json"), b"{}").unwrap();
        assert_eq!(measure(), 1752);
        std::fs::write(native.join("gpu-setup.json"), b"{\"a\":1}").unwrap();
        assert_eq!(measure(), 1757);
        std::fs::remove_dir_all(native.join("engine")).unwrap();
        assert_eq!(measure(), 7);
        std::fs::remove_dir_all(&native).unwrap();
        assert_eq!(measure(), 0);
    }
}
