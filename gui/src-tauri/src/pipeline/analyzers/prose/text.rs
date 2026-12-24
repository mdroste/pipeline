//! The prose of a readable text, with byte offsets back into it. Headings,
//! tables, equations, footnotes, and exhibit notes are told apart from
//! running prose; nothing is rewritten. `latex` first finds where a LaTeX
//! file has any.
use super::latex;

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
    /// Sentences of footnotes printed as their own paragraphs. Leads and
    /// repeats look at running prose only.
    pub footnotes: Vec<Sentence>,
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
    /// An item of a list, without its mark.
    item: bool,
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
    Footnote,
    Exhibit,
    Equation,
    Other,
}

fn kind(paragraph: &str) -> Kind {
    const OTHER: [&str; 7] = ["#", "|", "<", "```", "\\", "%", "* "];
    const FOOTNOTE: [&str; 2] = ["$ ^{", "$^{"];
    const NOTES: [&str; 4] = ["note:", "notes:", "source:", "sources:"];
    if paragraph.starts_with("![") || paragraph.starts_with("<table") {
        return Kind::Exhibit;
    }
    if paragraph.starts_with("$$") {
        return Kind::Equation;
    }
    if FOOTNOTE.iter().any(|mark| paragraph.starts_with(mark)) {
        return Kind::Footnote;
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

/// Where the document's own text starts in the view of it that steps read.
/// Pipeline's description of the document comes before, with a line of its own
/// under the heading.
pub(super) fn start(source: &str) -> usize {
    source.find(DOCUMENT_START).map_or(0, |at| {
        let rest = at + DOCUMENT_START.len();
        source[rest..].trim_start().find('\n').map_or(rest, |line| {
            source.len() - source[rest..].trim_start().len() + line + 1
        })
    })
}

/// The words of a list item after its mark, or `None` for any other line.
/// `beside` has the lines of text above and below it.
fn item<'a>(line: &'a str, beside: [&str; 2]) -> Option<&'a str> {
    // One "* " alone marks an author or a significance level.
    let listed = |mark: &str| {
        !matches!(mark, "* " | "+ ") || beside.iter().any(|line| line.starts_with(mark))
    };
    ["- ", "• ", "* ", "+ "]
        .into_iter()
        .find_map(|mark| line.strip_prefix(mark).filter(|_| listed(mark)))
        .map(str::trim_start)
}

/// The lines of `source` that are fenced code, fences included. A fence that
/// nothing closes is no code.
fn fenced(source: &str) -> std::collections::HashSet<usize> {
    let mut found = std::collections::HashSet::new();
    let mut open: Option<(usize, (u8, usize))> = None;
    for (index, line) in source.lines().enumerate() {
        let Some(fence) = crate::output::fence_marker(line) else {
            continue;
        };
        match open {
            None => open = Some((index, fence)),
            Some((start, (mark, count))) if fence.0 == mark && fence.1 >= count => {
                found.extend(start..=index);
                open = None;
            }
            Some(_) => {}
        }
    }
    found
}

/// A Markdown heading on one line.
fn heading(line: &str, start: usize) -> Option<Heading> {
    let rest = line.trim().strip_prefix('#')?;
    let level = 1 + rest.len() - rest.trim_start_matches('#').len();
    let text = rest.trim_start_matches('#').trim();
    (level <= 6 && !text.is_empty()).then(|| Heading {
        start,
        level,
        text: text.to_string(),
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
/// `whole` keeps words after the last stop, which are otherwise a fragment.
fn boundaries(text: &str, latex: bool, whole: bool) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    // A footnote within a sentence has stops of its own.
    let notes = if latex {
        latex::footnotes(text)
    } else {
        Vec::new()
    };
    let mut start = 0;
    let characters: Vec<(usize, char)> = text.char_indices().collect();
    for (index, (at, character)) in characters.iter().enumerate() {
        if !matches!(character, '.' | '!' | '?')
            || *at < start
            || notes.iter().any(|(note, _)| note.contains(at))
        {
            continue;
        }
        let mut next = index + 1;
        while characters.get(next).is_some_and(|(_, c)| {
            matches!(c, '"' | '”' | '’' | ')') || (latex && matches!(c, '\'' | '}'))
        }) {
            next += 1;
        }
        let end = characters.get(next).map_or(text.len(), |(at, _)| *at);
        let rest = text[end..].trim_start();
        let boundary = rest.is_empty()
            || (rest.len() < text[end..].len()
                && (rest.starts_with(|c: char| {
                    c.is_uppercase() || matches!(c, '"' | '“' | '$') || (latex && c == '`')
                }) || (latex && opens_sentence(rest) && !abbreviates(&text[start..*at]))));
        if boundary {
            result.push((start, end));
            start = text.len() - rest.len();
        }
    }
    if whole && !text[start..].trim().is_empty() {
        result.push((start, text.len()));
    }
    result
}

/// Whether `rest` opens with a LaTeX command that a sentence can start with.
fn opens_sentence(rest: &str) -> bool {
    [
        "\\cite{",
        "\\cite[",
        "\\citet",
        "\\textcite",
        "\\citeauthor",
        "\\emph{",
        "\\textit{",
        "\\textbf{",
    ]
    .iter()
    .any(|command| rest.starts_with(command))
}

/// Whether a stop after `text` belongs to its last word, as in "see e.g.".
fn abbreviates(text: &str) -> bool {
    let word = text
        .rsplit(|c: char| c.is_whitespace() || matches!(c, '(' | '~'))
        .next()
        .unwrap_or_default();
    ["e.g", "i.e", "al", "cf", "vs"].contains(&word.to_lowercase().as_str())
}

#[derive(Default)]
struct Reader {
    document: Document,
    page: Option<u32>,
    /// Prose that a page break cut mid-sentence.
    open: Option<Paragraph>,
    /// A page break came after the open paragraph.
    crossed: bool,
    /// Nothing but footnotes came after the open paragraph.
    adjacent: bool,
    in_table: bool,
    /// Under the reference list's heading, where nothing is prose.
    in_references: bool,
    /// In a LaTeX file every paragraph is whole: no page breaks cut one.
    latex: bool,
    paragraphs: usize,
}

impl Reader {
    /// `whole` says the paragraph ends here even without a stop.
    fn sentences(&mut self, paragraph: &Paragraph, note: bool, whole: bool) {
        let sentences = self.split(paragraph, note, whole);
        self.document.sentences.extend(sentences);
    }

    fn split(&mut self, paragraph: &Paragraph, note: bool, whole: bool) -> Vec<Sentence> {
        self.paragraphs += 1;
        let mut found = Vec::new();
        // "The problem is:" leads into something that isn't prose.
        let whole = whole || self.latex || paragraph.text.ends_with(':');
        for (mut start, end) in boundaries(&paragraph.text, self.latex, whole) {
            // A footnote's mark belongs to the sentence before it.
            if let Some(rest) = paragraph.text[start..end].strip_prefix("$ ^{") {
                if let Some(mark) = rest.find("$ ") {
                    start = end - rest.len() + mark + 2;
                }
            }
            let (source, page) = paragraph.locate(start);
            found.push(Sentence {
                text: paragraph.text[start..end].trim().to_string(),
                start: source,
                page,
                note,
                paragraph: self.paragraphs,
            });
        }
        found
    }

    fn close(&mut self) {
        if let Some(paragraph) = self.open.take() {
            self.sentences(&paragraph, false, false);
        }
    }

    /// Ends the open paragraph at the equation or list it leads into.
    fn lead_in(&mut self, adjacent: bool) {
        if let Some(paragraph) = self.open.take() {
            self.sentences(&paragraph, false, adjacent);
        }
    }

    fn finish(&mut self, paragraph: Paragraph) {
        if paragraph.text.is_empty() {
            return;
        }
        let table = self.in_table || paragraph.text.contains("<table");
        self.in_table = table && !paragraph.text.contains("</table>");
        let first = paragraph.chunks[0].source;
        let mut kind = kind(&paragraph.text);
        if self.latex && kind == Kind::Other {
            // What isn't prose is blank by now, so a command opens a sentence.
            kind = Kind::Prose;
        }
        let adjacent = self.adjacent;
        if paragraph.item || !matches!(kind, Kind::Prose | Kind::Footnote) {
            self.adjacent = false;
        }
        match kind {
            Kind::Exhibit => self.document.exhibits.push(first),
            _ if table || self.in_references => {}
            _ if paragraph.item => {
                self.lead_in(adjacent);
                self.sentences(&paragraph, false, true);
            }
            Kind::Equation => self.lead_in(adjacent),
            Kind::Note => self.sentences(&paragraph, true, false),
            Kind::Footnote => {
                let sentences = self.split(&paragraph, false, false);
                self.document.footnotes.extend(sentences);
            }
            Kind::Prose => {
                // Some files break every line into its own paragraph.
                let broken =
                    self.adjacent && !paragraph.text.starts_with(|c: char| c.is_uppercase());
                if self.crossed || broken {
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
                // "(s.e." at the end of a broken line is not the end.
                let inside =
                    paragraph.text.matches('(').count() > paragraph.text.matches(')').count();
                if self.latex || (ends_sentence(&paragraph.text) && !inside) {
                    self.sentences(&paragraph, false, false);
                } else {
                    self.open = Some(paragraph);
                    self.crossed = false;
                    self.adjacent = true;
                }
            }
            Kind::Other => {}
        }
    }

    fn read(mut self, source: &str) -> Document {
        self.document.start = start(source);
        self.document.end = source.len();
        let from = self.document.start;
        match latex::read(&source[from..]) {
            None => self.lines(&source[from..], from),
            Some((text, asides)) => {
                self.latex = true;
                self.lines(&text, from);
                for aside in asides {
                    self.aside(&aside.text, from + aside.start, aside.note);
                }
            }
        }
        // An open paragraph is recorded when it closes, after later notes.
        self.document
            .sentences
            .sort_by_key(|sentence| sentence.start);
        self.document
    }

    /// Reads a footnote or an exhibit's note of a LaTeX file.
    fn aside(&mut self, text: &str, mut offset: usize, note: bool) {
        let mut paragraph = Paragraph::default();
        for line in text.split_inclusive('\n').chain(["\n"]) {
            let words = line.trim();
            if !words.is_empty() {
                let indent = line.len() - line.trim_start().len();
                paragraph.push(words, offset + indent, None);
            } else if !paragraph.text.is_empty() {
                let sentences = self.split(&std::mem::take(&mut paragraph), note, true);
                if note {
                    self.document.sentences.extend(sentences);
                } else {
                    self.document.footnotes.extend(sentences);
                }
            }
            offset += line.len();
        }
    }

    /// Reads `source`, which starts at `offset` in the document.
    fn lines(&mut self, source: &str, mut offset: usize) {
        let mut paragraph = Paragraph::default();
        // In LaTeX, marks like these open a quotation.
        let code = if self.latex {
            Default::default()
        } else {
            fenced(source)
        };
        let lines: Vec<&str> = source.lines().map(str::trim).collect();
        for (index, line) in source.split_inclusive('\n').enumerate() {
            let start = offset;
            offset += line.len();
            if code.contains(&index) {
                self.finish(std::mem::take(&mut paragraph));
                continue;
            }
            let mut trimmed = line.trim();
            let mark = page_mark(trimmed);
            let heading = heading(trimmed, start);
            if mark.is_none() && heading.is_none() && !trimmed.is_empty() {
                let mut indent = line.len() - line.trim_start().len();
                let text = !paragraph.text.starts_with(['<', '|', '`']);
                let beside = [
                    lines[..index].iter().rev().find(|line| !line.is_empty()),
                    lines[index + 1..].iter().find(|line| !line.is_empty()),
                ]
                .map(|line| line.copied().unwrap_or_default());
                if let Some(words) = item(trimmed, beside).filter(|_| text && !self.latex) {
                    self.finish(std::mem::take(&mut paragraph));
                    paragraph.item = true;
                    indent += trimmed.len() - words.len();
                    trimmed = words;
                }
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
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_not_prose_and_star_bullets_are() {
        let source = "# Data\n\nWe read the survey as sent.\n\n```python\nimport pandas\n\n# Load data\nframe = pandas.read_csv(path)\n```\n\nThe survey has two parts.\n\n* Wages come from the first part.\n* Hours come from the second part.\n\n## Sample\n\n* Significant at the 10 percent level.\n\nA lone fence hides nothing below.\n\n```\n\nThe rest is read as before.\n";
        let document = Document::read(source);
        let headings: Vec<_> = document.headings.iter().map(|h| h.text.as_str()).collect();
        assert_eq!(headings, ["Data", "Sample"]);
        let sentences: Vec<_> = document.sentences.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(
            sentences,
            [
                "We read the survey as sent.",
                "The survey has two parts.",
                "Wages come from the first part.",
                "Hours come from the second part.",
                "A lone fence hides nothing below.",
                "The rest is read as before.",
            ]
        );
    }
}
