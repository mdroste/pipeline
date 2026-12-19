use super::*;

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
        dirs::home_dir()?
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
    let text = read_utf8_capped(&path, crate::pipeline::claude::MAX_STDOUT_BYTES)?;
    let structure: PaddleStructure = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::file_viewer::display_path(&path)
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
    read_utf8_capped(&path, crate::pipeline::claude::MAX_STDOUT_BYTES).map(Some)
}

pub(super) fn paddle_full_cache_root(paper_hash: &str) -> Option<PathBuf> {
    if paper_hash.len() != 16 || !paper_hash.chars().all(|value| value.is_ascii_hexdigit()) {
        return None;
    }
    Some(
        dirs::home_dir()?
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
            crate::file_viewer::display_path(&active_path)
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
    let text = read_utf8_capped(&path, crate::pipeline::claude::MAX_STDOUT_BYTES)?;
    let structure: PaddleStructure = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::file_viewer::display_path(&path)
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
    let text = read_utf8_capped(&path, crate::pipeline::claude::MAX_STDOUT_BYTES)?;
    let structure: PaddleStructure = serde_json::from_str(&text).map_err(|error| {
        format!(
            "Failed to parse {}: {error}",
            crate::file_viewer::display_path(&path)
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

#[derive(Debug, Clone, Default)]
pub(crate) struct PaddleFullImageInventory {
    pub(crate) artifacts: Vec<PaddleFullImageArtifact>,
    /// Number of paper-level labels (for example, `figure_1`) that referred
    /// to more than one distinct caption and therefore needed disambiguation.
    pub(crate) disambiguated_labels: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(super) struct PaddleFigureIdentity {
    kind: String,
    number: String,
    page: u32,
    caption_id: String,
}

pub(super) fn normalized_figure_number(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect::<String>()
        .trim_matches('_')
        .to_string()
}

pub(super) fn paddle_figure_identity(
    block: &PaddleStructuredBlock,
    page: u32,
) -> Option<PaddleFigureIdentity> {
    let label = if block.block_label.is_empty() {
        block.role.as_str()
    } else {
        block.block_label.as_str()
    }
    .to_ascii_lowercase();
    if !matches!(
        label.as_str(),
        "caption"
            | "figure_title"
            | "image_caption"
            | "chart_title"
            | "table_title"
            | "table_caption"
            | "paragraph_title"
            | "section_title"
            | "figure"
            | "chart"
            | "table"
    ) {
        return None;
    }
    let caption = if block.text.trim().is_empty() {
        block.markdown.as_str()
    } else {
        block.text.as_str()
    };
    // A caption opens with its number: "Figure 2:", "**Table 3.**". A
    // heading that mentions "Table 2" later on names no figure.
    let captures = PADDLE_NUMBERED_CAPTION.captures(caption)?;
    let opening = &caption[..captures.get(0)?.start()];
    if !opening
        .chars()
        .all(|character| character.is_whitespace() || "*_#>([".contains(character))
    {
        return None;
    }
    let raw_kind = captures.get(1)?.as_str().to_ascii_lowercase();
    let kind = if raw_kind.starts_with("fig") {
        "figure"
    } else {
        "table"
    };
    let number = normalized_figure_number(captures.get(2)?.as_str());
    if number.is_empty() {
        return None;
    }
    Some(PaddleFigureIdentity {
        kind: kind.to_string(),
        number,
        page,
        caption_id: block.block_id.clone(),
    })
}

pub(super) fn paddle_asset_page(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let digits = name.strip_prefix("page-")?.split('-').next()?;
    digits.parse().ok()
}

pub(super) fn paddle_identity_base(identity: &PaddleFigureIdentity) -> String {
    if identity.number.is_empty() {
        format!("figure_page_{:04}", identity.page)
    } else {
        format!("{}_{}", identity.kind, identity.number)
    }
}

/// Whether a page puts captions below or above its images.
#[derive(Clone, Copy, PartialEq, Eq)]
enum CaptionSide {
    Below,
    Above,
    Unknown,
}

/// Pair each image block on a page (blocks in reading order) with its
/// caption. A page that opens with an image or closes with a caption puts
/// captions below; the reverse puts them above. Then every image takes the
/// next or previous caption, so panels before one caption share it. Without
/// a clear side, an image takes the caption of its own kind that no other
/// image separates it from, then the vertically closer one, and otherwise
/// stays unlabeled rather than borrowing a neighbour's number.
fn page_caption_assignments<'a>(
    blocks: &[&PaddleStructuredBlock],
    captions: &'a [(usize, PaddleFigureIdentity)],
) -> Vec<(usize, &'a PaddleFigureIdentity)> {
    let images: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| !block.asset_files.is_empty())
        .map(|(position, _)| position)
        .collect();
    let mut sequence: Vec<(usize, bool)> = images.iter().map(|&image| (image, true)).collect();
    sequence.extend(
        captions
            .iter()
            .filter(|(position, _)| !images.contains(position))
            .map(|(position, _)| (*position, false)),
    );
    sequence.sort_unstable();
    let opens_with_image = sequence.first().map(|(_, image)| *image);
    let closes_with_image = sequence.last().map(|(_, image)| *image);
    let below = opens_with_image == Some(true) || closes_with_image == Some(false);
    let above = opens_with_image == Some(false) || closes_with_image == Some(true);
    let side = match (below, above) {
        (true, false) => CaptionSide::Below,
        (false, true) => CaptionSide::Above,
        _ => CaptionSide::Unknown,
    };

    let mut assignments = Vec::new();
    for &image in &images {
        // A figure block that carries its own caption names itself.
        if let Some((_, identity)) = captions.iter().find(|(position, _)| *position == image) {
            assignments.push((image, identity));
            continue;
        }
        let previous = captions
            .iter()
            .rev()
            .find(|(position, _)| *position < image);
        let next = captions.iter().find(|(position, _)| *position > image);
        let kind = image_kind(blocks[image]);
        let fits = |caption: &&(usize, PaddleFigureIdentity)| {
            kind.is_none_or(|kind| caption.1.kind == kind)
        };
        let directed = match side {
            CaptionSide::Below => next,
            CaptionSide::Above => previous,
            CaptionSide::Unknown => None,
        }
        .filter(fits);
        let chosen = directed.or_else(|| {
            let mut candidates: Vec<&(usize, PaddleFigureIdentity)> =
                previous.into_iter().chain(next).collect();
            if candidates.iter().any(fits) {
                candidates.retain(fits);
            }
            match candidates.as_slice() {
                [only] => Some(*only),
                [first, second] => {
                    let separated = |caption: &(usize, PaddleFigureIdentity)| {
                        images.iter().any(|&other| {
                            other > caption.0.min(image) && other < caption.0.max(image)
                        })
                    };
                    match (separated(first), separated(second)) {
                        (false, true) => Some(*first),
                        (true, false) => Some(*second),
                        _ => closer_caption(blocks[image], blocks[first.0], blocks[second.0])
                            .map(|first_is_closer| if first_is_closer { *first } else { *second }),
                    }
                }
                _ => None,
            }
        });
        if let Some((_, identity)) = chosen {
            assignments.push((image, identity));
        }
    }
    assignments
}

/// The kind of caption an image block wants, when its label says.
fn image_kind(block: &PaddleStructuredBlock) -> Option<&'static str> {
    let label = if block.block_label.is_empty() {
        &block.role
    } else {
        &block.block_label
    };
    match label.to_ascii_lowercase().as_str() {
        "table" => Some("table"),
        "image" | "figure" | "chart" => Some("figure"),
        _ => None,
    }
}

/// True when caption `first` sits clearly closer to the image vertically
/// than `second`, false for the reverse, and None without boxes or a clear
/// difference.
fn closer_caption(
    image: &PaddleStructuredBlock,
    first: &PaddleStructuredBlock,
    second: &PaddleStructuredBlock,
) -> Option<bool> {
    let gap = |caption: &PaddleStructuredBlock| match (&image.bbox[..], &caption.bbox[..]) {
        ([_, image_top, _, image_bottom, ..], [_, top, _, bottom, ..]) => {
            Some((top - image_bottom).max(image_top - bottom).max(0.0))
        }
        _ => None,
    };
    let (first, second) = (gap(first)?, gap(second)?);
    if first * 2.0 < second {
        Some(true)
    } else if second * 2.0 < first {
        Some(false)
    } else {
        None
    }
}

pub(super) fn paddle_full_image_inventory_from(
    structure: &PaddleStructure,
    images: Vec<PathBuf>,
) -> PaddleFullImageInventory {
    let mut asset_identities: HashMap<String, PaddleFigureIdentity> = HashMap::new();
    // An image no block names takes its page's caption only when the page
    // has exactly one.
    let mut only_page_identity: HashMap<u32, PaddleFigureIdentity> = HashMap::new();
    for page in &structure.pages {
        let mut blocks: Vec<&PaddleStructuredBlock> = page.blocks.iter().collect();
        blocks.sort_by_key(|block| block.order.unwrap_or(u32::MAX));
        let captions: Vec<(usize, PaddleFigureIdentity)> = blocks
            .iter()
            .enumerate()
            .filter_map(|(position, block)| {
                paddle_figure_identity(block, page.number).map(|identity| (position, identity))
            })
            .collect();
        if let [(_, identity)] = captions.as_slice() {
            only_page_identity.insert(page.number, identity.clone());
        }
        for (image, identity) in page_caption_assignments(&blocks, &captions) {
            for asset in &blocks[image].asset_files {
                if let Some(name) = Path::new(asset).file_name().and_then(|name| name.to_str()) {
                    asset_identities.insert(name.to_string(), identity.clone());
                }
            }
        }
    }

    let records: Vec<(PathBuf, PaddleFigureIdentity)> = images
        .into_iter()
        .map(|path| {
            let page = paddle_asset_page(&path).unwrap_or(0);
            let identity = path
                .file_name()
                .and_then(|name| name.to_str())
                .and_then(|name| asset_identities.get(name))
                .cloned()
                .or_else(|| only_page_identity.get(&page).cloned())
                .unwrap_or_else(|| PaddleFigureIdentity {
                    kind: "figure".to_string(),
                    number: String::new(),
                    page,
                    caption_id: format!("unlabeled-page-{page:04}"),
                });
            (path, identity)
        })
        .collect();

    let mut identities_by_base: HashMap<String, BTreeSet<PaddleFigureIdentity>> = HashMap::new();
    let mut assets_by_identity: HashMap<PaddleFigureIdentity, usize> = HashMap::new();
    for (_, identity) in &records {
        identities_by_base
            .entry(paddle_identity_base(identity))
            .or_default()
            .insert(identity.clone());
        *assets_by_identity.entry(identity.clone()).or_default() += 1;
    }
    let disambiguated_labels = identities_by_base
        .values()
        .filter(|identities| identities.len() > 1)
        .count();
    let identity_ordinals: HashMap<PaddleFigureIdentity, usize> = identities_by_base
        .values()
        .flat_map(|identities| {
            identities
                .iter()
                .cloned()
                .enumerate()
                .map(|(index, identity)| (identity, index + 1))
                .collect::<Vec<_>>()
        })
        .collect();

    let mut seen_within_identity: HashMap<PaddleFigureIdentity, usize> = HashMap::new();
    let mut used_names = HashSet::new();
    let artifacts = records
        .into_iter()
        .map(|(source_path, identity)| {
            let base = paddle_identity_base(&identity);
            let identities = identities_by_base
                .get(&base)
                .map(BTreeSet::len)
                .unwrap_or(1);
            let mut stem = base;
            if identities > 1 {
                stem.push_str(&format!("_page_{:04}", identity.page));
                let same_page = identities_by_base
                    .values()
                    .find(|values| values.contains(&identity))
                    .map(|values| {
                        values
                            .iter()
                            .filter(|candidate| candidate.page == identity.page)
                            .count()
                    })
                    .unwrap_or(1);
                if same_page > 1 {
                    stem.push_str(&format!(
                        "_{}",
                        identity_ordinals.get(&identity).copied().unwrap_or(1)
                    ));
                }
            }
            let occurrence = seen_within_identity.entry(identity.clone()).or_default();
            *occurrence += 1;
            if assets_by_identity.get(&identity).copied().unwrap_or(1) > 1 {
                stem.push_str(&format!("_{occurrence}"));
            }
            let extension = source_path
                .extension()
                .and_then(|extension| extension.to_str())
                .unwrap_or("png")
                .to_ascii_lowercase();
            let mut display_name = format!("{stem}.{extension}");
            let mut collision = 2usize;
            while !used_names.insert(display_name.clone()) {
                display_name = format!("{stem}_{collision}.{extension}");
                collision += 1;
            }
            PaddleFullImageArtifact {
                source_path,
                display_name,
            }
        })
        .collect();
    PaddleFullImageInventory {
        artifacts,
        disambiguated_labels,
    }
}

pub(crate) fn paddle_full_image_inventory(
    paper_hash: &str,
) -> Result<PaddleFullImageInventory, String> {
    let images = paddle_full_image_files(paper_hash)?;
    let Some(structure) = read_paddle_full_structure(paper_hash)? else {
        return Ok(paddle_full_image_inventory_from(
            &PaddleStructure {
                schema_version: PADDLE_STRUCTURE_SCHEMA,
                parser: "paddleocr-vl-full".to_string(),
                parser_version: String::new(),
                settings: serde_json::Value::Null,
                quality_notes: Vec::new(),
                pages: Vec::new(),
            },
            images,
        ));
    };
    Ok(paddle_full_image_inventory_from(&structure, images))
}

pub(super) const EXTRACTION_CACHE_SCHEMA: u32 = 3;

pub(super) fn cache_fingerprint(value: &serde_json::Value) -> String {
    let bytes = serde_json::to_vec(value).unwrap_or_default();
    format!("{:x}", Sha256::digest(bytes))[..16].to_string()
}

pub(super) fn atomic_write_cache(path: &Path, content: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    let parent = path.parent().ok_or_else(|| {
        format!(
            "Cache path has no parent: {}",
            crate::file_viewer::display_path(path)
        )
    })?;
    fs::create_dir_all(parent)
        .map_err(|error| format!("Failed to create extraction cache: {error}"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .map_err(|error| format!("Failed to create extraction cache file: {error}"))?;
    temporary
        .write_all(content)
        .map_err(|error| format!("Failed to write extraction cache: {error}"))?;
    crate::safety::sync_file(temporary.as_file())
        .map_err(|error| format!("Failed to flush extraction cache: {error}"))?;
    crate::safety::persist_file(temporary, path)
        .map_err(|error| format!("Failed to publish extraction cache: {}", error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(
        id: &str,
        label: &str,
        text: &str,
        order: u32,
        assets: &[&str],
    ) -> PaddleStructuredBlock {
        PaddleStructuredBlock {
            block_id: id.to_string(),
            role: label.to_string(),
            block_label: label.to_string(),
            markdown: text.to_string(),
            text: text.to_string(),
            boundary: None,
            note_marker: None,
            order: Some(order),
            bbox: Vec::new(),
            polygon: Vec::new(),
            confidence: None,
            asset_files: assets.iter().map(|asset| asset.to_string()).collect(),
            raw: serde_json::Value::Null,
        }
    }

    fn names(pages: Vec<(u32, Vec<PaddleStructuredBlock>)>, images: &[&str]) -> Vec<String> {
        let structure = PaddleStructure {
            schema_version: PADDLE_STRUCTURE_SCHEMA,
            parser: "paddleocr-vl-full".to_string(),
            parser_version: "3.7.0".to_string(),
            settings: serde_json::Value::Null,
            quality_notes: Vec::new(),
            pages: pages
                .into_iter()
                .map(|(number, blocks)| PaddleStructuredPage {
                    number,
                    markdown: String::new(),
                    blank_page: false,
                    source_text_chars: None,
                    width: None,
                    height: None,
                    blocks,
                })
                .collect(),
        };
        let images = images.iter().map(PathBuf::from).collect();
        paddle_full_image_inventory_from(&structure, images)
            .artifacts
            .into_iter()
            .map(|artifact| artifact.display_name)
            .collect()
    }

    #[test]
    fn two_figures_with_captions_below_keep_their_own_numbers() {
        let page = vec![
            block("a", "image", "", 1, &["assets/page-0001-a.png"]),
            block("cap-a", "figure_title", "Figure 1: Wages", 2, &[]),
            block("b", "image", "", 3, &["assets/page-0001-b.png"]),
            block("cap-b", "figure_title", "Figure 2: Hours", 4, &[]),
        ];
        assert_eq!(
            names(
                vec![(1, page)],
                &["/c/page-0001-a.png", "/c/page-0001-b.png"]
            ),
            ["figure_1.png", "figure_2.png"]
        );
    }

    #[test]
    fn panels_before_one_caption_share_it() {
        let page = vec![
            block("a", "image", "", 1, &["assets/page-0003-a.png"]),
            block("b", "image", "", 2, &["assets/page-0003-b.png"]),
            block("cap", "figure_title", "**Figure 4.** Two panels", 3, &[]),
        ];
        assert_eq!(
            names(
                vec![(3, page)],
                &["/c/page-0003-a.png", "/c/page-0003-b.png"]
            ),
            ["figure_4_1.png", "figure_4_2.png"]
        );
    }

    #[test]
    fn a_heading_that_mentions_a_table_names_no_figure_and_ties_stay_unlabeled() {
        let heading = vec![
            block("h", "paragraph_title", "Comparison with Table 2", 1, &[]),
            block("a", "image", "", 2, &["assets/page-0002-a.png"]),
        ];
        let between = vec![
            block("cap-1", "figure_title", "Figure 1: Before", 1, &[]),
            block("a", "image", "", 2, &["assets/page-0005-a.png"]),
            block("cap-2", "figure_title", "Figure 2: After", 3, &[]),
        ];
        assert_eq!(
            names(
                vec![(2, heading), (5, between)],
                &["/c/page-0002-a.png", "/c/page-0005-a.png"]
            ),
            ["figure_page_0002.png", "figure_page_0005.png"]
        );
    }

    #[test]
    fn without_a_clear_side_the_matching_kind_or_the_closer_box_decides() {
        // A table caption above its table, a figure caption below its figure.
        let mixed = vec![
            block("cap-t", "table_title", "Table 1: Summary", 1, &[]),
            block("t", "table", "", 2, &["assets/page-0004-t.png"]),
            block("f", "image", "", 3, &["assets/page-0004-f.png"]),
            block("cap-f", "figure_title", "Figure 3: Trend", 4, &[]),
        ];
        let boxed = |mut block: PaddleStructuredBlock, top: f64, bottom: f64| {
            block.bbox = vec![0.0, top, 100.0, bottom];
            block
        };
        let boxes = vec![
            boxed(
                block("cap-1", "figure_title", "Figure 5: Far", 1, &[]),
                0.0,
                10.0,
            ),
            boxed(
                block("a", "image", "", 2, &["assets/page-0006-a.png"]),
                200.0,
                400.0,
            ),
            boxed(
                block("cap-2", "figure_title", "Figure 6: Near", 3, &[]),
                405.0,
                420.0,
            ),
        ];
        assert_eq!(
            names(
                vec![(4, mixed), (6, boxes)],
                &[
                    "/c/page-0004-t.png",
                    "/c/page-0004-f.png",
                    "/c/page-0006-a.png"
                ]
            ),
            ["table_1.png", "figure_3.png", "figure_6.png"]
        );
    }
}
