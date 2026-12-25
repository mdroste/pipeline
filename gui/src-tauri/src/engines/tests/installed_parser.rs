//! The installed parser: refresh, lease and integrity.
use super::*;

#[test]
#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn parser_sidecar_refresh_reuses_only_a_verified_pinned_runtime() {
    let root = tempfile::tempdir().unwrap();
    let version_root = root.path().join("versions").join(PADDLE_PARSER_RELEASE);
    let python = venv_python(&version_root.join("venv"));
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::write(&python, b"managed python fixture").unwrap();
    let packages = b"paddleocr==3.8.0\npaddlepaddle==3.2.1\n";
    std::fs::write(version_root.join("packages.txt"), packages).unwrap();
    let artifact = python_artifact().unwrap();
    std::fs::write(version_root.join("pylock.toml"), artifact.lock).unwrap();
    std::fs::write(
        version_root.join("runtime-lock.json"),
        PADDLE_PARSER_RUNTIME_LOCK,
    )
    .unwrap();
    let layout_model = version_root.join("models").join("PP-DocLayoutV4_infer");
    std::fs::create_dir_all(&layout_model).unwrap();
    for name in ["inference.json", "inference.yml", "inference.pdiparams"] {
        std::fs::write(layout_model.join(name), b"fixture").unwrap();
    }
    let integrity_sha256 = write_install_integrity(
        &version_root,
        &[
            "venv",
            "models",
            "packages.txt",
            "pylock.toml",
            "runtime-lock.json",
        ],
    )
    .unwrap();
    let manifest = serde_json::json!({
        "engine": "paddleocr-vl-parser",
        "release": PADDLE_PARSER_RELEASE,
        "paddleocr": PADDLE_PARSER_VERSION,
        "paddlepaddle": PADDLE_RUNTIME_VERSION,
        "python": PYTHON_VERSION,
        "python_build_release": PYTHON_BUILD_RELEASE,
        "python_artifact_sha256": artifact.sha256,
        "uv": UV_VERSION,
        "lock_sha256": artifact.lock_sha256,
        "runtime_lock_sha256": crate::sha256::hex(PADDLE_PARSER_RUNTIME_LOCK.as_bytes()),
        "layout_model_artifact_sha256": PADDLE_LAYOUT_MODEL_SHA256,
        "layout_ready": true,
        "offline_model_runtime": true,
        "recognition_backend": "managed llama.cpp",
        "packages_sha256": crate::sha256::hex(packages),
        "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
        "integrity_sha256": integrity_sha256,
    });
    std::fs::write(
        version_root.join("install.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();

    assert!(parser_runtime_reusable_for_sidecar_refresh(root.path()));
    assert_eq!(
        refresh_paddle_parser_sidecar_locked(root.path()).unwrap(),
        SidecarRefresh::Refreshed
    );
    assert!(verified_parser_sidecar_at(root.path()).is_some());
    // A current sidecar is reported as such; an install must not read this
    // as "not reusable" and rebuild the healthy runtime.
    assert_eq!(
        refresh_paddle_parser_sidecar_locked(root.path()).unwrap(),
        SidecarRefresh::AlreadyCurrent
    );
    std::fs::write(version_root.join("packages.txt"), b"changed").unwrap();
    assert!(!parser_runtime_reusable_for_sidecar_refresh(root.path()));
}

#[test]
#[cfg(not(all(target_os = "macos", target_arch = "x86_64")))]
fn full_parser_lease_verifies_the_runtime_once() {
    let root = tempfile::tempdir().unwrap();
    let version_root = root.path().join("versions").join(PADDLE_PARSER_RELEASE);
    let python = venv_python(&version_root.join("venv"));
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::write(&python, b"managed python fixture").unwrap();
    let packages = b"paddleocr==3.8.0\npaddlepaddle==3.2.1\n";
    std::fs::write(version_root.join("packages.txt"), packages).unwrap();
    let artifact = python_artifact().unwrap();
    std::fs::write(version_root.join("pylock.toml"), artifact.lock).unwrap();
    std::fs::write(
        version_root.join("runtime-lock.json"),
        PADDLE_PARSER_RUNTIME_LOCK,
    )
    .unwrap();
    let layout_model = version_root.join("models").join("PP-DocLayoutV4_infer");
    std::fs::create_dir_all(&layout_model).unwrap();
    for name in ["inference.json", "inference.yml", "inference.pdiparams"] {
        std::fs::write(layout_model.join(name), b"fixture").unwrap();
    }
    let integrity_sha256 = write_install_integrity(
        &version_root,
        &[
            "venv",
            "models",
            "packages.txt",
            "pylock.toml",
            "runtime-lock.json",
        ],
    )
    .unwrap();
    // Built-in recognition keeps the fixture independent of the separately
    // installed llama.cpp component.
    let manifest = serde_json::json!({
        "engine": "paddleocr-vl-parser",
        "release": PADDLE_PARSER_RELEASE,
        "paddleocr": PADDLE_PARSER_VERSION,
        "paddlepaddle": PADDLE_RUNTIME_VERSION,
        "python": PYTHON_VERSION,
        "lock_sha256": artifact.lock_sha256,
        "runtime_lock_sha256": crate::sha256::hex(PADDLE_PARSER_RUNTIME_LOCK.as_bytes()),
        "layout_ready": true,
        "offline_model_runtime": true,
        "recognition_backend": RecognitionBackend::BuiltIn.manifest_value(),
        "packages_sha256": crate::sha256::hex(packages),
        "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
        "integrity_sha256": integrity_sha256.clone(),
    });
    std::fs::write(
        version_root.join("install.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let bundled = crate::sha256::hex(PADDLE_PARSER_SCRIPT.as_bytes());

    // The first lease installs the bundled sidecar into the verified runtime.
    let refreshed = resolve_full_parser_locked(root.path())
        .unwrap()
        .expect("verified runtime with a refreshed sidecar");
    assert_eq!(refreshed.sidecar_sha256, bundled);
    assert_eq!(refreshed.integrity_sha256, integrity_sha256);

    // A current install costs one full verification per lease, not three.
    INTEGRITY_VERIFICATIONS.with(|count| count.set(0));
    let paths = resolve_full_parser_locked(root.path())
        .unwrap()
        .expect("verified runtime");
    assert_eq!(INTEGRITY_VERIFICATIONS.with(std::cell::Cell::get), 1);
    assert_eq!(paths.sidecar_sha256, bundled);
    assert!(matches!(
        paths.recognition,
        PaddleRecognition::BuiltIn { ref model_dir } if *model_dir == native_model_dir(&version_root)
    ));

    // Verification still refuses a changed runtime and a changed sidecar.
    std::fs::write(version_root.join("paddle_parser_sidecar.py"), b"# changed").unwrap();
    let repaired = resolve_full_parser_locked(root.path())
        .unwrap()
        .expect("a stale sidecar is refreshed, not executed");
    assert_eq!(repaired.sidecar_sha256, bundled);
    assert_eq!(
        std::fs::read(version_root.join("paddle_parser_sidecar.py")).unwrap(),
        PADDLE_PARSER_SCRIPT.as_bytes()
    );
    std::fs::write(version_root.join("packages.txt"), b"changed").unwrap();
    assert!(resolve_full_parser_locked(root.path()).unwrap().is_none());
}

#[test]
fn parser_runtime_provisioned_by_an_older_app_build_still_verifies() {
    // A runtime installed by an older app build carries the lock contents and
    // provisioning provenance of that build. The release name is the
    // compatibility contract; everything else must verify against the
    // install-time record, not this binary's constants.
    let root = tempfile::tempdir().unwrap();
    let version_root = root.path().join("versions").join(PADDLE_PARSER_RELEASE);
    let python = venv_python(&version_root.join("venv"));
    std::fs::create_dir_all(python.parent().unwrap()).unwrap();
    std::fs::write(&python, b"managed python fixture").unwrap();
    let packages = b"paddleocr==3.8.0\npaddlepaddle==3.2.1\n";
    std::fs::write(version_root.join("packages.txt"), packages).unwrap();
    let legacy_lock = b"# pylock written by an older app build\n";
    std::fs::write(version_root.join("pylock.toml"), legacy_lock).unwrap();
    let legacy_runtime_lock = br#"{"note": "runtime lock from an older app build"}"#;
    std::fs::write(version_root.join("runtime-lock.json"), legacy_runtime_lock).unwrap();
    let layout_model = version_root.join("models").join("PP-DocLayoutV4_infer");
    std::fs::create_dir_all(&layout_model).unwrap();
    for name in ["inference.json", "inference.yml", "inference.pdiparams"] {
        std::fs::write(layout_model.join(name), b"fixture").unwrap();
    }
    let integrity_sha256 = write_install_integrity(
        &version_root,
        &[
            "venv",
            "models",
            "packages.txt",
            "pylock.toml",
            "runtime-lock.json",
        ],
    )
    .unwrap();
    let manifest = serde_json::json!({
        "engine": "paddleocr-vl-parser",
        "release": PADDLE_PARSER_RELEASE,
        "paddleocr": PADDLE_PARSER_VERSION,
        "paddlepaddle": PADDLE_RUNTIME_VERSION,
        "python": PYTHON_VERSION,
        "python_build_release": "20240101",
        "python_artifact_sha256": "0".repeat(64),
        "uv": "0.0.1",
        "lock_sha256": crate::sha256::hex(legacy_lock),
        "runtime_lock_sha256": crate::sha256::hex(legacy_runtime_lock),
        "layout_model_artifact_sha256": "1".repeat(64),
        "layout_ready": true,
        "offline_model_runtime": true,
        "recognition_backend": "managed llama.cpp",
        "packages_sha256": crate::sha256::hex(packages),
        "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
        "integrity_sha256": integrity_sha256,
    });
    let manifest_path = version_root.join("install.json");
    std::fs::write(&manifest_path, serde_json::to_vec(&manifest).unwrap()).unwrap();

    assert!(parser_runtime_reusable_for_sidecar_refresh(root.path()));

    // Tampered lock contents must still fail: on-disk files are pinned to the
    // digests recorded at install time.
    std::fs::write(version_root.join("runtime-lock.json"), b"{}").unwrap();
    assert!(!parser_runtime_reusable_for_sidecar_refresh(root.path()));
    std::fs::write(version_root.join("runtime-lock.json"), legacy_runtime_lock).unwrap();
    assert!(parser_runtime_reusable_for_sidecar_refresh(root.path()));
    std::fs::write(version_root.join("pylock.toml"), b"# tampered").unwrap();
    assert!(!parser_runtime_reusable_for_sidecar_refresh(root.path()));
    std::fs::write(version_root.join("pylock.toml"), legacy_lock).unwrap();
    assert!(parser_runtime_reusable_for_sidecar_refresh(root.path()));

    // A different release is a different contract and never reused.
    let mut renamed = manifest.clone();
    renamed["release"] = serde_json::Value::String("some-other-release".to_string());
    std::fs::write(&manifest_path, serde_json::to_vec(&renamed).unwrap()).unwrap();
    assert!(!parser_runtime_reusable_for_sidecar_refresh(root.path()));
}

#[test]
fn install_integrity_detects_same_size_file_replacement() {
    let root = tempfile::tempdir().unwrap();
    let runtime = root.path().join("runtime");
    std::fs::create_dir_all(&runtime).unwrap();
    let program = runtime.join("program");
    std::fs::write(&program, b"trusted").unwrap();
    // Opening ~/.pipeline/ in Finder may add this inert metadata file.
    // It must neither enter nor invalidate the executable inventory.
    std::fs::write(runtime.join(".DS_Store"), b"finder metadata").unwrap();
    let expected_file_sha256 = crate::sha256::hex(b"trusted");
    let manifest_sha256 = write_install_integrity(root.path(), &["runtime"]).unwrap();
    verify_install_integrity(
        root.path(),
        &manifest_sha256,
        &[("runtime/program", expected_file_sha256.as_str())],
    )
    .unwrap();
    // Exercise the metadata-gated verification cache before replacing the
    // file with a different inode and the same byte length.
    verify_install_integrity(root.path(), &manifest_sha256, &[]).unwrap();
    let injected = runtime.join("injected.py");
    std::fs::write(&injected, b"import me").unwrap();
    assert!(verify_install_integrity(root.path(), &manifest_sha256, &[])
        .unwrap_err()
        .contains("file inventory changed"));
    std::fs::remove_file(injected).unwrap();
    verify_install_integrity(root.path(), &manifest_sha256, &[]).unwrap();
    let replacement = runtime.join("replacement");
    std::fs::write(&replacement, b"changed").unwrap();
    std::fs::remove_file(&program).unwrap();
    std::fs::rename(&replacement, &program).unwrap();
    assert!(verify_install_integrity(root.path(), &manifest_sha256, &[])
        .unwrap_err()
        .contains("content changed"));
}
