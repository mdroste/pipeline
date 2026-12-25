//! The llama.cpp builds a parser may run, and where each is published.
//!
//! To raise the version, change `LLAMA_CPP_VERSION`, list the new archives in
//! `LLAMA_ARTIFACTS`, and keep the replaced build in `LLAMA_BUILDS`.

use super::LLAMA_CPP_VERSION;

pub(super) struct LlamaArtifact {
    pub(super) os: &'static str,
    pub(super) arch: &'static str,
    pub(super) filename: &'static str,
    pub(super) sha256: &'static str,
}

// SHA-256 digests are published on the official llama.cpp b13368 release, which
// v1.2.0 names. It has no Intel Mac build; the Full Parser doesn't support one.
pub(super) const LLAMA_ARTIFACTS: &[LlamaArtifact] = &[
    LlamaArtifact {
        os: "macos",
        arch: "aarch64",
        filename: "llama-b13368-bin-macos-arm64.tar.gz",
        sha256: "615d610946ca893197d29d6fe4fced29db4a65aafc06c6883617902cdf8b066c",
    },
    LlamaArtifact {
        os: "linux",
        arch: "x86_64",
        filename: "llama-b13368-bin-ubuntu-x64.tar.gz",
        sha256: "20bc773e5520fd593df1cd7f51d9845f4b7e565296fbda940db739727358ba83",
    },
    LlamaArtifact {
        os: "linux",
        arch: "aarch64",
        filename: "llama-b13368-bin-ubuntu-arm64.tar.gz",
        sha256: "d8d87879ea308f4f3e6bfcd2ed2b913e39da20d1da890958607be6aa51494580",
    },
    LlamaArtifact {
        os: "windows",
        arch: "x86_64",
        filename: "llama-b13368-bin-win-cpu-x64.zip",
        sha256: "6ddc1b22f4d41c191097cb1474e6ccc64d76f006c2b178cb04c61e64cddc103f",
    },
    LlamaArtifact {
        os: "windows",
        arch: "aarch64",
        filename: "llama-b13368-bin-win-cpu-arm64.zip",
        sha256: "657c75770f99e64ad1be8714244af0889e68fa77cb12fc080867e497286c7598",
    },
];

const LLAMA_B9637_ARTIFACTS: &[LlamaArtifact] = &[
    LlamaArtifact {
        os: "macos",
        arch: "aarch64",
        filename: "llama-b9637-bin-macos-arm64.tar.gz",
        sha256: "72a93f3e68c31de3e438d462669aad1fcdb423b995e9c41033cc7d27a9a3ac69",
    },
    LlamaArtifact {
        os: "macos",
        arch: "x86_64",
        filename: "llama-b9637-bin-macos-x64.tar.gz",
        sha256: "71743f8db0958e7c266cceb7add7b16aa418a964667e471094aa6ae65b9c8298",
    },
    LlamaArtifact {
        os: "linux",
        arch: "x86_64",
        filename: "llama-b9637-bin-ubuntu-x64.tar.gz",
        sha256: "a50ee14f021a9d8e92e30f622f7e3be1318ee1125bb9a9ba8d2025388df48743",
    },
    LlamaArtifact {
        os: "linux",
        arch: "aarch64",
        filename: "llama-b9637-bin-ubuntu-arm64.tar.gz",
        sha256: "211d9e9ee738698beb7ca271be82661ae2b5da3fbb489cf7d9e4e6ed601be106",
    },
    LlamaArtifact {
        os: "windows",
        arch: "x86_64",
        filename: "llama-b9637-bin-win-cpu-x64.zip",
        sha256: "f7783c2b8c007f95e710ac40f26a24861a80b603b0b739fc54d7c926a4716c1e",
    },
    LlamaArtifact {
        os: "windows",
        arch: "aarch64",
        filename: "llama-b9637-bin-win-cpu-arm64.zip",
        sha256: "db1d3f4c13c08b693f539e100bf6d3a435148b0ffc186b044fdd65d490cc6df7",
    },
];

pub(super) struct LlamaBuild {
    pub(super) version: &'static str,
    pub(super) artifacts: &'static [LlamaArtifact],
}

/// Every llama.cpp build an installed parser may run, newest first. New
/// installs get the first. A parser installed by an earlier release keeps its
/// own build until the researcher updates it: an install this app rejects
/// counts as missing, and Automatic extraction then sends PDFs to a model.
pub(super) const LLAMA_BUILDS: &[LlamaBuild] = &[
    LlamaBuild {
        version: LLAMA_CPP_VERSION,
        artifacts: LLAMA_ARTIFACTS,
    },
    LlamaBuild {
        version: "b9637",
        artifacts: LLAMA_B9637_ARTIFACTS,
    },
];

/// The build and archive an install manifest names, if this app accepts them
/// on this computer.
pub(super) fn installed_llama(
    manifest: &serde_json::Value,
) -> Option<(&'static LlamaBuild, &'static LlamaArtifact)> {
    let text = |key: &str| manifest.get(key).and_then(serde_json::Value::as_str);
    let build = LLAMA_BUILDS
        .iter()
        .find(|build| text("llama_cpp_version") == Some(build.version))?;
    let artifact = artifact_for(
        build.artifacts,
        std::env::consts::OS,
        std::env::consts::ARCH,
    )?;
    (text("runtime_sha256") == Some(artifact.sha256)).then_some((build, artifact))
}

pub(super) fn artifact_for(
    artifacts: &'static [LlamaArtifact],
    os: &str,
    arch: &str,
) -> Option<&'static LlamaArtifact> {
    artifacts
        .iter()
        .find(|artifact| artifact.os == os && artifact.arch == arch)
}

pub(super) fn llama_artifact_for(os: &str, arch: &str) -> Option<&'static LlamaArtifact> {
    artifact_for(LLAMA_ARTIFACTS, os, arch)
}

pub(super) fn llama_artifact() -> Result<&'static LlamaArtifact, String> {
    llama_artifact_for(std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        format!(
            "No managed PaddleOCR-VL runtime for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })
}

pub(super) fn llama_download_url(artifact: &LlamaArtifact) -> String {
    format!(
        "https://github.com/ggml-org/llama.cpp/releases/download/{LLAMA_CPP_VERSION}/{}",
        artifact.filename
    )
}

// No build runs on an Intel Mac, so these have nothing to install there.
#[cfg(all(test, not(all(target_os = "macos", target_arch = "x86_64"))))]
mod tests {
    use super::super::{
        exe, paddle_install_committed, recognition_build_outdated, CURRENT, PADDLE_MMPROJ_FILE,
        PADDLE_MMPROJ_SHA256, PADDLE_MODEL_FILE, PADDLE_MODEL_REVISION, PADDLE_MODEL_SHA256,
    };
    use super::*;
    use std::path::Path;

    /// A committed recognition install that `build` provisioned.
    fn write_recognition_install(root: &Path, build: &LlamaBuild) -> &'static LlamaArtifact {
        let artifact = artifact_for(
            build.artifacts,
            std::env::consts::OS,
            std::env::consts::ARCH,
        )
        .unwrap();
        std::fs::create_dir_all(root.join("models")).unwrap();
        std::fs::create_dir_all(root.join("runtime")).unwrap();
        std::fs::write(root.join("models").join(PADDLE_MODEL_FILE), b"model").unwrap();
        std::fs::write(root.join("models").join(PADDLE_MMPROJ_FILE), b"projector").unwrap();
        std::fs::write(root.join("runtime").join(exe("llama-server")), b"server").unwrap();
        std::fs::write(
            root.join("install.json"),
            serde_json::to_vec(&serde_json::json!({
                "engine": "paddleocr-vl",
                "model_version": "1.8",
                "model_revision": PADDLE_MODEL_REVISION,
                "llama_cpp_version": build.version,
                "runtime_sha256": artifact.sha256,
                "model_sha256": PADDLE_MODEL_SHA256,
                "mmproj_sha256": PADDLE_MMPROJ_SHA256,
            }))
            .unwrap(),
        )
        .unwrap();
        artifact
    }

    /// Rejecting an earlier build would make its parser look uninstalled, and
    /// Automatic extraction would send PDFs to a model.
    #[test]
    fn a_parser_from_an_earlier_release_stays_installed_and_offers_an_update() {
        assert_eq!(LLAMA_BUILDS[0].version, LLAMA_CPP_VERSION);
        assert!(LLAMA_BUILDS.iter().any(|build| build.version == "b9637"));
        for build in LLAMA_BUILDS {
            let root = tempfile::tempdir().unwrap();
            write_recognition_install(root.path(), build);
            assert!(
                paddle_install_committed(root.path(), CURRENT),
                "{}",
                build.version
            );
            assert_eq!(
                recognition_build_outdated(root.path()),
                build.version != LLAMA_CPP_VERSION,
                "{}",
                build.version
            );
        }
    }

    #[test]
    fn an_unknown_build_or_a_mismatched_archive_is_not_accepted() {
        let root = tempfile::tempdir().unwrap();
        let artifact = write_recognition_install(root.path(), &LLAMA_BUILDS[1]);
        let path = root.path().join("install.json");
        let saved = std::fs::read_to_string(&path).unwrap();
        for changed in [
            saved.replace("b9637", "b1"),
            saved.replace("b9637", LLAMA_CPP_VERSION),
            saved.replace(artifact.sha256, &"0".repeat(64)),
        ] {
            assert_ne!(changed, saved);
            std::fs::write(&path, changed).unwrap();
            assert!(!paddle_install_committed(root.path(), CURRENT));
            assert!(!recognition_build_outdated(root.path()));
        }
    }
}
