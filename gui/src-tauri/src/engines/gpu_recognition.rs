//! Optional graphics-card recognition for the Full Parser on Windows.
//!
//! The engine installer downloads a signed llama.cpp Vulkan runtime and the
//! GGUF model files it reads. Older bundled runtimes remain usable. Once it is
//! installed, recognition runs through the same managed server as macOS and
//! Linux, and page layout stays on the processor. Researchers turn it off with
//! `paddle_use_gpu`. Extraction never moves between devices on its own.

use super::{
    active_release, bind_gpu_runtime, bounded_regular_file, check_install_space,
    current_parser_installed, download_verified_resuming, emit_phase, ensure_gpu_runtime,
    gpu_runtime_committed, gpu_runtime_outdated, gpu_server, install_space_requirement, log,
    paddle_model_url, paddle_parser_root, path_present, pipeline_home, probe_exit_error,
    probe_start_error, remove_children_matching, remove_owned_path, rename_when_free,
    verify_install_integrity, write_install_integrity, EngineSpec, PaddleEnginePaths,
    ParserRelease, CURRENT, GPU_RUNTIME_DIR, INSTALL_CANCEL, INSTALL_INTEGRITY_SCHEMA, LEGACY,
    LLAMA_CPP_VERSION, MAX_PADDLE_MODEL_BYTES, PADDLE_MMPROJ_FILE, PADDLE_MMPROJ_SHA256,
    PADDLE_MODEL_FILE, PADDLE_MODEL_REVISION, PADDLE_MODEL_SHA256,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

pub(super) const GPU_RECOGNITION_ID: &str = "paddleocr-vl-gpu";
const GPU_BACKEND: &str = "Vulkan";
const GPU_MANIFEST_ENGINE: &str = "paddleocr-vl-gpu";
pub(super) const GPU_STAGING_PREFIX: &str = ".paddleocr-vl-gpu-staging-";
pub(super) const GPU_BACKUP_NAME: &str = ".paddleocr-vl-gpu-backup";
/// Model downloads in progress. They outlive a paused or cancelled attempt so
/// the next one resumes instead of starting the 1.7 GB again.
pub(super) const GPU_PARTIAL_NAME: &str = ".paddleocr-vl-gpu-partial";
/// How long a finished download waits for another try at moving into place.
const GPU_STAGE_KEEP: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 60 * 60);
const DEVICE_PROBE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const DEVICE_PROBE_OUTPUT_BYTES: usize = 256 * 1024;

pub(super) fn gpu_recognition_root_at(native_root: &Path) -> PathBuf {
    native_root.join("paddleocr-vl-gpu")
}

fn gpu_recognition_root() -> Result<PathBuf, String> {
    Ok(gpu_recognition_root_at(&pipeline_home()?.join("native")))
}

/// Other platforms retain their existing managed recognition backend.
pub(super) fn gpu_recognition_listed_for(os: &str, arch: &str) -> bool {
    os == "windows" && arch == "x86_64"
}

pub(super) fn gpu_recognition_listed() -> bool {
    gpu_recognition_listed_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) fn gpu_recognition_support_for(
    supported_platform: bool,
    parser_installed: bool,
) -> Result<(), String> {
    if !supported_platform {
        return Err("Graphics card recognition requires 64-bit Windows.".to_string());
    }
    if !parser_installed {
        return Err("Install the Full Parser first.".to_string());
    }
    Ok(())
}

pub(super) fn gpu_recognition_support() -> Result<(), String> {
    gpu_recognition_support_for(gpu_recognition_listed(), current_parser_installed())
}

/// The Vulkan devices `llama-server --list-devices` printed. An empty list
/// means llama.cpp would run on the processor, far slower than built-in
/// recognition.
pub(super) fn vulkan_devices(listing: &str) -> Vec<String> {
    listing
        .lines()
        .map(str::trim)
        .filter(|line| {
            line.strip_prefix(GPU_BACKEND).is_some_and(|rest| {
                let digits = rest.chars().take_while(char::is_ascii_digit).count();
                digits > 0 && rest[digits..].starts_with(':')
            })
        })
        .map(str::to_owned)
        .collect()
}

pub(super) fn probe_devices(server: &Path) -> Result<Vec<String>, String> {
    let mut probe = std::process::Command::new(server);
    probe.arg("--list-devices");
    let output =
        crate::process::run_bounded(&mut probe, DEVICE_PROBE_TIMEOUT, DEVICE_PROBE_OUTPUT_BYTES)
            .map_err(|error| probe_start_error("llama-server", &error))?;
    if !output.status.success() || output.stdout_truncated {
        return Err(probe_exit_error(
            "The graphics card runtime",
            output.status.code(),
        ));
    }
    Ok(vulkan_devices(&String::from_utf8_lossy(&output.stdout)))
}

fn gpu_manifest_matches(manifest: &serde_json::Value, pins: ParserRelease) -> bool {
    let text = |key: &str| manifest.get(key).and_then(serde_json::Value::as_str);
    text("engine") == Some(GPU_MANIFEST_ENGINE)
        && text("model_revision") == Some(pins.revision)
        && text("model_sha256") == Some(pins.model_hash)
        && text("mmproj_sha256") == Some(pins.projector_hash)
        && manifest
            .get("integrity_schema")
            .and_then(serde_json::Value::as_u64)
            == Some(u64::from(INSTALL_INTEGRITY_SCHEMA))
}

/// Cheap commit-marker check. Only a directory the installer finished has a
/// readable manifest.
pub(super) fn gpu_install_committed(root: &Path) -> bool {
    gpu_release_committed(root, CURRENT)
}

pub(super) fn gpu_release_committed(root: &Path, pins: ParserRelease) -> bool {
    let manifest = root.join("install.json");
    bounded_regular_file(&manifest, 2 * 1024 * 1024)
        && bounded_regular_file(
            &root.join("models").join(pins.model_file),
            MAX_PADDLE_MODEL_BYTES,
        )
        && bounded_regular_file(
            &root.join("models").join(pins.projector_file),
            MAX_PADDLE_MODEL_BYTES,
        )
        && std::fs::read(&manifest)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|manifest| gpu_manifest_matches(&manifest, pins))
}

pub(super) fn gpu_paths_at(root: &Path, server: &Path) -> Option<PaddleEnginePaths> {
    gpu_paths_pinned_at(
        root,
        server,
        CURRENT,
        CURRENT.model_hash,
        CURRENT.projector_hash,
    )
}

fn gpu_paths_pinned_at(
    root: &Path,
    server: &Path,
    pins: ParserRelease,
    model_sha256: &str,
    mmproj_sha256: &str,
) -> Option<PaddleEnginePaths> {
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(root.join("install.json")).ok()?).ok()?;
    if !gpu_manifest_matches(&manifest, pins) {
        return None;
    }
    let models_integrity = manifest
        .get("integrity_sha256")
        .and_then(serde_json::Value::as_str)?;
    let model_relative = format!("models/{}", pins.model_file);
    let mmproj_relative = format!("models/{}", pins.projector_file);
    verify_install_integrity(
        root,
        models_integrity,
        &[
            (model_relative.as_str(), model_sha256),
            (mmproj_relative.as_str(), mmproj_sha256),
        ],
    )
    .ok()?;
    // Bind the pinned engine version; managed runtime integrity is bound by
    // the resolver as well, before any extraction can execute it.
    let integrity_sha256 = crate::sha256::hex(format!(
        "{models_integrity}:{LLAMA_CPP_VERSION}:{GPU_BACKEND}"
    ));
    Some(PaddleEnginePaths {
        server: server.to_path_buf(),
        model: root.join("models").join(pins.model_file),
        mmproj: root.join("models").join(pins.projector_file),
        integrity_sha256,
        gpu: true,
    })
}

/// Models installed by an earlier app release: a manifest for this engine
/// whose pinned revision, hashes or integrity schema differ from this
/// release's. Setup replaces them; none of their files is used meanwhile.
fn gpu_models_outdated_at(root: &Path) -> bool {
    let manifest = root.join("install.json");
    bounded_regular_file(&manifest, 2 * 1024 * 1024)
        && std::fs::read(&manifest)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .is_some_and(|manifest| {
                manifest.get("engine").and_then(serde_json::Value::as_str)
                    == Some(GPU_MANIFEST_ENGINE)
                    && !gpu_manifest_matches(&manifest, CURRENT)
            })
}

/// Whether installed graphics card support is waiting to be replaced after an
/// app update changed the pinned runtime or models. Extraction then uses the
/// processor rather than failing.
pub(crate) fn gpu_update_pending() -> bool {
    gpu_recognition_listed()
        && gpu_recognition_root().is_ok_and(|root| {
            path_present(&root.join("install.json"))
                && (gpu_models_outdated_at(&root) || gpu_runtime_outdated())
        })
}

/// Resolve graphics-card recognition for an extraction. An absent component,
/// or one an app update left outdated, means built-in recognition. A damaged
/// one stops the run rather than quietly moving a researcher's documents to
/// the processor.
pub(super) fn resolve_gpu_recognition_at(
    root: &Path,
    server: Option<&Path>,
) -> Result<Option<PaddleEnginePaths>, String> {
    if !path_present(&root.join("install.json")) || gpu_models_outdated_at(root) {
        return Ok(None);
    }
    // An app upgrade may leave existing models awaiting the optional runtime.
    // Corrupt managed runtimes are rejected by gpu_server before this point.
    let Some(server) = server else {
        return Ok(None);
    };
    gpu_paths_at(root, server)
        .map(Some)
        .ok_or_else(|| {
            "Graphics card recognition failed verification. Repair it from Settings → Reviews → PDF reading, or turn off Use graphics card."
                .to_string()
        })
}

pub(super) fn resolve_gpu_recognition(
    pins: ParserRelease,
) -> Result<Option<PaddleEnginePaths>, String> {
    if !gpu_recognition_listed() {
        return Ok(None);
    }
    let root = gpu_recognition_root()?;
    if !path_present(&root.join("install.json")) {
        return Ok(None);
    }
    let server = match gpu_server() {
        Ok(server) => server,
        // Signed, but from an earlier release: wait for setup to replace it.
        Err(_) if gpu_runtime_outdated() => return Ok(None),
        Err(error) => return Err(error),
    };
    let binary = server.as_ref().map(|server| server.path.as_path());
    let paths = if pins.release == LEGACY.release {
        let Some(binary) = binary else {
            return Ok(None);
        };
        Some(gpu_paths_pinned_at(&root, binary, pins, pins.model_hash, pins.projector_hash)
            .ok_or("Legacy graphics card recognition failed verification. Update the parser or turn off Use graphics card in Settings → Reviews → PDF reading.")?)
    } else {
        resolve_gpu_recognition_at(&root, binary)?
    };
    Ok(paths
        .zip(server)
        .map(|(paths, server)| bind_gpu_runtime(paths, &server)))
}

pub(super) fn gpu_recognition_status() -> Option<PathBuf> {
    let root = gpu_recognition_root().ok()?;
    let pins = active_release(&paddle_parser_root().ok()?);
    (gpu_release_committed(&root, pins) && gpu_runtime_committed()).then_some(root)
}

/// Whether the installed component passes full verification. Repair is
/// offered on every install, so a sound copy must not cost another 1.9 GB.
pub(super) async fn gpu_recognition_sound() -> Result<bool, String> {
    let target = gpu_recognition_root()?;
    tokio::task::spawn_blocking(move || {
        gpu_server()
            .ok()
            .flatten()
            .is_some_and(|server| gpu_paths_at(&target, &server.path).is_some())
    })
    .await
    .map_err(|error| format!("Graphics card check failed: {error}"))
}

pub(super) async fn install_gpu_recognition(
    app: &crate::emit::EventBus,
    spec: &EngineSpec,
) -> Result<bool, String> {
    gpu_recognition_support()?;
    emit_phase(app, spec.id, "gpu", "running");
    let result = async {
        let server = ensure_gpu_runtime(app).await?;
        let probe_server = server.path.clone();
        let devices = tokio::task::spawn_blocking(move || probe_devices(&probe_server))
            .await
            .map_err(|error| format!("Graphics card check failed: {error}"))??;
        if devices.is_empty() {
            log(
                app,
                "No supported graphics card was found. The PDF parser will use the processor.",
            );
            return Ok(false);
        }
        log(app, format!("Found {}", devices.join("; ")));
        install_gpu_files(app, spec, &server.path).await?;
        Ok(true)
    }
    .await;
    emit_phase(
        app,
        spec.id,
        "gpu",
        if result.is_ok() { "done" } else { "failed" },
    );
    result
}

async fn install_gpu_files(
    app: &crate::emit::EventBus,
    spec: &EngineSpec,
    server: &Path,
) -> Result<(), String> {
    // Runtime upgrades and repair preserve already verified GPU models.
    let existing = gpu_recognition_root()?;
    let check_server = server.to_path_buf();
    if tokio::task::spawn_blocking(move || gpu_paths_at(&existing, &check_server).is_some())
        .await
        .map_err(|error| error.to_string())?
    {
        log(app, "Using the graphics card model files already installed");
        return Ok(());
    }

    let native_dir = pipeline_home()?.join("native");
    std::fs::create_dir_all(&native_dir)
        .map_err(|error| format!("Failed to create native engine directory: {error}"))?;
    let stage_root = native_dir.clone();
    let stage_server = server.to_path_buf();
    let finished = tokio::task::spawn_blocking(move || {
        reusable_gpu_stage(&stage_root, |stage| {
            gpu_paths_at(stage, &stage_server).is_some()
        })
    })
    .await
    .map_err(|error| format!("Graphics card check failed: {error}"))?;
    let stage = match finished {
        Some(stage) => {
            log(app, "Using the model files already downloaded");
            stage
        }
        None => {
            let (plan, required) =
                install_space_requirement(GPU_RECOGNITION_ID, false, false, false)?;
            if let Ok(free) = crate::disk_space::available_space(&native_dir) {
                check_install_space(free, plan, required)?;
            }
            download_gpu_stage(app, &native_dir, server).await?
        }
    };
    if INSTALL_CANCEL.load(Ordering::Acquire) {
        return Err("Install cancelled".to_string());
    }

    let target = gpu_recognition_root()?;
    let backup = native_dir.join(GPU_BACKUP_NAME);
    remove_owned_path(&backup)?;
    if target.exists() {
        rename_when_free(&target, &backup)
            .await
            .map_err(|error| format!("Failed to stage the previous model: {error}"))?;
    }
    if let Err(error) = rename_when_free(&stage, &target).await {
        if backup.exists() {
            let _ = rename_when_free(&backup, &target).await;
        }
        return Err(format!(
            "Failed to activate graphics card recognition: {error}"
        ));
    }
    let _ = remove_owned_path(&backup);
    log(app, format!("{} installed", spec.label));
    Ok(())
}

const GPU_MODEL_FILES: [(&str, &str, &str); 2] = [
    (
        PADDLE_MODEL_FILE,
        PADDLE_MODEL_SHA256,
        "PaddleOCR-VL Q8 model",
    ),
    (
        PADDLE_MMPROJ_FILE,
        PADDLE_MMPROJ_SHA256,
        "PaddleOCR-VL vision projector",
    ),
];

/// A partial download is named for the digest it must reach, so a file left
/// by a release that pinned other models is never resumed.
fn gpu_partial_file(sha256: &str) -> String {
    format!("{sha256}.part")
}

/// Remove partial model downloads that no attempt will resume: those for
/// models this release does not pin, and those untouched for a week.
pub(super) fn sweep_gpu_partials_at(
    native_root: &Path,
    now: std::time::SystemTime,
) -> Result<usize, String> {
    let partials = native_root.join(GPU_PARTIAL_NAME);
    let current = GPU_MODEL_FILES.map(|(_, sha256, _)| gpu_partial_file(sha256));
    remove_children_matching(&partials, |name| {
        !current.iter().any(|file| file == name)
            || std::fs::symlink_metadata(partials.join(name))
                .and_then(|metadata| metadata.modified())
                .map_or(true, |written| {
                    now.duration_since(written)
                        .is_ok_and(|age| age >= GPU_STAGE_KEEP)
                })
    })
}

/// Downloads and verifies the model files, then assembles them in a new
/// staging folder, returned once it is complete. Downloads resume from what
/// an earlier, paused attempt left, so pausing for a document costs nothing.
async fn download_gpu_stage(
    app: &crate::emit::EventBus,
    native_dir: &Path,
    server: &Path,
) -> Result<PathBuf, String> {
    let partials = native_dir.join(GPU_PARTIAL_NAME);
    std::fs::create_dir_all(&partials)
        .map_err(|error| format!("Failed to create the model download folder: {error}"))?;
    for (filename, sha256, label) in GPU_MODEL_FILES {
        download_verified_resuming(
            app,
            &[paddle_model_url(filename)],
            &partials.join(gpu_partial_file(sha256)),
            sha256,
            MAX_PADDLE_MODEL_BYTES,
            label,
        )
        .await?;
    }
    if INSTALL_CANCEL.load(Ordering::Acquire) {
        return Err("Install cancelled".to_string());
    }
    let staging = tempfile::Builder::new()
        .prefix(GPU_STAGING_PREFIX)
        .tempdir_in(native_dir)
        .map_err(|error| format!("Failed to create graphics card staging directory: {error}"))?;
    let model_dir = staging.path().join("models");
    std::fs::create_dir_all(&model_dir)
        .map_err(|error| format!("Failed to create model directory: {error}"))?;
    for (filename, sha256, _) in GPU_MODEL_FILES {
        std::fs::rename(
            partials.join(gpu_partial_file(sha256)),
            model_dir.join(filename),
        )
        .map_err(|error| format!("Failed to stage {filename}: {error}"))?;
    }
    let stage_root = staging.path().to_path_buf();
    let integrity_sha256 =
        tokio::task::spawn_blocking(move || write_install_integrity(&stage_root, &["models"]))
            .await
            .map_err(|error| format!("Graphics card check failed: {error}"))??;
    let manifest = serde_json::json!({
        "engine": GPU_MANIFEST_ENGINE,
        "model_version": "1.8",
        "quantization": "Q8",
        "model_revision": PADDLE_MODEL_REVISION,
        "model_sha256": PADDLE_MODEL_SHA256,
        "mmproj_sha256": PADDLE_MMPROJ_SHA256,
        "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
        "integrity_sha256": integrity_sha256,
    });
    std::fs::write(
        staging.path().join("install.json"),
        serde_json::to_vec_pretty(&manifest)
            .map_err(|error| format!("Failed to serialize install manifest: {error}"))?,
    )
    .map_err(|error| format!("Failed to write install manifest: {error}"))?;
    let stage_root = staging.path().to_path_buf();
    let stage_server = server.to_path_buf();
    let complete =
        tokio::task::spawn_blocking(move || gpu_paths_at(&stage_root, &stage_server).is_some())
            .await
            .map_err(|error| format!("Graphics card check failed: {error}"))?;
    if !complete {
        return Err("The staged graphics card model is incomplete".to_string());
    }
    let stage = staging.keep();
    if INSTALL_CANCEL.load(Ordering::Acquire) {
        // A complete, verified stage is kept for the next attempt to move
        // into place (see `reusable_gpu_stage`).
        return Err("Install cancelled".to_string());
    }
    Ok(stage)
}

/// Whether cleanup leaves this staging folder: a finished download that could
/// not be moved into place, until the next attempt or the end of its keep.
pub(super) fn gpu_stage_worth_keeping(stage: &Path, now: std::time::SystemTime) -> bool {
    std::fs::symlink_metadata(stage).is_ok_and(|metadata| metadata.is_dir())
        && gpu_install_committed(stage)
        && std::fs::metadata(stage.join("install.json"))
            .and_then(|metadata| metadata.modified())
            .is_ok_and(|written| {
                now.duration_since(written)
                    .is_ok_and(|age| age < GPU_STAGE_KEEP)
            })
}

/// A finished download from an earlier attempt. One that fails `verified` is
/// removed, so nothing unverified is ever moved into place.
fn reusable_gpu_stage(native_dir: &Path, verified: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let now = std::time::SystemTime::now();
    for entry in std::fs::read_dir(native_dir).ok()?.flatten() {
        let stage = entry.path();
        let staged = entry
            .file_name()
            .to_string_lossy()
            .starts_with(GPU_STAGING_PREFIX);
        if !staged || !gpu_stage_worth_keeping(&stage, now) {
            continue;
        }
        if verified(&stage) {
            return Some(stage);
        }
        let _ = remove_owned_path(&stage);
    }
    None
}

pub(super) async fn uninstall_gpu_recognition(app: &crate::emit::EventBus) -> Result<(), String> {
    let root = gpu_recognition_root()?;
    let runtime = pipeline_home()?.join("native").join(GPU_RUNTIME_DIR);
    tokio::task::spawn_blocking(move || {
        remove_owned_path(&root)?;
        remove_owned_path(&runtime)
    })
    .await
    .map_err(|error| format!("Managed engine cleanup task failed: {error}"))??;
    log(app, "Graphics card recognition uninstalled");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::cleanup_managed_engine_storage_at;
    use super::*;

    fn committed_component(root: &Path) -> String {
        let models = root.join("models");
        std::fs::create_dir_all(&models).unwrap();
        std::fs::write(models.join(PADDLE_MODEL_FILE), "model").unwrap();
        std::fs::write(models.join(PADDLE_MMPROJ_FILE), "projector").unwrap();
        let integrity = write_install_integrity(root, &["models"]).unwrap();
        std::fs::write(
            root.join("install.json"),
            serde_json::to_vec(&serde_json::json!({
                "engine": GPU_MANIFEST_ENGINE,
                "model_revision": PADDLE_MODEL_REVISION,
                "model_sha256": PADDLE_MODEL_SHA256,
                "mmproj_sha256": PADDLE_MMPROJ_SHA256,
                "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
                "integrity_sha256": integrity,
            }))
            .unwrap(),
        )
        .unwrap();
        integrity
    }

    #[test]
    fn only_windows_x64_lists_graphics_card_recognition() {
        assert!(gpu_recognition_listed_for("windows", "x86_64"));
        assert!(!gpu_recognition_listed_for("windows", "aarch64"));
        assert!(!gpu_recognition_listed_for("macos", "aarch64"));
        assert!(!gpu_recognition_listed_for("linux", "x86_64"));
    }

    #[test]
    fn support_names_what_is_missing() {
        assert!(gpu_recognition_support_for(true, true).is_ok());
        assert!(gpu_recognition_support_for(false, true)
            .unwrap_err()
            .contains("64-bit Windows"));
        assert!(gpu_recognition_support_for(true, false)
            .unwrap_err()
            .contains("Install the Full Parser first"));
    }

    #[test]
    fn only_vulkan_devices_count_as_a_usable_graphics_card() {
        let listing = "load_backend: loaded Vulkan backend from ggml-vulkan.dll\n\
            Available devices:\n  \
            Vulkan0: NVIDIA GeForce RTX 4070 (12282 MiB, 11000 MiB free)\n  \
            Vulkan1: AMD Radeon 780M (8192 MiB, 8000 MiB free)\n  \
            RPC0: remote\n";
        assert_eq!(
            vulkan_devices(listing),
            vec![
                "Vulkan0: NVIDIA GeForce RTX 4070 (12282 MiB, 11000 MiB free)",
                "Vulkan1: AMD Radeon 780M (8192 MiB, 8000 MiB free)",
            ]
        );
        assert!(vulkan_devices("Available devices:\n").is_empty());
        assert!(vulkan_devices("Vulkan backend failed to load\n").is_empty());
    }

    #[test]
    fn an_absent_component_keeps_built_in_recognition() {
        let root = tempfile::tempdir().unwrap();
        let resolved = resolve_gpu_recognition_at(root.path(), None).unwrap();
        assert!(resolved.is_none());
    }

    #[test]
    fn a_verified_component_binds_the_bundled_server_version() {
        let root = tempfile::tempdir().unwrap();
        let models_integrity = committed_component(root.path());
        let server = root.path().join("llama-server.exe");
        let resolved = gpu_paths_pinned_at(
            root.path(),
            &server,
            CURRENT,
            &crate::sha256::hex("model"),
            &crate::sha256::hex("projector"),
        )
        .unwrap();
        assert!(resolved.gpu);
        assert_eq!(resolved.server, server);
        assert_ne!(resolved.integrity_sha256, models_integrity);
        assert!(gpu_install_committed(root.path()));
    }

    #[test]
    fn a_damaged_component_stops_extraction_instead_of_changing_device() {
        let root = tempfile::tempdir().unwrap();
        committed_component(root.path());
        std::fs::write(root.path().join("models").join(PADDLE_MODEL_FILE), "other").unwrap();
        let server = root.path().join("llama-server.exe");
        assert!(gpu_paths_pinned_at(
            root.path(),
            &server,
            CURRENT,
            &crate::sha256::hex("model"),
            &crate::sha256::hex("projector")
        )
        .is_none());
        let error = resolve_gpu_recognition_at(root.path(), Some(&server)).unwrap_err();
        assert!(error.contains("turn off Use graphics card"));
    }

    fn stage_in(native: &Path, name: &str) -> PathBuf {
        let stage = native.join(format!("{GPU_STAGING_PREFIX}{name}"));
        committed_component(&stage);
        stage
    }

    #[test]
    fn a_finished_download_survives_cleanup_and_is_reused() {
        let native = tempfile::tempdir().unwrap();
        let stage = stage_in(native.path(), "finished");
        let partial = native.path().join(format!("{GPU_STAGING_PREFIX}partial"));
        std::fs::create_dir_all(partial.join("models")).unwrap();
        cleanup_managed_engine_storage_at(native.path(), true).unwrap();
        assert!(stage.is_dir());
        assert!(!partial.exists());
        assert_eq!(reusable_gpu_stage(native.path(), |_| true), Some(stage));
    }

    #[test]
    fn a_kept_download_that_fails_verification_is_removed() {
        let native = tempfile::tempdir().unwrap();
        let stage = stage_in(native.path(), "damaged");
        assert_eq!(reusable_gpu_stage(native.path(), |_| false), None);
        assert!(!stage.exists());
    }

    #[test]
    fn a_kept_download_does_not_outlast_its_keep() {
        let native = tempfile::tempdir().unwrap();
        let stage = stage_in(native.path(), "old");
        let now = std::time::SystemTime::now();
        assert!(gpu_stage_worth_keeping(&stage, now));
        assert!(!gpu_stage_worth_keeping(&stage, now + GPU_STAGE_KEEP));
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_folder_is_never_kept_as_a_download() {
        let native = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        committed_component(elsewhere.path());
        let link = native.path().join(format!("{GPU_STAGING_PREFIX}link"));
        std::os::unix::fs::symlink(elsewhere.path(), &link).unwrap();
        assert!(!gpu_stage_worth_keeping(
            &link,
            std::time::SystemTime::now()
        ));
    }

    #[test]
    fn models_from_an_earlier_release_use_the_processor_until_setup_replaces_them() {
        let root = tempfile::tempdir().unwrap();
        committed_component(root.path());
        let manifest_path = root.path().join("install.json");
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&manifest_path).unwrap()).unwrap();
        manifest["model_revision"] = serde_json::json!("earlier-revision");
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        let server = root.path().join("llama-server.exe");
        assert!(gpu_models_outdated_at(root.path()));
        assert!(resolve_gpu_recognition_at(root.path(), Some(&server))
            .unwrap()
            .is_none());
        // A manifest that is not this engine's is damaged, not outdated.
        manifest["engine"] = serde_json::json!("something-else");
        std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        assert!(!gpu_models_outdated_at(root.path()));
        assert!(resolve_gpu_recognition_at(root.path(), Some(&server)).is_err());
    }

    #[test]
    fn existing_models_can_use_cpu_while_optional_runtime_download_is_pending() {
        let root = tempfile::tempdir().unwrap();
        committed_component(root.path());
        assert!(resolve_gpu_recognition_at(root.path(), None)
            .unwrap()
            .is_none());
    }

    #[test]
    fn partial_model_downloads_survive_cleanup_until_they_are_stale() {
        let native = tempfile::tempdir().unwrap();
        let partials = native.path().join(GPU_PARTIAL_NAME);
        std::fs::create_dir_all(&partials).unwrap();
        let current = partials.join(gpu_partial_file(PADDLE_MODEL_SHA256));
        std::fs::write(&current, b"first half").unwrap();
        std::fs::write(partials.join("0000.part"), b"an earlier release").unwrap();
        let now = std::time::SystemTime::now();

        assert_eq!(sweep_gpu_partials_at(native.path(), now).unwrap(), 1);
        assert_eq!(std::fs::read(&current).unwrap(), b"first half");
        // Partials are not staging folders, so storage cleanup keeps them.
        cleanup_managed_engine_storage_at(native.path(), true).unwrap();
        assert!(current.exists());

        assert_eq!(
            sweep_gpu_partials_at(native.path(), now + GPU_STAGE_KEEP).unwrap(),
            1
        );
        assert!(!current.exists());
    }
}
