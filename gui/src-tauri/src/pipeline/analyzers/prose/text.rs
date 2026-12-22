//! The prose of a readable text, with byte offsets back into it. Headings,
//! tables, equations, footnotes, and exhibit notes are told apart from
//! running prose; nothing is rewritten.

const PAGE_MARK: &str = "<!-- PAGE ";
/// The heading above the document in the copy the editors read, which opens
/// with an inventory of the document's structure.
const DOCUMENT_START: &str = "## Extracted document\n";

/// The page number of a `<!-- PAGE n -->` line.
fn page_mark(line: &str) -> Option<u32> {
    line.trim()
        .strip_prefix(PAGE_MARK)?
        .strip_suffix("-->")?
        .trim()
        .parse()
        .ok()
}

/// The length of the page mark `text` starts with, if it does.
pub(crate) fn page_mark_length(text: &str) -> Option<usize> {
    let end = text.strip_prefix(PAGE_MARK)?.find("-->")? + PAGE_MARK.len() + 3;
    page_mark(&text[..end]).map(|_| end)
}

/// The page `offset` falls on, from the marks before it.
pub(crate) fn page_at(source: &str, offset: usize) -> Option<u32> {
    let before = source.get(..offset)?;
    let start = before.rfind(PAGE_MARK)?;
    page_mark(source[start..].lines().next()?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Heading {
    pub start: usize,
    pub level: usize,
    /// The heading as printed, without its marks.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Sentence {
    /// Spacing collapsed; otherwise as printed.
    pub text: String,
    pub start: usize,
    pub page: Option<u32>,
    /// From a table's or figure's note, which has to stand on its own.
    pub note: bool,
    pub paragraph: usize,
}

#[derive(Debug, Default)]
pub(super) struct Document {
    /// Where the document itself starts and ends in the text.
    pub start: usize,
    pub end: usize,
    pub headings: Vec<Heading>,
    pub sentences: Vec<Sentence>,
    /// Where each figure, table, or exhibit caption starts.
    pub exhibits: Vec<usize>,
}

impl Document {
    pub fn prose(&self) -> impl Iterator<Item = &Sentence> {
        self.sentences.iter().filter(|sentence| !sentence.note)
    }

    /// Words of running prose from `start` to `end`.
    pub fn words(&self, start: usize, end: usize) -> usize {
        self.prose()
            .filter(|sentence| (start..end).contains(&sentence.start))
            .map(|sentence| sentence.text.split_whitespace().count())
            .sum()
    }

    pub fn read(source: &str) -> Self {
        Reader::default().read(source)
    }
}

/// Part of a paragraph as joined text: where it starts there and in the source.
struct Chunk {
    at: usize,
    source: usize,
    page: Option<u32>,
}

#[derive(Default)]
struct Paragraph {
    text: String,
    chunks: Vec<Chunk>,
}

impl Paragraph {
    fn push(&mut self, line: &str, source: usize, page: Option<u32>) {
        if !self.text.is_empty() {
            self.text.push(' ');
        }
        self.chunks.push(Chunk {
            at: self.text.len(),
            source,
            page,
        });
        self.text.push_str(line);
    }

    fn locate(&self, at: usize) -> (usize, Option<u32>) {
        let index = self.chunks.partition_point(|chunk| chunk.at <= at);
        let chunk = &self.chunks[index.saturating_sub(1)];
        (chunk.source + (at - chunk.at), chunk.page)
    }
}

#[derive(PartialEq, Eq)]
enum Kind {
    Prose,
    Note,
    Exhibit,
    Other,
}

fn kind(paragraph: &str) -> Kind {
    const OTHER: [&str; 11] = [
        "#", "|", "<", "$$", "```", "\\", "%", "$ ^{", "$^{", "- ", "* ",
    ];
    const NOTES: [&str; 4] = ["note:", "notes:", "source:", "sources:"];
    if paragraph.starts_with("![") || paragraph.starts_with("<table") {
        return Kind::Exhibit;
    }
    let lower: String = paragraph
        .chars()
        .take(16)
        .collect::<String>()
        .to_lowercase();
    if NOTES.iter().any(|mark| lower.starts_with(mark)) {
        return Kind::Note;
    }
    // "Figure 3. Sales" and "Table A2: Counts" are captions; "Figure 3 shows"
    // is prose.
    let mut words = paragraph.split_whitespace();
    if matches!(
        words.next().map(str::to_lowercase).as_deref(),
        Some("figure" | "table" | "exhibit")
    ) && words
        .next()
        .is_some_and(|number| number.ends_with(['.', ':']))
    {
        return Kind::Exhibit;
    }
    if lower.starts_with("panel ") || OTHER.iter().any(|mark| paragraph.starts_with(mark)) {
        return Kind::Other;
    }
    Kind::Prose
}

fn ends_sentence(text: &str) -> bool {
    text.trim_end_matches(['"', '”', '’', ')', '*'])
        .ends_with(['.', '!', '?', ':'])
}

/// A Markdown or LaTeX heading on one line.
fn heading(line: &str, start: usize) -> Option<Heading> {
    let trimmed = line.trim();
    if let Some(rest) = trimmed.strip_prefix('#') {
        let level = 1 + rest.len() - rest.trim_start_matches('#').len();
        let text = rest.trim_start_matches('#').trim();
        return (level <= 6 && !text.is_empty()).then(|| Heading {
            start,
            level,
            text: text.to_string(),
        });
    }
    if trimmed == "\\appendix" {
        return Some(Heading {
            start,
            level: 1,
            text: "Appendix".into(),
        });
    }
    let (level, rest) = [
        ("\\section", 1),
        ("\\subsection", 2),
        ("\\subsubsection", 3),
    ]
    .iter()
    .find_map(|(command, level)| Some((*level, trimmed.strip_prefix(command)?)))?;
    let rest = rest.strip_prefix('*').unwrap_or(rest).strip_prefix('{')?;
    let end = rest.find('}')?;
    Some(Heading {
        start,
        level,
        text: rest[..end].trim().to_string(),
    })
}

fn is_reference_list(heading: &str) -> bool {
    let name = heading
        .trim_matches(|c: char| !c.is_alphabetic())
        .to_lowercase();
    ["references", "bibliography", "works cited"].contains(&name.as_str())
}

/// Sentence starts and ends in `text`. A stop counts only before a capital or
/// an opening quotation, so "e.g. wages" and "? and ?" stay in one sentence.
fn boundaries(text: &str) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    let mut start = 0;
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    for (index, (at, character)) in characters.iter().enumerate() {
        if !matches!(character, '.' | '!' | '?') || *at < start {
            continue;
        }
        let mut next = index + 1;
        while characters
            .get(next)
            .is_some_and(|(_, c)| matches!(c, '"' | '”' | '’' | ')'))
        {
            next += 1;
        }
        let end = characters.get(next).map_or(text.len(), |(at, _)| *at);
        let rest = text[end..].trim_start();
        let boundary = rest.is_empty()
            || (rest.len() < text[end..].len()
                && rest.starts_with(|c: char| c.is_uppercase() || matches!(c, '"' | '“' | '$')));
        if boundary {
            result.push((start, end));
            start = text.len() - rest.len();
        }
    }
    result
}

#[derive(Default)]
struct Reader {
    document: Document,
    page: Option<u32>,
    /// Prose that a page break cut mid-sentence.
    open: Option<Paragraph>,
    /// A page break came after the open paragraph.
    crossed: bool,
    in_table: bool,
    /// Under the reference list's heading, where nothing is prose.
    in_references: bool,
    paragraphs: usize,
}

impl Reader {
    fn sentences(&mut self, paragraph: &Paragraph, note: bool) {
        self.paragraphs += 1;
        for (mut start, end) in boundaries(&paragraph.text) {
            // A footnote's mark belongs to the sentence before it.
            if let Some(rest) = paragraph.text[start..end].strip_prefix("$ ^{") {
                if let Some(mark) = rest.find("$ ") {
                    start = end - rest.len() + mark + 2;
                }
            }
            let (source, page) = paragraph.locate(start);
            self.document.sentences.push(Sentence {
                text: paragraph.text[start..end].trim().to_string(),
                start: source,
                page,
                note,
                paragraph: self.paragraphs,
            });
        }
    }

    fn close(&mut self) {
        if let Some(paragraph) = self.open.take() {
            self.sentences(&paragraph, false);
        }
    }

    fn finish(&mut self, paragraph: Paragraph) {
        if paragraph.text.is_empty() {
            return;
        }
        let table = self.in_table || paragraph.text.contains("<table");
        self.in_table = table && !paragraph.text.contains("</table>");
        let first = paragraph.chunks[0].source;
        match kind(&paragraph.text) {
            Kind::Exhibit => self.document.exhibits.push(first),
            _ if table || self.in_references => {}
            Kind::Note => self.sentences(&paragraph, true),
            Kind::Prose => {
                if self.crossed {
                    if let Some(open) = &mut self.open {
                        // The page's first prose carries the sentence on.
                        for chunk in &paragraph.chunks {
                            let end = paragraph
                                .chunks
                                .iter()
                                .find(|next| next.at > chunk.at)
                                .map_or(paragraph.text.len(), |next| next.at - 1);
                            open.push(&paragraph.text[chunk.at..end], chunk.source, chunk.page);
                        }
                        self.crossed = false;
                        if ends_sentence(&open.text) {
                            self.close();
                        }
                        return;
                    }
                }
                self.close();
                if ends_sentence(&paragraph.text) {
                    self.sentences(&paragraph, false);
                } else {
                    self.open = Some(paragraph);
                    self.crossed = false;
                }
            }
            Kind::Other => {}
        }
    }

    fn read(mut self, source: &str) -> Document {
        // The explanatory line under the start heading is Pipeline's own.
        self.document.start = source.find(DOCUMENT_START).map_or(0, |at| {
            let rest = at + DOCUMENT_START.len();
            source[rest..].trim_start().find('\n').map_or(rest, |line| {
                source.len() - source[rest..].trim_start().len() + line + 1
            })
        });
        self.document.end = source.len();
        let mut paragraph = Paragraph::default();
        let mut offset = self.document.start;
        for line in source[offset..].split_inclusive('\n') {
            let start = offset;
            offset += line.len();
            let trimmed = line.trim();
            let mark = page_mark(trimmed);
            let heading = heading(trimmed, start);
            if mark.is_none() && heading.is_none() && !trimmed.is_empty() {
                let indent = line.len() - line.trim_start().len();
                paragraph.push(trimmed, start + indent, self.page);
                continue;
            }
            self.finish(std::mem::take(&mut paragraph));
            if mark.is_some() {
                self.page = mark;
                self.crossed = true;
            }
            if let Some(heading) = heading {
                self.close();
                self.in_references = is_reference_list(&heading.text);
                self.document.headings.push(heading);
            }
        }
        self.finish(paragraph);
        self.close();
        // An open paragraph is recorded when it closes, after later notes.
        self.document
            .sentences
            .sort_by_key(|sentence| sentence.start);
        self.document
    }
}
