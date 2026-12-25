use super::{
    acquire_engine_guard, active_release, exe, find_file_named, full_parser_support,
    installed_llama, native_model_committed, native_path, new_install_recognition_backend,
    paddle_parser_root, paddle_root, pipeline_home, release_committed, resolve_gpu_recognition,
    sha256_regular_file, venv_python, verify_install_integrity, LlamaBuild, PaddleEnginePaths,
    PaddleFullParserPaths, PaddleRecognition, ParserRelease, RecognitionBackend, CURRENT,
    INSTALL_INTEGRITY_SCHEMA, LEGACY, LLAMA_CPP_VERSION, MAX_INTEGRITY_MANIFEST_BYTES,
    MAX_LAYOUT_MODEL_EXTRACTED_BYTES, MAX_PADDLE_MODEL_BYTES, PADDLE_PARSER_SCRIPT,
    PADDLE_RUNTIME_VERSION, PYTHON_VERSION,
};
use std::io::Write;
use std::path::{Path, PathBuf};

pub(super) fn paddle_paths_at(root: &Path) -> Option<PaddleEnginePaths> {
    recognition_paths_at(root, CURRENT)
}

fn recognition_paths_at(root: &Path, pins: ParserRelease) -> Option<PaddleEnginePaths> {
    let server = find_file_named(root, &exe("llama-server"))?;
    let model = root.join("models").join(pins.model_file);
    let mmproj = root.join("models").join(pins.projector_file);
    let manifest_path = root.join("install.json");
    if !model.is_file() || !mmproj.is_file() || !manifest_path.is_file() {
        return None;
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest_path).ok()?).ok()?;
    let (_, artifact) = installed_llama(&manifest)?;
    if manifest.get("engine").and_then(serde_json::Value::as_str) != Some("paddleocr-vl")
        || manifest
            .get("model_version")
            .and_then(serde_json::Value::as_str)
            != Some(pins.model_version)
        || manifest
            .get("quantization")
            .and_then(serde_json::Value::as_str)
            != Some("Q8")
        || manifest
            .get("model_revision")
            .and_then(serde_json::Value::as_str)
            != Some(pins.revision)
        || manifest
            .get("runtime_archive")
            .and_then(serde_json::Value::as_str)
            != Some(artifact.filename)
        || manifest
            .get("model_sha256")
            .and_then(serde_json::Value::as_str)
            != Some(pins.model_hash)
        || manifest
            .get("mmproj_sha256")
            .and_then(serde_json::Value::as_str)
            != Some(pins.projector_hash)
        || manifest
            .get("integrity_schema")
            .and_then(serde_json::Value::as_u64)
            != Some(u64::from(INSTALL_INTEGRITY_SCHEMA))
    {
        return None;
    }
    let integrity_sha256 = manifest
        .get("integrity_sha256")
        .and_then(serde_json::Value::as_str)?
        .to_string();
    let model_relative = format!("models/{}", pins.model_file);
    let mmproj_relative = format!("models/{}", pins.projector_file);
    verify_install_integrity(
        root,
        &integrity_sha256,
        &[
            (model_relative.as_str(), pins.model_hash),
            (mmproj_relative.as_str(), pins.projector_hash),
        ],
    )
    .ok()?;
    Some(PaddleEnginePaths {
        server,
        model,
        mmproj,
        integrity_sha256,
        gpu: false,
    })
}

/// Resolve the complete managed Paddle stack. Partial installs are rejected
/// so extraction never starts with a missing projector or runtime library.
pub fn paddle_engine_paths() -> Result<PaddleEnginePaths, String> {
    let root = paddle_root()?;
    paddle_paths_at(&root).ok_or_else(|| {
        "The PaddleOCR-VL Full Parser recognition component is missing. Install or repair the Full Parser from Settings → PDF extraction."
            .to_string()
    })
}

#[derive(Debug, Clone)]
pub struct PaddleFullParserStatus {
    pub script: PathBuf,
    pub release: String,
}

pub(super) fn bounded_regular_file(path: &Path, max_bytes: u64) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| {
        metadata.is_file()
            && !metadata.file_type().is_symlink()
            && metadata.len() > 0
            && metadata.len() <= max_bytes
    })
}

pub(super) fn paddle_install_committed(root: &Path, pins: ParserRelease) -> bool {
    committed_llama_build(root, pins).is_some()
}

/// Whether this parser reads pages with a llama.cpp build from an earlier
/// release. It works as it is; the researcher chooses when to update it. The
/// 1.6 parser has its own update, and Windows installs that still use managed
/// llama.cpp keep it, because new ones read pages another way.
pub(super) fn recognition_update_available_at(native_root: &Path) -> bool {
    new_install_recognition_backend() == RecognitionBackend::ManagedLlama
        && active_release(&native_root.join("paddleocr-parser")).release == CURRENT.release
        && recognition_build_outdated(&native_root.join(CURRENT.recognition_root))
}

pub(super) fn recognition_build_outdated(root: &Path) -> bool {
    committed_llama_build(root, CURRENT).is_some_and(|build| build.version != LLAMA_CPP_VERSION)
}

fn committed_llama_build(root: &Path, pins: ParserRelease) -> Option<&'static LlamaBuild> {
    let manifest_path = root.join("install.json");
    if !bounded_regular_file(&manifest_path, 2 * 1024 * 1024)
        || !bounded_regular_file(
            &root.join("models").join(pins.model_file),
            MAX_PADDLE_MODEL_BYTES,
        )
        || !bounded_regular_file(
            &root.join("models").join(pins.projector_file),
            MAX_PADDLE_MODEL_BYTES,
        )
        || find_file_named(root, &exe("llama-server")).is_none()
    {
        return None;
    }
    std::fs::read(&manifest_path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .filter(|manifest| {
            manifest.get("engine").and_then(serde_json::Value::as_str) == Some("paddleocr-vl")
                && manifest
                    .get("model_version")
                    .and_then(serde_json::Value::as_str)
                    == Some(pins.model_version)
                && manifest
                    .get("model_revision")
                    .and_then(serde_json::Value::as_str)
                    == Some(pins.revision)
                && manifest
                    .get("model_sha256")
                    .and_then(serde_json::Value::as_str)
                    == Some(pins.model_hash)
                && manifest
                    .get("mmproj_sha256")
                    .and_then(serde_json::Value::as_str)
                    == Some(pins.projector_hash)
        })
        .and_then(|manifest| installed_llama(&manifest))
        .map(|(build, _)| build)
}

pub(super) fn paddle_full_parser_status_at(native_root: &Path) -> Option<PaddleFullParserStatus> {
    let parser_root = native_root.join("paddleocr-parser");
    let pins = active_release(&parser_root);
    let version_root = parser_root.join("versions").join(pins.release);
    let layout_model = version_root.join("models").join(pins.layout);
    let script = version_root.join("paddle_parser_sidecar.py");
    let recognition_committed = match installed_recognition_backend(&version_root) {
        Some(RecognitionBackend::BuiltIn) => native_model_committed(&version_root, pins),
        _ => paddle_install_committed(&native_root.join(pins.recognition_root), pins),
    };
    if !recognition_committed
        || !release_committed(&parser_root, pins)
        || !venv_python(&version_root.join("venv")).is_file()
        || !bounded_regular_file(&script, 2 * 1024 * 1024)
        || !bounded_regular_file(&version_root.join("packages.txt"), 2 * 1024 * 1024)
        || !bounded_regular_file(&version_root.join("pylock.toml"), 4 * 1024 * 1024)
        || !bounded_regular_file(&version_root.join("runtime-lock.json"), 1024 * 1024)
        || !bounded_regular_file(
            &version_root.join("integrity.json"),
            MAX_INTEGRITY_MANIFEST_BYTES,
        )
        || !bounded_regular_file(&layout_model.join("inference.json"), 16 * 1024 * 1024)
        || !bounded_regular_file(&layout_model.join("inference.yml"), 16 * 1024 * 1024)
        || !bounded_regular_file(
            &layout_model.join("inference.pdiparams"),
            MAX_LAYOUT_MODEL_EXTRACTED_BYTES,
        )
    {
        return None;
    }
    Some(PaddleFullParserStatus {
        script,
        release: pins.release.to_string(),
    })
}

/// Fast startup/status probe. This checks the installer's commit markers and
/// required file shapes only; extraction still uses `paddle_full_parser_paths`
/// for complete cryptographic verification before executing the parser.
pub fn paddle_full_parser_status() -> Result<PaddleFullParserStatus, String> {
    full_parser_support()?;
    let native_root = pipeline_home()?.join("native");
    paddle_full_parser_status_at(&native_root).ok_or_else(|| {
        "The managed PaddleOCR-VL Full Parser is incomplete. Install or repair it from Settings → PDF extraction."
            .to_string()
    })
}

/// Read which backend an install recorded, for the fast commit-marker checks.
/// Full verification reads the same value from its authenticated manifest.
pub(super) fn installed_recognition_backend(version_root: &Path) -> Option<RecognitionBackend> {
    let manifest = version_root.join("install.json");
    if !bounded_regular_file(&manifest, 2 * 1024 * 1024) {
        return None;
    }
    let manifest = serde_json::from_slice(&std::fs::read(manifest).ok()?).ok()?;
    RecognitionBackend::from_manifest(&manifest)
}

pub(super) struct VerifiedParserRuntime {
    pins: ParserRelease,
    pub(super) version_root: PathBuf,
    pub(super) manifest: serde_json::Value,
    pub(super) integrity_sha256: String,
}

/// Verify the installed parser runtime against its own install-time record.
///
/// The release identity — engine, selected release, and the
/// PaddleOCR/PaddlePaddle/Python versions it encodes — must match this
/// binary: the release name is the compatibility contract, and any material
/// runtime change must bump it. Provisioning provenance (`pylock.toml`,
/// `runtime-lock.json`, the package inventory, Python/uv build metadata) is
/// instead verified for self-consistency against the manifest digests and the
/// install integrity inventory recorded when the runtime was provisioned, so
/// a runtime installed by an older app build keeps verifying after the app
/// updates. The sidecar script is deliberately not checked here; callers pin
/// or refresh it against the binary's bundled copy.
pub(super) fn verified_parser_runtime_at(
    root: &Path,
    pins: ParserRelease,
) -> Option<VerifiedParserRuntime> {
    let version_root = root.join("versions").join(pins.release);
    let python = venv_python(&version_root.join("venv"));
    let manifest_path = version_root.join("install.json");
    let packages = version_root.join("packages.txt");
    let lock = version_root.join("pylock.toml");
    let runtime_lock = version_root.join("runtime-lock.json");
    let integrity = version_root.join("integrity.json");
    let layout_model = version_root.join("models").join(pins.layout);
    if !python.is_file()
        || !manifest_path.is_file()
        || !packages.is_file()
        || !lock.is_file()
        || !runtime_lock.is_file()
        || !integrity.is_file()
        || !layout_model.join("inference.json").is_file()
        || !layout_model.join("inference.yml").is_file()
        || !layout_model.join("inference.pdiparams").is_file()
    {
        return None;
    }
    if std::fs::metadata(&manifest_path).ok()?.len() > 2 * 1024 * 1024
        || std::fs::metadata(&packages).ok()?.len() > 2 * 1024 * 1024
    {
        return None;
    }
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&manifest_path).ok()?).ok()?;
    if manifest.get("engine").and_then(serde_json::Value::as_str) != Some("paddleocr-vl-parser")
        || manifest.get("release").and_then(serde_json::Value::as_str) != Some(pins.release)
        || manifest
            .get("paddleocr")
            .and_then(serde_json::Value::as_str)
            != Some(pins.package)
        || manifest
            .get("paddlepaddle")
            .and_then(serde_json::Value::as_str)
            != Some(PADDLE_RUNTIME_VERSION)
        || manifest.get("python").and_then(serde_json::Value::as_str) != Some(PYTHON_VERSION)
        || manifest
            .get("layout_ready")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
        || manifest
            .get("offline_model_runtime")
            .and_then(serde_json::Value::as_bool)
            != Some(true)
        || RecognitionBackend::from_manifest(&manifest).is_none()
        || manifest
            .get("integrity_schema")
            .and_then(serde_json::Value::as_u64)
            != Some(u64::from(INSTALL_INTEGRITY_SCHEMA))
    {
        return None;
    }
    let package_bytes = std::fs::read(&packages).ok()?;
    let package_digest = crate::sha256::hex(&package_bytes);
    if manifest
        .get("packages_sha256")
        .and_then(serde_json::Value::as_str)
        != Some(package_digest.as_str())
    {
        return None;
    }
    let lock_digest = sha256_regular_file(&lock, 4 * 1024 * 1024).ok()?;
    if manifest
        .get("lock_sha256")
        .and_then(serde_json::Value::as_str)
        != Some(lock_digest.as_str())
    {
        return None;
    }
    let runtime_lock_digest = sha256_regular_file(&runtime_lock, 1024 * 1024).ok()?;
    if manifest
        .get("runtime_lock_sha256")
        .and_then(serde_json::Value::as_str)
        != Some(runtime_lock_digest.as_str())
    {
        return None;
    }
    let integrity_sha256 = manifest
        .get("integrity_sha256")
        .and_then(serde_json::Value::as_str)?
        .to_string();
    verify_install_integrity(&version_root, &integrity_sha256, &[]).ok()?;
    Some(VerifiedParserRuntime {
        pins,
        version_root,
        manifest,
        integrity_sha256,
    })
}

/// Verify the runtime and its sidecar without requiring the separately
/// installed recognition component.
pub(super) fn verified_parser_sidecar_at(
    root: &Path,
) -> Option<(VerifiedParserRuntime, PathBuf, String)> {
    let verified = verified_parser_runtime_at(root, CURRENT)?;
    let (script, script_digest) = current_parser_sidecar(&verified)?;
    Some((verified, script, script_digest))
}

/// Check an already verified runtime's sidecar against this binary's bundled
/// copy, returning the script and its digest.
fn current_parser_sidecar(verified: &VerifiedParserRuntime) -> Option<(PathBuf, String)> {
    let script = verified.version_root.join("paddle_parser_sidecar.py");
    if !script.is_file() || std::fs::metadata(&script).ok()?.len() > 2 * 1024 * 1024 {
        return None;
    }
    // The sidecar is code this app executes, so unlike the provisioned
    // runtime it must match this binary's bundled copy exactly.
    let script_bytes = std::fs::read(&script).ok()?;
    let script_digest = crate::sha256::hex(&script_bytes);
    let expected_script_digest = crate::sha256::hex(PADDLE_PARSER_SCRIPT.as_bytes());
    if script_digest != expected_script_digest {
        return None;
    }
    if verified
        .manifest
        .get("sidecar_sha256")
        .and_then(serde_json::Value::as_str)
        != Some(script_digest.as_str())
        || verified
            .manifest
            .get("sidecar_contract")
            .and_then(serde_json::Value::as_u64)
            != Some(2)
    {
        return None;
    }
    Some((script, script_digest))
}

pub(super) fn paddle_full_parser_paths_at(root: &Path) -> Option<PaddleFullParserPaths> {
    let (verified, script, script_digest) = verified_parser_sidecar_at(root)?;
    full_parser_paths(verified, script, script_digest)
}

fn full_parser_paths(
    verified: VerifiedParserRuntime,
    script: PathBuf,
    script_digest: String,
) -> Option<PaddleFullParserPaths> {
    let pins = verified.pins;
    let version_root = verified.version_root;
    let recognition = match RecognitionBackend::from_manifest(&verified.manifest)? {
        RecognitionBackend::ManagedLlama => PaddleRecognition::Llama(recognition_paths_at(
            &pipeline_home()
                .ok()?
                .join("native")
                .join(pins.recognition_root),
            pins,
        )?),
        RecognitionBackend::BuiltIn => PaddleRecognition::BuiltIn {
            model_dir: version_root.join("models").join(pins.native_model),
        },
    };
    Some(PaddleFullParserPaths {
        python: venv_python(&version_root.join("venv")),
        script,
        model_cache: version_root.join("cache"),
        layout_model: version_root.join("models").join(pins.layout),
        recognition,
        release: pins.release.to_string(),
        integrity_sha256: verified.integrity_sha256,
        sidecar_sha256: script_digest,
    })
}

pub(super) fn parser_runtime_reusable_for_sidecar_refresh(root: &Path) -> bool {
    verified_parser_runtime_at(root, CURRENT).is_some()
}

fn atomic_replace_runtime_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("Managed runtime path has no parent: {}", path.display()))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Failed to create parser refresh file: {error}"))?;
    temporary
        .write_all(bytes)
        .map_err(|error| format!("Failed to write parser refresh file: {error}"))?;
    temporary
        .flush()
        .map_err(|error| format!("Failed to flush parser refresh file: {error}"))?;
    crate::safety::sync_file(temporary.as_file())
        .map_err(|error| format!("Failed to sync parser refresh file: {error}"))?;
    crate::safety::persist_file(temporary, path)
        .map_err(|error| format!("Failed to publish parser refresh file: {}", error.error))?;
    #[cfg(unix)]
    if let Ok(directory) = std::fs::File::open(parent) {
        crate::safety::sync_landed(&directory);
    }
    Ok(())
}

/// Caller must hold the managed-engine guard. Each file replacement is atomic;
/// if the process stops between the sidecar and manifest swaps, the next
/// guarded resolution observes the digest mismatch and completes the refresh.
/// Outcome of a sidecar-only refresh. `AlreadyCurrent` must short-circuit an
/// install: falling through would rebuild a healthy multi-GB runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SidecarRefresh {
    NotReusable,
    AlreadyCurrent,
    Refreshed,
}

pub(super) fn refresh_paddle_parser_sidecar_locked(root: &Path) -> Result<SidecarRefresh, String> {
    let Some(verified) = verified_parser_runtime_at(root, CURRENT) else {
        return Ok(SidecarRefresh::NotReusable);
    };
    if current_parser_sidecar(&verified).is_some() {
        return Ok(SidecarRefresh::AlreadyCurrent);
    }
    refresh_verified_sidecar(verified)?;
    Ok(SidecarRefresh::Refreshed)
}

/// Only the two files outside the integrity inventory change. Keep the
/// verified tree under the same engine guard and read both replacements back.
fn refresh_verified_sidecar(
    mut verified: VerifiedParserRuntime,
) -> Result<(VerifiedParserRuntime, PathBuf, String), String> {
    let version_root = &verified.version_root;
    let script = version_root.join("paddle_parser_sidecar.py");
    let manifest_path = version_root.join("install.json");
    let expected_digest = crate::sha256::hex(PADDLE_PARSER_SCRIPT.as_bytes());
    let manifest = &mut verified.manifest;
    atomic_replace_runtime_file(&script, PADDLE_PARSER_SCRIPT.as_bytes())?;
    manifest["sidecar_sha256"] = serde_json::Value::String(expected_digest);
    manifest["sidecar_contract"] = serde_json::Value::from(2);
    atomic_replace_runtime_file(
        &manifest_path,
        &serde_json::to_vec_pretty(&manifest)
            .map_err(|error| format!("Failed to serialize parser manifest: {error}"))?,
    )?;
    let error = "The refreshed parser sidecar failed its integrity check";
    if !bounded_regular_file(&manifest_path, 2 * 1024 * 1024)
        || std::fs::read(&manifest_path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
            .as_ref()
            != Some(&verified.manifest)
    {
        return Err(error.into());
    }
    let (script, digest) = current_parser_sidecar(&verified).ok_or(error)?;
    Ok((verified, script, digest))
}

/// Keep the managed installation fixed through validation and native extraction.
/// The same cross-process gate protects install, repair, cleanup and uninstall.
pub(crate) fn paddle_full_parser_lease(
    use_gpu: bool,
) -> Result<
    (
        PaddleFullParserPaths,
        std::sync::Arc<super::installer_io::InstallGuard>,
    ),
    String,
> {
    let lease = std::sync::Arc::new(acquire_engine_guard(false)?);
    full_parser_support()?;
    let root = paddle_parser_root()?;
    let mut paths = resolve_full_parser_locked(&root)?.ok_or_else(|| {
        "PaddleOCR-VL Full Parser is not installed or failed verification. \
         Install or repair it from Settings → PDF extraction."
            .to_string()
    })?;
    if use_gpu {
        let pins = if paths.release == LEGACY.release {
            LEGACY
        } else {
            CURRENT
        };
        if let Some(engine) = resolve_gpu_recognition(pins)? {
            paths.recognition = PaddleRecognition::Llama(engine);
        }
    }
    Ok((paths, lease))
}

/// Resolve the parser for one lease from a single verification of the pinned
/// runtime. A full verification walks every runtime file, so repeating it
/// within one guard hold only adds latency. Caller must hold the
/// managed-engine guard, which keeps the verified tree fixed until extraction
/// ends.
pub(super) fn resolve_full_parser_locked(
    root: &Path,
) -> Result<Option<PaddleFullParserPaths>, String> {
    let pins = active_release(root);
    let Some(verified) = verified_parser_runtime_at(root, pins) else {
        return Ok(None);
    };
    let (verified, script, digest) = match current_parser_sidecar(&verified) {
        Some((script, digest)) => (verified, script, digest),
        // An app update may bundle a newer sidecar than the one on disk. The
        // pinned runtime verified, so refresh the sidecar in place and installs
        // provisioned by older app builds keep working without a reinstall. A
        // failure is surfaced instead of being collapsed into a generic "not
        // installed" message.
        None => refresh_verified_sidecar(verified)?,
    };
    Ok(full_parser_paths(verified, script, digest))
}

/// Runtime environment for the private parser process. Model weights and
/// caches remain inside Pipeline's managed root and user-site imports are
/// disabled so a global Python installation cannot alter extraction.
pub fn paddle_full_parser_env(paths: &PaddleFullParserPaths) -> Vec<(String, String)> {
    paddle_full_parser_env_at(&paths.model_cache)
}

pub(super) fn paddle_full_parser_env_at(model_cache: &Path) -> Vec<(String, String)> {
    let model_cache = native_path(model_cache);
    let managed_home = model_cache.to_string_lossy().to_string();
    vec![
        // pathlib.Path.home() uses USERPROFILE on Windows and HOME on Unix.
        // Point both at the app-owned cache because the managed environment
        // deliberately clears the user's ambient Python configuration.
        ("HOME".to_string(), managed_home.clone()),
        ("USERPROFILE".to_string(), managed_home),
        (
            "PADDLE_PDX_CACHE_HOME".to_string(),
            model_cache.to_string_lossy().to_string(),
        ),
        (
            "HF_HOME".to_string(),
            model_cache
                .join("huggingface")
                .to_string_lossy()
                .to_string(),
        ),
        ("HF_HUB_OFFLINE".to_string(), "1".to_string()),
        (
            "PADDLE_PDX_DISABLE_MODEL_SOURCE_CHECK".to_string(),
            "True".to_string(),
        ),
        ("PYTHONNOUSERSITE".to_string(), "1".to_string()),
        ("PYTHONUTF8".to_string(), "1".to_string()),
        ("PIP_DISABLE_PIP_VERSION_CHECK".to_string(), "1".to_string()),
    ]
}

/// Total size in bytes of a directory tree. Best-effort; unreadable entries
/// are skipped.
pub(super) fn dir_size(root: &Path) -> u64 {
    const MAX_ENTRIES: usize = 500_000;
    const MAX_ELAPSED: std::time::Duration = std::time::Duration::from_secs(2);
    let Ok(canonical_root) = root.canonicalize() else {
        return 0;
    };
    let mut total = 0u64;
    let mut stack = vec![canonical_root.clone()];
    let mut visited_dirs = std::collections::HashSet::new();
    let mut entries_seen = 0usize;
    let started = std::time::Instant::now();
    while let Some(dir) = stack.pop() {
        if entries_seen >= MAX_ENTRIES || started.elapsed() >= MAX_ELAPSED {
            break;
        }
        let Ok(canonical_dir) = dir.canonicalize() else {
            continue;
        };
        if !canonical_dir.starts_with(&canonical_root)
            || !visited_dirs.insert(canonical_dir.clone())
        {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&canonical_dir) else {
            continue;
        };
        for entry in entries.flatten() {
            entries_seen += 1;
            if entries_seen > MAX_ENTRIES || started.elapsed() >= MAX_ELAPSED {
                break;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file() {
                if let Ok(meta) = entry.metadata() {
                    total = total.saturating_add(meta.len());
                }
            }
        }
    }
    total
}

// ── Status ──────────────────────────────────────────────────────────

/// How long an extraction waits for the optional graphics-card step to yield.
const GPU_STEP_YIELD_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// Acquire through `acquire`, waiting while the engine gate is held by anything
/// but a user's install: another extraction, which can take as long as its
/// document, a detached runtime verification that a cancelled extraction left
/// running, or the optional graphics-card step, which yields to the document.
/// `on_wait` runs once, with what the wait is for, when the first attempt finds
/// the gate busy. Dropping the future stops the wait, so cancellation works at
/// any point.
pub(crate) async fn acquire_waiting_on_engine_gate<T: Send + 'static>(
    acquire: impl Fn() -> Result<T, String> + Send + Sync + Clone + 'static,
    on_wait: impl FnOnce(&'static str) + Send,
) -> Result<T, String> {
    let mut on_wait = Some(on_wait);
    let mut yielding_since = None;
    loop {
        tokio::task::spawn_blocking(super::installer_io::record_engine_demand)
            .await
            .map_err(|error| format!("Engine gate task failed: {error}"))?;
        let attempt = acquire.clone();
        match tokio::task::spawn_blocking(attempt)
            .await
            .map_err(|error| format!("Engine gate task failed: {error}"))?
        {
            Ok(value) => return Ok(value),
            Err(error)
                if error.contains("already running")
                    && super::installer_io::engine_gate_busy_without_install() =>
            {
                if let Some(on_wait) = on_wait.take() {
                    on_wait("Waiting for the PDF parser to finish another document…");
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            Err(error) if super::installer_io::gpu_step_holds_gate(&error) => {
                let since = *yielding_since.get_or_insert_with(std::time::Instant::now);
                if since.elapsed() > GPU_STEP_YIELD_WAIT {
                    return Err(error);
                }
                if let Some(on_wait) = on_wait.take() {
                    on_wait(
                        "Pausing graphics card setup so the PDF parser can read this document…",
                    );
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
            Err(error) => return Err(error),
        }
    }
}
