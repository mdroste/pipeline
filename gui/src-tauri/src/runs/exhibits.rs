//! The figures and tables of a review's document, as Sources lists them.
//!
//! The list is worked out from the document the run saved each time it is
//! read, so a review that predates it gets the same list and no saved file
//! changes. New reviews save each exhibit as a whole image. For the rest, the
//! region is cropped from the saved PDF, or from the page's saved image.

use super::{load_manifest, runs_dir, ArtifactContent, RunManifest, DOCUMENT_TEXT_PATH};
use crate::document_bundle::DocumentBundle;
use crate::latex_text::{
    latex_floats, latex_without_comments, tex_file_name, TEX_GRAPHICS_PATTERN,
};
use crate::pipeline::analyzers::prose::latex::exhibit_notes;
use crate::pipeline::extract::exhibits::{self, plain_text, Exhibit, ExhibitKind, Region};
use crate::pipeline::extract::{PaddleStructure, PaddleStructuredBlock, PaddleStructuredPage};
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
    let captions = || -> Vec<RunExhibit> {
        exhibits::from_page_text(crate::document_bundle::split_pages(&text))
            .into_iter()
            .map(|exhibit| saved(exhibit, manifest, &[]))
            .collect()
    };
    // Text read from a PDF can have LaTeX equations, and a model reading one
    // sometimes writes its tables as LaTeX.
    let mut found = if is_latex(bundle.as_ref(), &text) {
        latex(&text, manifest)
    } else {
        captions()
    };
    if found.is_empty() {
        found = if is_latex(bundle.as_ref(), &text) {
            captions()
        } else {
            latex(&text, manifest)
        };
    }
    if let Some(bundle) = &bundle {
        add_grids(&mut found, bundle, &text);
    }
    found.extend(unclaimed_images(manifest, &found));
    Ok(found)
}

/// Whether the document is a LaTeX source rather than text with some LaTeX.
fn is_latex(bundle: Option<&DocumentBundle>, text: &str) -> bool {
    bundle.is_some_and(|bundle| bundle.source_kind == "latex")
        || text.contains("\\documentclass")
        || text.contains("\\begin{document}")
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

static TEX_GRAPHIC: LazyLock<Regex> = LazyLock::new(|| Regex::new(TEX_GRAPHICS_PATTERN).unwrap());

/// Floats in LaTeX source.
fn latex(source: &str, manifest: &RunManifest) -> Vec<RunExhibit> {
    let mut found: Vec<RunExhibit> = Vec::new();
    for float in latex_floats(&latex_without_comments(source)) {
        let parts: Vec<RunExhibitPart> = TEX_GRAPHIC
            .captures_iter(float.body)
            .filter_map(|graphic| saved_graphic(manifest, &tex_file_name(&graphic[1])))
            .map(|rel_path| RunExhibitPart {
                page: None,
                rel_path: Some(rel_path),
                region: None,
                page_size: None,
            })
            .collect();
        let title = plain_text(&float.caption);
        if title.is_empty() && parts.is_empty() {
            continue;
        }
        let kind = float.kind;
        found.push(RunExhibit {
            id: format!("{}-{}", kind.slug(), found.len() + 1),
            kind: kind.slug(),
            label: float
                .number
                .map_or_else(String::new, |number| format!("{} {number}", kind.noun())),
            title,
            notes: plain_text(&exhibit_notes(float.body)),
            appendix: float.appendix,
            parts,
            panels: Vec::new(),
            text: (kind == ExhibitKind::Table && float.body.len() <= MAX_TABLE_TEXT_BYTES).then(
                || RunExhibitText {
                    format: "latex",
                    content: float.body.trim().to_string(),
                },
            ),
        });
    }
    found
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

/// Adds the tables the bundle keeps as cells. A Word table goes to the caption
/// printed above or below it.
fn add_grids(found: &mut Vec<RunExhibit>, bundle: &DocumentBundle, text: &str) {
    let word = bundle.source_kind == "docx";
    let captions = if word {
        crate::document_bundle::docx_text::beside_tables(text)
    } else {
        Vec::new()
    };
    let tables = bundle.nodes.iter().filter(|node| {
        // A Word table is in the bundle twice: as read from the file, and
        // again from the readable text.
        node.kind == "table" && (!word || node.provenance.method == "ooxml")
    });
    for (index, node) in tables.enumerate() {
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
        let cells = RunExhibitText {
            format: "html",
            content: format!("<table>{html}</table>"),
        };
        let captioned = captions.get(index).into_iter().flatten().find_map(|line| {
            let caption = exhibits::from_page_text(std::iter::once((None, *line))).pop()?;
            found.iter().position(|exhibit| {
                exhibit.id == caption.id
                    && exhibit.kind == ExhibitKind::Table.slug()
                    && exhibit.text.is_none()
            })
        });
        if let Some(captioned) = captioned {
            found[captioned].text = Some(cells);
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
            text: Some(cells),
        });
    }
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
