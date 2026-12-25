//! Built-in PaddlePaddle recognition for the Full Parser.
//!
//! New Windows installs read pages on the processor with PaddlePaddle itself.
//! GPU recognition uses a separately downloaded, signed Vulkan runtime.
//! The choice is recorded in the parser manifest when the runtime is installed
//! and never changes during extraction. Installs made with managed llama.cpp
//! keep using it. Graphics-card recognition is a separate optional component;
//! see `gpu_recognition.rs`.

use super::{bounded_regular_file, download_verified, ParserRelease, CURRENT};
use std::path::{Path, PathBuf};

const MANAGED_LLAMA_BACKEND: &str = "managed llama.cpp";
const BUILT_IN_BACKEND: &str = "built-in PaddlePaddle";
const NATIVE_MODEL_WEIGHTS: &str = "model.safetensors";
pub(super) const NATIVE_MODEL_REVISION: &str = "104b2c073daf3dd0fa96d2f1eca46c5002f0e6f5";

pub(super) struct NativeModelFile {
    pub(super) name: &'static str,
    pub(super) bytes: u64,
    pub(super) sha256: &'static str,
}

// PaddleX loads these directly, so the repository's Python files are excluded.
pub(super) const NATIVE_MODEL_FILES: &[NativeModelFile] = &[
    NativeModelFile {
        name: "added_tokens.json",
        bytes: 25_435,
        sha256: "d6c4f5455c5a5f4fe27fc12fcb48e1823829ace3cf43c64fd9f08199e0c91a73",
    },
    NativeModelFile {
        name: "chat_template.jinja",
        bytes: 1_474,
        sha256: "2f27812dab7f333e471884e0c803d807f11953d5453140dfb1aaba234f872bc8",
    },
    NativeModelFile {
        name: "config.json",
        bytes: 2_155,
        sha256: "7dc0128ff592e66934f0894d894fef61a960a9446995801ff98c895b77c0c7f3",
    },
    NativeModelFile {
        name: "generation_config.json",
        bytes: 133,
        sha256: "f688e88f7f102d267e2d4b774b521f019f92ad279ad4b9cfbf7d1fd9f6abd28c",
    },
    NativeModelFile {
        name: "inference.yml",
        bytes: 43,
        sha256: "3e94fc4aa69fefdab01d6b7c42dc6e36826650de362354583c7d24f3d56477f8",
    },
    NativeModelFile {
        name: NATIVE_MODEL_WEIGHTS,
        bytes: 1_917_255_968,
        sha256: "f81de9c1db9fa5efcc0e7b330ae139303293706c071bbaeea2b0e8cd21c66b61",
    },
    NativeModelFile {
        name: "preprocessor_config.json",
        bytes: 641,
        sha256: "111872ab1e8bb7fd040ac5087bfced7ab8f011f02139b088cba294964c3b1d0e",
    },
    NativeModelFile {
        name: "processor_config.json",
        bytes: 137,
        sha256: "1568858960a9760c54431dae693a6152e601ff55cdf6d2eab97a4a99958faea0",
    },
    NativeModelFile {
        name: "special_tokens_map.json",
        bytes: 1_152,
        sha256: "215bf3a1b155fafe3497f8790bedf280af92d29c2f0286c2f87a5c78baff8f7c",
    },
    NativeModelFile {
        name: "tokenizer.json",
        bytes: 11_189_060,
        sha256: "c8a215a59183d0d0781adc33bacd3ce6162716f7fd568fb30234a74d69803a7d",
    },
    NativeModelFile {
        name: "tokenizer.model",
        bytes: 1_614_363,
        sha256: "34ef7db83df785924fb83d7b887b6e822a031c56e15cff40aaf9b982988180df",
    },
    NativeModelFile {
        name: "tokenizer_config.json",
        bytes: 186_948,
        sha256: "60a639c9e6933f4b4f14fa53a57bc15eb3d14ea6909637577582c27975d37c23",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RecognitionBackend {
    ManagedLlama,
    BuiltIn,
}

impl RecognitionBackend {
    pub(super) fn manifest_value(self) -> &'static str {
        match self {
            Self::ManagedLlama => MANAGED_LLAMA_BACKEND,
            Self::BuiltIn => BUILT_IN_BACKEND,
        }
    }

    pub(super) fn from_manifest(manifest: &serde_json::Value) -> Option<Self> {
        match manifest
            .get("recognition_backend")
            .and_then(serde_json::Value::as_str)
        {
            Some(MANAGED_LLAMA_BACKEND) => Some(Self::ManagedLlama),
            Some(BUILT_IN_BACKEND) => Some(Self::BuiltIn),
            _ => None,
        }
    }
}

pub(super) fn recognition_backend_for(os: &str, arch: &str) -> RecognitionBackend {
    if os == "windows" && arch == "x86_64" {
        RecognitionBackend::BuiltIn
    } else {
        RecognitionBackend::ManagedLlama
    }
}

/// The backend a new install uses on this computer.
pub(super) fn new_install_recognition_backend() -> RecognitionBackend {
    recognition_backend_for(std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) fn native_model_dir(version_root: &Path) -> PathBuf {
    version_root.join("models").join(CURRENT.native_model)
}

pub(super) fn native_model_committed(version_root: &Path, pins: ParserRelease) -> bool {
    let model = version_root.join("models").join(pins.native_model);
    NATIVE_MODEL_FILES
        .iter()
        .all(|file| bounded_regular_file(&model.join(file.name), file.bytes))
}

fn native_model_url(filename: &str) -> String {
    format!(
        "https://huggingface.co/PaddlePaddle/PaddleOCR-VL-1.8/resolve/{NATIVE_MODEL_REVISION}/{filename}?download=true"
    )
}

/// Download every pinned recognition file into the parser's `models` scope, so
/// the install integrity inventory binds them with the rest of the runtime.
pub(super) async fn install_native_recognition_model(
    app: &crate::emit::EventBus,
    version_root: &Path,
) -> Result<PathBuf, String> {
    let model = native_model_dir(version_root);
    std::fs::create_dir_all(&model)
        .map_err(|error| format!("Failed to create recognition model directory: {error}"))?;
    for file in NATIVE_MODEL_FILES {
        download_verified(
            app,
            &[native_model_url(file.name)],
            &model.join(file.name),
            file.sha256,
            file.bytes,
            "PaddleOCR-VL recognition model",
        )
        .await?;
    }
    Ok(model)
}
