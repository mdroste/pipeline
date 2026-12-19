//! Managed local-engine provisioning.
//!
//! Native engines use pinned, SHA-256-verified runtime and model artifacts.
//! Everything remains inside the app-owned toolchain under `~/.pipeline/`:
//!
//! ```text
//! ~/.pipeline/
//! └── native/    native runtimes + GGUF models
//! ```
//!
//! Installs stream progress to the frontend via `engines:phase`,
//! `engines:download`, and `engines:log` events.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, VecDeque};
use std::io::Read as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

// ── Pinned PaddleOCR-VL native stack ───────────────────────────────

const LLAMA_CPP_VERSION: &str = "b9637";
const PADDLE_MODEL_REVISION: &str = "160d75aebaf1c56c6bd3b8b195e14d2a2b9b52a2";
const PADDLE_MODEL_FILE: &str = "PaddleOCR-VL-1.8-GGUF.gguf";
const PADDLE_MMPROJ_FILE: &str = "PaddleOCR-VL-1.8-GGUF-mmproj.gguf";
const PADDLE_MODEL_SHA256: &str =
    "01583c92c074f87c87b6b79f40097848fdc79c752eb312dd77dfed4af61414ac";
const PADDLE_MMPROJ_SHA256: &str =
    "7562bdda11508e21e988791409a01b2e65a7e7dd97d8ecd5baec475ec76ab567";
const MAX_PADDLE_MODEL_BYTES: u64 = 1_100_000_000;
const MAX_LLAMA_ARCHIVE_BYTES: u64 = 500_000_000;
const MAX_LLAMA_EXTRACTED_BYTES: u64 = 1_000_000_000;
const MAX_LLAMA_ARCHIVE_ENTRIES: usize = 100_000;

// The full parser is an optional, app-owned Python sidecar. uv is used only
// while provisioning that private runtime; extraction never consults a
// system Python or package manager.
const UV_VERSION: &str = "0.11.26";
const PYTHON_VERSION: &str = "3.12.13";
const PYTHON_BUILD_RELEASE: &str = "20260623";
const PADDLE_PARSER_VERSION: &str = "3.8.0";
const PADDLE_RUNTIME_VERSION: &str = "3.2.1";
const PADDLE_PARSER_RELEASE: &str = "paddleocr-3.8.0-paddle-3.2.1-python-3.12.13-r1";
const PADDLE_PARSER_SCRIPT: &str = include_str!("paddle_parser_sidecar.py");
const PADDLE_PARSER_RUNTIME_LOCK: &str =
    include_str!("../resources/paddle-parser/runtime-lock.json");
const PADDLE_LAYOUT_MODEL_URL: &str = "https://paddle-model-ecology.bj.bcebos.com/paddlex/official_inference_model/paddle3.0.0/PP-DocLayoutV4_infer.tar";
const PADDLE_LAYOUT_MODEL_SHA256: &str =
    "77ecec9d38126535936f73892fffd9dcc1c0a90ed86d8d1288c24c9017670618";
const MAX_PYTHON_ARCHIVE_BYTES: u64 = 80_000_000;
const MAX_PYTHON_EXTRACTED_BYTES: u64 = 1_500_000_000;
const MAX_PYTHON_ARCHIVE_ENTRIES: usize = 100_000;
const MAX_LAYOUT_MODEL_ARCHIVE_BYTES: u64 = 200_000_000;
const MAX_LAYOUT_MODEL_EXTRACTED_BYTES: u64 = 200_000_000;
const MAX_UV_ARCHIVE_BYTES: u64 = 80_000_000;
const MAX_UV_EXTRACTED_BYTES: u64 = 150_000_000;

struct PythonArtifact {
    os: &'static str,
    arch: &'static str,
    target: &'static str,
    sha256: &'static str,
    lock: &'static str,
    lock_sha256: &'static str,
}

const PYTHON_ARTIFACTS: &[PythonArtifact] = &[
    PythonArtifact {
        os: "macos",
        arch: "aarch64",
        target: "aarch64-apple-darwin",
        sha256: "41df7d3ae4757e84b97874f76d634268456aaa271740d33f968d826374998fb7",
        lock: include_str!("../resources/paddle-parser/pylock.macos-arm64.toml"),
        lock_sha256: "71abd70dd03c2546f235c3cd8949525fd3dd1fbbc5713df2cfe8d88b8ceb61c0",
    },
    PythonArtifact {
        os: "windows",
        arch: "x86_64",
        target: "x86_64-pc-windows-msvc",
        sha256: "de3e362376859b060fa8b856c434efa81fcf6d4ede3d6e177c7e2169670cac50",
        lock: include_str!("../resources/paddle-parser/pylock.windows-x86_64.toml"),
        lock_sha256: "a9239e0a646bfa896fa56af6d2de464fe919f86637d3963f615b14ff6a6444c1",
    },
    PythonArtifact {
        os: "linux",
        arch: "x86_64",
        target: "x86_64-unknown-linux-gnu",
        sha256: "10a452caac7041357805f0c19a60576df53f1ab06d1abfc9200f1f0157cb3bd1",
        lock: include_str!("../resources/paddle-parser/pylock.linux-x86_64.toml"),
        lock_sha256: "23584fd940f0919f7d52d3f5cde45ac1ce317693a5cf03363e762f9c66e35954",
    },
    PythonArtifact {
        os: "linux",
        arch: "aarch64",
        target: "aarch64-unknown-linux-gnu",
        sha256: "b85154b9c7ca9de3f85f2c9f032d503151db16ef198de86b885fc61890c075ed",
        lock: include_str!("../resources/paddle-parser/pylock.linux-aarch64.toml"),
        lock_sha256: "ea79df6b357226cb00ae406db1a5c7fc6f98bafa062732786259bbb022848e87",
    },
];

struct UvArtifact {
    os: &'static str,
    arch: &'static str,
    target: &'static str,
    sha256: &'static str,
}

// SHA-256 digests are Astral's published uv 0.11.26 release checksums.
const UV_ARTIFACTS: &[UvArtifact] = &[
    UvArtifact {
        os: "macos",
        arch: "aarch64",
        target: "aarch64-apple-darwin",
        sha256: "8f7fbf1708399b921857bce71e1d60f0d3ccf52a30caebc1c1a2f175dce13ab6",
    },
    UvArtifact {
        os: "macos",
        arch: "x86_64",
        target: "x86_64-apple-darwin",
        sha256: "922b460202707dd5f4ccacbadbe7f6a546cc46e82a99bf50ca99a7977a78eddd",
    },
    UvArtifact {
        os: "windows",
        arch: "x86_64",
        target: "x86_64-pc-windows-msvc",
        sha256: "4e1278ede866be6c0bf32d2f466cc6de7a9fb399ecf20c9ce2d186e52424be47",
    },
    UvArtifact {
        os: "linux",
        arch: "x86_64",
        target: "x86_64-unknown-linux-gnu",
        sha256: "6426a73c3837e6e2483ee344cbc00f36394d179afcba6183cb77437e67db4af0",
    },
    UvArtifact {
        os: "linux",
        arch: "aarch64",
        target: "aarch64-unknown-linux-gnu",
        sha256: "befa1a59c91e96eb601b0fd9a97c03dd666f17baba644b2b4db9c59a767e387e",
    },
];

struct LlamaArtifact {
    os: &'static str,
    arch: &'static str,
    filename: &'static str,
    sha256: &'static str,
}

// SHA-256 digests are published on the official llama.cpp b9637 release.
const LLAMA_ARTIFACTS: &[LlamaArtifact] = &[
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

fn llama_artifact_for(os: &str, arch: &str) -> Option<&'static LlamaArtifact> {
    LLAMA_ARTIFACTS
        .iter()
        .find(|artifact| artifact.os == os && artifact.arch == arch)
}

fn llama_artifact() -> Result<&'static LlamaArtifact, String> {
    llama_artifact_for(std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        format!(
            "No managed PaddleOCR-VL runtime for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })
}

fn llama_download_url(artifact: &LlamaArtifact) -> String {
    format!(
        "https://github.com/ggml-org/llama.cpp/releases/download/{LLAMA_CPP_VERSION}/{}",
        artifact.filename
    )
}

fn paddle_model_url(filename: &str) -> String {
    format!(
        "https://huggingface.co/PaddlePaddle/PaddleOCR-VL-1.8-GGUF/resolve/{PADDLE_MODEL_REVISION}/{filename}?download=true"
    )
}

fn uv_artifact_for(os: &str, arch: &str) -> Option<&'static UvArtifact> {
    UV_ARTIFACTS
        .iter()
        .find(|artifact| artifact.os == os && artifact.arch == arch)
}

fn uv_artifact() -> Result<&'static UvArtifact, String> {
    uv_artifact_for(std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        format!(
            "No managed Python bootstrap for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })
}

fn uv_artifact_name(artifact: &UvArtifact) -> String {
    if artifact.os == "windows" {
        format!("uv-{}.zip", artifact.target)
    } else {
        format!("uv-{}.tar.gz", artifact.target)
    }
}

/// GitHub first, then Astral's mirror of the same release assets.
fn uv_download_urls(artifact: &UvArtifact) -> Vec<String> {
    let path = format!(
        "uv/releases/download/{UV_VERSION}/{}",
        uv_artifact_name(artifact)
    );
    vec![
        format!("https://github.com/astral-sh/{path}"),
        format!("https://releases.astral.sh/github/{path}"),
    ]
}

fn python_artifact_for(os: &str, arch: &str) -> Option<&'static PythonArtifact> {
    PYTHON_ARTIFACTS
        .iter()
        .find(|artifact| artifact.os == os && artifact.arch == arch)
}

fn python_artifact() -> Result<&'static PythonArtifact, String> {
    python_artifact_for(std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| {
        format!(
            "No managed Python parser runtime for {}/{}",
            std::env::consts::OS,
            std::env::consts::ARCH
        )
    })
}

/// Astral's mirror first, then the same release assets on GitHub.
fn python_download_urls(artifact: &PythonArtifact) -> Vec<String> {
    let path = format!(
        "python-build-standalone/releases/download/{PYTHON_BUILD_RELEASE}/cpython-{PYTHON_VERSION}%2B{PYTHON_BUILD_RELEASE}-{}-install_only_stripped.tar.gz",
        artifact.target
    );
    vec![
        format!("https://releases.astral.sh/github/{path}"),
        format!("https://github.com/astral-sh/{path}"),
    ]
}

fn standalone_python(root: &Path) -> PathBuf {
    if cfg!(windows) {
        root.join("python").join("python.exe")
    } else {
        root.join("python").join("bin").join("python3")
    }
}

fn full_parser_support_for(os: &str, arch: &str) -> Result<(), String> {
    if os == "macos" && arch == "x86_64" {
        return Err("The Full Parser doesn't run on Intel Macs.".to_string());
    }
    match (os, arch) {
        ("macos", "aarch64")
        | ("windows", "x86_64")
        | ("linux", "x86_64")
        | ("linux", "aarch64") => Ok(()),
        _ => Err("The Full Parser isn't available for this computer.".to_string()),
    }
}

fn full_parser_support() -> Result<(), String> {
    full_parser_support_for(std::env::consts::OS, std::env::consts::ARCH)
}

// ── Engine registry ─────────────────────────────────────────────────

pub struct EngineSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Rough total download (packages + model weights), for the UI.
    pub est_download_mb: u64,
    pub est_disk_mb: u64,
}

const PADDLE_RECOGNITION_COMPONENT: EngineSpec = EngineSpec {
    id: "paddleocr-vl",
    label: "PaddleOCR-VL 1.8 Q8 recognition component",
    description: "Internal recognition model and llama.cpp runtime used by the Full Parser.",
    est_download_mb: 1900,
    est_disk_mb: 2300,
};

pub const ENGINES: &[EngineSpec] = &[
    EngineSpec {
        id: "paddleocr-vl-parser",
        // Researchers know it by this name everywhere in the app; the
        // description names the PaddleOCR-VL model it runs.
        label: "Full Parser",
        description: "Uses PaddleOCR-VL 1.8 to read PDFs on this computer, keeping equations, tables, and reading order. On supported Windows computers, graphics card recognition is set up automatically unless you turn it off (up to 2 GB extra).",
        est_download_mb: 2900,
        est_disk_mb: 3800,
    },
    EngineSpec {
        id: GPU_RECOGNITION_ID,
        label: "Graphics card recognition",
        description: "Downloads graphics card support and its model. Enabled by default with the Full Parser on supported NVIDIA, AMD, and Intel graphics; processor parsing remains available.",
        est_download_mb: 2000,
        est_disk_mb: 2100,
    },
];

const PADDLE_BASE_INSTALLED_MB: u64 = 2300;
const PADDLE_PARSER_ADDON_INSTALLED_MB: u64 = 1500;
const PADDLE_BASE_STAGING_HEADROOM_MB: u64 = 600;
const PADDLE_PARSER_STAGING_HEADROOM_MB: u64 = 700;
const PADDLE_SIDECAR_REFRESH_HEADROOM_MB: u64 = 16;
const GPU_RECOGNITION_INSTALLED_MB: u64 = 2100;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InstallSpacePlan {
    BaseInstallOrRepair,
    ParserFreshStack,
    ParserAddOn,
    ParserRepairOrUpgrade,
    ParserSidecarRefresh,
    GpuRecognition,
}

impl InstallSpacePlan {
    fn label(self) -> &'static str {
        match self {
            Self::BaseInstallOrRepair => "base-engine install or repair",
            Self::ParserFreshStack => "fresh full-parser stack",
            Self::ParserAddOn => "full-parser add-on",
            Self::ParserRepairOrUpgrade => "full-parser repair or upgrade",
            Self::ParserSidecarRefresh => "full-parser sidecar refresh",
            Self::GpuRecognition => "graphics card recognition",
        }
    }
}

fn install_space_requirement(
    engine_id: &str,
    base_installed: bool,
    parser_target_present: bool,
    lightweight_parser_refresh: bool,
) -> Result<(InstallSpacePlan, u64), String> {
    match engine_id {
        "paddleocr-vl" => Ok((
            InstallSpacePlan::BaseInstallOrRepair,
            PADDLE_BASE_INSTALLED_MB + PADDLE_BASE_STAGING_HEADROOM_MB,
        )),
        "paddleocr-vl-parser" if lightweight_parser_refresh && base_installed => Ok((
            InstallSpacePlan::ParserSidecarRefresh,
            PADDLE_SIDECAR_REFRESH_HEADROOM_MB,
        )),
        "paddleocr-vl-parser" if !base_installed => Ok((
            InstallSpacePlan::ParserFreshStack,
            PADDLE_BASE_INSTALLED_MB
                + PADDLE_PARSER_ADDON_INSTALLED_MB
                + PADDLE_PARSER_STAGING_HEADROOM_MB,
        )),
        "paddleocr-vl-parser" if parser_target_present => Ok((
            InstallSpacePlan::ParserRepairOrUpgrade,
            PADDLE_PARSER_ADDON_INSTALLED_MB + PADDLE_PARSER_STAGING_HEADROOM_MB,
        )),
        "paddleocr-vl-parser" => Ok((
            InstallSpacePlan::ParserAddOn,
            PADDLE_PARSER_ADDON_INSTALLED_MB + PADDLE_PARSER_STAGING_HEADROOM_MB,
        )),
        GPU_RECOGNITION_ID => Ok((
            InstallSpacePlan::GpuRecognition,
            GPU_RECOGNITION_INSTALLED_MB + PADDLE_BASE_STAGING_HEADROOM_MB,
        )),
        _ => Err(format!("Unknown engine '{engine_id}'")),
    }
}

fn check_install_space(
    free_bytes: u64,
    plan: InstallSpacePlan,
    required_mb: u64,
) -> Result<(), String> {
    let required_bytes = required_mb.saturating_mul(1_000_000);
    if free_bytes >= required_bytes {
        return Ok(());
    }
    Err(format!(
        "Not enough disk space for {}: ~{:.1} GB additional working space is required, {:.1} GB is available.",
        plan.label(),
        required_mb as f64 / 1000.0,
        free_bytes as f64 / 1_000_000_000.0,
    ))
}

fn engine(id: &str) -> Result<&'static EngineSpec, String> {
    if id == PADDLE_RECOGNITION_COMPONENT.id {
        return Ok(&PADDLE_RECOGNITION_COMPONENT);
    }
    ENGINES
        .iter()
        .find(|e| e.id == id)
        .ok_or_else(|| format!("Unknown engine '{id}'"))
}

// ── Paths and environment ───────────────────────────────────────────

fn pipeline_home() -> Result<PathBuf, String> {
    Ok(dirs::home_dir()
        .ok_or("Cannot determine home directory")?
        .join(".pipeline"))
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

#[derive(Debug, Clone)]
pub struct PaddleEnginePaths {
    pub server: PathBuf,
    pub model: PathBuf,
    pub mmproj: PathBuf,
    /// Digest of the verified immutable runtime closure. Cache identities use
    /// this release-bound value rather than mutable path metadata.
    pub integrity_sha256: String,
    /// The server is the Windows Vulkan build, so a load failure usually means
    /// the graphics card, not the install.
    pub gpu: bool,
}

/// How an installed parser reads page regions. Recorded in its manifest when
/// the runtime is installed. On Windows, the optional graphics-card component
/// replaces built-in recognition with a managed server.
#[derive(Debug, Clone)]
pub enum PaddleRecognition {
    Llama(PaddleEnginePaths),
    BuiltIn { model_dir: PathBuf },
}

#[derive(Debug, Clone)]
pub struct PaddleFullParserPaths {
    pub python: PathBuf,
    pub script: PathBuf,
    pub model_cache: PathBuf,
    pub layout_model: PathBuf,
    pub recognition: PaddleRecognition,
    pub release: String,
    pub integrity_sha256: String,
    pub sidecar_sha256: String,
}

fn paddle_root() -> Result<PathBuf, String> {
    Ok(pipeline_home()?
        .join("native")
        .join(CURRENT.recognition_root))
}

fn paddle_parser_root() -> Result<PathBuf, String> {
    Ok(pipeline_home()?.join("native").join("paddleocr-parser"))
}

fn paddle_parser_version_root() -> Result<PathBuf, String> {
    Ok(paddle_parser_root()?
        .join("versions")
        .join(PADDLE_PARSER_RELEASE))
}

fn venv_python(venv: &Path) -> PathBuf {
    if cfg!(windows) {
        venv.join("Scripts").join("python.exe")
    } else {
        venv.join("bin").join("python")
    }
}

fn find_file_named(root: &Path, name: &str) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        if visited >= 10_000 {
            return None;
        }
        let entries = std::fs::read_dir(dir).ok()?;
        for entry in entries.flatten() {
            visited += 1;
            let file_type = entry.file_type().ok()?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                stack.push(entry.path());
            } else if file_type.is_file()
                && entry
                    .file_name()
                    .to_str()
                    .is_some_and(|value| value == name)
            {
                return Some(entry.path());
            }
        }
    }
    None
}

mod download;
mod gpu_recognition;
mod gpu_runtime;
mod gpu_setup;
mod installer_io;
mod integrity;
mod layout_model;
mod native_paths;
mod native_recognition;
mod operations;
mod paddle_install;
mod parser_release;
mod process;
mod rename;
mod runtime;
mod storage;

pub use gpu_setup::schedule_default_gpu_setup;
pub use installer_io::*;
pub(crate) use native_paths::native_path;
pub use operations::*;
pub(crate) use rename::rename_when_free;
pub use runtime::*;
pub use storage::*;

use download::*;
use gpu_recognition::*;
use gpu_runtime::*;
use gpu_setup::*;
use integrity::*;
use layout_model::*;
use native_paths::ensure_native_path;
use native_recognition::*;
use paddle_install::*;
use parser_release::*;
use process::*;

#[cfg(test)]
mod tests;

pub(crate) use gpu_recognition::gpu_update_pending;
pub(crate) use runtime::paddle_full_parser_lease;
