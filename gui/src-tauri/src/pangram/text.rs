//! What a Pangram Check sends: the document's paragraphs and footnotes as one
//! plain text. References, tables, figures, their captions and notes, display
//! equations, headings, and acknowledgements stay behind. Pangram says its
//! model isn't made for those, and they would add to the price.
//!
//! Markup comes out of each paragraph on the way. Every byte sent keeps the
//! place it came from, so a label on the sent text can be drawn on the
//! document's own words.

use crate::document_bundle::docx_text::NOTES;
use crate::pipeline::analyzers::prose::{latex, layout, passages};

/// The name `passages` gives everything after the conclusion.
const BACK: &str = "Figures, tables, and appendices";
/// Between paragraphs, so Pangram reads them as paragraphs.
const BREAK: &str = "\n\n";

/// One paragraph of the document and where its words are in the sent text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Paragraph {
    /// As the report shows it, formulas included.
    pub text: String,
    /// The nearest heading.
    pub section: String,
    /// The main section, for the shares.
    pub chapter: String,
    pub page: Option<u32>,
    pub footnote: bool,
    /// Its bytes in the sent text.
    pub start: usize,
    pub end: usize,
    /// For each of those bytes, the byte of `text` it came from.
    pub map: Vec<usize>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Selection {
    /// Exactly what is sent.
    pub text: String,
    pub paragraphs: Vec<Paragraph>,
    /// Parts of the document left out, by name.
    pub unchecked: Vec<String>,
    /// Pipeline found where the main text ends. Without that, only the whole
    /// document can be checked.
    pub bounded: bool,
}

impl Selection {
    pub fn words(&self) -> usize {
        self.text.split_whitespace().count()
    }
}

/// The parts of `source`, a readable document, that a check covers.
/// `method` says how it was read.
pub(super) fn select(source: &str, method: &str, appendices: bool) -> Selection {
    let prose = layout::by_method(source, method);
    let source = prose.as_deref().unwrap_or(source);
    let rebuilt = (method != layout::METHOD)
        .then(|| with_reference_heading(source))
        .flatten();
    let source = rebuilt.as_deref().unwrap_or(source);
    let passages = passages::read(source);
    // The prose reader finds the back matter of a long document. A short one
    // it leaves whole, so its end is found here: a paragraph's place in the
    // list depends only on the text before it.
    let end = back_matter(source);
    let before_end = end.map_or(passages.len(), |end| {
        passages::read(&source[..end]).len().min(passages.len())
    });
    // Word's notes come after everything else, whatever part they belong to.
    let is_notes = |index: usize| {
        passages[index].footnote && NOTES.contains(&passages[index].section.as_str())
    };
    let is_back =
        |index: usize| !is_notes(index) && (index >= before_end || passages[index].chapter == BACK);
    let mut selection = Selection {
        bounded: end.is_some() || (0..passages.len()).any(is_back),
        ..Default::default()
    };
    let chapters = chapters(&passages, source);
    let start = front_matter(&passages);
    let mut left_back = false;
    for (index, passage) in passages.iter().enumerate() {
        // A table's or figure's note describes the exhibit, not the argument.
        if index < start || passage.note {
            continue;
        }
        if is_back(index) && !appendices {
            left_back = true;
            continue;
        }
        // LaTeX can have a footnote inside a sentence, which reads on without
        // it. Its text is a paragraph of its own, as other footnotes are.
        let notes = latex::footnotes(&passage.text)
            .into_iter()
            .map(|(_, words)| (&passage.text[words], true));
        for (words, footnote) in [(passage.text.as_str(), passage.footnote)]
            .into_iter()
            .chain(notes)
        {
            let (plain, map) = plain(words);
            if plain.split_whitespace().count() < 4 {
                continue;
            }
            if !selection.text.is_empty() {
                selection.text.push_str(BREAK);
            }
            let start = selection.text.len();
            selection.text.push_str(&plain);
            selection.paragraphs.push(Paragraph {
                text: words.to_string(),
                section: passage.section.clone(),
                chapter: if is_notes(index) {
                    passage.section.clone()
                } else {
                    chapters[index].clone()
                },
                page: passage.pages.first().copied().flatten(),
                footnote,
                start,
                end: selection.text.len(),
                map,
            });
        }
    }
    if left_back {
        selection.unchecked.push("Appendices".into());
    }
    if has_references(source) {
        selection.unchecked.push("References".into());
    }
    selection
}

/// Reading a PDF can leave "References" as an ordinary line. Given back its
/// heading, the list under it is recognized and stays out.
fn with_reference_heading(source: &str) -> Option<String> {
    let lines: Vec<&str> = source.lines().collect();
    if lines.iter().any(|line| is_reference_list(line)) {
        return None;
    }
    let blank = |index: Option<usize>| {
        index
            .and_then(|index| lines.get(index))
            .is_none_or(|line| line.trim().is_empty())
    };
    let at = lines.iter().enumerate().rposition(|(index, line)| {
        is_reference_list(&format!("# {}", line.trim()))
            && blank(index.checked_sub(1))
            && blank(Some(index + 1))
    })?;
    // At the level of the document's sections, so it doesn't look like a
    // second title.
    let levels = |level: usize| {
        lines
            .iter()
            .filter(|line| {
                let marks = line.len() - line.trim_start_matches('#').len();
                marks == level
            })
            .count()
    };
    let level = (1..=6).find(|level| levels(*level) > 1).unwrap_or(1);
    let heading = format!("{} {}", "#".repeat(level), lines[at].trim());
    let mut rebuilt: Vec<&str> = lines;
    rebuilt[at] = &heading;
    Some(rebuilt.join("\n"))
}

/// The top number of a numbered heading and whether it is a section of its
/// own: "2" and true for "2 Data", "2" and false for "2.1 Sample".
fn numbering(heading: &str) -> Option<(&str, bool)> {
    let number = heading.split_whitespace().next()?;
    heading.split_whitespace().nth(1)?;
    let number = number.trim_end_matches(['.', ':']);
    let mut parts = number.split('.');
    let top = parts.next()?;
    let numbered = !top.is_empty()
        && (top.len() <= 2 && top.bytes().all(|b| b.is_ascii_digit())
            || top.len() <= 5 && top.bytes().all(|b| matches!(b, b'I' | b'V' | b'X')));
    let rest: Vec<&str> = parts.collect();
    (numbered && rest.iter().all(|part| part.len() <= 2)).then_some((top, rest.is_empty()))
}

/// How many passages come before the abstract or the introduction. A title
/// page, a disclosure statement, or a letter to the editor names people and
/// isn't part of the paper.
fn front_matter(passages: &[passages::Passage]) -> usize {
    passages
        .iter()
        .take(passages.len().div_ceil(4))
        .position(|passage| {
            let section = passage.section.to_lowercase();
            section.contains("abstract") || section.contains("introduction")
        })
        .unwrap_or(0)
}

/// The main section of each passage. The document's own numbers say what a
/// section is better than heading levels, which reading a PDF often confuses.
fn chapters(passages: &[passages::Passage], source: &str) -> Vec<String> {
    let mut sections: Vec<&str> = passages.iter().map(|p| p.section.as_str()).collect();
    sections.dedup();
    let whole = sections
        .iter()
        .filter(|section| numbering(section).is_some_and(|(_, whole)| whole))
        .count();
    if whole < 2 {
        return passages.iter().map(|p| p.chapter.clone()).collect();
    }
    let named = |section: &str| {
        let name = section.to_lowercase();
        [
            "abstract",
            "introduction",
            "conclu",
            "appendi",
            "discussion",
        ]
        .iter()
        .any(|word| name.contains(word))
    };
    let mut current = String::new();
    let mut top = String::new();
    passages
        .iter()
        .map(|passage| {
            let section = passage.section.as_str();
            if passage.chapter == BACK {
                return BACK.to_string();
            }
            match numbering(section) {
                Some((number, whole)) if whole || number != top => {
                    top = number.to_string();
                    // A section can open with a subsection, with no text of
                    // its own to carry its name.
                    current = if whole {
                        section.to_string()
                    } else {
                        source
                            .lines()
                            .filter(|line| line.starts_with('#'))
                            .map(|line| line.trim_start_matches('#').trim())
                            .find(|line| numbering(line) == Some((number, true)))
                            .unwrap_or(section)
                            .to_string()
                    };
                }
                Some(_) => {}
                None if current.is_empty() || named(section) => {
                    current = if section.is_empty() {
                        passage.chapter.clone()
                    } else {
                        section.to_string()
                    };
                }
                None => {}
            }
            current.clone()
        })
        .collect()
}

/// The words of a heading line, or `None` for any other line.
fn heading_name(line: &str) -> Option<String> {
    let line = line.trim();
    if line == "\\appendix" || line == "\\begin{appendices}" {
        return Some("appendix".into());
    }
    let rest = line
        .strip_prefix('#')
        .or_else(|| line.strip_prefix("\\section"))?;
    Some(
        rest.trim_matches(|c: char| !c.is_alphabetic())
            .to_lowercase(),
    )
}

/// A line that opens the reference list.
fn is_reference_list(line: &str) -> bool {
    let line = line.trim();
    heading_name(line)
        .is_some_and(|name| ["references", "bibliography", "works cited"].contains(&name.as_str()))
        || [
            "\\bibliography{",
            "\\printbibliography",
            "\\begin{thebibliography}",
        ]
        .iter()
        .any(|command| line.starts_with(command))
}

fn has_references(source: &str) -> bool {
    source.lines().any(is_reference_list)
}

/// Where the references or the first appendix start, whichever comes first.
/// The first fifth of a document can name either in a list of contents.
fn back_matter(source: &str) -> Option<usize> {
    let mut offset = 0;
    for line in source.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        if start * 5 < source.len() {
            continue;
        }
        let appendix = heading_name(line).is_some_and(|name| {
            name.split_whitespace()
                .take(4)
                .any(|word| matches!(word, "appendix" | "appendices" | "supplement"))
        });
        if appendix || is_reference_list(line) {
            return Some(start);
        }
    }
    None
}

const GREEK: &[(&str, &str)] = &[
    ("alpha", "α"),
    ("beta", "β"),
    ("gamma", "γ"),
    ("delta", "δ"),
    ("epsilon", "ε"),
    ("varepsilon", "ε"),
    ("zeta", "ζ"),
    ("eta", "η"),
    ("theta", "θ"),
    ("kappa", "κ"),
    ("lambda", "λ"),
    ("mu", "μ"),
    ("nu", "ν"),
    ("xi", "ξ"),
    ("pi", "π"),
    ("rho", "ρ"),
    ("sigma", "σ"),
    ("tau", "τ"),
    ("phi", "φ"),
    ("chi", "χ"),
    ("psi", "ψ"),
    ("omega", "ω"),
    ("Gamma", "Γ"),
    ("Delta", "Δ"),
    ("Theta", "Θ"),
    ("Lambda", "Λ"),
    ("Sigma", "Σ"),
    ("Phi", "Φ"),
    ("Omega", "Ω"),
    ("times", "×"),
    ("cdot", "·"),
    ("leq", "≤"),
    ("le", "≤"),
    ("geq", "≥"),
    ("ge", "≥"),
    ("neq", "≠"),
    ("approx", "≈"),
    ("pm", "±"),
    ("in", "∈"),
    ("sum", "∑"),
    ("infty", "∞"),
    ("ldots", "…"),
    ("dots", "…"),
    ("S", "§"),
    ("textendash", "–"),
    ("textemdash", "—"),
];

/// LaTeX commands whose braces hold a key or a number, not words. A sentence
/// reads on without them.
const KEYS: &[&str] = &[
    "cite",
    "citet",
    "citep",
    "citealt",
    "citealp",
    "citeauthor",
    "citeyear",
    "citeyearpar",
    "textcite",
    "parencite",
    "autocite",
    "nocite",
    "label",
    "ref",
    "eqref",
    "autoref",
    "cref",
    "Cref",
    "pageref",
    "footnotemark",
    "footnote",
    "thanks",
    "vspace",
    "hspace",
    "input",
    "include",
    "url",
];

struct Writer {
    text: String,
    map: Vec<usize>,
}

impl Writer {
    fn push(&mut self, value: &str, origin: usize) {
        for character in value.chars() {
            if character.is_whitespace() {
                // One space between words, and none before a stop.
                if self.text.is_empty() || self.text.ends_with(' ') {
                    continue;
                }
                self.text.push(' ');
                self.map.push(origin);
                continue;
            }
            if matches!(character, '.' | ',' | ';' | ':' | ')' | '?' | '!')
                && self.text.ends_with(' ')
            {
                self.text.pop();
                self.map.pop();
            }
            // A PDF's text layer can hold "fi" as one letter.
            let letters = match character {
                '\u{fb00}' => "ff",
                '\u{fb01}' => "fi",
                '\u{fb02}' => "fl",
                '\u{fb03}' => "ffi",
                '\u{fb04}' => "ffl",
                _ => {
                    self.text.push(character);
                    self.map
                        .extend(std::iter::repeat_n(origin, character.len_utf8()));
                    continue;
                }
            };
            self.text.push_str(letters);
            self.map.extend(std::iter::repeat_n(origin, letters.len()));
        }
    }
}

/// The end of the braces that open at `start`, past the closing one.
fn group_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut escaped = false;
    for (at, character) in text[start..].char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(start + at + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// `text` without its markup, and for each byte the byte it came from.
pub(super) fn plain(text: &str) -> (String, Vec<usize>) {
    let mut out = Writer {
        text: String::with_capacity(text.len()),
        map: Vec::with_capacity(text.len()),
    };
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        let rest = &text[at..];
        // A footnote's mark is a number nobody reads as part of the sentence.
        if character == '$' {
            let mark = rest[1..].trim_start();
            if mark.starts_with("^{") {
                if let Some(end) = rest[1..].find('$') {
                    at += end + 2;
                    continue;
                }
            }
            at += 1;
            continue;
        }
        if character == '\\' {
            let name_length = rest[1..]
                .find(|c: char| !c.is_ascii_alphabetic())
                .unwrap_or(rest.len() - 1);
            let name = &rest[1..1 + name_length];
            if name.is_empty() {
                // "\%" and "\&" stand for the character; "\," is a space.
                let next = rest[1..].chars().next();
                match next {
                    Some(c @ ('%' | '&' | '$' | '#' | '_' | '{' | '}')) => {
                        out.push(&c.to_string(), at);
                    }
                    Some('(' | ')' | '[' | ']') => {}
                    _ => out.push(" ", at),
                }
                at += 1 + next.map_or(0, char::len_utf8);
                continue;
            }
            let mut end = at + 1 + name_length;
            if text[end..].starts_with('*') {
                end += 1;
            }
            if KEYS.contains(&name) {
                // Optional arguments, then the key.
                while text[end..].starts_with('[') {
                    match text[end..].find(']') {
                        Some(close) => end += close + 1,
                        None => break,
                    }
                }
                if text[end..].starts_with('{') {
                    end = group_end(text, end).unwrap_or(text.len());
                }
                at = end;
                continue;
            }
            // The first braces hold a color or an address, the second words.
            if ["textcolor", "href", "colorbox"].contains(&name) && text[end..].starts_with('{') {
                at = group_end(text, end).unwrap_or(text.len());
                continue;
            }
            if let Some((_, symbol)) = GREEK.iter().find(|(known, _)| *known == name) {
                out.push(symbol, at);
            } else if text[end..].starts_with(|c: char| c.is_whitespace()) {
                out.push(" ", at);
            }
            // Other commands go; what their braces hold stays.
            at = end;
            continue;
        }
        if rest.starts_with("``") || rest.starts_with("''") {
            out.push(if character == '`' { "“" } else { "”" }, at);
            at += 2;
            continue;
        }
        if rest.starts_with("---") {
            out.push("—", at);
            at += 3;
            continue;
        }
        if rest.starts_with("--") {
            out.push("–", at);
            at += 2;
            continue;
        }
        if rest.starts_with("**") {
            at += 2;
            continue;
        }
        // Emphasis marks touch a word; a lone star or underscore stands.
        if character == '*'
            && (rest[1..].starts_with(|c: char| c.is_alphanumeric())
                || text[..at].ends_with(|c: char| c.is_alphanumeric()))
        {
            at += 1;
            continue;
        }
        if character == '<' {
            // Inline tags such as <sup>. "p < 0.05" is not one.
            if let Some(end) = rest.find('>') {
                if rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/') && end < 40
                {
                    at += end + 1;
                    continue;
                }
            }
        }
        match character {
            '{' | '}' => {}
            '~' => out.push(" ", at),
            '^' | '_'
                if rest[1..].starts_with('{') || rest[1..].starts_with(char::is_alphanumeric) => {}
            '\u{ad}' | '\u{200b}' | '\u{feff}' => {}
            _ => {
                let end = at + character.len_utf8();
                out.push(&text[at..end], at);
            }
        }
        at += character.len_utf8();
    }
    while out.text.ends_with(' ') {
        out.text.pop();
        out.map.pop();
    }
    debug_assert_eq!(out.text.len(), out.map.len());
    (out.text, out.map)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(text: &str) -> String {
        plain(text).0
    }

    #[test]
    fn markup_comes_out_and_words_stay() {
        for (written, read) in [
            (
                "Wages rose by $\\beta = 0.04$ (s.e. 0.01).",
                "Wages rose by β = 0.04 (s.e. 0.01).",
            ),
            (
                "We follow \\citet{card1994} and \\textit{extend} it.",
                "We follow and extend it.",
            ),
            (
                "It fell $ ^{12} $ sharply\\footnote{See \\cite{a}.}.",
                "It fell sharply.",
            ),
            (
                "Only 5\\% said ``no''---or 3--4 percent.",
                "Only 5% said “no”—or 3–4 percent.",
            ),
            (
                "A **bold** and *plain* word.<sup>3</sup>",
                "A bold and plain word.3",
            ),
            (
                "Here p < 0.05 and y_{it} > 2.",
                "Here p < 0.05 and yit > 2.",
            ),
            ("Sales~in $\\mathrm{NJ}$ rose.", "Sales in NJ rose."),
            ("A ﬁnancial eﬀect.", "A financial effect."),
        ] {
            assert_eq!(words(written), read, "{written}");
        }
    }

    #[test]
    fn every_byte_keeps_its_place() {
        let written = "Wages rose by $\\beta$ in “towns” \\emph{far} away.";
        let (read, map) = plain(written);
        assert_eq!(read, "Wages rose by β in “towns” far away.");
        assert_eq!(read.len(), map.len());
        for (at, character) in read.char_indices() {
            if character.is_alphanumeric() && character.is_ascii() {
                assert!(written[map[at]..].starts_with(character), "{character}");
            }
        }
        assert!(map.is_sorted());
    }

    const PAPER: &str = "# Abstract\n\nWe study how buses change who works, using eleven routes.\n\n# 1 Introduction\n\nThe first line opened in 2009. It cut the trip to thirty-five minutes.$ ^{1} $\n\n$ ^{1} $ The survey asks about paid work in the last week only.\n\nTable 1. Sample sizes\n\nNotes: The sample covers all adults aged 18 to 60 in the city.\n\n# 2 Conclusion\n\nThe line mattered because it reached the port and little else.\n\n# References\n\nCard, David. 1994. Minimum wages and employment. AER 84, 772–793.\n\n# A Appendix\n\nThis appendix describes how we matched the addresses to stations.\n";

    #[test]
    fn a_check_covers_the_argument_and_names_what_it_leaves_out() {
        let main = select(PAPER, "llm", false);
        assert!(main.bounded);
        assert!(main.text.contains("eleven routes.\n\nThe first line"));
        // Footnotes are the author's prose; exhibit notes, headings, and
        // references are not part of the argument.
        assert!(main.text.contains("The survey asks"));
        for left in [
            "Sample sizes",
            "all adults",
            "Introduction",
            "Card, David",
            "matched the",
        ] {
            assert!(!main.text.contains(left), "{left}: {}", main.text);
        }
        assert_eq!(main.unchecked, ["Appendices", "References"]);

        let whole = select(PAPER, "llm", true);
        assert!(whole.text.contains("matched the addresses"));
        assert!(!whole.text.contains("Card, David"));
        assert_eq!(whole.unchecked, ["References"]);
        assert!(whole.words() > main.words());
    }

    #[test]
    fn paragraphs_say_where_they_are_in_the_sent_text() {
        let selection = select(PAPER, "llm", false);
        for paragraph in &selection.paragraphs {
            let sent = &selection.text[paragraph.start..paragraph.end];
            assert_eq!(sent.len(), paragraph.map.len());
            assert_eq!(sent, plain(&paragraph.text).0);
        }
        assert!(selection.paragraphs.iter().any(|p| p.footnote));
    }

    #[test]
    fn a_reference_list_without_a_heading_mark_is_still_left_out() {
        let paper = PAPER.replace("# References", "References");
        for appendices in [false, true] {
            let selection = select(&paper, "llm", appendices);
            assert!(
                !selection.text.contains("Card, David"),
                "{}",
                selection.text
            );
            assert!(selection.unchecked.contains(&"References".to_string()));
        }
        // The word in a sentence, or inside a paragraph, is not a heading.
        assert_eq!(with_reference_heading("See the\nReferences\nbelow."), None);
    }

    #[test]
    fn a_title_page_and_its_names_stay_behind() {
        let front = "Disclosure statement\n\nI declare that Hiroaki Example and I have no interests that relate to this paper.\n\n";
        for paper in [
            format!("{front}{PAPER}"),
            format!(
                "# Buses and Work\n\n{front}{}",
                PAPER.replace(
                    "# Abstract\n\nWe study how buses change who works, using eleven routes.\n\n",
                    ""
                )
            ),
        ] {
            let selection = select(&paper, "llm", true);
            assert!(!selection.text.contains("Hiroaki"), "{}", selection.text);
            assert!(selection.text.contains("The first line opened"));
        }
    }

    #[test]
    fn a_section_that_opens_with_a_subsection_keeps_its_name() {
        let paper = "# 1 Introduction\n\nThe first line opened in 2009 and cut the trip to the port.\n\n# 2 Data\n\n## 2.1 Sample\n\nWe keep every adult between eighteen and sixty in the survey.\n\n# 3 Conclusion\n\nThe line mattered because it reached the harbor and the port.\n";
        let selection = select(paper, "llm", true);
        assert_eq!(selection.paragraphs[1].chapter, "2 Data");
        assert_eq!(selection.paragraphs[1].section, "2.1 Sample");
    }

    #[test]
    fn the_papers_own_numbers_decide_its_sections() {
        // Both the title page and the paper have the title, and a subsection
        // was read at the level of a section.
        let paper = "# Buses and Work\n\nSubmitted to a journal on buses, for review by readers.\n\n# Buses and Work\n\n## 1 Introduction\n\nThe first line opened in 2009 and cut the trip to the port.\n\n## 2 Data\n\nWe use a survey of every household in the city for ten years.\n\n## 2.1 Sample\n\nWe keep every adult between eighteen and sixty in the survey.\n\n### Attrition\n\nFew households leave the survey before its last quarter ends.\n\n## 3 Conclusion\n\nThe line mattered because it reached the harbor and the port.\n";
        let selection = select(paper, "llm", true);
        let chapters: Vec<_> = selection
            .paragraphs
            .iter()
            .map(|p| (p.chapter.as_str(), p.section.as_str()))
            .collect();
        assert_eq!(
            chapters,
            [
                ("1 Introduction", "1 Introduction"),
                ("2 Data", "2 Data"),
                ("2 Data", "2.1 Sample"),
                ("2 Data", "Attrition"),
                ("3 Conclusion", "3 Conclusion"),
            ]
        );
        assert_eq!(numbering("III.A Admission"), Some(("III", false)));
        assert_eq!(numbering("A Simple Model"), None);
        assert_eq!(numbering("2009 Results"), None);
    }

    #[test]
    fn a_latex_paper_is_sent_as_plain_sentences() {
        let paper = "\\begin{document}\n\\begin{abstract}\nWe study a bus line between the hills and the port.\n\\end{abstract}\n\\section{Introduction}\n\\noindent The line cut the trip\\footnote{The old trip took 50\\% longer, by $\\alpha$ hours.} in half \\citep{card1994}. \\textcolor{red}{Women gained the most from it.}\n\\begin{equation}\ny = \\beta x\n\\end{equation}\n\\section{Conclusion}\nThe line helped the people of the hills.\n\\bibliography{refs}\n\\begin{appendices}\nWe matched every address to the nearest station.\n\\end{appendices}\n\\end{document}\n";
        let selection = select(paper, "llm", false);
        assert_eq!(
            selection.text.split(BREAK).collect::<Vec<_>>(),
            [
                "We study a bus line between the hills and the port.",
                "The line cut the trip in half. Women gained the most from it.",
                "The old trip took 50% longer, by α hours.",
                "The line helped the people of the hills.",
            ]
        );
        assert!(selection.paragraphs[2].footnote && !selection.paragraphs[1].footnote);
        assert_eq!(selection.unchecked, ["Appendices", "References"]);
        for paragraph in &selection.paragraphs {
            assert_eq!(paragraph.map.len(), paragraph.end - paragraph.start);
        }
        assert!(select(paper, "llm", true)
            .text
            .ends_with("nearest station."));
    }

    #[test]
    fn a_document_without_an_end_is_checked_whole() {
        let memo = "# Memo\n\nBuses run every ten minutes from the harbor to the hills.\n";
        let selection = select(memo, "llm", false);
        assert!(!selection.bounded);
        assert_eq!(selection.paragraphs.len(), 1);
        assert!(selection.unchecked.is_empty());
    }

    #[test]
    fn a_word_papers_notes_are_sent_one_by_one_and_its_cells_are_not() {
        let paper = "# Introduction\n\nThe first line cut the trip to the port for women in the hills.\n\nTable 1. Coverage\n\nDistrict\n\nCoverage starts in 2009 and ends in 2015.\n\nHarbor\n\nYes\n\n# Conclusion\n\nThe line mattered because it reached the harbor and little else.\n\n# References\n\nLee, A. 2019. Buses and work in the city. Journal of Buses.\n\n## Extracted tables\n\n### Table 1\n\n| District | Coverage starts in 2009 and ends in 2015. |\n| --- | --- |\n| Harbor | Yes |\n\n## Footnotes\n\n1. The survey asks every adult about paid work.\n2. Wages are in 2010 dollars throughout the paper.\n\n";
        let selection = select(paper, "docx", false);
        assert!(
            !selection.text.contains("Coverage starts"),
            "{}",
            selection.text
        );
        assert!(!selection.text.contains("Journal of Buses"));
        assert_eq!(selection.unchecked, ["References"]);
        let notes: Vec<_> = selection
            .paragraphs
            .iter()
            .filter(|p| p.footnote)
            .map(|p| (p.text.as_str(), p.chapter.as_str()))
            .collect();
        assert_eq!(
            notes,
            [
                ("The survey asks every adult about paid work.", "Footnotes"),
                (
                    "Wages are in 2010 dollars throughout the paper.",
                    "Footnotes"
                ),
            ]
        );
        assert_eq!(select(paper, "docx", true).text, selection.text);
    }

    #[test]
    fn a_check_of_a_plain_pdf_stops_at_the_references() {
        let paper = layout::tests::paper();
        let selection = select(&paper, layout::METHOD, false);
        assert!(selection.bounded);
        assert!(selection.text.contains("The first line opened"));
        assert!(!selection.text.contains("Krueger"), "{}", selection.text);
        assert_eq!(selection.unchecked, ["References"]);
        let pages: Vec<_> = selection.paragraphs.iter().map(|p| p.page).collect();
        assert_eq!(pages.first(), Some(&Some(1)));
        assert_eq!(pages.last(), Some(&Some(3)));
    }
}
