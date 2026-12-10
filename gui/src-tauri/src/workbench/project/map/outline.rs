//! What the Quarto, R Markdown and Word readers share: sections from a list
//! of headings, numbers in order of appearance, the section that discusses
//! each table and figure, and the label closest to a misspelt one.
//!
//! The LaTeX reader in `paper.rs` has its own, older code for each of these.

use super::flat::Flat;
use super::paper::Float;
use super::paths;
use super::tex;
use super::Section;
use std::collections::HashMap;

/// A heading as a reader found it.
pub(super) struct Heading {
    /// Where it starts in the flat text.
    pub at: usize,
    /// Its level as written: 1 for `#` or for Word's `Heading 1`.
    pub level: u8,
    pub title: String,
    /// A number typed into the heading itself, as in `2. Data`.
    pub typed: Option<String>,
    /// Whether the paper numbers this heading.
    pub numbered: bool,
    /// Whether the appendix starts here.
    pub appendix: bool,
}

fn letter(n: usize) -> String {
    let n = n.max(1) - 1;
    char::from_u32('A' as u32 + (n % 26) as u32)
        .map(String::from)
        .unwrap_or_default()
}

/// Sections and subsections, and each top-level section's extent in the flat
/// text. The shallowest heading level the paper uses is its top level, so a
/// paper written under `##` alone still has sections.
#[allow(clippy::type_complexity)]
pub(super) fn sections(
    flat: &Flat,
    headings: &[Heading],
    end: usize,
    prose: &[(usize, usize)],
) -> (Vec<Section>, Vec<(usize, usize, String)>) {
    let Some(top) = headings.iter().map(|heading| heading.level).min() else {
        return (Vec::new(), Vec::new());
    };
    let text = flat.text.as_str();
    let mut sections: Vec<Section> = Vec::new();
    let mut starts: Vec<(usize, u8)> = Vec::new();
    let (mut count, mut sub, mut appendix) = (0usize, 0usize, false);
    let mut parent: Option<(String, String)> = None;
    for heading in headings {
        let level = match heading.level - top {
            0 => 1,
            1 => 2,
            _ => continue,
        };
        if level == 1 && heading.appendix && !appendix {
            appendix = true;
            count = 0;
        }
        let number = match (&heading.typed, level) {
            (Some(typed), _) => typed.clone(),
            (None, _) if !heading.numbered => String::new(),
            (None, 1) => {
                count += 1;
                if appendix {
                    letter(count)
                } else {
                    count.to_string()
                }
            }
            (None, _) => match &parent {
                Some((_, above)) if !above.is_empty() => {
                    sub += 1;
                    format!("{above}.{sub}")
                }
                _ => String::new(),
            },
        };
        let (path, line) = flat.locate(heading.at);
        let id = format!("s{}", sections.len() + 1);
        if level == 1 {
            parent = Some((id.clone(), number.clone()));
            sub = 0;
        }
        sections.push(Section {
            id,
            number,
            title: heading.title.clone(),
            level,
            appendix,
            path: path.to_owned(),
            line,
            words: 0,
            parent: match (level, &parent) {
                (2, Some((above, _))) => Some(above.clone()),
                _ => None,
            },
        });
        starts.push((heading.at, level));
    }
    let mut spans = Vec::new();
    for (i, (start, level)) in starts.iter().enumerate() {
        let to = starts[i + 1..]
            .iter()
            .find(|(_, next)| next <= level)
            .map_or(end, |(next, _)| *next);
        sections[i].words = prose
            .iter()
            .filter(|(from, _)| (*start..to).contains(from))
            .map(|(from, to)| tex::words(&text[*from..*to]))
            .sum();
        if *level == 1 {
            spans.push((*start, to, sections[i].id.clone()));
        }
    }
    (sections, spans)
}

/// The top-level section holding `at`.
pub(super) fn section_at(spans: &[(usize, usize, String)], at: usize) -> Option<&str> {
    spans
        .iter()
        .find(|(from, to, _)| (*from..*to).contains(&at))
        .map(|(_, _, id)| id.as_str())
}

/// Give each float its section, and whether that section is an appendix.
pub(super) fn place(floats: &mut [Float], sections: &[Section], spans: &[(usize, usize, String)]) {
    for float in floats {
        float.section = section_at(spans, float.at).map(str::to_owned);
        float.appendix = float
            .section
            .as_ref()
            .and_then(|id| sections.iter().find(|section| &section.id == id))
            .is_some_and(|section| section.appendix);
    }
}

/// Number the floats `numbered` picks in order of appearance, a count for
/// each kind. `prefix` leads the number, as a chapter's does in a book.
pub(super) fn number_in_order(
    floats: &mut [Float],
    numbered: impl Fn(&Float) -> bool,
    prefix: impl Fn(&Float) -> String,
) {
    let mut counts: HashMap<(&'static str, String), usize> = HashMap::new();
    for float in floats.iter_mut() {
        if float.number.is_some() || !numbered(float) {
            continue;
        }
        let prefix = prefix(float);
        let count = counts.entry((float.kind, prefix.clone())).or_insert(0);
        *count += 1;
        float.number = Some(format!("{prefix}{count}"));
    }
}

/// Say which section discusses each float, from how often each section's
/// text refers to it. The section it sits in wins when that section's own
/// text refers to it; otherwise the section that refers to it most does, the
/// earliest on a tie. A float no text refers to is left without one.
pub(super) fn discuss(
    floats: &mut [Float],
    referred: &[HashMap<String, usize>],
    spans: &[(usize, usize, String)],
) {
    for (float, counts) in floats.iter_mut().zip(referred) {
        let own = float.section.as_deref();
        float.discussed = if own.is_some_and(|own| counts.contains_key(own)) {
            own.map(str::to_owned)
        } else {
            // `max_by_key` keeps the last of equals, so the earliest section
            // is offered last.
            spans
                .iter()
                .rev()
                .map(|(_, _, id)| id.as_str())
                .max_by_key(|id| counts.get(*id).copied().unwrap_or(0))
                .filter(|id| counts.contains_key(*id))
                .map(str::to_owned)
        };
    }
}

/// The defined label closest in spelling to `name`, when one is close.
pub(super) fn closest<'a>(labels: impl Iterator<Item = &'a str>, name: &str) -> Option<&'a str> {
    labels
        .map(|label| {
            let contained = label.contains(name) || name.contains(label);
            let far = if contained {
                label
                    .len()
                    .abs_diff(name.len())
                    .min(paths::distance(label, name, 3))
            } else {
                paths::distance(label, name, 3)
            };
            (far, contained, label)
        })
        .filter(|(far, contained, _)| *far <= 3 || (*contained && *far <= 8))
        .min()
        .map(|(_, _, label)| label)
}
