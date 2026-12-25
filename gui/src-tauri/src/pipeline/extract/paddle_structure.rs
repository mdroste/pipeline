//! The Full Parser's saved reading of a paper: where it is kept, and its pages,
//! blocks and pictures.
use super::exhibits::{exhibits, image_labels, Exhibit};
use super::{
    ext_eq, read_utf8_capped, PADDLE_FULL_ACTIVE_FILE, PADDLE_FULL_STRUCTURE_FILE,
    PADDLE_STRUCTURE_FILE, PADDLE_STRUCTURE_SCHEMA,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PaddleStructure {
    pub(crate) schema_version: u32,
    #[serde(default)]
    pub(crate) parser: String,
    #[serde(default)]
    pub(crate) parser_version: String,
    #[serde(default)]
    pub(crate) settings: serde_json::Value,
    #[serde(default)]
    pub(crate) quality_notes: Vec<String>,
    #[serde(default)]
    pub(crate) pages: Vec<PaddleStructuredPage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PaddleStructuredPage {
    pub(crate) number: u32,
    #[serde(default)]
    pub(crate) markdown: String,
    /// Substantive recognition characters measured before Paddle's
    /// cross-page restructuring can move blocks between neighboring pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) source_text_chars: Option<usize>,
    /// The sidecar saw no ink on the page image, so an empty page is not a
    /// failed recognition.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub(crate) blank_page: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) width: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) height: Option<u32>,
    #[serde(default)]
    pub(crate) blocks: Vec<PaddleStructuredBlock>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct PaddleStructuredBlock {
    pub(crate) block_id: String,
    pub(crate) role: String,
    #[serde(default)]
    pub(crate) block_label: String,
    #[serde(default)]
    pub(crate) markdown: String,
    #[serde(default)]
    pub(crate) text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) boundary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) note_marker: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) order: Option<u32>,
    #[serde(default)]
    pub(crate) bbox: Vec<f64>,
    #[serde(default)]
    pub(crate) polygon: Vec<Vec<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) confidence: Option<f32>,
    #[serde(default)]
    pub(crate) asset_files: Vec<String>,
    #[serde(default)]
    pub(crate) raw: serde_json::Value,
}

pub(super) fn paddle_structure_path(paper_hash: &str) -> Option<PathBuf> {
    if paper_hash.len() != 16 || !paper_hash.chars().all(|value| value.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        crate::home::dir()?
            .join(".pipeline")
            .join("cache")
            .join("paddleocr-vl")
            .join(paper_hash)
            .join(PADDLE_STRUCTURE_FILE),
    )
}

pub(crate) fn read_paddle_structure(paper_hash: &str) -> Result<Option<PaddleStructure>, String> {
    let Some(path) = paddle_structure_path(paper_hash) else {
        return Ok(None);
    };
    if !path.is_file() {
        return Ok(None);
    }
    let text = read_utf8_capped(&path, crate::pipeline::cli_process::MAX_STDOUT_BYTES)?;
    let structure: PaddleStructure = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::external_path::display_path(&path)
        )
    })?;
    if !(1..=PADDLE_STRUCTURE_SCHEMA).contains(&structure.schema_version) {
        return Ok(None);
    }
    Ok(Some(structure))
}

pub(crate) fn read_paddle_structure_json(paper_hash: &str) -> Result<Option<String>, String> {
    let Some(path) = paddle_structure_path(paper_hash) else {
        return Ok(None);
    };
    if !path.is_file() {
        return Ok(None);
    }
    read_utf8_capped(&path, crate::pipeline::cli_process::MAX_STDOUT_BYTES).map(Some)
}

pub(super) fn paddle_full_cache_root(paper_hash: &str) -> Option<PathBuf> {
    if paper_hash.len() != 16 || !paper_hash.chars().all(|value| value.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        crate::home::dir()?
            .join(".pipeline")
            .join("cache")
            .join("paddleocr-vl-full")
            .join(paper_hash),
    )
}

pub(super) fn valid_cache_fingerprint(value: &str) -> bool {
    value.len() == 16 && value.chars().all(|character| character.is_ascii_hexdigit())
}

pub(super) fn paddle_full_active_dir(paper_hash: &str) -> Result<Option<PathBuf>, String> {
    let Some(root) = paddle_full_cache_root(paper_hash) else {
        return Ok(None);
    };
    let active_path = root.join(PADDLE_FULL_ACTIVE_FILE);
    if !active_path.is_file() {
        return Ok(None);
    }
    let text = read_utf8_capped(&active_path, 64 * 1024)?;
    let value: serde_json::Value = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::external_path::display_path(&active_path)
        )
    })?;
    if value.get("schema").and_then(serde_json::Value::as_u64)
        != Some(EXTRACTION_CACHE_SCHEMA as u64)
    {
        return Ok(None);
    }
    let Some(fingerprint) = value.get("fingerprint").and_then(serde_json::Value::as_str) else {
        return Ok(None);
    };
    if !valid_cache_fingerprint(fingerprint) {
        return Err("PaddleOCR-VL full-parser cache has an invalid active fingerprint".to_string());
    }
    let directory = root.join(fingerprint);
    Ok(directory.is_dir().then_some(directory))
}

pub(crate) fn read_paddle_full_structure(
    paper_hash: &str,
) -> Result<Option<PaddleStructure>, String> {
    let Some(directory) = paddle_full_active_dir(paper_hash)? else {
        return Ok(None);
    };
    let path = directory.join(PADDLE_FULL_STRUCTURE_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = read_utf8_capped(&path, crate::pipeline::cli_process::MAX_STDOUT_BYTES)?;
    let structure: PaddleStructure = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::external_path::display_path(&path)
        )
    })?;
    if structure.schema_version != PADDLE_STRUCTURE_SCHEMA
        || structure.parser != "paddleocr-vl-full"
    {
        return Ok(None);
    }
    Ok(Some(structure))
}

pub(crate) fn read_paddle_structure_for_method(
    paper_hash: &str,
    method: &str,
) -> Result<Option<PaddleStructure>, String> {
    if method == "paddleocr-vl-full" {
        read_paddle_full_structure(paper_hash)
    } else {
        read_paddle_structure(paper_hash)
    }
}

pub(crate) fn read_paddle_structure_json_for_method(
    paper_hash: &str,
    method: &str,
) -> Result<Option<String>, String> {
    if method != "paddleocr-vl-full" {
        return read_paddle_structure_json(paper_hash);
    }
    let Some(directory) = paddle_full_active_dir(paper_hash)? else {
        return Ok(None);
    };
    let path = directory.join(PADDLE_FULL_STRUCTURE_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let text = read_utf8_capped(&path, crate::pipeline::cli_process::MAX_STDOUT_BYTES)?;
    let structure: PaddleStructure = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::external_path::display_path(&path)
        )
    })?;
    if structure.schema_version != PADDLE_STRUCTURE_SCHEMA
        || structure.parser != "paddleocr-vl-full"
    {
        return Ok(None);
    }
    Ok(Some(text))
}

pub(super) fn paddle_full_image_files(paper_hash: &str) -> Result<Vec<PathBuf>, String> {
    let Some(directory) = paddle_full_active_dir(paper_hash)? else {
        return Ok(Vec::new());
    };
    let assets = directory.join("assets");
    if !assets.is_dir() {
        return Ok(Vec::new());
    }
    let mut images = Vec::new();
    let mut walk = crate::safety::WalkBudget::new("PaddleOCR-VL full-parser image discovery");
    for entry in fs::read_dir(&assets)
        .map_err(|error| format!("Failed to read parser image directory: {error}"))?
    {
        walk.entry()?;
        let entry = entry.map_err(|error| format!("Failed to read parser image: {error}"))?;
        let file_type = entry
            .file_type()
            .map_err(|error| format!("Failed to inspect parser image: {error}"))?;
        let path = entry.path();
        if file_type.is_file()
            && ["png", "jpg", "jpeg", "gif", "webp"]
                .iter()
                .any(|extension| ext_eq(&path, extension))
        {
            images.push(path);
        }
    }
    images.sort();
    Ok(images)
}

#[derive(Debug, Clone)]
pub(crate) struct PaddleFullImageArtifact {
    pub(crate) source_path: PathBuf,
    pub(crate) display_name: String,
}

pub(super) fn paddle_asset_page(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let digits = name.strip_prefix("page-")?.split('-').next()?;
    digits.parse().ok()
}

/// Name each parser image after the exhibit it shows. Images are listed by
/// exhibit and panel, then any that belong to none.
pub(super) fn paddle_full_image_inventory_from(
    exhibits: &[Exhibit],
    images: Vec<PathBuf>,
) -> Vec<PaddleFullImageArtifact> {
    let labels = image_labels(exhibits);
    let rank: HashMap<&str, usize> = exhibits
        .iter()
        .flat_map(|exhibit| &exhibit.parts)
        .flat_map(|part| &part.panels)
        .flat_map(|panel| &panel.images)
        .enumerate()
        .map(|(rank, name)| (name.as_str(), rank))
        .collect();
    let mut unnamed: HashMap<u32, usize> = HashMap::new();
    let mut artifacts: Vec<(usize, PaddleFullImageArtifact)> = images
        .into_iter()
        .map(|source_path| {
            let name = source_path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            let display_name = labels.get(name).cloned().unwrap_or_else(|| {
                let page = paddle_asset_page(&source_path).unwrap_or(0);
                let copy = unnamed.entry(page).or_default();
                *copy += 1;
                format!("Small image {copy} on page {page}")
            });
            let rank = rank.get(name).copied().unwrap_or(usize::MAX);
            (
                rank,
                PaddleFullImageArtifact {
                    source_path,
                    display_name,
                },
            )
        })
        .collect();
    artifacts.sort_by_key(|(rank, _)| *rank);
    artifacts
        .into_iter()
        .map(|(_, artifact)| artifact)
        .collect()
}

/// A full parse's exhibits and its images, for the run that captures them.
#[derive(Debug, Clone, Default)]
pub(crate) struct PaddleFullVisuals {
    pub(crate) exhibits: Vec<Exhibit>,
    pub(crate) images: Vec<PaddleFullImageArtifact>,
}

pub(crate) fn paddle_full_visuals(paper_hash: &str) -> Result<PaddleFullVisuals, String> {
    let images = paddle_full_image_files(paper_hash)?;
    let exhibits = read_paddle_full_structure(paper_hash)?
        .map(|structure| exhibits(&structure.pages))
        .unwrap_or_default();
    Ok(PaddleFullVisuals {
        images: paddle_full_image_inventory_from(&exhibits, images),
        exhibits,
    })
}

pub(super) const EXTRACTION_CACHE_SCHEMA: u32 = 3;

pub(super) fn cache_fingerprint(value: &serde_json::Value) -> String {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    crate::sha256::short(bytes)
}

pub(super) fn atomic_write_cache(path: &Path, content: &[u8]) -> Result<(), String> {
    use crate::safety::{Folder, Step};
    crate::safety::write_atomic(path, content, true, Folder::Leave).map_err(|(step, error)| {
        let what = match step {
            Step::Parent => {
                return format!(
                    "Cache path has no parent: {}",
                    crate::external_path::display_path(path)
                )
            }
            Step::CreateParent => "Failed to create extraction cache",
            Step::Create => "Failed to create extraction cache file",
            Step::Write => "Failed to write extraction cache",
            Step::Flush | Step::Sync => "Failed to flush extraction cache",
            Step::Persist | Step::Folder => "Failed to publish extraction cache",
        };
        format!("{what}: {error}")
    })
}
