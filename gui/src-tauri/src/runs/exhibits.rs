//! The figures and tables of a review's document, as Sources lists them.
//!
//! The list is worked out from the document the run saved each time it is
//! read, so a review that predates it gets the same list and no saved file
//! changes. New reviews save each exhibit as a whole image. For the rest, the
//! region is cropped from the saved PDF, or from the page's saved image.

use super::{load_manifest, runs_dir, ArtifactContent, RunManifest, DOCUMENT_TEXT_PATH};
use crate::document_bundle::DocumentBundle;
use crate::pipeline::extract::exhibits::{self, plain_text, Exhibit, ExhibitKind, Region};
use crate::pipeline::extract::{
    latex_without_comments, tex_file_name, PaddleStructure, PaddleStructuredBlock,
    PaddleStructuredPage, TEX_GRAPHICS_PATTERN,
};
use regex::Regex;
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

const MAX_STRUCTURE_BYTES: usize = 50 * 1024 * 1024;
const MAX_EXHIBITS: usize = 1_000;
const MAX_TABLE_TEXT_BYTES: usize = 200_000;
/// Saved page images are drawn at 120 dpi and the parser reads at 144.
const PARSER_PIXELS_PER_PAGE_PIXEL: f64 = 1.2;

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RunExhibit {
    pub id: String,
    /// `figure` or `table`.
    pub kind: &'static str,
    /// "Figure 4". Empty when the source gives no number.
    pub label: String,
    pub title: String,
    pub notes: String,
    pub appendix: bool,
    /// Its pages, or its image files when the source has no pages.
    pub parts: Vec<RunExhibitPart>,
    pub panels: Vec<RunExhibitPanel>,
    /// The table as the review read it.
    pub text: Option<RunExhibitText>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RunExhibitPart {
    pub page: Option<u32>,
    /// A saved image of this part.
    pub rel_path: Option<String>,
    /// Where it is on the page, for a part with no image of its own.
    pub region: Option<Region>,
    /// The width and height `region` is measured in.
    pub page_size: Option<[f64; 2]>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RunExhibitPanel {
    pub letter: Option<String>,
    pub title: String,
    pub rel_paths: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RunExhibitText {
    /// `html` or `latex`.
    pub format: &'static str,
    pub content: String,
}

/// An image, and the part of it to show when it is a whole page.
#[derive(Debug, Clone, Serialize)]
pub struct PageRegionImage {
    pub mime: &'static str,
    pub base64: String,
    /// Left, top, right, bottom as shares of the image.
    pub crop: Option<Region>,
}

pub fn list_exhibits(run_id: &str) -> Result<Vec<RunExhibit>, String> {
    let manifest = load_manifest(run_id)?;
    let mut found = exhibits_in(&runs_dir()?.join(run_id), &manifest)?;
    found.truncate(MAX_EXHIBITS);
    Ok(found)
}

fn exhibits_in(run_dir: &Path, manifest: &RunManifest) -> Result<Vec<RunExhibit>, String> {
    let read = |rel: &str, limit| super::stored::read_run_file_bytes(run_dir, rel, limit);
    // The parser's own record has the page sizes; the bundle keeps the same
    // blocks when a resumed review did not carry that record over.
    if let Some(bytes) = read("context/paddle_structure.json", MAX_STRUCTURE_BYTES)? {
        let structure: PaddleStructure = serde_json::from_slice(&bytes)
            .map_err(|error| format!("The saved document layout cannot be read: {error}"))?;
        return Ok(parsed(run_dir, manifest, structure.pages));
    }
    let bundle: Option<DocumentBundle> = match read(
        "context/document_bundle.json",
        crate::document_bundle::MAX_DOCUMENT_BUNDLE_BYTES,
    )? {
        Some(bytes) => Some(
            serde_json::from_slice(&bytes)
                .map_err(|error| format!("The saved document cannot be read: {error}"))?,
        ),
        None => None,
    };
    if let Some(bundle) = &bundle {
        let pages = parsed_pages(bundle);
        if !pages.is_empty() {
            return Ok(parsed(run_dir, manifest, pages));
        }
    }
    let text = read(DOCUMENT_TEXT_PATH, MAX_STRUCTURE_BYTES)?
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let mut found = if text.contains("\\begin{") {
        latex(&text, manifest)
    } else {
        exhibits::from_page_text(crate::document_bundle::split_pages(&text))
            .into_iter()
            .map(|exhibit| saved(exhibit, manifest, &[]))
            .collect()
    };
    if let Some(bundle) = &bundle {
        found.extend(word_tables(bundle));
    }
    found.extend(unclaimed_images(manifest, &found));
    Ok(found)
}

/// Rebuild the parser's pages from the blocks the bundle kept.
fn parsed_pages(bundle: &DocumentBundle) -> Vec<PaddleStructuredPage> {
    let mut pages: std::collections::BTreeMap<u32, PaddleStructuredPage> = Default::default();
    for node in &bundle.nodes {
        let Some(number) = node.page else { continue };
        for block in &node.representations {
            if block.format != "paddle_block" {
                continue;
            }
            let mut content = block.content.clone();
            // Text equal to the node's own is stored once, on the node.
            if let Some(fields) = content.as_object_mut() {
                fields
                    .entry("markdown")
                    .or_insert_with(|| node.text.as_str().into());
                fields
                    .entry("text")
                    .or_insert_with(|| node.text.as_str().into());
                for key in ["boundary", "note_marker", "order", "confidence"] {
                    if fields.get(key).is_some_and(serde_json::Value::is_null) {
                        fields.remove(key);
                    }
                }
            }
            let Ok(block) = serde_json::from_value::<PaddleStructuredBlock>(content) else {
                continue;
            };
            pages
                .entry(number)
                .or_insert_with(|| {
                    let page = bundle.pages.iter().find(|page| page.number == number);
                    let size = |pixels: Option<u32>| {
                        pixels.map(|p| (f64::from(p) * PARSER_PIXELS_PER_PAGE_PIXEL).round() as u32)
                    };
                    PaddleStructuredPage {
                        number,
                        markdown: String::new(),
                        source_text_chars: None,
                        blank_page: false,
                        width: page.and_then(|page| size(page.width)),
                        height: page.and_then(|page| size(page.height)),
                        blocks: Vec::new(),
                    }
                })
                .blocks
                .push(block);
        }
    }
    pages.into_values().collect()
}

fn parsed(
    run_dir: &Path,
    manifest: &RunManifest,
    mut pages: Vec<PaddleStructuredPage>,
) -> Vec<RunExhibit> {
    let mut found = exhibits::exhibits(&pages);
    // An image without a caption may only be missing it in the parser's
    // record. The PDF's own text can still name it.
    if found.iter().any(|exhibit| exhibit.title.is_empty()) {
        if let Some(pdf) = reviewed_pdf(run_dir, manifest) {
            pages = exhibits::with_printed_captions(pages, &pdf);
            found = exhibits::exhibits(&pages);
        }
    }
    found
        .into_iter()
        .map(|exhibit| saved(exhibit, manifest, &pages))
        .collect()
}

/// The exhibit with the paths of the images the run saved for it.
fn saved(exhibit: Exhibit, manifest: &RunManifest, pages: &[PaddleStructuredPage]) -> RunExhibit {
    let has = |path: &String| manifest.artifacts.iter().any(|a| a.rel_path == *path);
    let mut tables = String::new();
    let mut panels = Vec::new();
    let mut parts = Vec::new();
    for (index, part) in exhibit.parts.iter().enumerate() {
        for table in &part.tables {
            if tables.len() + table.len() <= MAX_TABLE_TEXT_BYTES {
                tables.push_str(table);
                tables.push_str("\n\n");
            }
        }
        for panel in &part.panels {
            let rel_paths: Vec<String> = panel
                .images
                .iter()
                .map(|image| format!("artifacts/figures/{image}"))
                .filter(has)
                .collect();
            if !rel_paths.is_empty() {
                panels.push(RunExhibitPanel {
                    letter: panel.letter.clone(),
                    title: panel.title.clone(),
                    rel_paths,
                });
            }
        }
        let stem = exhibit.image_stem(index);
        let size = pages
            .iter()
            .find(|page| page.number == part.page)
            .and_then(|page| Some([f64::from(page.width?), f64::from(page.height?)]));
        parts.push(RunExhibitPart {
            page: Some(part.page),
            rel_path: ["png", "jpg"]
                .map(|extension| format!("artifacts/figures/{stem}.{extension}"))
                .into_iter()
                .find(has),
            region: part.region.filter(|_| size.is_some()),
            page_size: size,
        });
    }
    let tables = tables.trim();
    RunExhibit {
        id: exhibit.id,
        kind: exhibit.kind.slug(),
        label: exhibit.label,
        title: exhibit.title,
        notes: exhibit.notes,
        appendix: exhibit.appendix,
        parts,
        panels,
        text: (!tables.is_empty()).then(|| RunExhibitText {
            format: "html",
            content: tables.to_string(),
        }),
    }
}

/// The single PDF the run captured as its document.
fn reviewed_pdf(run_dir: &Path, manifest: &RunManifest) -> Option<PathBuf> {
    let mut found = manifest.artifacts.iter().filter(|artifact| {
        artifact.group == "source"
            && artifact.kind == "pdf"
            && artifact
                .rel_path
                .strip_prefix("source-snapshot/")
                .is_some_and(|name| !name.contains('/'))
    });
    let only = found.next()?;
    if found.next().is_some() {
        return None;
    }
    let path = run_dir.join(&only.rel_path).canonicalize().ok()?;
    (path.starts_with(run_dir.canonicalize().ok()?) && path.is_file()).then_some(path)
}

/// Draw one region of a page: from the PDF when the run kept it, or the
/// page's saved image with the region to show.
pub fn read_page_region(
    run_id: &str,
    page: u32,
    region: Region,
    page_size: [f64; 2],
) -> Result<PageRegionImage, String> {
    use base64::Engine as _;
    let [width, height] = page_size;
    let valid = region.iter().chain(&page_size).all(|v| v.is_finite())
        && width > 0.0
        && height > 0.0
        && region[0] >= 0.0
        && region[1] >= 0.0
        && region[0] < region[2]
        && region[1] < region[3]
        && region[2] <= width
        && region[3] <= height;
    if !valid {
        return Err("That part of the page is not valid".into());
    }
    let manifest = load_manifest(run_id)?;
    // A caption whose figure is not where it seemed to be shows its page.
    let mut blank = false;
    if let Some(pdf) = reviewed_pdf(&runs_dir()?.join(run_id), &manifest) {
        let directory = tempfile::Builder::new()
            .prefix("pipeline-exhibit-")
            .tempdir()
            .map_err(|error| format!("Cannot prepare the image: {error}"))?;
        let drawn = crate::pipeline::extract::render_pdf_region(
            &pdf,
            directory.path(),
            "exhibit",
            page,
            region,
        );
        blank = matches!(drawn, Ok(None));
        if let Ok(Some(image)) = drawn {
            let bytes =
                std::fs::read(&image).map_err(|error| format!("Cannot read the image: {error}"))?;
            return Ok(PageRegionImage {
                mime: if image.extension().is_some_and(|e| e == "png") {
                    "image/png"
                } else {
                    "image/jpeg"
                },
                base64: base64::engine::general_purpose::STANDARD.encode(bytes),
                crop: None,
            });
        }
    }
    let rel_path = match &manifest.page_artifacts {
        Some(index) => index.rel_path(page)?,
        None => manifest
            .artifacts
            .iter()
            .find(|artifact| artifact.group == "pages" && artifact.label == format!("Page {page}"))
            .map(|artifact| artifact.rel_path.clone())
            .ok_or_else(|| format!("Page {page} has no saved image"))?,
    };
    let ArtifactContent { base64, .. } = super::read_artifact(run_id, &rel_path)?;
    Ok(PageRegionImage {
        mime: if rel_path.ends_with(".png") {
            "image/png"
        } else {
            "image/jpeg"
        },
        base64: base64.ok_or("The page image is too large to show")?,
        crop: (!blank).then_some([
            region[0] / width,
            region[1] / height,
            region[2] / width,
            region[3] / height,
        ]),
    })
}

static TEX_FLOAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\begin\{(sideways)?(figure|table|longtable)\*?\}|\\(appendix)\b|\\begin\{(appendices)\}|(\\(?:counterwithin|numberwithin|setcounter)\*?\s*\{(?:figure|table)\}|\\thefigure|\\thetable)")
        .unwrap()
});
static TEX_CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\caption(\*?)").unwrap());
static TEX_PANEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\\begin\{sub(?:figure|table)\}.*?\\end\{sub(?:figure|table)\}").unwrap()
});
static TEX_GRAPHIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(TEX_GRAPHICS_PATTERN).unwrap());

/// Floats in LaTeX source. TeX numbers them in order, so the number is known
/// until the source starts an appendix or changes the numbering itself.
fn latex(source: &str, manifest: &RunManifest) -> Vec<RunExhibit> {
    let source = latex_without_comments(source);
    let mut found: Vec<RunExhibit> = Vec::new();
    let (mut figures, mut tables) = (0usize, 0usize);
    let (mut numbered, mut appendix) = (true, false);
    let mut from = 0;
    while let Some(opening) = TEX_FLOAT.captures_at(&source, from) {
        let whole = opening.get(0).expect("a match has a whole");
        from = whole.end();
        let Some(environment) = opening.get(2) else {
            numbered = false;
            appendix |= opening.get(3).or(opening.get(4)).is_some();
            continue;
        };
        let name = whole.as_str().trim_start_matches("\\begin");
        let Some(length) = source[from..].find(&format!("\\end{name}")) else {
            continue;
        };
        let body = &source[from..from + length];
        from += length;
        let kind = if environment.as_str() == "figure" {
            ExhibitKind::Figure
        } else {
            ExhibitKind::Table
        };
        // A subfigure's caption letters a panel; it takes no number.
        let outer = TEX_PANEL.replace_all(body, "");
        let captions: Vec<(bool, String)> = TEX_CAPTION
            .captures_iter(&outer)
            .filter_map(|caption| {
                let text = braced(&outer[caption.get(0)?.end()..])?;
                Some((caption[1].is_empty(), plain_text(text)))
            })
            .collect();
        let count = match kind {
            ExhibitKind::Figure => &mut figures,
            ExhibitKind::Table => &mut tables,
        };
        let first = *count + 1;
        *count += captions.iter().filter(|(counted, _)| *counted).count();
        let counted = captions.first().is_some_and(|(counted, _)| *counted);
        let parts: Vec<RunExhibitPart> = TEX_GRAPHIC
            .captures_iter(body)
            .filter_map(|graphic| saved_graphic(manifest, &tex_file_name(&graphic[1])))
            .map(|rel_path| RunExhibitPart {
                page: None,
                rel_path: Some(rel_path),
                region: None,
                page_size: None,
            })
            .collect();
        let title = captions
            .into_iter()
            .next()
            .map_or_else(String::new, |c| c.1);
        if title.is_empty() && parts.is_empty() {
            continue;
        }
        found.push(RunExhibit {
            id: format!("{}-{}", kind.slug(), found.len() + 1),
            kind: kind.slug(),
            label: if numbered && counted {
                format!("{} {first}", kind.noun())
            } else {
                String::new()
            },
            title,
            notes: String::new(),
            appendix,
            parts,
            panels: Vec::new(),
            text: (kind == ExhibitKind::Table && body.len() <= MAX_TABLE_TEXT_BYTES).then(|| {
                RunExhibitText {
                    format: "latex",
                    content: body.trim().to_string(),
                }
            }),
        });
    }
    found
}

/// The braced argument after an optional bracketed one.
fn braced(text: &str) -> Option<&str> {
    let mut text = text.trim_start();
    if text.starts_with('[') {
        text = text[text.find(']')? + 1..].trim_start();
    }
    if !text.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, character) in text.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[1..index]);
                }
            }
            _ => {}
        }
    }
    None
}

/// The copy the run kept of a graphic the source names. Its label is the
/// name in the source.
fn saved_graphic(manifest: &RunManifest, name: &str) -> Option<String> {
    manifest
        .artifacts
        .iter()
        .find(|artifact| artifact.group == "figures" && artifact.label == name)
        .map(|artifact| artifact.rel_path.clone())
}

/// Tables of a Word document, which the bundle keeps as cells.
fn word_tables(bundle: &DocumentBundle) -> Vec<RunExhibit> {
    let mut found = Vec::new();
    for node in bundle.nodes.iter().filter(|node| node.kind == "table") {
        let Some(grid) = node.representations.iter().find(|r| r.format == "grid") else {
            continue;
        };
        let Ok(rows) = serde_json::from_value::<Vec<Vec<String>>>(grid.content.clone()) else {
            continue;
        };
        let escape = |cell: &str| {
            cell.replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
        };
        let html: String = rows
            .iter()
            .map(|row| {
                let cells: String = row
                    .iter()
                    .map(|cell| format!("<td>{}</td>", escape(cell)))
                    .collect();
                format!("<tr>{cells}</tr>")
            })
            .collect();
        if html.len() > MAX_TABLE_TEXT_BYTES {
            continue;
        }
        found.push(RunExhibit {
            id: node.id.clone(),
            kind: ExhibitKind::Table.slug(),
            label: String::new(),
            title: node.label.clone().unwrap_or_default(),
            notes: String::new(),
            appendix: false,
            parts: Vec::new(),
            panels: Vec::new(),
            text: Some(RunExhibitText {
                format: "html",
                content: format!("<table>{html}</table>"),
            }),
        });
    }
    found
}

/// Saved images no caption claims, under their own file names. Only sources
/// without a page layout come here, so none is a piece of a figure.
fn unclaimed_images(manifest: &RunManifest, found: &[RunExhibit]) -> Vec<RunExhibit> {
    let claimed: HashSet<&String> = found
        .iter()
        .flat_map(|exhibit| &exhibit.parts)
        .filter_map(|part| part.rel_path.as_ref())
        .collect();
    manifest
        .artifacts
        .iter()
        .filter(|artifact| artifact.group == "figures" && !claimed.contains(&artifact.rel_path))
        .enumerate()
        .map(|(index, artifact)| RunExhibit {
            id: format!("image-{}", index + 1),
            kind: ExhibitKind::Figure.slug(),
            label: String::new(),
            title: artifact.label.clone(),
            notes: String::new(),
            appendix: false,
            parts: vec![RunExhibitPart {
                page: None,
                rel_path: Some(artifact.rel_path.clone()),
                region: None,
                page_size: None,
            }],
            panels: Vec::new(),
            text: None,
        })
        .collect()
}

#[cfg(test)]
#[path = "exhibits_tests.rs"]
mod tests;
