//! Which caption each image or table belongs to, which heading names each
//! panel, and which notes belong to which exhibit.

use super::{
    body_kind, image_name, is_margin_label, is_note, label_of, parse_panel, region, region_of,
    text_of, Caption, ExhibitKind, Group, Panel, Region, MIN_UNCAPTIONED_SHARE,
};
use crate::pipeline::extract::paddle_structure::PaddleStructuredPage;
use std::collections::HashMap;

/// Captions this close in height share a row, so the one beside wins.
const ROW_SLACK: f64 = 40.0;
/// How far a panel heading may sit from its image.
const MAX_HEADING_GAP: f64 = 90.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The caption is below its exhibit.
    Below,
    Above,
}

/// Where a block sits. Without boxes, reading order stands in for height.
struct Layout<'a> {
    page: &'a PaddleStructuredPage,
    boxed: bool,
}

impl Layout<'_> {
    /// The distance from a body to a caption on one side of it.
    fn gap(&self, body: usize, caption: usize, side: Side, bodies: &[usize]) -> Option<f64> {
        if !self.boxed {
            let on_side = match side {
                Side::Below => caption > body,
                Side::Above => caption < body,
            };
            let (first, last) = (body.min(caption), body.max(caption));
            let between = bodies
                .iter()
                .filter(|&&other| other > first && other < last)
                .count();
            return on_side.then_some(between as f64);
        }
        let own = region_of(&self.page.blocks[body])?;
        let other = region_of(&self.page.blocks[caption])?;
        let middle = (own[1] + own[3]) / 2.0;
        match side {
            Side::Below => (other[1] >= middle).then(|| (other[1] - own[3]).max(0.0)),
            Side::Above => (other[3] <= middle).then(|| (own[1] - other[3]).max(0.0)),
        }
    }

    /// The nearest caption on `side`, preferring one in the same column when
    /// two share a row.
    fn nearest(
        &self,
        body: usize,
        captions: &[usize],
        side: Side,
        bodies: &[usize],
    ) -> Option<(usize, f64)> {
        let gaps: Vec<(usize, f64)> = captions
            .iter()
            .filter_map(|&caption| Some((caption, self.gap(body, caption, side, bodies)?)))
            .collect();
        let least = gaps
            .iter()
            .map(|(_, gap)| *gap)
            .min_by(|a, b| a.total_cmp(b))?;
        let slack = if self.boxed { ROW_SLACK } else { 0.0 };
        gaps.into_iter()
            .filter(|(_, gap)| *gap <= least + slack)
            .min_by(|(a, _), (b, _)| self.sideways(body, *a).total_cmp(&self.sideways(body, *b)))
    }

    fn sideways(&self, a: usize, b: usize) -> f64 {
        let center = |index: usize| {
            region_of(&self.page.blocks[index]).map(|region| (region[0] + region[2]) / 2.0)
        };
        match (center(a), center(b)) {
            (Some(a), Some(b)) => (a - b).abs(),
            _ => (a as f64 - b as f64).abs(),
        }
    }
}

/// The caption, by position in `captions`, of each body that has one. Bodies
/// first look for a caption of their own kind. What is left is matched across
/// kinds, because the parser reads some tables as images and the reverse.
pub(super) fn bodies_to_captions(
    page: &PaddleStructuredPage,
    bodies: &[(usize, ExhibitKind)],
    captions: &[(usize, Caption)],
) -> HashMap<usize, usize> {
    let mut assigned = HashMap::new();
    let position = |block: usize| captions.iter().position(|(index, _)| *index == block);
    // A block that carries its own caption names itself.
    for (body, _) in bodies {
        if let Some(own) = position(*body) {
            assigned.insert(*body, own);
        }
    }
    for kind in [ExhibitKind::Figure, ExhibitKind::Table] {
        let own_bodies: Vec<usize> = bodies
            .iter()
            .filter(|(body, body_kind)| *body_kind == kind && !assigned.contains_key(body))
            .map(|(body, _)| *body)
            .collect();
        let own_captions: Vec<usize> = captions
            .iter()
            .filter(|(index, caption)| caption.kind == kind && !assigned.contains_key(index))
            .map(|(index, _)| *index)
            .collect();
        for (body, caption) in pair(page, &own_bodies, &own_captions) {
            assigned.extend(position(caption).map(|caption| (body, caption)));
        }
    }
    let left_bodies: Vec<usize> = bodies
        .iter()
        .map(|(body, _)| *body)
        .filter(|body| !assigned.contains_key(body))
        .filter(|&body| region::share(page, &[body]) >= MIN_UNCAPTIONED_SHARE)
        .collect();
    let left_captions: Vec<usize> = captions
        .iter()
        .enumerate()
        .filter(|(position, _)| !assigned.values().any(|used| used == position))
        .map(|(_, (index, _))| *index)
        .collect();
    for (body, caption) in pair(page, &left_bodies, &left_captions) {
        assigned.extend(position(caption).map(|caption| (body, caption)));
    }
    assigned
}

/// Pair bodies with captions. A page puts its captions on one side: the side
/// that leaves the fewest bodies and captions alone. When both sides fit
/// equally, a body takes a caption only if it is clearly the closer one, and
/// otherwise stays unnamed rather than borrowing a neighbour's number.
fn pair(page: &PaddleStructuredPage, bodies: &[usize], captions: &[usize]) -> Vec<(usize, usize)> {
    match captions {
        [] => return Vec::new(),
        [only] => return bodies.iter().map(|&body| (body, *only)).collect(),
        _ => {}
    }
    let boxed = bodies
        .iter()
        .chain(captions)
        .all(|&index| region_of(&page.blocks[index]).is_some());
    let layout = Layout { page, boxed };
    let on = |side: Side| -> Vec<(usize, usize)> {
        bodies
            .iter()
            .filter_map(|&body| {
                layout
                    .nearest(body, captions, side, bodies)
                    .map(|(caption, _)| (body, caption))
            })
            .collect()
    };
    let served = |pairs: &[(usize, usize)]| {
        captions
            .iter()
            .filter(|caption| pairs.iter().any(|(_, used)| used == *caption))
            .count()
    };
    let (below, above) = (on(Side::Below), on(Side::Above));
    let score = |pairs: &[(usize, usize)]| (pairs.len(), served(pairs));
    match score(&below).cmp(&score(&above)) {
        std::cmp::Ordering::Greater => below,
        std::cmp::Ordering::Less => above,
        std::cmp::Ordering::Equal => bodies
            .iter()
            .filter_map(|&body| {
                let below = layout.nearest(body, captions, Side::Below, bodies);
                let above = layout.nearest(body, captions, Side::Above, bodies);
                let caption = match (below, above) {
                    (Some((below, near)), Some((_, far))) if near * 2.0 < far => below,
                    (Some((_, far)), Some((above, near))) if near * 2.0 < far => above,
                    (Some((only, _)), None) | (None, Some((only, _))) => only,
                    _ => return None,
                };
                Some((body, caption))
            })
            .collect(),
    }
}

/// Give each "Notes:" block to the exhibit it follows.
pub(super) fn notes(page: &PaddleStructuredPage, groups: &mut [Group]) {
    for (index, block) in page.blocks.iter().enumerate() {
        if body_kind(block).is_some()
            || is_margin_label(&label_of(block))
            || !is_note(text_of(block))
        {
            continue;
        }
        let end = |group: &Group| -> Option<f64> {
            let blocks = group
                .bodies
                .iter()
                .copied()
                .chain(group.caption.as_ref().map(|(caption, _)| *caption));
            blocks
                .filter_map(|member| {
                    let member_block = &page.blocks[member];
                    match (region_of(member_block), region_of(block)) {
                        (Some(member), Some(note)) => {
                            (member[1] < note[1]).then_some(member[3].min(note[1]))
                        }
                        _ => (member < index).then_some(member as f64),
                    }
                })
                .max_by(|a, b| a.total_cmp(b))
        };
        let nearest = groups
            .iter()
            .enumerate()
            .filter_map(|(position, group)| Some((position, end(group)?)))
            .max_by(|(_, a), (_, b)| a.total_cmp(b));
        if let Some((position, _)) = nearest {
            groups[position].notes.push(index);
        }
    }
}

fn overlap(a: Region, b: Region) -> f64 {
    a[2].min(b[2]) - a[0].max(b[0])
}

/// Split each group into panels, each with the heading nearest its images.
pub(super) fn panels(page: &PaddleStructuredPage, groups: &mut [Group]) {
    let headings: Vec<(usize, String, String)> = page
        .blocks
        .iter()
        .enumerate()
        .filter(|(index, block)| {
            body_kind(block).is_none()
                && !is_margin_label(&label_of(block))
                && !groups
                    .iter()
                    .any(|group| group.caption.as_ref().is_some_and(|(c, _)| c == index))
        })
        .filter_map(|(index, block)| {
            parse_panel(text_of(block)).map(|(letter, title)| (index, letter, title))
        })
        .collect();
    let bodies: Vec<usize> = groups.iter().flat_map(|g| g.bodies.clone()).collect();
    let captions: Vec<usize> = groups
        .iter()
        .filter_map(|group| group.caption.as_ref().map(|(index, _)| *index))
        .collect();
    // A page puts its panel headings above or below the images throughout.
    let on = |side: Side| -> Vec<(usize, usize, f64)> {
        bodies
            .iter()
            .filter_map(|&body| {
                headings
                    .iter()
                    .enumerate()
                    .filter_map(|(position, (heading, _, _))| {
                        heading_gap(page, body, *heading, side, &captions)
                            .map(|gap| (body, position, gap))
                    })
                    .min_by(|a, b| a.2.total_cmp(&b.2))
            })
            .collect()
    };
    let (above, below) = (on(Side::Above), on(Side::Below));
    let total = |pairs: &[(usize, usize, f64)]| pairs.iter().map(|pair| pair.2).sum::<f64>();
    let below_wins =
        below.len() > above.len() || (below.len() == above.len() && total(&below) < total(&above));
    let chosen: HashMap<usize, usize> = if below_wins { below } else { above }
        .into_iter()
        .map(|(body, heading, _)| (body, heading))
        .collect();
    for group in groups {
        let mut panels: Vec<Panel> = Vec::new();
        for body in reading_order(page, &group.bodies) {
            let images: Vec<String> = page.blocks[body]
                .asset_files
                .iter()
                .filter_map(|asset| image_name(asset).map(str::to_string))
                .collect();
            let heading = chosen.get(&body).map(|&position| &headings[position]);
            if let Some(panel) = heading.and_then(|(index, _, _)| {
                panels
                    .iter_mut()
                    .find(|panel| panel.heading == Some(*index))
            }) {
                panel.images.extend(images);
                panel.blocks.push(body);
                continue;
            }
            panels.push(Panel {
                letter: heading.map(|(_, letter, _)| letter.clone()),
                title: heading.map_or_else(String::new, |(_, _, title)| title.clone()),
                images,
                blocks: vec![body],
                heading: heading.map(|(index, _, _)| *index),
            });
        }
        // Letters give the order the paper means when every panel has one.
        let mut letters: Vec<&String> = panels.iter().filter_map(|p| p.letter.as_ref()).collect();
        letters.sort();
        letters.dedup();
        if letters.len() == panels.len() && letters.iter().all(|letter| letter.len() == 1) {
            panels.sort_by(|a, b| a.letter.cmp(&b.letter));
        }
        group.panels = panels;
    }
}

fn heading_gap(
    page: &PaddleStructuredPage,
    body: usize,
    heading: usize,
    side: Side,
    captions: &[usize],
) -> Option<f64> {
    let (Some(image), Some(title)) = (
        region_of(&page.blocks[body]),
        region_of(&page.blocks[heading]),
    ) else {
        // Without boxes, only a heading right beside the image is its own.
        let adjacent = match side {
            Side::Above => heading + 1 == body,
            Side::Below => heading == body + 1,
        };
        return adjacent.then_some(0.0);
    };
    if overlap(image, title) <= 0.0 {
        return None;
    }
    // A caption between them makes the heading a section's, not a panel's.
    let between = |caption: Region| {
        let middle = (caption[1] + caption[3]) / 2.0;
        middle > title[1].min(image[1]) && middle < title[3].max(image[3])
    };
    let outer =
        |caption: Region| between(caption) && !(caption[1] >= image[1] && caption[3] <= image[3]);
    if captions
        .iter()
        .filter_map(|&c| region_of(&page.blocks[c]))
        .any(outer)
    {
        return None;
    }
    // A detected chart often runs a little over its own heading.
    let middle = (image[1] + image[3]) / 2.0;
    let gap = match side {
        Side::Above if title[3] <= middle => image[1] - title[3],
        Side::Below if title[1] >= middle => title[1] - image[3],
        _ => return None,
    };
    (gap <= MAX_HEADING_GAP).then_some(gap.max(0.0))
}

/// Rows from the top, then left to right.
pub(super) fn reading_order(page: &PaddleStructuredPage, blocks: &[usize]) -> Vec<usize> {
    let mut placed: Vec<(usize, Region)> = Vec::new();
    for &block in blocks {
        match region_of(&page.blocks[block]) {
            Some(region) => placed.push((block, region)),
            None => return blocks.to_vec(),
        }
    }
    placed.sort_by(|(_, a), (_, b)| a[1].total_cmp(&b[1]));
    let mut rows: Vec<Vec<(usize, Region)>> = Vec::new();
    for (block, region) in placed {
        let middle = (region[1] + region[3]) / 2.0;
        match rows.last_mut() {
            // The row's first block is its highest one.
            Some(row) if row[0].1[3] > middle => row.push((block, region)),
            _ => rows.push(vec![(block, region)]),
        }
    }
    rows.into_iter()
        .flat_map(|mut row| {
            row.sort_by(|(_, a), (_, b)| a[0].total_cmp(&b[0]));
            row.into_iter().map(|(block, _)| block)
        })
        .collect()
}
