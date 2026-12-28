//! Where a LaTeX file has prose. The file is copied byte for byte with
//! everything else blanked: the preamble, comments, equations, tables,
//! figures, and layout commands. Headings become Markdown ones. A sentence
//! read from the copy is therefore the file's own, at the same offset, so an
//! edit to it can be found in the file again.
//!
//! Commands inside a sentence stay, because an edit has to keep them. A
//! footnote after a sentence is read on its own; one within a sentence stays
//! in it.
use std::ops::Range;
use std::sync::LazyLock;

/// A footnote inside this many others isn't one anybody wrote.
const DEEPEST: usize = 8;

/// Environments that are an equation.
const EQUATIONS: &[&str] = &[
    "equation",
    "align",
    "alignat",
    "flalign",
    "gather",
    "multline",
    "eqnarray",
    "displaymath",
    "math",
];
/// Environments that hold no prose but their notes.
const EXHIBITS: &[&str] = &[
    "table",
    "sidewaystable",
    "longtable",
    "tabular",
    "tabularx",
    "threeparttable",
    "figure",
    "sidewaysfigure",
    "wrapfigure",
    "tikzpicture",
    "algorithm",
    "algorithmic",
    "lstlisting",
    "verbatim",
    "comment",
    "filecontents",
    "thebibliography",
];
/// Commands that end a paragraph and take nothing.
const BREAKS: &[&str] = &[
    "par",
    "newpage",
    "clearpage",
    "cleardoublepage",
    "pagebreak",
    "smallskip",
    "medskip",
    "bigskip",
    "maketitle",
    "tableofcontents",
    "listoffigures",
    "listoftables",
];
/// Commands about layout that take nothing.
const LAYOUT: &[&str] = &[
    "noindent",
    "indent",
    "centering",
    "raggedright",
    "doublespacing",
    "onehalfspacing",
    "singlespacing",
    "phantomsection",
    "hfill",
    "vfill",
];
/// Commands whose braces hold a setting, a name, or a note to the authors.
const SETTINGS: &[&str] = &[
    "title",
    "author",
    "date",
    "thanks",
    "affil",
    "affiliation",
    "institute",
    "address",
    "email",
    "caption",
    "label",
    "todo",
    "input",
    "include",
    "includegraphics",
    "includepdf",
    "vspace",
    "hspace",
    "vskip",
    "color",
    "setcounter",
    "addtocounter",
    "setlength",
    "addtolength",
    "counterwithin",
    "numberwithin",
    "newcommand",
    "renewcommand",
    "providecommand",
    "newtheorem",
    "pagestyle",
    "thispagestyle",
    "pagenumbering",
    "bibliographystyle",
    "addcontentsline",
    "markboth",
    "markright",
    "linespread",
    "hypersetup",
    "captionsetup",
    "titleformat",
    "fontsize",
];
const HEADINGS: &[(&str, usize)] = &[
    ("chapter", 1),
    ("section", 1),
    ("subsection", 2),
    ("subsubsection", 3),
];

/// "Notes:" in a table or figure, with the braces around it.
static NOTE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(r"(?i)\b(?:notes?|sources?)\s*\}*\s*:\s*\}*\s*").expect("valid note pattern")
});

/// Text outside the running prose, blanked like the rest.
#[derive(Debug, Default)]
pub(super) struct Aside {
    pub text: String,
    /// Where `text` starts in the file.
    pub start: usize,
    /// A table's or figure's note; otherwise a footnote.
    pub note: bool,
}

/// The copy of `source`, as long as it is, and what stands outside its text.
/// `None` when it isn't LaTeX.
pub(super) fn read(source: &str) -> Option<(String, Vec<Aside>)> {
    const BEGIN: &str = "\\begin{document}";
    let begin = source.find(BEGIN);
    let is_latex = begin.is_some()
        || source.lines().any(|line| {
            let line = line.trim_start();
            ["\\section", "\\subsection", "\\chapter"]
                .iter()
                .filter_map(|command| line.strip_prefix(command))
                .any(|rest| rest.starts_with(['{', '*', '[']))
        });
    if !is_latex {
        return None;
    }
    let start = begin.map_or(0, |at| at + BEGIN.len());
    let end = source[start..]
        .rfind("\\end{document}")
        .map_or(source.len(), |at| start + at);
    let mut body = Blanked::of(&source[start..end], 0);
    body.read();
    let (text, mut asides) = body.finish();
    for aside in &mut asides {
        aside.start += start;
    }
    let around = |bytes: usize| "\n".repeat(bytes);
    Some((
        format!("{}{text}{}", around(start), around(source.len() - end)),
        asides,
    ))
}

/// The footnotes inside `text`: each whole command, and what its braces hold.
pub(crate) fn footnotes(text: &str) -> Vec<(Range<usize>, Range<usize>)> {
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("\\footnote").map(|at| from + at) {
        from = at + "\\footnote".len();
        let open = options(text, from);
        if text[open..].starts_with('{') {
            let end = braces(text, open);
            found.push((at..end, inside(text, open, end)));
            from = end;
        }
    }
    found
}

/// What a table or figure says under "Notes:" or "Source:", that word included.
/// `body` is what its environment holds.
pub(crate) fn exhibit_notes(body: &str) -> String {
    let mut exhibit = Blanked::of(body, 0);
    exhibit.notes(0..body.len());
    let notes: Vec<_> = exhibit
        .asides
        .iter()
        .filter(|aside| aside.note)
        .map(|aside| {
            let label = NOTE
                .find_iter(&body[..aside.start])
                .last()
                .map_or("Notes", |label| {
                    label
                        .as_str()
                        .split(|c: char| !c.is_alphabetic())
                        .next()
                        .unwrap_or("Notes")
                });
            format!("{label}: {}", aside.text.trim())
        })
        .collect();
    notes.join(" ")
}

/// The end of the braces that open at `at`, past the last one.
fn braces(text: &str, at: usize) -> usize {
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, character) in text[at..].char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return at + index + 1;
                }
            }
            _ => {}
        }
    }
    text.len()
}

/// What the braces from `open` to `end` hold.
fn inside(text: &str, open: usize, end: usize) -> Range<usize> {
    let closed = end > open + 1 && text[..end].ends_with('}');
    open + 1..if closed { end - 1 } else { end }
}

/// Past any "[…]" that starts at `at`.
fn options(text: &str, mut at: usize) -> usize {
    while text[at..].starts_with('[') {
        match text[at..].find(']') {
            Some(end) => at += end + 1,
            None => break,
        }
    }
    at
}

/// Past every "[…]" and "{…}" that starts at `at`.
fn arguments(text: &str, mut at: usize) -> usize {
    loop {
        let mut next = options(text, at);
        if text[next..].starts_with('{') {
            next = braces(text, next);
        }
        if next == at {
            return at;
        }
        at = next;
    }
}

struct Blanked<'a> {
    source: &'a str,
    copy: Vec<u8>,
    asides: Vec<Aside>,
    /// No sentence is under way: a paragraph starts here or a sentence ended.
    between: bool,
    depth: usize,
}

impl<'a> Blanked<'a> {
    fn of(source: &'a str, depth: usize) -> Self {
        Self {
            source,
            copy: source.as_bytes().to_vec(),
            asides: Vec::new(),
            between: true,
            depth,
        }
    }

    fn finish(self) -> (String, Vec<Aside>) {
        // Whole characters are blanked, so this never replaces anything.
        let text = String::from_utf8_lossy(&self.copy).into_owned();
        (text, self.asides)
    }

    /// Takes `range` out of the sentence or space around it.
    fn erase(&mut self, range: Range<usize>) {
        self.copy[range].fill(b' ');
    }

    /// Takes `range` out and ends the paragraph there.
    fn cut(&mut self, range: Range<usize>) {
        self.copy[range].fill(b'\n');
        self.between = true;
    }

    /// Writes a heading on a line of its own over `range`, which is longer.
    fn heading(&mut self, range: Range<usize>, level: usize, title: &str) {
        let mut at = range.start;
        let last = range.end - 1;
        self.cut(range);
        if at > 0 && self.copy[at - 1] == b' ' {
            self.copy[at - 1] = b'\n';
        } else if at > 0 && self.copy[at - 1] != b'\n' {
            at += 1;
        }
        self.copy[at..at + level].fill(b'#');
        // The title ends where it did, before the closing brace.
        let from = last - title.len();
        self.copy[at + level..from].fill(b' ');
        self.copy[from..last].copy_from_slice(title.as_bytes());
    }

    fn aside(&mut self, content: Range<usize>, note: bool) {
        if self.depth >= DEEPEST {
            return;
        }
        let mut inner = Blanked::of(&self.source[content.clone()], self.depth + 1);
        inner.read();
        let (text, asides) = inner.finish();
        self.asides.push(Aside {
            text,
            start: content.start,
            note,
        });
        self.asides.extend(asides.into_iter().map(|aside| Aside {
            start: aside.start + content.start,
            ..aside
        }));
    }

    fn read(&mut self) {
        let source = self.source;
        let mut at = 0;
        while let Some(character) = source[at..].chars().next() {
            let rest = &source[at..];
            let next = at + character.len_utf8();
            at = match character {
                '%' => self.comment(at),
                '\\' => self.command(at),
                '$' if rest.starts_with("$$") => {
                    let end = rest[2..]
                        .find("$$")
                        .map_or(source.len(), |end| at + end + 4);
                    self.cut(at..end);
                    end
                }
                '$' => {
                    self.between = false;
                    // A formula ends in its own paragraph; a price has no end.
                    let text = &source[next..];
                    match text.find('$') {
                        Some(end) if !text[..end].contains("\n\n") => next + end + 1,
                        _ => next,
                    }
                }
                '\n' => {
                    let line = source[next..].lines().next().unwrap_or_default();
                    self.between |= line.trim().is_empty();
                    next
                }
                '.' | '!' | '?' => {
                    self.between = true;
                    next
                }
                '"' | '”' | '’' | '\'' | ')' | '}' | '{' => next,
                other => {
                    self.between &= other.is_whitespace();
                    next
                }
            };
        }
    }

    /// LaTeX ignores the rest of a line after "%", and a line that is only a
    /// comment doesn't end a paragraph.
    fn comment(&mut self, at: usize) -> usize {
        let line = self.source[..at].rfind('\n').map_or(0, |end| end + 1);
        let end = self.source[at..].find('\n').map(|end| at + end);
        let alone = self.source[line..at].trim().is_empty();
        let end = match end {
            Some(end) if alone => end + 1,
            Some(end) => end,
            None => self.source.len(),
        };
        self.erase(at..end);
        end
    }

    /// The braces after a command's options, with what they hold.
    fn group(&self, at: usize) -> Option<(Range<usize>, usize)> {
        let open = options(self.source, at);
        self.source[open..].starts_with('{').then(|| {
            let end = braces(self.source, open);
            (inside(self.source, open, end), end)
        })
    }

    /// Reads the command at `at` and returns where the text goes on.
    fn command(&mut self, at: usize) -> usize {
        let source = self.source;
        let rest = &source[at..];
        if rest.starts_with("\\[") {
            let end = rest.find("\\]").map_or(source.len(), |end| at + end + 2);
            self.cut(at..end);
            return end;
        }
        let length = rest[1..]
            .find(|c: char| !c.is_ascii_alphabetic())
            .unwrap_or(rest.len() - 1);
        let name = &rest[1..1 + length];
        if name.is_empty() {
            // "\%" or "\\": two characters that stay together.
            let end = at + 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            if !rest.starts_with("\\\\") {
                self.between = false;
                return end;
            }
            // A line break after a sentence isn't part of the next one.
            let end = options(source, end);
            if self.between {
                self.erase(at..end);
            }
            return end;
        }
        let mut end = at + 1 + length;
        if source[end..].starts_with('*') {
            end += 1;
        }
        if let Some((_, level)) = HEADINGS.iter().find(|(heading, _)| *heading == name) {
            let Some((title, end)) = self.group(end) else {
                return end;
            };
            self.heading(at..end, *level, &heading_text(&source[title]));
            return self.after_heading(end);
        }
        match name {
            "begin" => match self.group(end) {
                Some((name, end)) => self.begin(at, &source[name], end),
                None => end,
            },
            "end" => {
                let end = arguments(source, end);
                self.cut(at..end);
                end
            }
            "item" => {
                let end = options(source, end);
                self.cut(at..end);
                end
            }
            "appendix" => {
                // The optional star stays blank. Keep the following text at
                // its original byte offset in either form.
                let marker = b"#Appendix";
                self.cut(at..end);
                self.copy[at..at + marker.len()].copy_from_slice(marker);
                self.after_heading(end)
            }
            // A run-in title is a heading, not a sentence.
            "bibliography" | "printbibliography" | "paragraph" | "subparagraph" => {
                let end = arguments(source, end);
                self.cut(at..end);
                end
            }
            "footnote" | "footnotetext" => {
                let Some((content, end)) = self.group(end) else {
                    return end;
                };
                if self.between || name == "footnotetext" {
                    self.erase(at..end);
                    self.aside(content, false);
                }
                end
            }
            "iffalse" => {
                let end = rest
                    .find("\\fi")
                    .map_or(source.len(), |end| at + end + "\\fi".len());
                self.cut(at..end);
                end
            }
            _ if BREAKS.contains(&name) => {
                self.cut(at..end);
                end
            }
            // Within a sentence these stay, as any command does.
            _ if LAYOUT.contains(&name) => {
                if self.between {
                    self.erase(at..end);
                }
                end
            }
            _ if SETTINGS.contains(&name) => {
                let end = arguments(source, end);
                if self.between {
                    self.erase(at..end);
                }
                end
            }
            _ => {
                self.between = false;
                end
            }
        }
    }

    /// Puts what follows a heading on the next line.
    fn after_heading(&mut self, at: usize) -> usize {
        let rest = &self.source[at..];
        if rest.starts_with([' ', '\t']) {
            self.copy[at] = b'\n';
        } else if rest.starts_with("\\label") {
            let end = arguments(self.source, at + "\\label".len());
            self.cut(at..end);
            return end;
        }
        at
    }

    /// Reads the start of an environment and returns where the text goes on.
    fn begin(&mut self, at: usize, name: &str, end: usize) -> usize {
        let kind = name.trim_end_matches('*');
        let exhibit = EXHIBITS.contains(&kind);
        if exhibit || EQUATIONS.contains(&kind) {
            let close = format!("\\end{{{name}}}");
            let stop = self.source[end..]
                .find(&close)
                .map_or(self.source.len(), |found| end + found);
            if exhibit {
                self.notes(end..stop);
            }
            let stop = (stop + close.len()).min(self.source.len());
            self.cut(at..stop);
            return stop;
        }
        match kind {
            "abstract" => self.heading(at..end, 1, "Abstract"),
            "appendices" => self.heading(at..end, 1, "Appendix"),
            _ => {
                let end = arguments(self.source, end);
                self.cut(at..end);
                return end;
            }
        }
        end
    }

    /// Keeps what a table or figure says under "Notes:".
    fn notes(&mut self, range: Range<usize>) {
        let source = self.source;
        let mut from = range.start;
        while let Some(label) = NOTE.find(&source[from..range.end]) {
            let start = from + label.end();
            let label = from + label.start();
            from = start;
            // The label opens its line, after commands such as "\textit{".
            let line = source[range.start..label]
                .rfind('\n')
                .map_or(range.start, |end| range.start + end + 1);
            let before = source[line..label].trim_end();
            let opens = before.is_empty()
                || before.ends_with(['{', '}', ']'])
                || before
                    .split_whitespace()
                    .next_back()
                    .is_some_and(|word| word.starts_with('\\'));
            if !opens {
                continue;
            }
            let end = start + note_length(&source[start..range.end]);
            self.aside(start..end, true);
            from = end;
        }
    }
}

/// How far a note goes: to the brace that closes around it, an empty line, the
/// end of a table's row, or the end of its environment.
fn note_length(text: &str) -> usize {
    let mut depth = 0usize;
    let mut at = 0;
    while let Some(character) = text[at..].chars().next() {
        let rest = &text[at..];
        match character {
            '\\' if rest.starts_with("\\\\") || rest.starts_with("\\end{") => return at,
            '\\' => {
                at += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            '{' => depth += 1,
            '}' if depth == 0 => return at,
            '}' => depth -= 1,
            '\n' if rest[1..]
                .lines()
                .next()
                .unwrap_or_default()
                .trim()
                .is_empty() =>
            {
                return at
            }
            _ => {}
        }
        at += character.len_utf8();
    }
    text.len()
}

/// A heading's words, without its label, notes, and formatting.
fn heading_text(title: &str) -> String {
    let mut text = String::new();
    let mut at = 0;
    while let Some(character) = title[at..].chars().next() {
        at += character.len_utf8();
        match character {
            '\\' => {
                let length = title[at..]
                    .find(|c: char| !c.is_ascii_alphabetic())
                    .unwrap_or(title.len() - at);
                let name = &title[at..at + length];
                at += length;
                if ["label", "footnote", "thanks", "vspace", "hspace"].contains(&name)
                    || name.ends_with("ref")
                    || name.contains("cite")
                {
                    at = arguments(title, at);
                } else if !name.is_empty() {
                    text.push(' ');
                }
            }
            '{' | '}' => {}
            '~' => text.push(' '),
            '$' => {
                let end = title[at..]
                    .find('$')
                    .map_or(title.len(), |end| at + end + 1);
                text.push('$');
                text.push_str(&title[at..end]);
                at = end;
            }
            other => text.push(other),
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}
