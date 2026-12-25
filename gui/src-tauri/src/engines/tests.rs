use super::*;
use std::io::Write;
use std::sync::atomic::Ordering;
use std::sync::Mutex;

mod gate;
mod installed_parser;
mod unpacking;

#[test]
fn checksums_are_well_formed() {
    for checksum in [
        PADDLE_MODEL_SHA256,
        PADDLE_MMPROJ_SHA256,
        PADDLE_LAYOUT_MODEL_SHA256,
    ] {
        assert_eq!(checksum.len(), 64);
        assert!(checksum.chars().all(|c| c.is_ascii_hexdigit()));
    }
    for build in LLAMA_BUILDS {
        for artifact in build.artifacts {
            assert_eq!(artifact.sha256.len(), 64, "{}", artifact.filename);
            assert!(artifact.sha256.chars().all(|c| c.is_ascii_hexdigit()));
            assert!(artifact.filename.contains(build.version));
        }
    }
    for artifact in UV_ARTIFACTS {
        assert_eq!(artifact.sha256.len(), 64, "{}", artifact.target);
        assert!(artifact.sha256.chars().all(|c| c.is_ascii_hexdigit()));
    }
    for artifact in PYTHON_ARTIFACTS {
        for checksum in [artifact.sha256, artifact.lock_sha256] {
            assert_eq!(checksum.len(), 64, "{}", artifact.target);
            assert!(checksum.chars().all(|c| c.is_ascii_hexdigit()));
        }
        assert_eq!(
            crate::sha256::hex(artifact.lock.as_bytes()),
            artifact.lock_sha256,
            "{}",
            artifact.target
        );
    }
}

#[test]
fn managed_bootstrap_digest_is_bounded() {
    let mut file = tempfile::NamedTempFile::new().unwrap();
    file.write_all(b"abc").unwrap();
    assert_eq!(
        sha256_regular_file(file.path(), 3).unwrap(),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(sha256_regular_file(file.path(), 2).is_err());
}

#[test]
fn registry_has_unique_ids() {
    let mut ids = std::collections::HashSet::new();
    for e in ENGINES {
        assert!(ids.insert(e.id), "duplicate engine id {}", e.id);
    }
    assert_eq!(
        ids,
        std::collections::HashSet::from(["paddleocr-vl-parser", GPU_RECOGNITION_ID])
    );
    assert!(engine("paddleocr-vl").is_ok());
}

#[test]
fn managed_engine_cleanup_removes_only_installer_owned_leftovers() {
    let native = tempfile::tempdir().unwrap();
    let native_root = native.path();
    let parser_root = native_root.join("paddleocr-parser");
    let uv_name = exe("uv");
    let uv_backup_name = format!(".{uv_name}-backup");
    let versions = parser_root.join("versions");
    let current = versions.join(PADDLE_PARSER_RELEASE);
    let current_backup = versions.join(format!(".{PADDLE_PARSER_RELEASE}-backup"));
    let old_release = versions.join("paddleocr-3.7.0-paddle-3.2.1-r1");

    for path in [
        native_root.join("paddleocr-vl"),
        native_root.join(".paddleocr-vl-backup"),
        native_root.join(".paddleocr-vl-staging-abandoned"),
        current.clone(),
        current_backup.clone(),
        old_release.clone(),
        parser_root.join("uv-cache"),
        parser_root.join("python"),
        parser_root.join("models"),
        parser_root.join("runtime/.uv-staging-abandoned"),
    ] {
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("fixture"), b"fixture").unwrap();
    }
    std::fs::write(parser_root.join("runtime").join(&uv_name), b"uv").unwrap();
    std::fs::write(parser_root.join("runtime").join(&uv_backup_name), b"old uv").unwrap();
    std::fs::create_dir_all(versions.join("notes")).unwrap();
    std::fs::create_dir_all(native_root.join("unrelated-engine-data")).unwrap();

    let removed = cleanup_managed_engine_storage_at(native_root, true).unwrap();
    assert!(removed >= 7);
    assert!(native_root.join("paddleocr-vl").is_dir());
    assert!(!native_root.join(".paddleocr-vl-backup").exists());
    assert!(!native_root.join(".paddleocr-vl-staging-abandoned").exists());
    assert!(current.is_dir());
    assert!(!current_backup.exists());
    assert!(!old_release.exists());
    assert!(!parser_root.join("uv-cache").exists());
    assert!(!parser_root.join("python").exists());
    assert!(!parser_root.join("runtime/.uv-staging-abandoned").exists());
    assert!(!parser_root.join("runtime").join(&uv_backup_name).exists());

    // Runtime data and names outside the installer's namespaces survive.
    assert!(parser_root.join("models/fixture").is_file());
    assert!(parser_root.join("runtime").join(&uv_name).is_file());
    assert!(versions.join("notes").is_dir());
    assert!(native_root.join("unrelated-engine-data").is_dir());
}

#[test]
fn managed_engine_cleanup_recovers_interrupted_swaps() {
    let native = tempfile::tempdir().unwrap();
    let native_root = native.path();
    let uv_name = exe("uv");
    let uv_backup_name = format!(".{uv_name}-backup");
    let base_backup = native_root.join(".paddleocr-vl-backup");
    std::fs::create_dir_all(&base_backup).unwrap();
    std::fs::write(base_backup.join("previous"), b"base").unwrap();

    let parser_root = native_root.join("paddleocr-parser");
    let versions = parser_root.join("versions");
    let current = versions.join(PADDLE_PARSER_RELEASE);
    let current_backup = versions.join(format!(".{PADDLE_PARSER_RELEASE}-backup"));
    std::fs::create_dir_all(&current).unwrap();
    std::fs::write(current.join("partial"), b"partial").unwrap();
    std::fs::create_dir_all(&current_backup).unwrap();
    std::fs::write(current_backup.join("previous"), b"parser").unwrap();
    std::fs::create_dir_all(parser_root.join("runtime")).unwrap();
    std::fs::write(parser_root.join("runtime").join(&uv_backup_name), b"uv").unwrap();

    cleanup_managed_engine_storage_at(native_root, false).unwrap();

    assert!(native_root.join("paddleocr-vl/previous").is_file());
    assert!(!base_backup.exists());
    assert!(current.join("previous").is_file());
    assert!(!current.join("partial").exists());
    assert!(!current_backup.exists());
    assert!(parser_root.join("runtime").join(&uv_name).is_file());
    assert!(!parser_root.join("runtime").join(&uv_backup_name).exists());
    assert_eq!(
        cleanup_managed_engine_storage_at(native_root, true).unwrap(),
        0
    );
}

#[test]
fn managed_engine_cleanup_drops_unrecoverable_partial_parser() {
    let native = tempfile::tempdir().unwrap();
    let current = native
        .path()
        .join("paddleocr-parser/versions")
        .join(PADDLE_PARSER_RELEASE);
    std::fs::create_dir_all(&current).unwrap();
    std::fs::write(current.join("partial"), b"partial").unwrap();

    cleanup_managed_engine_storage_at(native.path(), false).unwrap();

    assert!(!current.exists());
}

#[test]
fn parser_cleanup_commit_marker_is_bounded_and_release_specific() {
    let parser = tempfile::tempdir().unwrap();
    let version = parser.path().join("versions").join(PADDLE_PARSER_RELEASE);
    std::fs::create_dir_all(&version).unwrap();
    let manifest = version.join("install.json");
    std::fs::write(&manifest, b"not json").unwrap();
    assert!(!parser_install_committed(parser.path()));

    std::fs::write(
        &manifest,
        serde_json::to_vec(&serde_json::json!({
            "engine": "paddleocr-vl-parser",
            "release": "obsolete",
            "integrity_sha256": "0".repeat(64),
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(!parser_install_committed(parser.path()));

    std::fs::write(
        &manifest,
        serde_json::to_vec(&serde_json::json!({
            "engine": "paddleocr-vl-parser",
            "release": PADDLE_PARSER_RELEASE,
            "integrity_sha256": "0".repeat(64),
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(parser_install_committed(parser.path()));
}

#[test]
fn windows_code_integrity_blocks_explain_smart_app_control() {
    for code in [0xC0E9_0002_u32, 0xC0E9_0007, 0xC000_0428] {
        let message = probe_exit_error("llama-server", Some(code as i32));
        assert!(message.contains("Smart App Control"), "{message}");
    }
    let refused = "Failed to start subprocess: An Application Control policy has blocked \
                   this file. (os error 4551)";
    assert!(probe_start_error("llama-server", refused).contains("Smart App Control"));
}

#[test]
fn other_probe_failures_keep_their_diagnostics() {
    assert_eq!(
        probe_exit_error("llama-server", Some(0xC000_0135_u32 as i32)),
        "llama-server failed its validation check (exit code 0xC0000135)"
    );
    assert_eq!(
        probe_exit_error("llama-server", None),
        "llama-server failed its validation check"
    );
    assert_eq!(
        probe_start_error("llama-server", "Subprocess timed out after 15s"),
        "llama-server validation failed: Subprocess timed out after 15s"
    );
}

#[test]
fn new_windows_installs_use_built_in_recognition() {
    assert_eq!(
        recognition_backend_for("windows", "x86_64"),
        RecognitionBackend::BuiltIn
    );
    for (os, arch) in [
        ("macos", "aarch64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
        ("windows", "aarch64"),
    ] {
        assert_eq!(
            recognition_backend_for(os, arch),
            RecognitionBackend::ManagedLlama
        );
    }
}

#[test]
fn recognition_backend_round_trips_through_the_manifest() {
    for backend in [
        RecognitionBackend::ManagedLlama,
        RecognitionBackend::BuiltIn,
    ] {
        let manifest = serde_json::json!({ "recognition_backend": backend.manifest_value() });
        assert_eq!(RecognitionBackend::from_manifest(&manifest), Some(backend));
    }
    assert_eq!(
        RecognitionBackend::from_manifest(&serde_json::json!({ "recognition_backend": "other" })),
        None
    );
    assert_eq!(
        RecognitionBackend::from_manifest(&serde_json::json!({})),
        None
    );
}

#[test]
fn native_model_files_are_pinned_and_fit_the_integrity_limits() {
    assert_eq!(NATIVE_MODEL_REVISION.len(), 40);
    assert!(NATIVE_MODEL_FILES.iter().all(|file| {
        file.sha256.len() == 64
            && file.sha256.chars().all(|c| c.is_ascii_hexdigit())
            && file.bytes > 0
            && file.bytes <= MAX_INTEGRITY_FILE_BYTES
            && !file.name.ends_with(".py")
    }));
    for required in ["inference.yml", "config.json", "model.safetensors"] {
        assert!(NATIVE_MODEL_FILES.iter().any(|file| file.name == required));
    }
}

#[test]
fn built_in_parser_status_needs_no_llama_component() {
    let native = tempfile::tempdir().unwrap();
    let parser = native.path().join("paddleocr-parser");
    let version = parser.join("versions").join(PADDLE_PARSER_RELEASE);
    let layout = version.join("models/PP-DocLayoutV4_infer");
    let python = venv_python(&version.join("venv"));
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&layout).unwrap();
    std::fs::write(&python, b"python").unwrap();
    for path in [
        version.join("paddle_parser_sidecar.py"),
        version.join("packages.txt"),
        version.join("pylock.toml"),
        version.join("runtime-lock.json"),
        version.join("integrity.json"),
        layout.join("inference.json"),
        layout.join("inference.yml"),
        layout.join("inference.pdiparams"),
    ] {
        std::fs::write(path, b"fixture").unwrap();
    }
    std::fs::write(
        version.join("install.json"),
        serde_json::to_vec(&serde_json::json!({
            "engine": "paddleocr-vl-parser",
            "release": PADDLE_PARSER_RELEASE,
            "recognition_backend": RecognitionBackend::BuiltIn.manifest_value(),
            "integrity_sha256": "0".repeat(64),
        }))
        .unwrap(),
    )
    .unwrap();
    assert!(paddle_full_parser_status_at(native.path()).is_none());

    let model = native_model_dir(&version);
    std::fs::create_dir_all(&model).unwrap();
    for file in NATIVE_MODEL_FILES {
        std::fs::write(model.join(file.name), b"x").unwrap();
    }
    assert!(paddle_full_parser_status_at(native.path()).is_some());
    assert!(!native.path().join(CURRENT.recognition_root).exists());
}

/// The recognition folder as the installer leaves it, with small files.
pub(super) fn write_recognition_fixture(native: &Path) {
    let base = native.join(CURRENT.recognition_root);
    let base_models = base.join("models");
    let base_runtime = base.join("runtime");
    std::fs::create_dir_all(&base_models).unwrap();
    std::fs::create_dir_all(&base_runtime).unwrap();
    std::fs::write(base_models.join(PADDLE_MODEL_FILE), b"model").unwrap();
    std::fs::write(base_models.join(PADDLE_MMPROJ_FILE), b"projector").unwrap();
    std::fs::write(base_runtime.join(exe("llama-server")), b"server").unwrap();
    let llama = llama_artifact().unwrap();
    std::fs::write(
        base.join("install.json"),
        serde_json::to_vec(&serde_json::json!({
            "engine": "paddleocr-vl",
            "model_version": "1.8",
            "model_revision": PADDLE_MODEL_REVISION,
            "llama_cpp_version": LLAMA_CPP_VERSION,
            "runtime_sha256": llama.sha256,
            "model_sha256": PADDLE_MODEL_SHA256,
            "mmproj_sha256": PADDLE_MMPROJ_SHA256,
        }))
        .unwrap(),
    )
    .unwrap();
}

/// The parser folder as the installer leaves it, with small files. Everything
/// but `install.json`, which the installer writes last, is also what an
/// interrupted install can leave.
pub(super) fn write_parser_fixture(native: &Path) -> PathBuf {
    let parser = native.join("paddleocr-parser");
    let version = parser.join("versions").join(PADDLE_PARSER_RELEASE);
    let layout = version.join("models/PP-DocLayoutV4_infer");
    let python = venv_python(&version.join("venv"));
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::create_dir_all(&layout).unwrap();
    std::fs::write(&python, b"python").unwrap();
    for (path, contents) in [
        (
            version.join("paddle_parser_sidecar.py"),
            b"script".as_slice(),
        ),
        (version.join("packages.txt"), b"packages".as_slice()),
        (version.join("pylock.toml"), b"lock".as_slice()),
        (version.join("runtime-lock.json"), b"runtime".as_slice()),
        (version.join("integrity.json"), b"integrity".as_slice()),
        (layout.join("inference.json"), b"json".as_slice()),
        (layout.join("inference.yml"), b"yaml".as_slice()),
        (layout.join("inference.pdiparams"), b"params".as_slice()),
    ] {
        std::fs::write(path, contents).unwrap();
    }
    std::fs::write(
        version.join("install.json"),
        serde_json::to_vec(&serde_json::json!({
            "engine": "paddleocr-vl-parser",
            "release": PADDLE_PARSER_RELEASE,
            "integrity_sha256": "0".repeat(64),
        }))
        .unwrap(),
    )
    .unwrap();
    version
}

#[test]
fn parser_status_probe_uses_committed_file_shapes() {
    let native = tempfile::tempdir().unwrap();
    write_recognition_fixture(native.path());
    let version = write_parser_fixture(native.path());

    let status = paddle_full_parser_status_at(native.path()).unwrap();
    assert_eq!(status.release, PADDLE_PARSER_RELEASE);
    assert_eq!(status.script, version.join("paddle_parser_sidecar.py"));

    let models = native.path().join(CURRENT.recognition_root).join("models");
    std::fs::remove_file(models.join(PADDLE_MMPROJ_FILE)).unwrap();
    assert!(paddle_full_parser_status_at(native.path()).is_none());
}

#[cfg(unix)]
#[test]
fn managed_engine_cleanup_unlinks_staging_symlinks_without_following_them() {
    let native = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let protected = outside.path().join("keep");
    std::fs::write(&protected, b"keep").unwrap();
    let staging_link = native.path().join(".paddleocr-vl-staging-symlink");
    std::os::unix::fs::symlink(outside.path(), &staging_link).unwrap();

    cleanup_managed_engine_storage_at(native.path(), false).unwrap();

    assert!(!staging_link.exists());
    assert!(protected.is_file());
}

#[test]
fn llama_artifacts_cover_desktop_release_platforms() {
    for (os, arch) in [
        ("macos", "aarch64"),
        ("linux", "aarch64"),
        ("linux", "x86_64"),
        ("windows", "aarch64"),
        ("windows", "x86_64"),
    ] {
        assert!(
            llama_artifact_for(os, arch).is_some(),
            "missing llama.cpp artifact for {os}/{arch}"
        );
    }
    assert!(llama_artifact_for("linux", "riscv64").is_none());
    // llama.cpp stopped publishing Intel Mac builds, and the parser never
    // supported those computers.
    assert!(llama_artifact_for("macos", "x86_64").is_none());
    assert!(full_parser_support_for("macos", "x86_64").is_err());
}

#[test]
fn full_parser_support_is_explicit_for_release_platforms() {
    assert!(full_parser_support_for("macos", "aarch64").is_ok());
    assert!(full_parser_support_for("windows", "x86_64").is_ok());
    assert!(full_parser_support_for("linux", "x86_64").is_ok());
    assert!(full_parser_support_for("macos", "x86_64")
        .unwrap_err()
        .contains("Intel Macs"));
    assert!(full_parser_support_for("windows", "aarch64").is_err());
}

#[test]
fn uv_artifacts_cover_supported_full_parser_platforms() {
    for (os, arch) in [
        ("macos", "aarch64"),
        ("windows", "x86_64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
    ] {
        assert!(
            uv_artifact_for(os, arch).is_some(),
            "missing uv for {os}/{arch}"
        );
    }
}

#[test]
fn python_artifacts_and_locks_cover_supported_full_parser_platforms() {
    let runtime_lock: serde_json::Value = serde_json::from_str(PADDLE_PARSER_RUNTIME_LOCK).unwrap();
    assert_eq!(
        runtime_lock
            .get("release")
            .and_then(serde_json::Value::as_str),
        Some(PADDLE_PARSER_RELEASE)
    );
    assert_eq!(
        runtime_lock
            .pointer("/python/version")
            .and_then(serde_json::Value::as_str),
        Some(PYTHON_VERSION)
    );
    assert_eq!(
        runtime_lock
            .pointer("/layoutModel/url")
            .and_then(serde_json::Value::as_str),
        Some(PADDLE_LAYOUT_MODEL_URL)
    );
    assert_eq!(
        runtime_lock
            .pointer("/layoutModel/sha256")
            .and_then(serde_json::Value::as_str),
        Some(PADDLE_LAYOUT_MODEL_SHA256)
    );
    for (os, arch) in [
        ("macos", "aarch64"),
        ("windows", "x86_64"),
        ("linux", "x86_64"),
        ("linux", "aarch64"),
    ] {
        let artifact = python_artifact_for(os, arch)
            .unwrap_or_else(|| panic!("missing Python artifact for {os}/{arch}"));
        assert!(artifact.lock.contains("requires-python = \">=3.12.13\""));
        assert!(artifact
            .lock
            .contains("name = \"paddleocr\"\nversion = \"3.8.0\""));
        assert!(artifact
            .lock
            .contains("name = \"paddlepaddle\"\nversion = \"3.2.1\""));
        assert!(artifact.lock.contains("https://files.pythonhosted.org/"));
        let lock_arch = if os == "macos" && arch == "aarch64" {
            "arm64"
        } else {
            arch
        };
        let key = format!("{os}-{lock_arch}");
        let locked = runtime_lock
            .pointer(&format!("/python/artifacts/{key}"))
            .unwrap();
        assert_eq!(
            locked.get("sha256").and_then(serde_json::Value::as_str),
            Some(artifact.sha256)
        );
        assert_eq!(
            locked.get("lockSha256").and_then(serde_json::Value::as_str),
            Some(artifact.lock_sha256)
        );
        let uv = uv_artifact_for(os, arch).unwrap();
        let locked_uv = runtime_lock
            .pointer(&format!("/uv/artifacts/{key}"))
            .unwrap();
        assert_eq!(
            locked_uv.get("sha256").and_then(serde_json::Value::as_str),
            Some(uv.sha256)
        );
    }
}

#[test]
fn install_space_is_incremental_and_includes_staging_headroom() {
    assert_eq!(
        install_space_requirement("paddleocr-vl", false, false, false).unwrap(),
        (InstallSpacePlan::BaseInstallOrRepair, 2900)
    );
    assert_eq!(
        install_space_requirement("paddleocr-vl-parser", false, false, false).unwrap(),
        (InstallSpacePlan::ParserFreshStack, 4500)
    );
    let add_on = install_space_requirement("paddleocr-vl-parser", true, false, false).unwrap();
    assert_eq!(add_on, (InstallSpacePlan::ParserAddOn, 2200));
    assert!(add_on.1 < engine("paddleocr-vl-parser").unwrap().est_disk_mb);
    assert_eq!(
        install_space_requirement("paddleocr-vl-parser", true, true, false).unwrap(),
        (InstallSpacePlan::ParserRepairOrUpgrade, 2200)
    );
    assert_eq!(
        install_space_requirement("paddleocr-vl-parser", true, true, true).unwrap(),
        (InstallSpacePlan::ParserSidecarRefresh, 16)
    );
    // A missing base stack is downloaded first; the 16 MB plan cannot cover it.
    assert_eq!(
        install_space_requirement("paddleocr-vl-parser", false, true, true).unwrap(),
        (InstallSpacePlan::ParserFreshStack, 4500)
    );
    assert!(check_install_space(2_200_000_000, add_on.0, add_on.1).is_ok());
    assert!(check_install_space(2_199_999_999, add_on.0, add_on.1).is_err());
}

#[test]
fn interrupted_parser_staging_is_swept_and_finished_caches_stay() {
    let cache = tempfile::tempdir().unwrap();
    let paper = cache.path().join("0123456789abcdef");
    let abandoned = paper.join(format!("{PADDLE_FULL_STAGING_PREFIX}Ab12"));
    let finished = paper.join("fedcba9876543210");
    std::fs::create_dir_all(abandoned.join("assets")).unwrap();
    std::fs::create_dir_all(&finished).unwrap();
    std::fs::write(paper.join("active.json"), b"{}").unwrap();

    assert_eq!(cleanup_parser_staging_at(cache.path()).unwrap(), 1);

    assert!(!abandoned.exists());
    assert!(finished.is_dir());
    assert!(paper.join("active.json").is_file());
    assert_eq!(cleanup_parser_staging_at(cache.path()).unwrap(), 0);
}

#[test]
fn parser_staging_sweep_tolerates_a_missing_cache() {
    let cache = tempfile::tempdir().unwrap();
    assert_eq!(
        cleanup_parser_staging_at(&cache.path().join("absent")).unwrap(),
        0
    );
}
