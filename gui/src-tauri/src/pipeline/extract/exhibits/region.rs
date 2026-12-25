//! The page region that shows an exhibit whole: its images, panel headings
//! and legends, without the caption and notes shown beside it as text.

use super::{
    body_kind, is_margin_label, is_note, label_of, region_of, text_of, ExhibitKind, Group, Region,
};
use crate::pipeline::extract::paddle_structure::PaddleStructuredPage;

const SIDE_MARGIN: f64 = 14.0;
const TOP_MARGIN: f64 = 8.0;
const BOTTOM_MARGIN: f64 = 10.0;
/// Short lines this near an exhibit are its legend or axis title.
const MAX_LEGEND_GAP: f64 = 45.0;
const MAX_LEGEND_CHARS: usize = 200;
/// A longer line the parser calls text is a sentence of the paper.
const MAX_LEGEND_TEXT_CHARS: usize = 80;
/// An empty stretch beside a caption at least this share of the page tall is
/// a figure the parser did not see.
const MIN_MISSED_SHARE: f64 = 0.12;

fn page_size(page: &PaddleStructuredPage) -> Option<(f64, f64)> {
    Some((f64::from(page.width?), f64::from(page.height?)))
}

fn union(a: Region, b: Region) -> Region {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// The share of the page these blocks cover, or 1 when it is not known.
pub(super) fn share(page: &PaddleStructuredPage, blocks: &[usize]) -> f64 {
    if blocks.is_empty() {
        return 0.0;
    }
    let Some((width, height)) = page_size(page) else {
        return 1.0;
    };
    let mut area = 0.0;
    for &block in blocks {
        let Some(region) = region_of(&page.blocks[block]) else {
            return 1.0;
        };
        area += (region[2] - region[0]) * (region[3] - region[1]);
    }
    area / (width * height)
}

pub(super) fn fill(page: &PaddleStructuredPage, groups: &mut [Group]) {
    // A box another exhibit, caption or note owns is a wall for this one.
    let walls: Vec<(usize, usize, Region)> = groups
        .iter()
        .enumerate()
        .flat_map(|(owner, group)| {
            let caption = group.caption.as_ref().map(|(index, _)| *index);
            let own_body = caption.is_some_and(|index| body_kind(&page.blocks[index]).is_some());
            caption
                .filter(|_| !own_body)
                .into_iter()
                .chain(group.notes.iter().copied())
                .map(move |block| (owner, block))
                .collect::<Vec<_>>()
        })
        .filter_map(|(owner, block)| Some((owner, block, region_of(&page.blocks[block])?)))
        .collect();
    let taken: Vec<usize> = groups
        .iter()
        .flat_map(|group| {
            group
                .bodies
                .iter()
                .copied()
                .chain(group.panels.iter().filter_map(|panel| panel.heading))
        })
        .chain(walls.iter().map(|(_, block, _)| *block))
        .collect();
    let found: Vec<(Option<Region>, bool)> = groups
        .iter()
        .map(|group| {
            if !group.bodies.is_empty() {
                return (whole(page, group, &walls, &taken), false);
            }
            let shared = shared(page, group, groups);
            (shared.or_else(|| missed(page, group)), shared.is_some())
        })
        .collect();
    for (group, (region, shares_images)) in groups.iter_mut().zip(found) {
        group.region = region;
        group.shares_images = shares_images;
    }
}

fn whole(
    page: &PaddleStructuredPage,
    group: &Group,
    walls: &[(usize, usize, Region)],
    taken: &[usize],
) -> Option<Region> {
    let own = group
        .bodies
        .iter()
        .copied()
        .chain(group.panels.iter().filter_map(|panel| panel.heading));
    let mut region = own
        .map(|block| region_of(&page.blocks[block]))
        .collect::<Option<Vec<_>>>()?
        .into_iter()
        .reduce(union)?;
    let core = region;
    // Legends and axis titles stand just outside the images. Two passes let
    // a second line follow the first.
    for _ in 0..2 {
        for (index, block) in page.blocks.iter().enumerate() {
            let label = label_of(block);
            let text = text_of(block);
            if taken.contains(&index)
                || is_margin_label(&label)
                || body_kind(block).is_some()
                || matches!(label.as_str(), "footnote" | "paragraph_title" | "doc_title")
                || text.chars().count()
                    > if label == "text" {
                        MAX_LEGEND_TEXT_CHARS
                    } else {
                        MAX_LEGEND_CHARS
                    }
                || is_note(text)
            {
                continue;
            }
            let Some(other) = region_of(block) else {
                continue;
            };
            let beside = other[0] < region[2] && other[2] > region[0];
            let near =
                other[1] < region[3] + MAX_LEGEND_GAP && other[3] > region[1] - MAX_LEGEND_GAP;
            let walled = walls.iter().any(|(_, _, wall)| {
                (wall[1] >= core[3] - 1.0 && other[3] > wall[1])
                    || (wall[3] <= core[1] + 1.0 && other[1] < wall[3])
            });
            if beside && near && !walled {
                region = union(region, other);
            }
        }
    }
    let region = with_missed_panels(page, group, region);
    let mut padded = [
        region[0] - SIDE_MARGIN,
        region[1] - TOP_MARGIN,
        region[2] + SIDE_MARGIN,
        region[3] + BOTTOM_MARGIN,
    ];
    for (_, _, wall) in walls {
        if wall[0] < padded[2] && wall[2] > padded[0] {
            if wall[1] >= region[3] {
                padded[3] = padded[3].min(wall[1]);
            }
            if wall[3] <= region[1] {
                padded[1] = padded[1].max(wall[3]);
            }
        }
    }
    Some(within_page(page, padded))
}

/// Widen a figure over panels the parser missed. A figure is centered on its
/// caption, so images to one side of a centered caption, with nothing printed
/// on the other side, are part of a wider figure. An empty stretch between
/// the images and the caption is a missed row.
fn with_missed_panels(page: &PaddleStructuredPage, group: &Group, region: Region) -> Region {
    let (Some((width, height)), Some((index, _)), ExhibitKind::Figure) =
        (page_size(page), group.caption.as_ref(), group.kind)
    else {
        return region;
    };
    let Some(caption) = region_of(&page.blocks[*index]) else {
        return region;
    };
    let clear = |wider: Region| {
        page.blocks.iter().filter_map(region_of).all(|block| {
            let outside =
                |a: Region, b: Region| a[2] <= b[0] || a[0] >= b[2] || a[3] <= b[1] || a[1] >= b[3];
            outside(block, wider) || !outside(block, region)
        })
    };
    let mut whole = region;
    let center = width / 2.0;
    if ((caption[0] + caption[2]) / 2.0 - center).abs() < 0.05 * width {
        let half = (center - region[0]).max(region[2] - center);
        let off_center = ((region[0] + region[2]) / 2.0 - center).abs();
        let wider = [center - half, region[1], center + half, region[3]];
        if off_center > 0.08 * width && clear(wider) {
            whole = wider;
        }
    }
    let taller = if caption[1] >= region[3] {
        [whole[0], whole[1], whole[2], caption[1]]
    } else {
        [whole[0], caption[3], whole[2], whole[3]]
    };
    let added = (taller[3] - taller[1]) - (whole[3] - whole[1]);
    if added > MIN_MISSED_SHARE * height && clear(taller) {
        whole = taller;
    }
    whole
}

/// The images of a neighbouring exhibit, for a caption right beside it. A
/// table reproduced as a figure can carry its own printed caption as well.
fn shared(page: &PaddleStructuredPage, group: &Group, groups: &[Group]) -> Option<Region> {
    let (caption, _) = group.caption.as_ref()?;
    let own = region_of(&page.blocks[*caption])?;
    groups
        .iter()
        .filter(|other| !other.bodies.is_empty() && other.kind != group.kind)
        .filter_map(|other| {
            let printed = other.caption.as_ref().map(|(index, _)| index);
            let blocks = other.bodies.iter().chain(printed);
            blocks
                .filter_map(|&block| region_of(&page.blocks[block]))
                .reduce(union)
        })
        .find(|whole| {
            let gap = (own[1] - whole[3]).max(whole[1] - own[3]);
            whole[0] < own[2] && whole[2] > own[0] && gap <= MAX_LEGEND_GAP
        })
}

/// The empty stretch above or below a caption whose figure the parser left
/// out, across the page's text width.
fn missed(page: &PaddleStructuredPage, group: &Group) -> Option<Region> {
    let (_, height) = page_size(page)?;
    let (caption, _) = group.caption.as_ref()?;
    let own = region_of(&page.blocks[*caption])?;
    let others: Vec<Region> = page
        .blocks
        .iter()
        .enumerate()
        .filter(|(index, block)| index != caption && !is_margin_label(&label_of(block)))
        .filter_map(|(_, block)| region_of(block))
        .collect();
    let top = others
        .iter()
        .filter(|other| other[1] < own[1])
        .map(|other| other[3].min(own[1]))
        .fold(height * 0.06, f64::max);
    let bottom = others
        .iter()
        .filter(|other| other[1] >= own[1])
        .map(|other| other[1].max(own[3]))
        .fold(height * 0.94, f64::min);
    let (from, to) = if own[1] - top >= bottom - own[3] {
        (top, own[1])
    } else {
        (own[3], bottom)
    };
    if to - from < MIN_MISSED_SHARE * height {
        return None;
    }
    let left = others
        .iter()
        .fold(own[0], |least, other| least.min(other[0]));
    let right = others.iter().fold(own[2], |most, other| most.max(other[2]));
    Some(within_page(
        page,
        [left - SIDE_MARGIN, from, right + SIDE_MARGIN, to],
    ))
}

fn within_page(page: &PaddleStructuredPage, region: Region) -> Region {
    let (width, height) = page_size(page).unwrap_or((f64::MAX, f64::MAX));
    [
        region[0].clamp(0.0, width),
        region[1].clamp(0.0, height),
        region[2].clamp(0.0, width),
        region[3].clamp(0.0, height),
    ]
}
