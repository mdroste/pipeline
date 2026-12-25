//! A parser release binds one layout model to one recognition revision.
//! Provision only CURRENT. Keep the previous release executable and its
//! weights separate until an explicit upgrade has passed full verification.

use super::{
    gpu_recognition_root_at, gpu_release_committed, paddle_full_parser_status,
    parser_install_committed, path_has_symlink_component, release_committed, remove_owned_path,
    PADDLE_MMPROJ_FILE, PADDLE_MMPROJ_SHA256, PADDLE_MODEL_FILE, PADDLE_MODEL_REVISION,
    PADDLE_MODEL_SHA256, PADDLE_PARSER_RELEASE, PADDLE_PARSER_VERSION,
};
use std::path::Path;

#[derive(Clone, Copy)]
pub(super) struct ParserRelease {
    pub release: &'static str,
    pub package: &'static str,
    pub layout: &'static str,
    pub native_model: &'static str,
    pub recognition_root: &'static str,
    pub model_version: &'static str,
    pub revision: &'static str,
    pub model_file: &'static str,
    pub projector_file: &'static str,
    pub model_hash: &'static str,
    pub projector_hash: &'static str,
}

pub(super) const CURRENT: ParserRelease = ParserRelease {
    release: PADDLE_PARSER_RELEASE,
    package: PADDLE_PARSER_VERSION,
    layout: "PP-DocLayoutV4_infer",
    native_model: "PaddleOCR-VL-1.8-0.9B",
    recognition_root: "paddleocr-vl-1.8",
    model_version: "1.8",
    revision: PADDLE_MODEL_REVISION,
    model_file: PADDLE_MODEL_FILE,
    projector_file: PADDLE_MMPROJ_FILE,
    model_hash: PADDLE_MODEL_SHA256,
    projector_hash: PADDLE_MMPROJ_SHA256,
};

pub(super) const LEGACY: ParserRelease = ParserRelease {
    release: "paddleocr-3.7.0-paddle-3.2.1-python-3.12.13-r2",
    package: "3.7.0",
    layout: "PP-DocLayoutV3_infer",
    native_model: "PaddleOCR-VL-1.6-0.9B",
    recognition_root: "paddleocr-vl",
    model_version: "1.6",
    revision: "511b09642bb324401f15f97cc23bc67e8f0a291d",
    model_file: "PaddleOCR-VL-1.6-GGUF.gguf",
    projector_file: "PaddleOCR-VL-1.6-GGUF-mmproj.gguf",
    model_hash: "f3ae46ec885050acf4b3d31944431e1fd90d50664fb09126af4a3c050ba14ee8",
    projector_hash: "204d757d7610d9b3faab10d506d69e5b244e32bf765e2bab2d0167e65e0a058a",
};

/// A partial update has no commit marker. Once committed, any verification
/// failure must be reported, never hidden by falling back to another model.
pub(super) fn active_release(parser_root: &Path) -> ParserRelease {
    if !parser_install_committed(parser_root) && release_committed(parser_root, LEGACY) {
        LEGACY
    } else {
        CURRENT
    }
}

pub(super) fn current_parser_installed() -> bool {
    paddle_full_parser_status().is_ok_and(|status| status.release == CURRENT.release)
}

pub(super) fn remove_legacy_at(native: &Path) -> Result<(), String> {
    let versions = native.join("paddleocr-parser/versions");
    if path_has_symlink_component(native, &versions) {
        return Err("Cannot remove the old parser through a symbolic link.".into());
    }
    remove_owned_path(&versions.join(LEGACY.release))?;
    remove_owned_path(&native.join(LEGACY.recognition_root))?;
    let gpu = gpu_recognition_root_at(native);
    if gpu_release_committed(&gpu, LEGACY) {
        remove_owned_path(&gpu)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::{
        cleanup_managed_engine_storage_at, paddle_full_parser_status_at,
        parser_runtime_reusable_for_sidecar_refresh, resolve_full_parser_locked, venv_python,
        write_install_integrity, PaddleRecognition, RecognitionBackend, INSTALL_INTEGRITY_SCHEMA,
        LAYOUT_MODEL_FILES, NATIVE_MODEL_FILES, PADDLE_RUNTIME_VERSION, PYTHON_VERSION,
    };
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn install_fixture(native: &Path, pins: ParserRelease) -> PathBuf {
        let root = native.join("paddleocr-parser/versions").join(pins.release);
        let model = root.join("models").join(pins.native_model);
        let layout = root.join("models").join(pins.layout);
        let python = venv_python(&root.join("venv"));
        fs::create_dir_all(python.parent().unwrap()).unwrap();
        fs::create_dir_all(&layout).unwrap();
        fs::create_dir_all(&model).unwrap();
        fs::write(python, b"python").unwrap();
        for file in NATIVE_MODEL_FILES {
            fs::write(model.join(file.name), b"x").unwrap();
        }
        for file in LAYOUT_MODEL_FILES {
            fs::write(layout.join(file.name), b"x").unwrap();
        }
        for file in [
            "packages.txt",
            "pylock.toml",
            "runtime-lock.json",
            "paddle_parser_sidecar.py",
        ] {
            fs::write(root.join(file), b"x").unwrap();
        }
        let hash = crate::sha256::hex(b"x");
        let integrity = write_install_integrity(
            &root,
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
            "release": pins.release,
            "paddleocr": pins.package,
            "paddlepaddle": PADDLE_RUNTIME_VERSION,
            "python": PYTHON_VERSION,
            "layout_ready": true,
            "offline_model_runtime": true,
            "recognition_backend": RecognitionBackend::BuiltIn.manifest_value(),
            "packages_sha256": hash,
            "runtime_lock_sha256": hash,
            "lock_sha256": hash,
            "integrity_schema": INSTALL_INTEGRITY_SCHEMA,
            "integrity_sha256": integrity,
        });
        fs::write(
            root.join("install.json"),
            serde_json::to_vec(&manifest).unwrap(),
        )
        .unwrap();
        root
    }

    #[test]
    fn startup_and_interrupted_upgrade_preserve_legacy_extraction() {
        let dir = tempfile::tempdir().unwrap();
        let native = dir.path();
        let parser = native.join("paddleocr-parser");
        let legacy = install_fixture(native, LEGACY);
        let current = parser.join("versions").join(CURRENT.release);
        fs::create_dir_all(&current).unwrap();
        for pins in [LEGACY, CURRENT] {
            fs::create_dir_all(native.join(pins.recognition_root)).unwrap();
        }
        cleanup_managed_engine_storage_at(native, false).unwrap();
        assert!(!current.exists());
        assert_eq!(
            paddle_full_parser_status_at(native).unwrap().release,
            LEGACY.release
        );
        assert!(!parser_runtime_reusable_for_sidecar_refresh(&parser));
        let paths = resolve_full_parser_locked(&parser).unwrap().unwrap();
        assert_eq!(paths.release, LEGACY.release);
        assert!(paths.layout_model.ends_with(LEGACY.layout));
        assert!(
            matches!(paths.recognition, PaddleRecognition::BuiltIn { model_dir } if model_dir.ends_with(LEGACY.native_model))
        );

        install_fixture(native, CURRENT);
        let upgraded = resolve_full_parser_locked(&parser).unwrap().unwrap();
        assert_eq!(upgraded.release, CURRENT.release);
        assert!(upgraded.layout_model.ends_with(CURRENT.layout));
        fs::write(current.join("packages.txt"), b"y").unwrap();
        assert!(resolve_full_parser_locked(&parser).unwrap().is_none());
        fs::write(current.join("packages.txt"), b"x").unwrap();
        assert!(resolve_full_parser_locked(&parser).unwrap().is_some());
        remove_legacy_at(native).unwrap();
        assert!(!legacy.exists());
        assert!(!native.join(LEGACY.recognition_root).exists());
        assert!(native.join(CURRENT.recognition_root).is_dir());
        assert_eq!(
            paddle_full_parser_status_at(native).unwrap().release,
            CURRENT.release
        );
    }
}
