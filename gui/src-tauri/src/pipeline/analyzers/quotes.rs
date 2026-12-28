//! Host verification of quoted Review evidence.
//!
//! The verifier never edits model text. It sets each evidence item's
//! host-owned `verification_status` and records how its quote matched in the
//! `evidence_verification` run product. A match establishes that the quoted
//! text exists where it is cited, not that the finding is correct.
//!
//! - `verified`: the quote occurs at its cited node, page, or source file once
//!   whitespace is collapsed (extraction line breaks are not differences). A
//!   quote that crosses a page break occurs on both pages.
//! - `verified_with_normalization`: it occurs there only after typographic
//!   folding (see `fold.rs`), after LaTeX markup is removed, as ordered
//!   segments around an ellipsis that lie close together, or without a
//!   leading or trailing ellipsis.
//! - `partially_verified`: it occurs elsewhere in the document
//!   (`locator_mismatch`), its node or page has no text (`locator_unknown`),
//!   or only a close paraphrase was found (`paraphrase_suspected`).
//! - `not_found`; `not_checkable` when there is no quote, the locator is
//!   external, or the cited file was not captured (`source_not_captured`) or
//!   is binary (`source_not_text`). A quote missing from the
//!   document is external when its evidence also names a URL or DOI, because
//!   `findings-v1` has no URL field and its evidence can only say so in the
//!   description.

use super::fold::{fold, tokens, Fold};
use crate::document_bundle::DocumentBundle;
use crate::models::{FindingEvidence, NamedRunProduct, RunProducts};
use serde::Serialize;
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap};

pub const VERIFIER_VERSION: &str = "evidence-verify-4";
pub const PRODUCT_KEY: &str = "evidence_verification";

pub const VERIFIED: &str = "verified";
pub const VERIFIED_NORMALIZED: &str = "verified_with_normalization";
pub const PARTIAL: &str = "partially_verified";
pub const NOT_FOUND: &str = "not_found";
pub const NOT_CHECKABLE: &str = "not_checkable";
const UNVERIFIED: &str = "unverified";

const MAX_QUOTE_CHARS: usize = 1_000;
const MAX_EVIDENCE_ITEMS: usize = 2_000;
const MAX_DOCUMENT_BYTES: usize = 8 * 1024 * 1024;
/// Largest captured source file read for verification.
pub const MAX_SOURCE_BYTES: u64 = 2 * 1024 * 1024;
const MIN_SEGMENT_CHARS: usize = 12;
const MIN_OVERLAP_TOKENS: usize = 6;
const OVERLAP_THRESHOLD: f64 = 0.8;
/// Neighboring nodes searched with a cited node, for quotes that cross a
/// paragraph or line-block boundary.
const NODE_SPILL: usize = 2;
const LINE_SLACK: u32 = 3;

#[derive(Clone, Copy)]
struct Piece<'a> {
    node_id: &'a str,
    kind: &'a str,
    page: Option<u32>,
    text: &'a str,
}

/// Largest gap of folded text allowed between consecutive ellipsis segments,
/// so phrases stitched from distant sections do not verify.
const MAX_ELLIPSIS_GAP_BYTES: usize = 1_500;
/// Occurrences of one quote examined when looking for one at its cited line.
const MAX_OCCURRENCES: usize = 10_000;
/// Position of the typographic level in `modes()`, used for paraphrase overlap.
const TYPOGRAPHIC: usize = 1;
/// Captured source files kept folded at once while verifying one run.
const MAX_CACHED_SOURCES: usize = 8;

/// Pieces folded at one level and joined by single spaces. `starts[i]` is
/// where piece `i` begins, so a match is attributed without a per-byte map.
/// A piece's folded-to-original map is built the first time a match lands
/// in it and then reused, as are the text's word byte ranges.
struct Scope {
    text: String,
    starts: Vec<usize>,
    mode: Fold,
    maps: Vec<OnceCell<Vec<usize>>>,
    words: OnceCell<Vec<(usize, usize)>>,
}

impl Scope {
    fn new(pieces: &[Piece<'_>], mode: Fold) -> Self {
        let mut text = String::new();
        let mut starts = Vec::with_capacity(pieces.len());
        for piece in pieces {
            if !text.is_empty() {
                text.push(' ');
            }
            starts.push(text.len());
            text.push_str(&fold(piece.text, mode).text);
        }
        Self {
            text,
            starts,
            mode,
            maps: pieces.iter().map(|_| OnceCell::new()).collect(),
            words: OnceCell::new(),
        }
    }

    fn piece_at(&self, offset: usize) -> usize {
        self.starts
            .partition_point(|start| *start <= offset)
            .saturating_sub(1)
    }

    fn map(&self, pieces: &[Piece<'_>], index: usize) -> &[usize] {
        self.maps[index].get_or_init(|| fold(pieces[index].text, self.mode).map)
    }

    /// The byte range of each of `tokens(&self.text)`, in order.
    fn words(&self) -> &[(usize, usize)] {
        self.words.get_or_init(|| {
            tokens(&self.text)
                .into_iter()
                .map(|(start, word)| (start, start + word.len()))
                .collect()
        })
    }
}

/// Unbuilt scopes, one per folding level in `modes()` order.
fn lazy_scopes(count: usize) -> Vec<OnceCell<Scope>> {
    (0..count).map(|_| OnceCell::new()).collect()
}

/// A captured source file, folded on first use and shared by every evidence
/// item that cites it.
struct SourceText {
    text: String,
    /// Byte offsets of each line feed, for line numbers by binary search.
    newlines: Vec<usize>,
    binary: bool,
    /// One per level of `modes(true)`; `modes(false)` is a prefix of it.
    scopes: Vec<OnceCell<Scope>>,
}

impl SourceText {
    fn new(text: String) -> Self {
        Self {
            newlines: text.match_indices('\n').map(|(at, _)| at).collect(),
            binary: text.contains('\0'),
            scopes: lazy_scopes(modes(true).len()),
            text,
        }
    }

    fn line_of(&self, offset: usize) -> u32 {
        self.newlines.partition_point(|at| *at < offset) as u32 + 1
    }
}

/// Reads each cited source file once per run, keeping a few folded at a time.
struct Sources<'r> {
    read: &'r mut dyn FnMut(&str) -> Option<String>,
    cache: HashMap<String, Option<SourceText>>,
}

impl<'r> Sources<'r> {
    fn new(read: &'r mut dyn FnMut(&str) -> Option<String>) -> Self {
        Self {
            read,
            cache: HashMap::new(),
        }
    }

    fn get(&mut self, path: &str) -> Option<&SourceText> {
        if !self.cache.contains_key(path) {
            if self.cache.len() >= MAX_CACHED_SOURCES {
                self.cache.clear();
            }
            let text = (self.read)(path).map(SourceText::new);
            self.cache.insert(path.to_string(), text);
        }
        self.cache.get(path).and_then(Option::as_ref)
    }
}

fn is_blank(value: &&str) -> bool {
    value.is_empty()
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MatchLocation {
    /// `node`, `page`, `document`, or `source`.
    pub scope: &'static str,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub node_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub end_node_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// UTF-8 byte range: `start` in the first node's text (or the source file),
    /// `end` in the last node's text.
    pub start: usize,
    pub end: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Outcome {
    pub status: &'static str,
    /// `exact`, `normalized`, `latex_markup`, `ellipsis`, or `overlap`.
    #[serde(skip_serializing_if = "is_blank")]
    pub method: &'static str,
    #[serde(skip_serializing_if = "is_blank")]
    pub reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<MatchLocation>,
}

impl Outcome {
    fn plain(status: &'static str, reason: &'static str) -> Self {
        Self {
            status,
            method: "",
            reason,
            matched: None,
        }
    }
}

type Mode = (Fold, &'static str, &'static str);

fn modes(latex: bool) -> Vec<Mode> {
    let mut modes = vec![
        (Fold::Whitespace, VERIFIED, "exact"),
        (Fold::Typographic, VERIFIED_NORMALIZED, "normalized"),
    ];
    if latex {
        modes.push((Fold::Latex, VERIFIED_NORMALIZED, "latex_markup"));
    }
    modes
}

/// Document text available to the verifier, folded once per run.
pub struct DocumentIndex<'a> {
    pieces: Vec<Piece<'a>>,
    node_positions: HashMap<&'a str, usize>,
    latex: bool,
    too_large: bool,
    /// Whole-document scopes in `modes()` order, folded on first use.
    document: Vec<OnceCell<Scope>>,
}

impl<'a> DocumentIndex<'a> {
    pub fn from_bundle(bundle: &'a DocumentBundle) -> Self {
        let mut nodes: Vec<_> = bundle
            .nodes
            .iter()
            .filter(|node| !node.text.trim().is_empty())
            .collect();
        nodes.sort_by_key(|node| node.order);
        let pieces = nodes
            .iter()
            .map(|node| Piece {
                node_id: node.id.as_str(),
                kind: node.kind.as_str(),
                page: node.page,
                text: node.text.as_str(),
            })
            .collect();
        Self::new(pieces, bundle.source_kind == "latex")
    }

    /// Fallback for runs without a DocumentBundle: one unlocated piece.
    pub fn from_text(text: &'a str, latex: bool) -> Self {
        Self::new(
            vec![Piece {
                node_id: "",
                kind: "",
                page: None,
                text,
            }],
            latex,
        )
    }

    fn new(pieces: Vec<Piece<'a>>, latex: bool) -> Self {
        let bytes: usize = pieces.iter().map(|piece| piece.text.len()).sum();
        let too_large = bytes > MAX_DOCUMENT_BYTES;
        let node_positions = pieces
            .iter()
            .enumerate()
            .filter(|(_, piece)| !piece.node_id.is_empty())
            .map(|(index, piece)| (piece.node_id, index))
            .collect();
        let document = lazy_scopes(modes(latex).len());
        Self {
            pieces,
            node_positions,
            latex,
            too_large,
            document,
        }
    }

    fn page_pieces(&self, page: u32) -> Vec<Piece<'a>> {
        self.pieces
            .iter()
            .filter(|piece| piece.page == Some(page))
            .copied()
            .collect()
    }

    /// The running text of a page and of the pages beside it, for a quote
    /// that crosses a page break. What is printed between its halves, such as
    /// a footnote or a page number, is left out.
    fn page_turns(&self, page: u32) -> Vec<Piece<'a>> {
        let beside = page.saturating_sub(1)..=page.saturating_add(1);
        let near = || {
            self.pieces
                .iter()
                .filter(|piece| piece.page.is_some_and(|page| beside.contains(&page)))
        };
        // Such a page is one piece, with its headings and captions repeated.
        let whole: Vec<Option<u32>> = near()
            .filter(|piece| piece.kind == WHOLE_PAGE)
            .map(|piece| piece.page)
            .collect();
        near()
            .filter(|piece| {
                if whole.contains(&piece.page) {
                    piece.kind == WHOLE_PAGE
                } else {
                    !BESIDE_TEXT.contains(&piece.kind)
                }
            })
            .map(|piece| Piece {
                text: without_page_number(piece.text),
                ..*piece
            })
            .collect()
    }

    /// Whether a match starts or ends on `page`.
    fn touches(&self, matched: &MatchLocation, page: u32) -> bool {
        matched.page == Some(page)
            || self
                .node_positions
                .get(matched.end_node_id.as_str())
                .is_some_and(|position| self.pieces[*position].page == Some(page))
    }
}

/// The kind of a node that holds all of a page's text.
const WHOLE_PAGE: &str = "page_text";
/// Kinds of nodes printed beside the running text.
const BESIDE_TEXT: [&str; 7] = [
    "footnote",
    "possible_footnote",
    "page_header",
    "page_footer",
    "caption",
    "figure",
    "table",
];

/// A page's text up to the page number printed under it.
fn without_page_number(text: &str) -> &str {
    let text = text.trim_end();
    match text.rsplit_once('\n') {
        Some((above, last))
            if last.trim().len() <= 4 && last.trim().bytes().all(|b| b.is_ascii_digit()) =>
        {
            above
        }
        _ => text,
    }
}

const ELLIPSES: [&str; 4] = ["[...]", "[\u{2026}]", "...", "\u{2026}"];

/// Quote text without wrapping quotation marks, surrounding whitespace, or
/// leading and trailing ellipses. The flag reports whether an ellipsis was
/// removed.
fn trimmed_quote(quote: &str) -> (&str, bool) {
    let mut rest = quote;
    let mut elided = false;
    loop {
        let before = rest.len();
        rest = rest.trim().trim_matches(|c: char| {
            matches!(
                c,
                '"' | '\''
                    | '\u{201c}'
                    | '\u{201d}'
                    | '\u{2018}'
                    | '\u{2019}'
                    | '\u{ab}'
                    | '\u{bb}'
            )
        });
        for marker in ELLIPSES {
            if let Some(stripped) = rest.strip_prefix(marker) {
                rest = stripped;
                elided = true;
            }
            if let Some(stripped) = rest.strip_suffix(marker) {
                rest = stripped;
                elided = true;
            }
        }
        if rest.len() == before {
            return (rest, elided);
        }
    }
}

/// A quote that matched only after a leading or trailing ellipsis was removed
/// is a normalized match, like one matched as ellipsis segments.
fn mark_elided(mut outcome: Outcome, elided: bool) -> Outcome {
    if elided && matches!(outcome.method, "exact" | "normalized" | "latex_markup") {
        outcome.method = "ellipsis";
        if outcome.status == VERIFIED {
            outcome.status = VERIFIED_NORMALIZED;
        }
    }
    outcome
}

/// The segments a reviewer kept verbatim around ellipses.
fn ellipsis_segments(quote: &str) -> Vec<&str> {
    let mut parts = vec![quote];
    for marker in ELLIPSES {
        parts = parts
            .into_iter()
            .flat_map(|part| part.split(marker))
            .collect();
    }
    parts
        .into_iter()
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect()
}

/// Every occurrence of the folded quote in document order or, when it does
/// not occur whole, every run of its ellipsis segments in order with at most
/// `MAX_ELLIPSIS_GAP_BYTES` between consecutive segments.
fn find_folded<'h>(
    haystack: &'h str,
    needle: &'h str,
    segments: &'h [String],
) -> Box<dyn Iterator<Item = (usize, usize, bool)> + 'h> {
    if needle.is_empty() {
        return Box::new(std::iter::empty());
    }
    let mut whole = haystack
        .match_indices(needle)
        .map(move |(start, _)| (start, start + needle.len(), false))
        .peekable();
    if whole.peek().is_some() {
        return Box::new(whole);
    }
    if segments.len() < 2
        || segments
            .iter()
            .any(|segment| segment.chars().count() < MIN_SEGMENT_CHARS)
    {
        return Box::new(std::iter::empty());
    }
    Box::new(
        haystack
            .match_indices(segments[0].as_str())
            .filter_map(move |(first, _)| {
                let mut cursor = first + segments[0].len();
                for segment in &segments[1..] {
                    let limit = haystack
                        .floor_char_boundary(cursor + MAX_ELLIPSIS_GAP_BYTES + segment.len());
                    cursor += haystack[cursor..limit].find(segment.as_str())? + segment.len();
                }
                Some((first, cursor, true))
            }),
    )
}

/// Original byte offset of the character behind folded byte `at` (start) or
/// just after the character behind folded byte `at - 1` (end).
fn original_offset(piece: &str, map: &[usize], at: usize, end: bool) -> usize {
    if end {
        if at == 0 {
            return 0;
        }
        return map
            .get(at.min(map.len()).saturating_sub(1))
            .map(|offset| {
                offset
                    + piece[*offset..]
                        .chars()
                        .next()
                        .map(char::len_utf8)
                        .unwrap_or(0)
            })
            .unwrap_or(piece.len());
    }
    map.get(at).copied().unwrap_or(piece.len())
}

fn locate(
    pieces: &[Piece<'_>],
    scope: &Scope,
    (start, end): (usize, usize),
    label: &'static str,
) -> MatchLocation {
    let first = scope.piece_at(start);
    let last = scope.piece_at(end.saturating_sub(1)).max(first);
    let start_offset = original_offset(
        pieces[first].text,
        scope.map(pieces, first),
        start - scope.starts[first],
        false,
    );
    let end_offset = original_offset(
        pieces[last].text,
        scope.map(pieces, last),
        end - scope.starts[last],
        true,
    );
    MatchLocation {
        scope: label,
        node_id: pieces[first].node_id.to_string(),
        end_node_id: if first == last {
            String::new()
        } else {
            pieces[last].node_id.to_string()
        },
        page: pieces[first].page,
        start: start_offset,
        end: if first == last {
            end_offset.max(start_offset)
        } else {
            end_offset
        },
        line: None,
    }
}

/// The scope of `pieces` at level `index` of `modes`, folded on first use.
fn scope_at<'s>(
    scopes: &'s [OnceCell<Scope>],
    pieces: &[Piece<'_>],
    modes: &[Mode],
    index: usize,
) -> &'s Scope {
    scopes[index].get_or_init(|| Scope::new(pieces, modes[index].0))
}

/// Searches pieces at each folding level, cheapest first. `scopes` holds the
/// pieces' scopes in the same order as `modes`. Prefer a match at the
/// requested location even when it takes more normalization to find it.
fn search(
    pieces: &[Piece<'_>],
    modes: &[Mode],
    scopes: &[OnceCell<Scope>],
    quote: &str,
    label: &'static str,
    accept: Option<&dyn Fn(&MatchLocation) -> bool>,
) -> Option<Outcome> {
    let raw_segments = ellipsis_segments(quote);
    let mut first = None;
    for (index, (mode, status, method)) in modes.iter().enumerate() {
        let needle = fold(quote, *mode).text;
        let segments: Vec<String> = raw_segments
            .iter()
            .map(|segment| fold(segment, *mode).text)
            .collect();
        let scope = scope_at(scopes, pieces, modes, index);
        for (start, end, by_segments) in
            find_folded(&scope.text, &needle, &segments).take(MAX_OCCURRENCES)
        {
            let outcome = Outcome {
                status: if by_segments {
                    VERIFIED_NORMALIZED
                } else {
                    status
                },
                method: if by_segments { "ellipsis" } else { method },
                reason: "",
                matched: Some(locate(pieces, scope, (start, end), label)),
            };
            if accept.is_none_or(|accept| outcome.matched.as_ref().is_some_and(accept)) {
                return Some(outcome);
            }
            first.get_or_insert(outcome);
        }
    }
    first
}

/// The best window of scope words sharing at least 80% of the quote's words.
/// `scope` is the pieces' typographic scope.
fn overlap(
    pieces: &[Piece<'_>],
    scope: &Scope,
    quote: &str,
    label: &'static str,
) -> Option<Outcome> {
    let folded_quote = fold(quote, Fold::Typographic).text;
    let wanted_tokens = tokens(&folded_quote);
    let width = wanted_tokens.len();
    if width < MIN_OVERLAP_TOKENS {
        return None;
    }
    let words = scope.words();
    if words.len() < width {
        return None;
    }
    let word = |index: usize| &scope.text[words[index].0..words[index].1];
    let mut wanted: HashMap<&str, i64> = HashMap::new();
    for (_, token) in &wanted_tokens {
        *wanted.entry(token).or_default() += 1;
    }
    let mut window: HashMap<&str, i64> = HashMap::new();
    let mut shared = 0i64;
    let mut best = (0i64, 0usize);
    for index in 0..words.len() {
        let entering = word(index);
        let count = window.entry(entering).or_default();
        *count += 1;
        if *count <= wanted.get(entering).copied().unwrap_or(0) {
            shared += 1;
        }
        if index >= width {
            let leaving = word(index - width);
            let count = window.entry(leaving).or_default();
            if *count <= wanted.get(leaving).copied().unwrap_or(0) {
                shared -= 1;
            }
            *count -= 1;
        }
        if index + 1 >= width && shared > best.0 {
            best = (shared, index + 1 - width);
        }
    }
    if (best.0 as f64) < OVERLAP_THRESHOLD * width as f64 {
        return None;
    }
    let start = words[best.1].0;
    let last_end = words[best.1 + width - 1].1;
    Some(Outcome {
        status: PARTIAL,
        method: "overlap",
        reason: "paraphrase_suspected",
        matched: Some(locate(pieces, scope, (start, last_end), label)),
    })
}

fn verify_document(index: &DocumentIndex<'_>, evidence: &FindingEvidence, quote: &str) -> Outcome {
    if index.too_large {
        return Outcome::plain(NOT_CHECKABLE, "document_too_large");
    }
    let mut modes = modes(index.latex);
    let node = index.node_positions.get(evidence.node_id.as_str()).copied();
    let page = evidence
        .page
        .filter(|page| index.pieces.iter().any(|p| p.page == Some(*page)));
    let unknown = (!evidence.node_id.is_empty() && node.is_none()) || page != evidence.page;
    // Neighbors supply the rest of a passage across a break. They cannot
    // vouch for a passage found entirely outside either stated location.
    let touches = |matched: &MatchLocation| {
        let touches_node = node.is_none_or(|position| {
            matched.node_id == evidence.node_id
                || matched.end_node_id == evidence.node_id
                || index
                    .node_positions
                    .get(matched.node_id.as_str())
                    .is_some_and(|start| *start < position)
                    && index
                        .node_positions
                        .get(matched.end_node_id.as_str())
                        .is_some_and(|end| position < *end)
        });
        touches_node && page.is_none_or(|page| index.touches(matched, page))
    };
    let check_locator = |mut outcome: Outcome| {
        if unknown {
            outcome.status = PARTIAL;
            outcome.reason = "locator_unknown";
        } else if !outcome.matched.as_ref().is_some_and(touches) {
            outcome.status = PARTIAL;
            outcome.reason = "locator_mismatch";
        }
        outcome
    };
    let cited: Option<(Vec<Piece<'_>>, &'static str)> = if let Some(position) = node {
        let start = position.saturating_sub(NODE_SPILL);
        let end = (position + 1 + NODE_SPILL).min(index.pieces.len());
        Some((index.pieces[start..end].to_vec(), "node"))
    } else {
        page.map(|page| (index.page_pieces(page), "page"))
    };

    // Only in the stated page/node, for a multi-word passage. Keep this
    // more permissive comparison out of global and source-file searches.
    let regular = modes.len();
    if !index.latex && quote.split_whitespace().count() >= 6 {
        modes.push((Fold::Extracted, VERIFIED_NORMALIZED, "normalized"));
    }
    let cited_scopes = lazy_scopes(modes.len());
    if let Some((pieces, label)) = &cited {
        if let Some(outcome) = search(pieces, &modes, &cited_scopes, quote, label, Some(&touches)) {
            return check_locator(outcome);
        }
    }
    if let Some(page) = page.filter(|_| node.is_none()) {
        let pieces = index.page_turns(page);
        let scopes = lazy_scopes(modes.len());
        if let Some(outcome) = search(&pieces, &modes, &scopes, quote, "page", Some(&touches))
            .filter(|outcome| outcome.matched.as_ref().is_some_and(touches))
        {
            return check_locator(outcome);
        }
    }
    if let Some(outcome) = search(
        &index.pieces,
        &modes[..regular],
        &index.document,
        quote,
        "document",
        None,
    ) {
        return check_locator(outcome);
    }
    if let Some((pieces, label)) = &cited {
        let scope = scope_at(&cited_scopes, pieces, &modes, TYPOGRAPHIC);
        if let Some(outcome) = overlap(pieces, scope, quote, label) {
            return outcome;
        }
    }
    let scope = scope_at(&index.document, &index.pieces, &modes, TYPOGRAPHIC);
    overlap(&index.pieces, scope, quote, "document")
        .unwrap_or_else(|| Outcome::plain(NOT_FOUND, ""))
}

fn verify_source(
    source: &SourceText,
    path: &str,
    evidence: &FindingEvidence,
    quote: &str,
) -> Outcome {
    let lower = path.to_ascii_lowercase();
    let pieces = [Piece {
        node_id: "",
        kind: "",
        page: None,
        text: &source.text,
    }];
    let modes = modes(lower.ends_with(".tex") || lower.ends_with(".bib"));
    let cited = evidence
        .line_start
        .map(|start| (start, evidence.line_end.unwrap_or(start).max(start)));
    let near = |matched: &MatchLocation| {
        cited.is_none_or(|(start, end)| {
            let line = source.line_of(matched.start);
            line.saturating_add(LINE_SLACK) >= start && line <= end.saturating_add(LINE_SLACK)
        })
    };
    // A line that repeats in the file verifies at whichever occurrence is cited.
    let mut outcome = search(
        &pieces,
        &modes,
        &source.scopes,
        quote,
        "source",
        Some(&near),
    )
    .or_else(|| {
        let scope = scope_at(&source.scopes, &pieces, &modes, TYPOGRAPHIC);
        overlap(&pieces, scope, quote, "source")
    })
    .unwrap_or_else(|| Outcome::plain(NOT_FOUND, ""));
    if let Some(matched) = outcome.matched.as_mut() {
        matched.line = Some(source.line_of(matched.start));
        if !near(matched) && outcome.status != PARTIAL {
            outcome.status = PARTIAL;
            outcome.reason = "locator_mismatch";
        }
    }
    outcome
}

/// Verifies one evidence item. `read_source` returns a captured source file's
/// text by the evidence's run-relative artifact path.
#[cfg(test)]
pub fn verify_evidence(
    index: &DocumentIndex<'_>,
    evidence: &FindingEvidence,
    read_source: &mut dyn FnMut(&str) -> Option<String>,
) -> Outcome {
    verify_item(index, evidence, &mut Sources::new(read_source))
}

fn verify_item(
    index: &DocumentIndex<'_>,
    evidence: &FindingEvidence,
    sources: &mut Sources<'_>,
) -> Outcome {
    let (quote, elided) = trimmed_quote(&evidence.quote);
    if quote.is_empty() {
        return Outcome::plain(NOT_CHECKABLE, "no_quote");
    }
    if quote.chars().count() > MAX_QUOTE_CHARS {
        return Outcome::plain(NOT_CHECKABLE, "quote_too_long");
    }
    let kind = evidence.evidence_type.as_str();
    if kind == "source" || !evidence.source_path.is_empty() {
        if evidence.artifact_path.is_empty() {
            return Outcome::plain(NOT_CHECKABLE, "source_not_captured");
        }
        return match sources.get(&evidence.artifact_path) {
            Some(source) if source.binary => Outcome::plain(NOT_CHECKABLE, "source_not_text"),
            Some(source) => mark_elided(
                verify_source(source, &evidence.source_path, evidence, quote),
                elided,
            ),
            None => Outcome::plain(NOT_CHECKABLE, "source_not_captured"),
        };
    }
    let located = evidence.page.is_some() || !evidence.node_id.is_empty();
    let external = !evidence.url.is_empty()
        || !evidence.doi.is_empty()
        || !evidence.query_id.is_empty()
        || !evidence.call_id.is_empty();
    if matches!(kind, "external" | "call") || (external && !located) {
        return Outcome::plain(NOT_CHECKABLE, "external_locator");
    }
    let outcome = mark_elided(verify_document(index, evidence, quote), elided);
    if outcome.status == NOT_FOUND && (external || names_outside_source(&evidence.description)) {
        return Outcome::plain(NOT_CHECKABLE, "external_locator");
    }
    outcome
}

fn names_outside_source(description: &str) -> bool {
    let description = description.to_ascii_lowercase();
    ["http://", "https://", "doi.org/", "doi:"]
        .iter()
        .any(|marker| description.contains(marker))
}

#[derive(Serialize)]
struct Record {
    finding_id: String,
    evidence_index: usize,
    #[serde(flatten)]
    outcome: Outcome,
}

/// Sets every finding evidence item's host status and adds the
/// `evidence_verification` product. Statuses a model claimed are overwritten.
pub fn verify_products(
    products: &mut RunProducts,
    index: &DocumentIndex<'_>,
    bundle_id: &str,
    read_source: &mut dyn FnMut(&str) -> Option<String>,
) {
    let Some(findings) = products.findings.as_mut() else {
        return;
    };
    let mut sources = Sources::new(read_source);
    let mut records = Vec::new();
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let mut checked = 0usize;
    for finding in &mut findings.findings {
        for (evidence_index, evidence) in finding.evidence.iter_mut().enumerate() {
            if checked >= MAX_EVIDENCE_ITEMS {
                evidence.verification_status = UNVERIFIED.to_string();
                *counts.entry("skipped_at_limit").or_default() += 1;
                continue;
            }
            checked += 1;
            let outcome = verify_item(index, evidence, &mut sources);
            evidence.verification_status = outcome.status.to_string();
            *counts.entry(outcome.status).or_default() += 1;
            records.push(Record {
                finding_id: finding.id.clone(),
                evidence_index,
                outcome,
            });
        }
    }
    let source_step_id = findings.source_step_id.clone();
    let content = serde_json::json!({
        "schema_version": 1,
        "verifier": VERIFIER_VERSION,
        "bundle_id": bundle_id,
        "source_step_id": source_step_id,
        "counts": counts,
        "limits": {"max_evidence_items": MAX_EVIDENCE_ITEMS, "max_quote_chars": MAX_QUOTE_CHARS},
        "meaning": "A verified quote exists where it is cited. Verification does not assess whether a finding is correct.",
        "items": records,
    });
    products.named.retain(|product| product.key != PRODUCT_KEY);
    products.named.push(NamedRunProduct {
        key: PRODUCT_KEY.to_string(),
        source_step_id,
        media_type: "application/json".to_string(),
        viewer: "json".to_string(),
        export_policy: String::new(),
        sensitivity: String::new(),
        content,
    });
}

/// Reads a captured source file by its run-relative path. Only regular files
/// inside the run directory are read; links, special files, and oversized
/// files are treated as not captured. Files that are not UTF-8 are read as
/// Latin-1, as the reference check reads them, so their quotes still verify.
fn read_captured(run_dir: &std::path::Path, relative: &str) -> Option<String> {
    let relative = std::path::Path::new(relative);
    if relative.is_absolute()
        || relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let root = run_dir.canonicalize().ok()?;
    let path = root.join(relative);
    let metadata = std::fs::symlink_metadata(&path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return None;
    }
    if !path.canonicalize().ok()?.starts_with(&root) {
        return None;
    }
    Some(super::references::decode_bibliography(
        std::fs::read(&path).ok()?,
    ))
}

/// Verifies a finished run's evidence against its DocumentBundle, or its
/// extracted text when no bundle exists. Called before the quality ledger is
/// built so verified evidence is counted.
pub fn verify_run(
    products: &mut RunProducts,
    bundle: Option<&DocumentBundle>,
    extraction: &crate::models::ExtractionResult,
    run_dir: Option<&std::path::Path>,
) {
    if products
        .findings
        .as_ref()
        .is_none_or(|findings| findings.findings.is_empty())
    {
        return;
    }
    let mut read_source = |relative: &str| run_dir.and_then(|dir| read_captured(dir, relative));
    match bundle {
        Some(bundle) => verify_products(
            products,
            &DocumentIndex::from_bundle(bundle),
            &bundle.bundle_id,
            &mut read_source,
        ),
        None => {
            let lower = extraction.source_path.to_ascii_lowercase();
            let latex = extraction.method == "latex" || lower.ends_with(".tex");
            verify_products(
                products,
                &DocumentIndex::from_text(&extraction.text, latex),
                "",
                &mut read_source,
            )
        }
    }
}

#[cfg(test)]
#[path = "quotes_tests.rs"]
mod tests;
