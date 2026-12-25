//! Repairs to the parser's structure before anything reads it, so the
//! readable text, the document bundle and the image names agree:
//!
//! - a caption labeled as a page header stays in the text;
//! - a caption the parser dropped comes back from the PDF's own text;
//! - each panel heading sits next to its own image.
//!
//! Repairing a repaired structure changes nothing. Each block keeps the
//! parser's own label in `raw`.

use super::caption::{comparable, parse_caption};
use super::{
    body_kind, captions, is_margin_label, is_title_label, label_of, page_groups, region,
    ExhibitKind, Group, MIN_UNCAPTIONED_SHARE,
};
use crate::pipeline::extract::paddle_structure::{
    PaddleStructure, PaddleStructuredBlock, PaddleStructuredPage,
};

/// Repair every page and return how many changed. `printed` holds the
/// captions in each page's text layer.
pub(in crate::pipeline::extract) fn repair(
    structure: &mut PaddleStructure,
    printed: &[Vec<String>],
) -> usize {
    let mut known: Vec<_> = structure
        .pages
        .iter()
        .flat_map(captions)
        .map(|(_, caption)| caption)
        .collect();
    let mut changed = 0;
    for page in &mut structure.pages {
        let mut touched = false;
        let mut missing: Vec<usize> = Vec::new();
        for kind in [ExhibitKind::Figure, ExhibitKind::Table] {
            let Some((index, text)) = dropped_caption(page, kind, printed, &known) else {
                continue;
            };
            for earlier in &mut missing {
                if *earlier >= index {
                    *earlier += 1;
                }
            }
            known.extend(parse_caption(&text, false));
            page.blocks
                .insert(index, recovered_block(page.number, kind, text));
            missing.push(index);
            touched = true;
        }
        let groups = page_groups(page);
        for (index, caption) in groups.iter().filter_map(|group| group.caption.as_ref()) {
            let block = &mut page.blocks[*index];
            let label = label_of(block);
            if body_kind(block).is_some()
                || (is_title_label(&label) && !matches!(label.as_str(), "paragraph_title"))
            {
                continue;
            }
            if is_margin_label(&label) {
                missing.push(*index);
            }
            let title = match caption.kind {
                ExhibitKind::Figure => "figure_title",
                ExhibitKind::Table => "table_title",
            };
            block.role = title.to_string();
            block.block_label = title.to_string();
            touched = true;
        }
        // An empty export is rebuilt from the blocks, which now have both.
        if !page.markdown.trim().is_empty() {
            if let Some(markdown) = rewritten(page, &groups, &missing) {
                page.markdown = markdown;
                touched = true;
            }
        }
        changed += usize::from(touched);
    }
    changed
}

/// The one caption of `kind` in the page's text layer, when the page has an
/// exhibit of that kind and the parser returned no caption for it.
fn dropped_caption(
    page: &PaddleStructuredPage,
    kind: ExhibitKind,
    printed: &[Vec<String>],
    known: &[super::Caption],
) -> Option<(usize, String)> {
    let bodies: Vec<usize> = page
        .blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| body_kind(block) == Some(kind))
        .map(|(index, _)| index)
        .collect();
    if region::share(page, &bodies) < MIN_UNCAPTIONED_SHARE
        || captions(page)
            .iter()
            .any(|(_, caption)| caption.kind == kind)
    {
        return None;
    }
    let lines = printed.get(page.number.checked_sub(1)? as usize)?;
    let mut candidates = lines.iter().filter(|line| {
        parse_caption(line, false).is_some_and(|caption| {
            caption.kind == kind && !known.iter().any(|other| other.same_exhibit(&caption))
        })
    });
    let line = candidates.next()?;
    candidates
        .next()
        .is_none()
        .then(|| (bodies[0], line.clone()))
}

fn recovered_block(page: u32, kind: ExhibitKind, text: String) -> PaddleStructuredBlock {
    let label = match kind {
        ExhibitKind::Figure => "figure_title",
        ExhibitKind::Table => "table_title",
    };
    PaddleStructuredBlock {
        block_id: format!("paddle-full-page-{page:04}-recovered-{}", kind.slug()),
        role: label.to_string(),
        block_label: label.to_string(),
        markdown: text.clone(),
        text,
        boundary: None,
        note_marker: None,
        order: None,
        bbox: Vec::new(),
        polygon: Vec::new(),
        confidence: None,
        asset_files: Vec::new(),
        raw: serde_json::json!({ "recovered_from": "pdf_text_layer" }),
    }
}

/// The page's Markdown with captions put back and panels in order, or `None`
/// when it already reads that way.
fn rewritten(page: &PaddleStructuredPage, groups: &[Group], missing: &[usize]) -> Option<String> {
    let mut paragraphs: Vec<String> = paragraphs(&page.markdown);
    let mut changed = false;
    for group in groups {
        changed |= order_panels(page, group, &mut paragraphs);
        let Some((index, _)) = &group.caption else {
            continue;
        };
        if !missing.contains(index) {
            continue;
        }
        let block = &page.blocks[*index];
        let wanted = comparable(&block.markdown);
        if wanted.is_empty()
            || paragraphs
                .iter()
                .any(|paragraph| comparable(paragraph).contains(&wanted))
        {
            continue;
        }
        let places: Vec<usize> = members(page, group)
            .into_iter()
            .filter_map(|member| find(page, member, &paragraphs))
            .collect();
        let above = match (
            super::region_of(block),
            group
                .bodies
                .first()
                .and_then(|&b| super::region_of(&page.blocks[b])),
        ) {
            (Some(caption), Some(body)) => caption[1] <= body[1],
            _ => true,
        };
        let at = match (places.iter().min(), places.iter().max()) {
            (Some(&first), _) if above => first,
            (_, Some(&last)) => last + 1,
            _ if above => 0,
            _ => paragraphs.len(),
        };
        paragraphs.insert(at, block.markdown.trim().to_string());
        changed = true;
    }
    changed.then(|| paragraphs.join("\n\n"))
}

fn paragraphs(markdown: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut current: Vec<&str> = Vec::new();
    for line in markdown.lines().chain([""]) {
        if line.trim().is_empty() {
            if !current.is_empty() {
                paragraphs.push(current.join("\n"));
                current.clear();
            }
        } else {
            current.push(line);
        }
    }
    paragraphs
}

/// A group's headings and images in the order they should be read.
fn members(page: &PaddleStructuredPage, group: &Group) -> Vec<usize> {
    let mut order = Vec::new();
    for panel in &group.panels {
        let heading_first = panel.heading.is_none_or(|heading| {
            match (
                super::region_of(&page.blocks[heading]),
                super::region_of(&page.blocks[panel.blocks[0]]),
            ) {
                (Some(heading), Some(image)) => heading[1] <= image[1],
                _ => heading < panel.blocks[0],
            }
        });
        if heading_first {
            order.extend(panel.heading);
        }
        order.extend(&panel.blocks);
        if !heading_first {
            order.extend(panel.heading);
        }
    }
    order
}

/// The paragraph that is exactly this block: an image alone, or a heading.
fn find(page: &PaddleStructuredPage, block: usize, paragraphs: &[String]) -> Option<usize> {
    let block = &page.blocks[block];
    if let [asset] = &block.asset_files[..] {
        return paragraphs.iter().position(|paragraph| {
            paragraph.contains(asset.as_str())
                && paragraph.matches("assets/").count() == 1
                && comparable(&paragraph.replace(asset.as_str(), "")).is_empty()
        });
    }
    if body_kind(block).is_some() {
        return None;
    }
    let wanted = comparable(&block.markdown);
    let mut same = paragraphs
        .iter()
        .enumerate()
        .filter(|(_, paragraph)| comparable(paragraph) == wanted);
    let (position, _) = same.next()?;
    // Two headings with the same words cannot be told apart.
    same.next().is_none().then_some(position)
}

/// Refill the places a group's headings and images hold, in reading order.
/// Every other paragraph stays where it is.
fn order_panels(page: &PaddleStructuredPage, group: &Group, paragraphs: &mut [String]) -> bool {
    if group.panels.len() < 2 || group.panels.iter().all(|panel| panel.heading.is_none()) {
        return false;
    }
    let Some(places) = members(page, group)
        .into_iter()
        .map(|member| find(page, member, paragraphs))
        .collect::<Option<Vec<usize>>>()
    else {
        return false;
    };
    let mut slots = places.clone();
    slots.sort_unstable();
    slots.dedup();
    if slots.len() != places.len() || slots == places {
        return false;
    }
    let ordered: Vec<String> = places
        .iter()
        .map(|&place| paragraphs[place].clone())
        .collect();
    for (slot, paragraph) in slots.into_iter().zip(ordered) {
        paragraphs[slot] = paragraph;
    }
    true
}
