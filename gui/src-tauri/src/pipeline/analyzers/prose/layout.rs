//! Makes a PDF's own text layer readable to the prose reader. That text keeps
//! the printed page: running headers, tables as columns of numbers, and
//! headings that look like any other line. Without this, a plain "References"
//! goes unnoticed and the whole bibliography would be sent and paid for.
//!
//! The result has Markdown headings, one blank line between paragraphs, and
//! the page marks where they were. A line this can't place is left out rather
//! than guessed into a paragraph.

use regex::Regex;
use std::collections::HashMap;
use std::sync::LazyLock;

static NUMBERED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:Appendix\s+)?(?:[A-Z]\d{0,2}|\d{1,2}|[IVX]{1,5})((?:\.\d{1,2}){0,3})\.?\s+\p{Lu}",
    )
    .expect("valid heading pattern")
});
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:abstract|introduction|conclusions?|concluding remarks|discussion|references|bibliography|works cited|acknowledge?ments?|(?:online |internet )?appendix(?:es)?(?:\s+[A-Z])?(?:[.:]\s.*)?|appendices)$")
        .expect("valid heading names")
});
static CAPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:Figure|Table|Exhibit|Panel)\s+[A-Z]{0,2}\.?\d*[A-Za-z]?\s*[.:]")
        .expect("valid caption pattern")
});
static FOOTNOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,3})\s?(\p{Lu}.*)$").expect("valid footnote pattern"));
/// Columns: words set apart by wide gaps.
static GAPS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\S\s{3,}\S").expect("valid gap pattern"));

/// The name of the PDF reading method that gives this text.
pub(crate) const METHOD: &str = "pdftotext";
/// Why a page in columns can't be checked or edited.
pub(crate) const COLUMNS: &str =
    "This PDF prints its text in two columns, and the PDF’s own text layer mixes them up.";

/// The document's own text in the view of it that steps read, without
/// Pipeline's description above it.
pub(crate) fn document(view: &str) -> &str {
    &view[super::text::start(view)..]
}

/// `source` as the prose reader needs it, or `None` when it already is.
/// `method` says how the document was read, which decides what its text holds
/// besides prose.
pub(crate) fn by_method(source: &str, method: &str) -> Option<String> {
    match method {
        METHOD => Some(readable(source)),
        "docx" => Some(crate::document_bundle::docx_text::prose(source)),
        _ => None,
    }
}

struct Line<'a> {
    indent: usize,
    text: &'a str,
    /// Blank lines above it.
    gap: usize,
}

/// A running header or footer looks the same on every page but its number.
fn signature(line: &str) -> String {
    let mut signature = String::new();
    for character in line.trim().chars() {
        if character.is_ascii_digit() {
            if !signature.ends_with('#') {
                signature.push('#');
            }
        } else if !character.is_whitespace() {
            signature.extend(character.to_lowercase());
        }
    }
    signature
}

fn is_page_number(line: &str) -> bool {
    let text = line.trim().trim_matches(['-', '–', '—', ' ']);
    !text.is_empty()
        && text.len() <= 5
        && (text.bytes().all(|b| b.is_ascii_digit())
            || text
                .bytes()
                .all(|b| matches!(b.to_ascii_lowercase(), b'i' | b'v' | b'x')))
}

fn long_words(text: &str) -> usize {
    text.split_whitespace()
        .filter(|word| word.chars().filter(|c| c.is_alphabetic()).count() >= 3)
        .count()
}

/// Rows of a table, axis labels, and equations: columns, or few real words.
fn is_exhibit_line(text: &str) -> bool {
    let columns = GAPS.find_iter(text).count();
    let words = text.split_whitespace().count();
    let digits = text.chars().filter(char::is_ascii_digit).count();
    let letters = text.chars().filter(|c| c.is_alphabetic()).count();
    columns >= 2
        || (columns == 1 && long_words(text) < 6)
        || digits > letters
        || (words >= 3 && long_words(text) * 4 < words)
}

fn heading(text: &str) -> Option<String> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = text.as_str();
    if text.chars().count() > 90 || text.ends_with(['.', ',', ';']) && !NAMED.is_match(text) {
        return None;
    }
    if NAMED.is_match(text.trim_end_matches(['.', ':'])) {
        return Some(format!("# {text}"));
    }
    let depth = NUMBERED.captures(text)?.get(1)?.as_str();
    // "12 Months after the reform, wages" is a sentence that starts a line,
    // and "V F" or "2 K" is a scrap of an equation.
    let words = text.split_whitespace().count();
    if words > 14 || CAPTION.is_match(text) || long_words(text) * 2 < words {
        return None;
    }
    Some(format!(
        "{} {text}",
        "#".repeat(1 + depth.matches('.').count())
    ))
}

/// Follows the paper's own numbering, so that a table row or an axis label
/// that starts with a number isn't taken for a section.
#[derive(Default)]
struct Numbers {
    last: usize,
    roman: Option<bool>,
}

fn roman(number: &str) -> Option<usize> {
    let value = |byte| match byte {
        b'I' => Some(1),
        b'V' => Some(5),
        b'X' => Some(10),
        _ => None,
    };
    let values: Vec<usize> = number.bytes().map(value).collect::<Option<_>>()?;
    let total = values
        .iter()
        .enumerate()
        .fold(0i64, |total, (index, value)| {
            let sign = if values.get(index + 1).is_some_and(|next| next > value) {
                -1
            } else {
                1
            };
            total + sign * *value as i64
        });
    usize::try_from(total).ok().filter(|total| *total > 0)
}

impl Numbers {
    /// Whether `heading`, printed as `line`, comes next. One missed heading is
    /// forgiven.
    fn follows(&mut self, heading: &str, line: &str) -> bool {
        let words = heading.trim_start_matches('#').trim();
        let number = words.split_whitespace().next().unwrap_or_default();
        let mut parts = number.trim_end_matches('.').split('.');
        let top = parts.next().unwrap_or_default();
        let whole = parts.next().is_none();
        let (value, is_roman) = match (top.parse::<usize>(), roman(top)) {
            (Ok(value), _) => (value, false),
            (_, Some(value)) => (value, true),
            _ => {
                // "A Data" is an appendix and "A Simple Model" a phrase; the
                // appendix's letter is set apart or has a stop.
                let letter = top.len() == 1 && top.bytes().all(|b| b.is_ascii_uppercase());
                return !letter
                    || !whole
                    || number.ends_with('.')
                    || line.trim_start()[1..].starts_with("  ");
            }
        };
        if self.roman.is_some_and(|roman| roman != is_roman) {
            return false;
        }
        let next = if whole {
            (self.last + 1..=self.last + 2).contains(&value)
        } else {
            (self.last.max(1)..=self.last + 1).contains(&value)
        };
        if next {
            self.last = value;
            self.roman = Some(is_roman);
        }
        next
    }
}

/// The lines most pages repeat at their top or bottom.
fn running_lines(pages: &[Vec<Line<'_>>]) -> HashMap<String, usize> {
    let mut seen: HashMap<String, usize> = HashMap::new();
    for page in pages {
        let edges: std::collections::HashSet<String> = page
            .iter()
            .take(2)
            .chain(page.iter().rev().take(2))
            .map(|line| signature(line.text))
            .collect();
        for edge in edges {
            *seen.entry(edge).or_default() += 1;
        }
    }
    let often = 3.max(pages.len() / 8);
    seen.retain(|_, count| *count >= often);
    seen
}

fn lines(page: &str) -> Vec<Line<'_>> {
    let mut gap = 0;
    let mut lines = Vec::new();
    for line in page.lines() {
        if line.trim().is_empty() {
            gap += 1;
            continue;
        }
        lines.push(Line {
            indent: line.len() - line.trim_start().len(),
            text: line.trim(),
            gap,
        });
        gap = 0;
    }
    lines
}

/// The value that occurs most, the smaller one on a tie.
fn common(values: impl Iterator<Item = usize>) -> usize {
    let mut counts: HashMap<usize, usize> = HashMap::new();
    for value in values {
        *counts.entry(value).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by_key(|(value, count)| (*count, std::cmp::Reverse(*value)))
        .map_or(0, |(value, _)| value)
}

#[derive(Default)]
struct Output {
    text: String,
    paragraph: String,
}

impl Output {
    fn close(&mut self) {
        // A few words by themselves are a label, not a paragraph.
        if long_words(&self.paragraph) >= 4 {
            self.block(&self.paragraph.clone());
        }
        self.paragraph.clear();
    }

    fn block(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push_str("\n\n");
    }

    fn join(&mut self, line: &str) {
        if self.paragraph.ends_with('-')
            && !self.paragraph.ends_with("--")
            && line.starts_with(|c: char| c.is_lowercase())
        {
            // "employ-" and "ment" are one word cut by the line.
            self.paragraph.pop();
        } else if !self.paragraph.is_empty() {
            self.paragraph.push(' ');
        }
        self.paragraph.push_str(line);
    }
}

/// The page marks, and the text before, between, and after them.
fn split(source: &str) -> (Vec<&str>, Vec<String>) {
    let mut marks: Vec<&str> = Vec::new();
    let mut texts: Vec<String> = vec![String::new()];
    for line in source.lines() {
        if line.trim().starts_with("<!-- PAGE ") {
            marks.push(line.trim());
            texts.push(String::new());
            continue;
        }
        let page = texts.last_mut().expect("a page is always open");
        page.push_str(line);
        page.push('\n');
    }
    (marks, texts)
}

/// Whether the document prints its text in two columns. The text layer then
/// has a line of each on one line, and no sentence is whole. A table can look
/// the same, so it takes a good share of the pages. A paper of one column can
/// still print its references in two, so those pages don't count.
pub(crate) fn has_columns(source: &str) -> bool {
    static REFERENCES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?im)^\s*(?:[\dIVX]{1,4}\.?\s+)?(?:references|bibliography|works cited)\s*$")
            .expect("valid heading names")
    });
    let (mut pages, mut in_columns) = (0, 0);
    let texts = split(source).1;
    let end = (texts.len() / 2..texts.len())
        .find(|index| REFERENCES.is_match(&texts[*index]))
        .unwrap_or(texts.len());
    for page in &texts[..end] {
        let (mut prose, mut beside) = (0, 0);
        for line in page.lines().map(str::trim) {
            if long_words(line) >= 5 {
                prose += 1;
            }
            let gaps: Vec<_> = GAPS.find_iter(line).collect();
            let sides = gaps
                .iter()
                .filter(|gap| {
                    // The characters around the gap can be of any size.
                    let spaces = gap
                        .as_str()
                        .trim_start_matches(|c: char| !c.is_whitespace());
                    let left = gap.start() + gap.len() - spaces.len();
                    long_words(&line[..left]) >= 3 && long_words(&line[left..]) >= 3
                })
                .count();
            if sides == 1 && gaps.len() <= 2 {
                beside += 1;
            }
        }
        if prose >= 15 {
            pages += 1;
            in_columns += usize::from(beside >= 8 && beside * 3 >= prose);
        }
    }
    in_columns > 0 && in_columns * 3 >= pages
}

fn readable(source: &str) -> String {
    let (marks, texts) = split(source);
    let pages: Vec<Vec<Line<'_>>> = texts.iter().map(|page| lines(page)).collect();
    let running = running_lines(&pages);

    let mut out = Output::default();
    let mut numbers = Numbers::default();
    for (index, page) in pages.iter().enumerate() {
        if index > 0 {
            // The prose reader joins a sentence that carries on over the page.
            out.close();
            out.block(marks[index - 1]);
        }
        let last = page.len().saturating_sub(1);
        let body: Vec<&Line<'_>> = page
            .iter()
            .enumerate()
            .filter(|(at, line)| {
                let edge = *at < 2 || *at + 1 >= last;
                !(edge
                    && (is_page_number(line.text) || running.contains_key(&signature(line.text))))
            })
            .map(|(_, line)| line)
            .collect();
        let prose = || {
            body.iter()
                .filter(|line| !is_exhibit_line(line.text) && line.text.len() > 50)
        };
        // Double-spaced pages have a blank line after every line of text.
        let spacing = common(prose().skip(1).map(|line| line.gap));
        let width = prose().map(|line| line.text.len()).max().unwrap_or(0);
        let mut previous_short = true;
        let mut previous_indent = usize::MAX;
        for line in &body {
            // A first line is indented from the line above it. An abstract or
            // a quotation is indented as a whole, which is no new paragraph.
            let starts_paragraph = line.gap > spacing
                || (line.indent > previous_indent.saturating_add(1)
                    && line.indent <= previous_indent.saturating_add(12));
            previous_indent = line.indent;
            // A heading stands apart from the text above it. Its number can be
            // set wide of its words, which alone would look like two columns.
            if (line.gap > 0 || previous_short || out.paragraph.is_empty())
                && GAPS.find_iter(line.text).count() < 2
            {
                if let Some(heading) =
                    heading(line.text).filter(|heading| numbers.follows(heading, line.text))
                {
                    out.close();
                    out.block(&heading);
                    previous_short = true;
                    continue;
                }
            }
            previous_short = line.text.len() * 10 < width * 7;
            if is_exhibit_line(line.text) {
                out.close();
                continue;
            }
            if CAPTION.is_match(line.text) {
                out.close();
                out.block(line.text);
                continue;
            }
            if let Some(note) = FOOTNOTE
                .captures(line.text)
                .filter(|_| line.gap > 0 || starts_paragraph || out.paragraph.ends_with('.'))
            {
                out.close();
                // Marked as the prose reader expects a footnote.
                out.paragraph = format!("$ ^{{{}}} $ {}", &note[1], &note[2]);
                continue;
            }
            if starts_paragraph {
                out.close();
            }
            out.join(line.text);
        }
    }
    out.close();
    out.text
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn page(number: usize, body: &str) -> String {
        format!(
            "<!-- PAGE {number} -->\n                    Buses and Work in Port Harlan\n\n{body}\n\n                                  {number}\n"
        )
    }

    pub(crate) fn paper() -> String {
        [
            page(1, "1    Introduction\n\n    The first line opened in 2009 and cut the trip from the eastern districts to the port\nto thirty-five minutes. Women who had needed two buses could now reach the harbor employ-\nment office before it opened in the morning.\n    We study the eleven routes that followed. The city chose their order from a survey of road\nwidth, which predicts the opening year and does not predict earlier growth in jobs.\n\n   1 The survey asks every adult in the household about paid work during the last week only."),
            page(2, "    Table 1: Sample by district\n\n    District          Women      Men     All\n    Harbor            1,204    1,150   2,354\n    Hills               980      990   1,970\n\n    The table counts adults aged eighteen to sixty who answered in every quarter of the year."),
            page(3, "2    Conclusion\n\n    The line mattered because it reached the port, and it did little for women who lived\nmore than forty minutes from the harbor after it opened."),
            page(4, "References\n\nCard, David and Alan Krueger. 1994. Minimum Wages and Employment: A Case Study of the\n    Fast-Food Industry. American Economic Review 84 (4): 772-793."),
        ]
        .join("\n")
    }

    #[test]
    fn headings_paragraphs_and_pages_are_found_again() {
        let text = readable(&paper());
        assert!(text.contains("# 1 Introduction\n\n"), "{text}");
        assert!(text.contains("# References\n\n"), "{text}");
        assert!(text.contains("<!-- PAGE 3 -->\n\n# 2 Conclusion"), "{text}");
        // A word cut by the line is whole again.
        assert!(text.contains("harbor employment office"), "{text}");
        // An indented first line starts a paragraph.
        assert!(text.contains("in the morning.\n\nWe study"), "{text}");
        assert!(text.contains("$ ^{1} $ The survey asks"), "{text}");
    }

    #[test]
    fn running_headers_page_numbers_and_tables_are_left_out() {
        let text = readable(&paper());
        for gone in ["Port Harlan", "1,204", "District"] {
            assert!(!text.contains(gone), "{gone}: {text}");
        }
        assert!(text.contains("The table counts adults"), "{text}");
    }

    #[test]
    fn deslopify_reads_the_same_paragraphs_a_check_does() {
        use super::super::passages;
        let text = by_method(&paper(), METHOD).unwrap();
        let passages = passages::read(&text);
        let sections: Vec<_> = passages.iter().map(|p| p.section.as_str()).collect();
        assert!(sections.contains(&"1 Introduction"), "{sections:?}");
        assert!(sections.contains(&"2 Conclusion"), "{sections:?}");
        assert!(!sections.contains(&"References"), "{sections:?}");
        assert!(by_method(&paper(), "llm").is_none());
    }

    #[test]
    fn pipelines_description_of_a_document_names_none_of_its_sections() {
        let view = |text: &str| {
            format!(
            "# Document bundle\n\n- Pages: 4\n\n## Extraction quality\n\n- **warning / text:** Some symbols in this document could not be read.\n\n## Extracted document\n\nThe exact verified extraction view follows. Structural references are in `document_bundle.json`.\n\n{text}"
        )
        };
        let line = "The first line opened in 2009 and cut the trip to the port by half an hour.";
        for (method, text) in [
            (METHOD, format!("<!-- PAGE 1 -->\n{line}\n\n1    Costs\n\n{line}\n")),
            ("docx", format!("# Bus lines\n\n## Costs\n\n{line}\n\n## Routes\n\n{line}\n\n## Footnotes\n\n1. {line}\n\n")),
        ] {
            let chapters = |text: &str| -> Vec<String> {
                super::super::passages::read(&by_method(text, method).unwrap())
                    .into_iter()
                    .map(|passage| passage.chapter)
                    .collect()
            };
            let view = view(&text);
            assert_ne!(chapters(&view), chapters(&text), "{method}");
            assert_eq!(chapters(document(&view)), chapters(&text), "{method}");
            assert_eq!(document(&text), text);
        }
    }

    #[test]
    fn two_columns_are_told_from_one_and_from_a_table() {
        let left = "Attendance rises when classes are smaller, and the";
        let right = "effect is largest in the first grade of a school.";
        let columns = format!("{left:<58}{right}\n").repeat(30);
        let single = format!("{left} {right}\n").repeat(30);
        assert!(has_columns(&page(1, &columns)));
        assert!(!has_columns(&page(1, &single)));
        // Letters of more than one byte beside the gap.
        let columns = columns.replace("the  ", "é  ").replace("  effect", "  β");
        assert!(has_columns(&page(1, &columns)));
        assert!(!has_columns(&paper()));
        // References in two columns after a paper of one.
        let references = format!("7    References\n\n{columns}");
        let paper = [&single, &single, &references, &columns].map(|body| page(1, body));
        assert!(!has_columns(&paper.join("\n")));
        let paper = [&columns, &columns, &references, &columns].map(|body| page(1, body));
        assert!(has_columns(&paper.join("\n")));
        // One page of variable definitions in a paper of one column.
        let paper: Vec<_> = (1..=5)
            .map(|number| page(number, if number == 4 { &columns } else { &single }))
            .collect();
        assert!(!has_columns(&paper.join("\n")));
    }

    #[test]
    fn double_spaced_text_keeps_its_paragraphs() {
        let body = "    The first line opened in 2009 and cut the trip from the eastern districts to\n\nthe port to thirty-five minutes, so women could reach the office before it opened.\n\n    We study the eleven routes that followed it over the next seven years, one by one,\n\nin the order that the city chose for them.";
        let text = readable(&format!("<!-- PAGE 1 -->\n{body}\n"));
        assert!(
            text.contains("districts to the port to thirty-five minutes"),
            "{text}"
        );
        assert!(text.contains("it opened.\n\nWe study"), "{text}");
    }

    #[test]
    fn headings_follow_the_papers_own_numbers() {
        let mut numbers = Numbers::default();
        let mut follows =
            |line: &str| heading(line).is_some_and(|heading| numbers.follows(&heading, line));
        assert!(follows("Abstract"));
        assert!(follows("1 Introduction"));
        assert!(follows("2 Data and setting"));
        assert!(follows("2.1 Household survey"));
        // A table's row, a date, and a scrap of an equation.
        assert!(!follows("2 Reissuance of long bonds"));
        assert!(!follows("30 All HPC clusters"));
        assert!(!follows("X Ct"));
        // One heading was lost in reading.
        assert!(follows("4 Results by district"));
        assert!(!follows("A Simple Factor Model"));
        assert!(follows("A    Data appendix"));
        assert!(follows("B.1 Matching addresses"));
        assert!(follows("A7.4 Robustness checks"));
        assert_eq!(
            [roman("IV"), roman("VII"), roman("Q")],
            [Some(4), Some(7), None]
        );
    }

    #[test]
    fn sentences_that_begin_with_a_number_are_not_headings() {
        assert_eq!(heading("12 months after the reform, wages had risen"), None);
        assert_eq!(heading("Table 3 Results"), None);
        assert!(heading("3.2 Data and sample").is_some_and(|h| h.starts_with("## ")));
        assert!(heading("Appendix A. Data").is_some());
        assert_eq!(heading("In 2009 the city opened its first line."), None);
    }
}
