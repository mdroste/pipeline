//! Figures and tables of a parsed PDF: which images and tables belong to
//! which caption, and the page region that shows each exhibit whole.
//!
//! The parser cuts a figure into one image per chart and labels blocks by
//! their looks, so its labels alone cannot say what "Figure 4" is. Here a
//! caption is known by its wording and its images by their place on the page.
//! Everything in this module is a pure function of the parser's structure.
//! `repair` applies it to the text reviewers read. The run's images and the
//! Sources page use `exhibits`.
//!
//! Boxes are in the parser's page pixels: `PARSER_DPI`, from the top left.

mod assign;
mod caption;
mod region;
mod repair;
#[cfg(test)]
mod tests;

use super::structured::{PaddleStructuredBlock, PaddleStructuredPage};
pub(in crate::pipeline::extract) use caption::printed_captions;
use caption::{clip, comparable, is_note, parse_caption, parse_panel};
pub(crate) use caption::{plain_text, Caption};
pub(in crate::pipeline::extract) use repair::repair;
use std::collections::HashMap;

/// Paddle renders PDF pages at twice their size in points.
pub(crate) const PARSER_DPI: f64 = 144.0;
/// Uncaptioned images smaller than this share of the page are logos and
/// signatures, not exhibits.
const MIN_UNCAPTIONED_SHARE: f64 = 0.04;
const MAX_NOTES_CHARS: usize = 4_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum ExhibitKind {
    Figure,
    Table,
}

impl ExhibitKind {
    pub fn noun(self) -> &'static str {
        match self {
            Self::Figure => "Figure",
            Self::Table => "Table",
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::Figure => "figure",
            Self::Table => "table",
        }
    }
}

/// Left, top, right, bottom.
pub(crate) type Region = [f64; 4];

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Panel {
    /// "A", when the paper letters its panels.
    pub letter: Option<String>,
    pub title: String,
    /// File names of the parser's images for this panel.
    pub images: Vec<String>,
    blocks: Vec<usize>,
    heading: Option<usize>,
}

/// One page of an exhibit. Only a continued table has more than one.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ExhibitPart {
    pub page: u32,
    /// `None` when the page has the caption but no place for the exhibit.
    pub region: Option<Region>,
    pub panels: Vec<Panel>,
    /// The table as the parser read it.
    pub tables: Vec<String>,
    /// The caption's block on the page.
    caption: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Exhibit {
    /// Names the exhibit's image files: `figure-4`, `appendix-figure-ii`.
    pub id: String,
    pub kind: ExhibitKind,
    /// "Figure 4", or "Image on page 12" without a caption.
    pub label: String,
    pub title: String,
    pub notes: String,
    pub appendix: bool,
    pub parts: Vec<ExhibitPart>,
}

impl Exhibit {
    /// "Figure 4. Impacts of the reform".
    pub fn full_title(&self) -> String {
        if self.title.is_empty() {
            self.label.clone()
        } else {
            format!("{}. {}", self.label, clip(&self.title, 160))
        }
    }

    /// The file stem of one part's image.
    pub fn image_stem(&self, part: usize) -> String {
        if part == 0 {
            self.id.clone()
        } else {
            format!("{}-part-{}", self.id, part + 1)
        }
    }
}

/// A caption with the images or tables on its page that belong to it.
#[derive(Debug, Clone)]
struct Group {
    /// The caption's block and what it says.
    caption: Option<(usize, Caption)>,
    kind: ExhibitKind,
    bodies: Vec<usize>,
    panels: Vec<Panel>,
    notes: Vec<usize>,
    region: Option<Region>,
    /// The region is another exhibit's, which this caption also names.
    shares_images: bool,
}

fn label_of(block: &PaddleStructuredBlock) -> String {
    if block.block_label.is_empty() {
        &block.role
    } else {
        &block.block_label
    }
    .to_ascii_lowercase()
}

fn text_of(block: &PaddleStructuredBlock) -> &str {
    if block.text.trim().is_empty() {
        &block.markdown
    } else {
        &block.text
    }
}

fn region_of(block: &PaddleStructuredBlock) -> Option<Region> {
    match block.bbox[..] {
        [left, top, right, bottom] if right > left && bottom > top => {
            Some([left, top, right, bottom])
        }
        _ => None,
    }
}

/// What an image or table block shows, or `None` for any other block. Images
/// in the page margins are not exhibits.
fn body_kind(block: &PaddleStructuredBlock) -> Option<ExhibitKind> {
    match label_of(block).as_str() {
        "table" | "table_body" => Some(ExhibitKind::Table),
        "chart" | "image" | "figure" | "chart_body" | "image_body" | "picture" => {
            Some(ExhibitKind::Figure)
        }
        "header_image" | "footer_image" | "seal" => None,
        _ => (!block.asset_files.is_empty()).then_some(ExhibitKind::Figure),
    }
}

/// Labels the layout model gives to titles, whose wording is taken on trust.
fn is_title_label(label: &str) -> bool {
    matches!(
        label,
        "caption"
            | "figure_title"
            | "image_caption"
            | "chart_title"
            | "table_title"
            | "table_caption"
            | "paragraph_title"
            | "section_title"
    )
}

/// Page furniture the readable text leaves out.
pub(in crate::pipeline::extract) fn is_margin_label(label: &str) -> bool {
    matches!(
        label,
        "number" | "header" | "header_image" | "footer" | "footer_image"
    )
}

fn image_name(asset: &str) -> Option<&str> {
    std::path::Path::new(asset).file_name()?.to_str()
}

/// The captions on a page, with an empty title filled from the next line.
fn captions(page: &PaddleStructuredPage) -> Vec<(usize, Caption)> {
    let mut found = Vec::new();
    for (index, block) in page.blocks.iter().enumerate() {
        let label = label_of(block);
        let own = body_kind(block).is_some();
        if own && !matches!(label.as_str(), "figure" | "chart" | "table") {
            continue;
        }
        let Some(mut caption) = parse_caption(text_of(block), is_title_label(&label) || own) else {
            continue;
        };
        if caption.title.is_empty() && !own {
            // "Table 1" on a line of its own, then the title.
            if let Some(next) = page.blocks.get(index + 1) {
                let text = plain_text(text_of(next));
                let title = body_kind(next).is_none()
                    && !is_margin_label(&label_of(next))
                    && !text.is_empty()
                    && text.chars().count() <= 200
                    && !is_note(&text)
                    && parse_panel(&text).is_none()
                    && parse_caption(&text, true).is_none();
                if title {
                    caption.title = text;
                }
            }
        }
        found.push((index, caption));
    }
    found
}

/// Every exhibit on one page, in reading order.
fn page_groups(page: &PaddleStructuredPage) -> Vec<Group> {
    let captions = captions(page);
    let bodies: Vec<(usize, ExhibitKind)> = page
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| body_kind(block).map(|kind| (index, kind)))
        .collect();
    let assigned = assign::bodies_to_captions(page, &bodies, &captions);
    let mut groups: Vec<Group> = Vec::new();
    for (position, (index, caption)) in captions.iter().enumerate() {
        let own: Vec<usize> = bodies
            .iter()
            .map(|(body, _)| *body)
            .filter(|body| assigned.get(body) == Some(&position))
            .collect();
        groups.push(Group {
            caption: Some((*index, caption.clone())),
            kind: caption.kind,
            bodies: own,
            panels: Vec::new(),
            notes: Vec::new(),
            region: None,
            shares_images: false,
        });
    }
    let loose: Vec<usize> = bodies
        .iter()
        .filter(|(body, kind)| *kind == ExhibitKind::Figure && !assigned.contains_key(body))
        .map(|(body, _)| *body)
        .collect();
    if region::share(page, &loose) >= MIN_UNCAPTIONED_SHARE {
        groups.push(Group {
            caption: None,
            kind: ExhibitKind::Figure,
            bodies: loose,
            panels: Vec::new(),
            notes: Vec::new(),
            region: None,
            shares_images: false,
        });
    }
    assign::notes(page, &mut groups);
    assign::panels(page, &mut groups);
    region::fill(page, &mut groups);
    // Words alone do not make an exhibit: a list of figures has captions too.
    let bare = groups.iter().filter(|g| g.bodies.is_empty()).count();
    groups.retain(|group| {
        !group.bodies.is_empty()
            || (bare <= 2
                && group.caption.as_ref().is_some_and(|(index, _)| {
                    let label = label_of(&page.blocks[*index]);
                    (is_title_label(&label) && label != "paragraph_title") || group.shares_images
                }))
    });
    groups
}

/// The figures and tables of a document, in page order.
pub(crate) fn exhibits(pages: &[PaddleStructuredPage]) -> Vec<Exhibit> {
    let mut found: Vec<(Exhibit, Option<Caption>)> = Vec::new();
    let mut ids: HashMap<String, usize> = HashMap::new();
    for page in pages {
        for group in page_groups(page) {
            let part = ExhibitPart {
                page: page.number,
                region: group.region,
                tables: group
                    .bodies
                    .iter()
                    .map(|&body| &page.blocks[body])
                    .filter(|block| body_kind(block) == Some(ExhibitKind::Table))
                    .map(|block| block.markdown.clone())
                    .collect(),
                panels: group.panels.clone(),
                caption: group.caption.as_ref().map(|(index, _)| *index),
            };
            let printed = group
                .notes
                .iter()
                .map(|&note| plain_text(text_of(&page.blocks[note])))
                .collect::<Vec<_>>()
                .join(" ");
            let caption = group.caption.map(|(_, caption)| caption);
            let notes = [caption.as_ref().map_or("", |c| c.notes.as_str()), &printed]
                .into_iter()
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(" ");
            let notes = clip(&notes, MAX_NOTES_CHARS);
            if let Some(caption) = &caption {
                // "Table 3 (continued)" is a further page of Table 3.
                let earlier = found.iter_mut().rev().find(|(exhibit, earlier)| {
                    earlier.as_ref().is_some_and(|e| e.same_exhibit(caption))
                        && (caption.is_continuation()
                            || (exhibit
                                .parts
                                .last()
                                .is_some_and(|p| p.page + 1 == page.number)
                                && comparable(&exhibit.title) == comparable(&caption.title)))
                });
                if let Some((exhibit, _)) = earlier {
                    exhibit.parts.push(part);
                    if exhibit.notes.is_empty() {
                        exhibit.notes = notes;
                    }
                    continue;
                }
            }
            let label = caption
                .as_ref()
                .map_or_else(|| format!("Image on page {}", page.number), Caption::label);
            let base = caption.as_ref().map_or_else(
                || format!("figure-page-{}", page.number),
                |c| slug(&c.label()),
            );
            let copies = ids.entry(base.clone()).or_default();
            *copies += 1;
            let id = if *copies == 1 {
                base
            } else {
                format!("{base}-copy-{copies}")
            };
            found.push((
                Exhibit {
                    id,
                    kind: group.kind,
                    label,
                    title: caption
                        .as_ref()
                        .map_or_else(String::new, |c| c.title.clone()),
                    notes,
                    appendix: caption.as_ref().is_some_and(Caption::in_appendix),
                    parts: vec![part],
                },
                caption,
            ));
        }
    }
    found.into_iter().map(|(exhibit, _)| exhibit).collect()
}

/// What each parser image shows, by file name: "Figure 4, panel B".
pub(crate) fn image_labels(exhibits: &[Exhibit]) -> HashMap<String, String> {
    let mut labels = HashMap::new();
    for exhibit in exhibits {
        let images: usize = exhibit
            .parts
            .iter()
            .flat_map(|part| &part.panels)
            .map(|panel| panel.images.len())
            .sum();
        let mut ordinal = 0;
        for panel in exhibit.parts.iter().flat_map(|part| &part.panels) {
            for (copy, image) in panel.images.iter().enumerate() {
                ordinal += 1;
                let label = match &panel.letter {
                    _ if images == 1 => exhibit.label.clone(),
                    Some(letter) if panel.images.len() == 1 => {
                        format!("{}, panel {letter}", exhibit.label)
                    }
                    Some(letter) => {
                        format!("{}, panel {letter}, image {}", exhibit.label, copy + 1)
                    }
                    None => format!("{}, image {ordinal}", exhibit.label),
                };
                labels.insert(image.clone(), label);
            }
        }
    }
    labels
}

/// What one parser block shows, for the document bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BlockRole {
    /// "Figure 4, panel B: Profits After Tax", or the caption's label.
    pub label: String,
    /// The file stem of the image that shows the exhibit whole.
    pub image_stem: Option<String>,
}

/// The role of each caption, image and table block, by block id.
pub(crate) fn block_roles(
    pages: &[PaddleStructuredPage],
    exhibits: &[Exhibit],
) -> HashMap<String, BlockRole> {
    let mut roles = HashMap::new();
    let by_number: HashMap<u32, &PaddleStructuredPage> =
        pages.iter().map(|page| (page.number, page)).collect();
    for exhibit in exhibits {
        for (index, part) in exhibit.parts.iter().enumerate() {
            let Some(page) = by_number.get(&part.page) else {
                continue;
            };
            let image_stem = part.region.map(|_| exhibit.image_stem(index));
            let mut add = |block: usize, label: String, image_stem: Option<String>| {
                let id = page.blocks[block].block_id.clone();
                roles.insert(id, BlockRole { label, image_stem });
            };
            for panel in &part.panels {
                let label = match &panel.letter {
                    Some(letter) if panel.title.is_empty() => {
                        format!("{}, panel {letter}", exhibit.label)
                    }
                    Some(letter) => {
                        format!("{}, panel {letter}: {}", exhibit.label, panel.title)
                    }
                    None => exhibit.label.clone(),
                };
                for &block in &panel.blocks {
                    add(block, label.clone(), None);
                }
            }
            if let Some(caption) = part.caption {
                add(caption, format!("{} caption", exhibit.label), image_stem);
            }
        }
    }
    roles
}

/// Repair pages read back from a saved review, whose captions may predate
/// `repair`, with the captions printed in its PDF.
pub(crate) fn with_printed_captions(
    pages: Vec<PaddleStructuredPage>,
    pdf: &std::path::Path,
) -> Vec<PaddleStructuredPage> {
    let mut structure = super::structured::PaddleStructure {
        schema_version: 0,
        parser: String::new(),
        parser_version: String::new(),
        settings: serde_json::Value::Null,
        quality_notes: Vec::new(),
        pages,
    };
    if let Ok((_, printed)) = super::pdf::pdftotext_page_map(pdf) {
        repair(&mut structure, &printed);
    }
    structure.pages
}

/// Exhibits known only by the captions in plain page text. There is no layout
/// to crop, so each one stands for its page.
pub(crate) fn from_page_text<'a>(
    pages: impl Iterator<Item = (Option<u32>, &'a str)>,
) -> Vec<Exhibit> {
    let mut found: Vec<(Exhibit, Caption)> = Vec::new();
    for (page, text) in pages {
        for line in text.lines() {
            let Some(caption) = parse_caption(line, false).filter(|c| !c.title.is_empty()) else {
                continue;
            };
            if found.iter().any(|(_, other)| other.same_exhibit(&caption)) {
                continue;
            }
            let exhibit = Exhibit {
                id: slug(&caption.label()),
                kind: caption.kind,
                label: caption.label(),
                title: caption.title.clone(),
                notes: caption.notes.clone(),
                appendix: caption.in_appendix(),
                parts: page
                    .map(|page| ExhibitPart {
                        page,
                        region: None,
                        panels: Vec::new(),
                        tables: Vec::new(),
                        caption: None,
                    })
                    .into_iter()
                    .collect(),
            };
            found.push((exhibit, caption));
        }
    }
    found.into_iter().map(|(exhibit, _)| exhibit).collect()
}

fn slug(label: &str) -> String {
    let mut slug = String::new();
    for character in label.chars() {
        if character.is_ascii_alphanumeric() {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.trim_matches('-').to_string()
}
