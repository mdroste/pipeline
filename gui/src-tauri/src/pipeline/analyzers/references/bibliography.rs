//! Finds the bibliography in extracted document text and splits it into
//! entries. Segmentation is heuristic; each entry keeps its exact text and
//! node so the report can quote it and the evidence verifier can check it.

use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

const HEADINGS: &[&str] = &[
    "references",
    "bibliography",
    "works cited",
    "literature cited",
    "references and notes",
    "cited literature",
    "reference list",
];
/// A heading that starts with one of these ends the list, so "Appendix A:
/// Proofs" stops it as well as a bare "Appendix".
const STOP_HEADINGS: &[&str] = &[
    "appendix",
    "appendices",
    "online appendix",
    "web appendix",
    "internet appendix",
    "data appendix",
    "supplementary",
    "supplemental",
    "tables",
    "figures",
    // Sections Word extraction appends after the body.
    "extracted tables",
    "footnotes",
    "endnotes",
];
const MAX_STOP_HEADING_CHARS: usize = 100;
const MIN_ENTRY_CHARS: usize = 20;
const MAX_ENTRY_CHARS: usize = 1_500;
const MIN_LIST_ENTRIES: usize = 3;
const MAX_EARLIER_ENTRY_CHARS: usize = 600;
const ENTRY_YEAR_WINDOW_CHARS: usize = 200;
/// Lower-case words a name may hold before its year, as in "Bureau of Labor
/// Statistics (2020)". A sentence reaches a year with more.
const MAX_LOWERCASE_WORDS_BEFORE_YEAR: usize = 3;
/// Longest line read as a letter-numbered appendix section such as "A Proofs".
const MAX_LETTERED_HEADING_CHARS: usize = 60;
/// How far a numbered list may skip ahead, for a number lost at a page break.
const MAX_MARKER_GAP: u32 = 3;
/// Running page text, which is never part of a list.
const PAGE_FURNITURE: &[&str] = &["page_header", "page_footer"];
/// Node kinds that end a list. A `list` node does not: a parser can label a
/// reference list as one.
const LIST_ENDING_KINDS: &[&str] = &["section", "caption", "table", "figure", "equation"];

/// One piece of ordered document text.
pub struct Block<'a> {
    pub node_id: &'a str,
    /// The bundle node's kind, such as `section` or `page_header`. Empty for
    /// plain text, which has no kinds.
    pub kind: &'a str,
    pub text: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawEntry {
    pub node_id: String,
    pub text: String,
}

fn heading_text(text: &str) -> String {
    // Extracted Markdown marks headings with `#`, or with bold or italics.
    let trimmed = text
        .trim()
        .trim_matches(['#', '*', '_'])
        .trim()
        .trim_end_matches(':');
    // Drop leading numbering such as "7" or "VII.". `is_stop_heading` also
    // tries the text without a leading letter such as "A".
    let without_number = trimmed
        .trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ')
        .trim();
    let without_roman = without_number
        .split_once(['.', ' '])
        .filter(|(prefix, _)| {
            !prefix.is_empty() && prefix.chars().all(|c| "IVXLCivxlc".contains(c))
        })
        .map(|(_, rest)| rest.trim())
        .unwrap_or(without_number);
    without_roman.to_lowercase()
}

fn is_heading(text: &str, candidates: &[&str]) -> bool {
    text.trim().chars().count() <= 40 && candidates.contains(&heading_text(text).as_str())
}

/// True for a heading-length line that ends the list. A dated line stays a
/// candidate, because a reference can begin with these words.
fn is_stop_heading(text: &str) -> bool {
    static NUMBERED: OnceLock<Regex> = OnceLock::new();
    let numbered = NUMBERED
        .get_or_init(|| Regex::new(r"^(?:table|figure|fig\.)\s+[a-z]?\d+\b").expect("valid"));
    if text.trim().chars().count() > MAX_STOP_HEADING_CHARS || text.trim().contains('\n') {
        return false;
    }
    static LETTER: OnceLock<Regex> = OnceLock::new();
    let letter = LETTER.get_or_init(|| Regex::new(r"^[a-z](?:\.\d+)*\.?\s+").expect("valid"));
    let heading = heading_text(text);
    // "B Online Appendix" as well as "Online Appendix B". Only text after a
    // lone letter is affected, so "Appendix to the ..." reads as before.
    let unlettered = letter.replace(&heading, "");
    let named = [heading.as_str(), unlettered.as_ref()].iter().any(|form| {
        STOP_HEADINGS.iter().any(|stop| {
            form.strip_prefix(stop).is_some_and(|rest| {
                !rest
                    .chars()
                    .next()
                    .is_some_and(|next| next.is_alphanumeric())
            })
        })
    });
    (named || numbered.is_match(&heading) || is_lettered_heading(text)) && year(text).is_none()
}

/// A letter-numbered appendix section, as LaTeX prints "A Proofs" or "A.1
/// Sample Construction" after `\appendix`. Narrow on purpose, so that a line
/// of an entry is not read as one: a single line, short, with no comma and no
/// closing period, and no "D. Card" form, which is an author's initial.
fn is_lettered_heading(text: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN
        .get_or_init(|| Regex::new(r"^(?:[A-Z](?:\.\d+)+\.?|[A-Z])\s+[A-Z][a-z]").expect("valid"));
    let trimmed = text.trim().trim_matches(['#', '*', '_']).trim();
    !trimmed.contains('\n')
        && trimmed.chars().count() <= MAX_LETTERED_HEADING_CHARS
        && !trimmed.contains(',')
        && !trimmed.ends_with('.')
        && pattern.is_match(trimmed)
        && !is_heading(text, HEADINGS)
}

/// A short fragment that opens a new section rather than continuing the entry
/// before it, such as "A Data Construction" or "## Proofs".
fn reads_as_heading(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.ends_with('.') && (trimmed.starts_with('#') || is_lettered_heading(trimmed))
}

/// Only text that could be a reference may leave the computer in a lookup.
fn looks_like_reference(text: &str) -> bool {
    let unnumbered = numbered_marker().replace(text, "");
    year(text).is_some()
        || doi(text).is_some()
        || arxiv(text).is_some()
        || author_start().is_match(&unnumbered)
}

fn page_marker() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?im)^\s*<!--\s*PAGE\s+\d+\s*-->\s*$").expect("valid"))
}

/// "[12]" or "12." at a line start. The dotted form takes at most three
/// digits, so a wrapped line that starts with a year, as in "1994. Title",
/// is not a number.
fn numbered_marker() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"(?m)^\s*(?:\[(\d{1,4})\]|(\d{1,3})\.)\s+").expect("valid"))
}

fn author_start() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| {
        // "Card, D." / "Card, David" / "D. Card" / "van der Berg, J."
        Regex::new(r"^(?:(?:van|von|de|der|da|del|di|le|la)\s+)*[A-Z][A-Za-z'\u{00C0}-\u{024F}\-]+,\s|^[A-Z]\.\s?(?:[A-Z]\.\s?)*[A-Z][a-z]")
            .expect("valid")
    })
}

/// One block cut into entries. `lead` is text before the first numbered
/// entry, which continues the entry before the block when there is one.
#[derive(Debug, Default, PartialEq, Eq)]
struct Split {
    lead: Option<String>,
    parts: Vec<String>,
}

/// The starts of the longest run of markers whose numbers count up, with
/// small gaps allowed for a number lost at a page break. A number that breaks
/// the run, such as a page range's "93." on its own line, stays in its entry.
fn numbered_run(text: &str) -> Vec<usize> {
    let found: Vec<(usize, u32)> = numbered_marker()
        .captures_iter(text)
        .filter_map(|captures| {
            let number = captures.get(1).or(captures.get(2))?.as_str().parse().ok()?;
            Some((captures.get(0)?.start(), number))
        })
        .collect();
    let mut best: Vec<usize> = Vec::new();
    for (index, &(start, first)) in found.iter().enumerate() {
        let mut run = vec![start];
        let mut last = first;
        for &(start, number) in &found[index + 1..] {
            if number > last && number <= last + MAX_MARKER_GAP {
                run.push(start);
                last = number;
            }
        }
        if run.len() > best.len() {
            best = run;
        }
    }
    best
}

/// Splits one block into entries at numbered markers, or at line starts
/// that look like a new author list after a line ending in a period.
fn split_block(text: &str) -> Split {
    let markers = numbered_run(text);
    if markers.len() >= 2 {
        let lead = text[..markers[0]].trim();
        let mut parts = Vec::new();
        for (index, start) in markers.iter().enumerate() {
            let end = markers.get(index + 1).copied().unwrap_or(text.len());
            parts.push(text[*start..end].trim().to_string());
        }
        return Split {
            lead: (!lead.is_empty()).then(|| lead.to_string()),
            parts,
        };
    }
    let mut parts: Vec<String> = Vec::new();
    let mut current = String::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let ends_entry = current.trim_end().ends_with('.');
        if !current.is_empty() && ends_entry && author_start().is_match(line) {
            parts.push(std::mem::take(&mut current));
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(line);
    }
    if !current.is_empty() {
        parts.push(current);
    }
    Split { lead: None, parts }
}

/// Every reference list a document holds, in document order.
#[derive(Debug, Default)]
pub struct Lists {
    pub entries: Vec<RawEntry>,
    /// Earlier sections with a bibliography heading that do not read as a list.
    pub unread: usize,
    /// Earlier lists that ended at text that does not read as a reference.
    pub cut_short: usize,
    /// The document's list ended at a heading, table, figure, caption, or
    /// equation that may sit inside it, so entries after it were not read.
    pub last_cut_short: bool,
}

/// Text after an earlier list can be the next chapter with no heading this
/// reader recognizes, so an earlier list keeps only text that reads as an entry.
fn reads_as_entry(text: &str) -> bool {
    let unnumbered = numbered_marker().replace(text, "");
    looks_like_reference(text)
        && text.chars().count() <= MAX_EARLIER_ENTRY_CHARS
        && (author_start().is_match(&unnumbered)
            || doi(text).is_some()
            || arxiv(text).is_some()
            || opens_with_a_name_and_year(&unnumbered))
}

fn opens_with_a_name_and_year(text: &str) -> bool {
    year_pattern().find(text).is_some_and(|found| {
        let opening = &text[..found.start()];
        let lowercase = opening
            .split_whitespace()
            .filter(|word| word.chars().next().is_some_and(char::is_lowercase))
            .count();
        opening.chars().count() <= ENTRY_YEAR_WINDOW_CHARS
            && lowercase <= MAX_LOWERCASE_WORDS_BEFORE_YEAR
    })
}

/// Whether a document bibliography entry may be sent to a Crossref search. A
/// list can run on into text no heading marks, so only entry-shaped text goes
/// out: a DOI or arXiv ID, a numbered entry with a year, or an author opening
/// with a year (or "forthcoming") near the start. "However, the ..." is not
/// an author opening.
pub fn may_search(text: &str) -> bool {
    static NAME: OnceLock<Regex> = OnceLock::new();
    static UNDATED: OnceLock<Regex> = OnceLock::new();
    let name = NAME.get_or_init(|| {
        // "Card, D." / "Card, David" / "Card, and" / "D. Card"
        Regex::new(r"^(?:(?:van|von|de|der|da|del|di|le|la)\s+)*[A-Z][\w'\u{00C0}-\u{024F}\-]+,\s+(?:[A-Z]\.|[A-Z][a-z]+|and\b|&)|^[A-Z]\.\s?(?:[A-Z]\.\s?)*[A-Z][a-z]")
            .expect("valid")
    });
    let undated = UNDATED
        .get_or_init(|| Regex::new(r"(?i)\b(?:forthcoming|in press|n\.\s?d\.)").expect("valid"));
    if doi(text).is_some() || arxiv(text).is_some() {
        return true;
    }
    let text = text.trim_start();
    let numbered = numbered_marker()
        .find(text)
        .is_some_and(|found| found.start() == 0);
    if numbered && year(text).is_some() {
        return true;
    }
    let unnumbered = if numbered {
        numbered_marker().replace(text, "")
    } else {
        text.into()
    };
    let opening: String = unnumbered.chars().take(ENTRY_YEAR_WINDOW_CHARS).collect();
    let dated = year(&opening).is_some() || undated.is_match(&opening);
    dated && (name.is_match(&unnumbered) || opens_with_a_name_and_year(&unnumbered))
}

/// The short text after an earlier list that ends it, such as "Chapter 2". A
/// fragment ending in a period continues the entry before it.
fn ends_earlier_list(text: &str) -> bool {
    !text.trim_end().ends_with('.')
}

#[derive(Default)]
struct Section {
    entries: Vec<RawEntry>,
    cut_short: bool,
}

/// Reads the blocks under one heading. `earlier` applies the stricter rule for
/// any list that is not the document's last.
fn read_section(blocks: &[Block<'_>], earlier: bool) -> Section {
    let mut section = Section::default();
    for block in blocks {
        if PAGE_FURNITURE.contains(&block.kind) {
            continue;
        }
        if is_stop_heading(block.text) || is_heading(block.text, HEADINGS) {
            break;
        }
        // A Markdown heading or a section, caption, table, figure, or
        // equation node is never an entry. It can be a sub-heading inside the
        // list, so the report says the list may go on, unless it is the
        // heading of the chapter after an earlier list.
        let markdown_heading = block.text.trim_start().starts_with('#');
        if markdown_heading || LIST_ENDING_KINDS.contains(&block.kind) {
            let next_chapter = earlier && (markdown_heading || block.kind == "section");
            section.cut_short |= !next_chapter && !section.entries.is_empty();
            break;
        }
        let split = split_block(block.text);
        let mut parts = split.parts;
        if let Some(lead) = split.lead {
            if reads_as_heading(&lead) {
                return section;
            }
            match section.entries.last_mut() {
                Some(last) => {
                    last.text.push(' ');
                    last.text.push_str(&lead);
                    last.text = last.text.chars().take(MAX_ENTRY_CHARS).collect();
                }
                None => parts.insert(0, lead),
            }
        }
        for part in parts {
            if part.chars().count() < MIN_ENTRY_CHARS {
                if (earlier && ends_earlier_list(&part)) || reads_as_heading(&part) {
                    return section;
                }
                if let Some(last) = section.entries.last_mut() {
                    last.text.push(' ');
                    last.text.push_str(&part);
                }
                continue;
            }
            if earlier && !reads_as_entry(&part) {
                section.cut_short = true;
                return section;
            }
            if !looks_like_reference(&part) {
                continue;
            }
            section.entries.push(RawEntry {
                node_id: block.node_id.to_string(),
                text: part.chars().take(MAX_ENTRY_CHARS).collect(),
            });
        }
    }
    section
}

/// The same identity the duplicate check uses, so a work repeated in two
/// chapter bibliographies is read once rather than reported as a duplicate.
fn entry_identity(text: &str) -> String {
    doi(text).unwrap_or_else(|| {
        super::super::fold::fold(text, super::super::fold::Fold::Latex)
            .text
            .chars()
            .filter(|c| c.is_alphanumeric())
            .collect()
    })
}

/// Every bibliography in the document, which is more than one for a paper with
/// an online appendix or a thesis with chapter bibliographies. The last heading
/// followed by at least three entries is the document's list. Headings before
/// it add their entries under the stricter rule above. Paragraphs that cannot
/// be references are left out rather than sent to a lookup.
pub fn lists(blocks: &[Block<'_>]) -> Lists {
    let starts: Vec<usize> = blocks
        .iter()
        .enumerate()
        .filter(|(_, block)| {
            !PAGE_FURNITURE.contains(&block.kind) && is_heading(block.text, HEADINGS)
        })
        .map(|(index, _)| index)
        .collect();
    let Some((last_list, last_section)) =
        starts.iter().enumerate().rev().find_map(|(at, start)| {
            let section = read_section(&blocks[start + 1..], false);
            (section.entries.len() >= MIN_LIST_ENTRIES).then_some((at, section))
        })
    else {
        return Lists::default();
    };
    let last_entries = last_section.entries;
    let mut found = Lists {
        last_cut_short: last_section.cut_short,
        ..Lists::default()
    };
    let mut sections = Vec::with_capacity(last_list + 1);
    for start in &starts[..last_list] {
        let after = &blocks[start + 1..];
        let section = read_section(after, true);
        if section.entries.len() >= MIN_LIST_ENTRIES {
            found.cut_short += usize::from(section.cut_short);
            sections.push(section.entries);
        } else if read_section(after, false).entries.len() >= MIN_LIST_ENTRIES {
            found.unread += 1;
        }
    }
    sections.push(last_entries);
    let mut earlier_lists = HashSet::new();
    for section in sections {
        let identities: Vec<String> = section
            .iter()
            .map(|entry| entry_identity(&entry.text))
            .collect();
        for (entry, identity) in section.into_iter().zip(&identities) {
            if !earlier_lists.contains(identity) {
                found.entries.push(entry);
            }
        }
        earlier_lists.extend(identities);
    }
    found
}

#[cfg(test)]
pub fn entries(blocks: &[Block<'_>]) -> Vec<RawEntry> {
    lists(blocks).entries
}

/// Splits plain text into blocks at blank lines and page markers, for runs
/// without paragraph-level nodes. A marker never joins an entry's text.
pub fn text_blocks(text: &str) -> Vec<Block<'_>> {
    let mut blocks = Vec::new();
    for page in page_marker().split(text) {
        let page = page.trim();
        let mut start = 0;
        for (offset, _) in page.match_indices("\n\n") {
            if offset > start {
                blocks.push(Block {
                    node_id: "",
                    kind: "",
                    text: &page[start..offset],
                });
            }
            start = offset + 2;
        }
        if start < page.len() {
            blocks.push(Block {
                node_id: "",
                kind: "",
                text: &page[start..],
            });
        }
    }
    // A heading glued to its first entry by a single newline is split off.
    let mut split = Vec::with_capacity(blocks.len());
    for block in blocks {
        match block.text.split_once('\n') {
            Some((first, rest)) if is_heading(first, HEADINGS) || is_stop_heading(first) => {
                split.push(Block {
                    node_id: block.node_id,
                    kind: block.kind,
                    text: first,
                });
                split.push(Block {
                    node_id: block.node_id,
                    kind: block.kind,
                    text: rest,
                });
            }
            _ => split.push(block),
        }
    }
    split
}

/// Old serial item identifiers put `<...>` inside the DOI, as in
/// `11:1<1::AID-JAE372>3.0.CO;2-D`, and links carry those brackets escaped.
/// Brackets count as part of the DOI only with that shape, a colon inside and
/// the `3.0.CO;2` version after, so a tag still ends the DOI.
pub fn doi(text: &str) -> Option<String> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(
            r#"(?i)\b(10\.\d{4,9}/(?:[^\s"<>{}]|<[^\s"<>{}/]*:[^\s"<>{}/]*>\d\.\d\.[a-z0-9]{2};\d)+)"#,
        )
        .expect("valid")
    });
    let unescaped = unescape_brackets(text);
    let Some(found) = pattern.captures(&unescaped) else {
        return doi_cut_after_prefix(&unescaped);
    };
    let trimmed = found[1].trim_end_matches(['.', ',', ';', ')', ']', '-']);
    Some(trimmed.to_ascii_lowercase())
}

fn unescape_brackets(text: &str) -> String {
    let unescaped = ["&lt;", "%3C", "%3c"]
        .iter()
        .fold(text.to_string(), |text, escaped| text.replace(escaped, "<"));
    ["&gt;", "%3E", "%3e"]
        .iter()
        .fold(unescaped, |text, escaped| text.replace(escaped, ">"))
}

/// A DOI broken by a line break right after its prefix, `10.1257/` then
/// `aer.20141234`. Nothing ends a DOI at the slash, so the two parts join.
fn doi_cut_after_prefix(text: &str) -> Option<String> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r#"(?i)\b(10\.\d{4,9}/)\s+([A-Za-z0-9][^\s"<>{}]*)"#).expect("valid")
    });
    let found = pattern.captures(text)?;
    let joined = format!("{}{}", &found[1], &found[2]);
    Some(
        joined
            .trim_end_matches(['.', ',', ';', ')', ']', '-'])
            .to_ascii_lowercase(),
    )
}

/// The DOI a line break may have cut short: `10.1016/j.jfineco.2019.` then
/// `03.012`. When the DOI as printed ends in `.`, `/`, `-` or `_` and a word
/// follows, returns the two joined, for one more lookup.
pub fn wrapped_doi(text: &str, doi: &str) -> Option<String> {
    let lower = unescape_brackets(text).to_ascii_lowercase();
    let rest = &lower[lower.find(doi)? + doi.len()..];
    let (tail, after) = rest.split_at(rest.find(char::is_whitespace)?);
    if tail.chars().count() > 1 {
        return None;
    }
    let printed = format!("{doi}{tail}");
    if !printed.ends_with(['.', '/', '-', '_']) {
        return None;
    }
    let next = after
        .split_whitespace()
        .next()?
        .trim_end_matches(['.', ',', ';', ')', ']']);
    let continues = next.starts_with(|c: char| c.is_ascii_alphanumeric())
        && !next.contains(['"', '<', '>', '{', '}']);
    continues.then(|| format!("{printed}{next}"))
}

/// Whether an entry labels a DOI, as `doi:` or a `doi.org` link, whether or not
/// what follows is a valid one.
pub fn names_doi(text: &str) -> bool {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN
        .get_or_init(|| Regex::new(r"(?i)\bdoi\s*:\s*\S|\bdoi\.org/\S").expect("valid"))
        .is_match(text)
}

pub fn arxiv(text: &str) -> Option<String> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    let pattern = PATTERN.get_or_init(|| {
        Regex::new(r"(?i)(?:arxiv[:\s]*|arxiv\.org/abs/)(\d{4}\.\d{4,5})").expect("valid")
    });
    Some(pattern.captures(text)?[1].to_string())
}

fn year_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    PATTERN.get_or_init(|| Regex::new(r"\b(1[89]\d{2}|20\d{2})[a-z]?\b").expect("valid"))
}

pub fn year(text: &str) -> Option<u16> {
    year_pattern()
        .captures(text)
        .and_then(|captures| captures[1].parse().ok())
}

/// A title between the year and the venue in an author-year citation.
/// If its boundaries are unclear, a search hit alone cannot verify a notice.
pub fn author_year_title(text: &str) -> Option<&str> {
    let date = year_pattern().find(text)?;
    if text[..date.start()].chars().count() > ENTRY_YEAR_WINDOW_CHARS {
        return None;
    }
    let rest = text[date.end()..]
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ')' | '.' | ',' | ':'));
    let title = if let Some(quoted) = rest.strip_prefix(['"', '“']) {
        quoted.split_once(['"', '”'])?.0
    } else {
        rest.split_once(". ").map_or(rest, |(title, _)| title)
    };
    (!title.trim().is_empty()).then_some(title)
}

/// First author's family name from the start of an entry.
pub fn first_family(text: &str) -> Option<String> {
    static INITIALS_FIRST: OnceLock<Regex> = OnceLock::new();
    let initials_first = INITIALS_FIRST.get_or_init(|| {
        Regex::new(r"^(?:[A-Z]\.\s?-?)+\s*((?:(?i:van|von|de|der|den|da|del|della|di|du|le|la|dos|ter|ten)\s+)*[A-Z][A-Za-z'\u{00C0}-\u{024F}\-]+)")
            .expect("valid")
    });
    let text = numbered_marker().replace(text, "");
    let text = text.trim();
    let clean = |name: &str| {
        let name = name.trim_matches(|c: char| !c.is_alphabetic());
        (name.chars().count() >= 2).then(|| name.to_string())
    };
    // "D. Card and A. Krueger" / "J. Van Reenen"
    if let Some(captures) = initials_first.captures(text) {
        return clean(&captures[1]);
    }
    // "Card, David" / "Card D" / "David Card and Alan Krueger" / "van der Berg"
    let author = year_pattern()
        .find(text)
        .map_or(text, |date| &text[..date.start()]);
    let head = author.split([',', '(']).next()?.trim();
    let head = head
        .split_once(". ")
        .filter(|(name, _)| {
            name.split_whitespace()
                .next_back()
                .is_some_and(|word| word.chars().count() > 1)
        })
        .map_or(head, |(name, _)| name);
    let head = head.split(" and ").next().unwrap_or(head).trim();
    let mut words: Vec<&str> = head.split_whitespace().collect();
    // "Lucas Jr." names Lucas.
    while words.len() > 1
        && words
            .last()
            .is_some_and(|word| super::crossref::name_suffix(word))
    {
        words.pop();
    }
    let initials = |word: &&str| {
        let word = word.trim_end_matches('.');
        word.chars().all(|c| c.is_uppercase()) && word.chars().count() <= 3
    };
    if words.len() > 1 && words.last().is_some_and(initials) {
        // "Card D" / "Van Reenen J": the family name comes first.
        while words.len() > 1 && words.last().is_some_and(initials) {
            words.pop();
        }
        return clean(&words.join(" "));
    }
    // "David Card" / "Van Reenen" / "John Van Reenen": the last word, with
    // any particles written before it.
    let mut start = words.len().checked_sub(1)?;
    while start > 0 && super::crossref::name_particle(words[start - 1]) {
        start -= 1;
    }
    clean(&words[start..].join(" "))
}
