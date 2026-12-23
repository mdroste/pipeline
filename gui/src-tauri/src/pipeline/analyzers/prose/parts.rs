//! Divides a document among the editors: the opening and conclusion, which
//! most readers read, then the body, then exhibits and appendices. Headings
//! decide. A document without usable ones, or a short one, stays whole.
use super::text::{page_at, Document, Heading};
use super::{Part, Range, PARTS};
use std::sync::LazyLock;

/// A document shorter than this reads as one piece.
const WHOLE_BELOW: usize = 3_000;
/// A part with less prose than this joins the one before it.
const PART_ABOVE: usize = 400;

static NUMBERING: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"^(?:\d+|[IVXLC]+|[A-Z])(?:\.(?:\d+|[A-Z]))*[.:]?\s+")
        .expect("valid heading pattern")
});

/// A heading in lower case without its number.
pub(super) fn name(heading: &Heading) -> String {
    NUMBERING
        .replace(&heading.text, "")
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

pub(super) fn is_introduction(heading: &Heading) -> bool {
    let name = name(heading);
    name.starts_with("introduction") && name.split_whitespace().count() <= 2
}

fn is_conclusion(heading: &Heading) -> bool {
    let name = name(heading);
    name.contains("conclu") && name.split_whitespace().count() <= 5
}

fn is_back_matter(heading: &Heading) -> bool {
    let name = name(heading);
    ["appendix", "references", "bibliography", "supplement"]
        .iter()
        .any(|word| name.contains(word))
        || matches!(
            name.as_str(),
            "figures" | "tables" | "exhibits" | "figures and tables" | "tables and figures"
        )
}

/// "1. Data" or "I Data": where the first numbered section starts.
fn is_first_section(heading: &Heading) -> bool {
    let number = heading.text.split_whitespace().next().unwrap_or_default();
    matches!(number.trim_end_matches(['.', ':']), "1" | "I")
}

struct Cuts {
    /// Where the opening ends.
    body: usize,
    /// Where the conclusion starts, if there is one.
    conclusion: Option<usize>,
    /// Where exhibits and appendices start.
    back: usize,
}

fn cuts(document: &Document) -> Option<Cuts> {
    let headings = &document.headings;
    let body = match headings.iter().position(is_introduction) {
        // A subsection of the introduction, such as the literature, stays in it.
        Some(index) => headings[index + 1..]
            .iter()
            .find(|heading| heading.level <= headings[index].level)?,
        None => headings.iter().find(|heading| is_first_section(heading))?,
    }
    .start;
    let conclusion = headings
        .iter()
        .rfind(|heading| heading.start > body && is_conclusion(heading));
    let after = conclusion.map_or(body, |heading| heading.start);
    let back = headings
        .iter()
        .find(|heading| heading.start > after && is_back_matter(heading))
        .map(|heading| heading.start)
        .into_iter()
        // Exhibits placed after the conclusion often have no heading.
        .chain(conclusion.and_then(|heading| {
            document
                .exhibits
                .iter()
                .copied()
                .find(|start| *start > heading.start)
        }))
        // A section after the conclusion is an appendix, whatever its title.
        .chain(conclusion.and_then(|heading| {
            headings
                .iter()
                .find(|next| next.start > heading.start && next.level <= heading.level)
                .map(|next| next.start)
        }))
        .min()
        .unwrap_or(document.end);
    Some(Cuts {
        body,
        conclusion: conclusion.map(|heading| heading.start),
        back,
    })
}

fn range(document: &Document, source: &str, start: usize, end: usize) -> Range {
    let heading_at = |position: usize| {
        document
            .headings
            .iter()
            .find(|heading| heading.start == position)
            .map(|heading| heading.text.clone())
            .unwrap_or_default()
    };
    let from = heading_at(start);
    let until = heading_at(end);
    Range {
        start,
        end,
        from,
        until,
        first_page: page_at(source, start).or_else(|| {
            document
                .sentences
                .iter()
                .find(|sentence| sentence.start >= start)
                .and_then(|sentence| sentence.page)
        }),
        last_page: page_at(source, end),
    }
}

pub(super) fn divide(document: &Document, source: &str) -> Vec<Part> {
    let part = |index: usize, spans: &[(usize, usize)]| Part {
        part: PARTS[index].into(),
        words: spans
            .iter()
            .map(|(start, end)| document.words(*start, *end))
            .sum(),
        ranges: spans
            .iter()
            .filter(|(start, end)| start < end)
            .map(|(start, end)| range(document, source, *start, *end))
            .collect(),
    };
    let whole = || vec![part(0, &[(document.start, document.end)])];
    if document.words(document.start, document.end) < WHOLE_BELOW {
        return whole();
    }
    let Some(cuts) = cuts(document) else {
        return whole();
    };
    let middle = cuts.conclusion.unwrap_or(cuts.back);
    let mut opening = vec![(document.start, cuts.body)];
    if let Some(conclusion) = cuts.conclusion {
        opening.push((conclusion, cuts.back));
    }
    let mut body = vec![(cuts.body, middle)];
    let mut back = vec![(cuts.back, document.end)];
    // Notes are prose to edit too, so exhibits count even without paragraphs.
    let back_text = document
        .sentences
        .iter()
        .filter(|sentence| sentence.start >= cuts.back)
        .map(|sentence| sentence.text.split_whitespace().count())
        .sum::<usize>();
    if back_text < PART_ABOVE {
        body.append(&mut back);
    }
    if body
        .iter()
        .map(|(start, end)| document.words(*start, *end))
        .sum::<usize>()
        < PART_ABOVE
    {
        opening.append(&mut body);
        opening.sort_unstable();
    }
    [opening, body, back]
        .iter()
        .enumerate()
        .filter(|(_, spans)| !spans.is_empty())
        .map(|(index, spans)| part(index, spans))
        .collect()
}
