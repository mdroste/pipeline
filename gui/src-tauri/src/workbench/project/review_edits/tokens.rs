//! Reads LaTeX and text taken from its PDF into the same words, marks, and
//! formulas, each with the bytes it came from, so one can be found in the
//! other. What prints something the source doesn't spell out, such as a
//! citation or a result macro, is kept as one token that stands for it.

use super::super::map::tex::{braced, bracketed, group, silent, skip_space};
use super::dollars::formula;
use regex::Regex;
use std::ops::Range;
use std::sync::LazyLock;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization as _};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Word,
    Mark,
    Math,
    /// A citation or cross-reference.
    Reference,
    /// A command that prints text defined elsewhere.
    Macro,
    /// A footnote, or its number in the text.
    Note,
    /// The edge of a file, a table, or a footnote's own text.
    Break,
}

#[derive(Clone, Debug)]
pub(super) struct Token {
    pub kind: Kind,
    pub key: String,
    pub start: usize,
    pub end: usize,
}

impl Token {
    pub fn same(&self, other: &Token) -> bool {
        self.kind == other.kind && self.kind != Kind::Break && self.key == other.key
    }
}

/// Commands whose argument is ordinary text.
pub(super) const TEXT: &[&str] = &[
    "emph",
    "textit",
    "textbf",
    "textsc",
    "textrm",
    "textsf",
    "texttt",
    "textsl",
    "textup",
    "textmd",
    "textnormal",
    "text",
    "underline",
    "uline",
    "mbox",
    "hbox",
    "enquote",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
    "chapter",
    "part",
    "caption",
    "title",
    "subtitle",
    "uppercase",
    "lowercase",
    "MakeUppercase",
    "MakeLowercase",
    "item",
];

/// Commands that print nothing and take nothing.
pub(super) const QUIET: &[&str] = &[
    "noindent",
    "indent",
    "par",
    "centering",
    "raggedright",
    "raggedleft",
    "justifying",
    "onehalfspacing",
    "doublespacing",
    "singlespacing",
    "tiny",
    "scriptsize",
    "footnotesize",
    "small",
    "normalsize",
    "large",
    "Large",
    "LARGE",
    "huge",
    "Huge",
    "it",
    "itshape",
    "bf",
    "bfseries",
    "em",
    "rm",
    "sc",
    "scshape",
    "sl",
    "tt",
    "sf",
    "clearpage",
    "cleardoublepage",
    "newpage",
    "pagebreak",
    "linebreak",
    "newline",
    "smallskip",
    "medskip",
    "bigskip",
    "hfill",
    "vfill",
    "quad",
    "qquad",
    "protect",
    "relax",
    "xspace",
    "maketitle",
    "appendix",
    "tableofcontents",
    "toprule",
    "midrule",
    "bottomrule",
    "hline",
    "unskip",
    "ignorespaces",
    "nobreak",
    "allowbreak",
    "leavevmode",
    "null",
    "strut",
    "thinspace",
    "negthinspace",
    "enspace",
];

const MATH: &[&str] = &[
    "equation",
    "align",
    "gather",
    "multline",
    "displaymath",
    "math",
    "eqnarray",
    "flalign",
    "alignat",
];

/// Environments that hold no prose.
const CLOSED: &[&str] = &[
    "tabular",
    "tabular*",
    "tabularx",
    "longtable",
    "tikzpicture",
    "verbatim",
    "lstlisting",
    "comment",
    "thebibliography",
];

struct Reader<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    word: Option<Token>,
    /// Footnotes met on the way, read after the text around them: the text
    /// inside each, and all of its command.
    notes: Vec<((usize, usize), (usize, usize))>,
}

fn folded(text: impl Iterator<Item = char>) -> impl Iterator<Item = char> {
    text.nfkd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(|c| {
            // LaTeX has commands for these, such as `\o`, read as plain letters.
            let (first, second) = match c {
                'ø' => ('o', None),
                'Ø' => ('O', None),
                'ł' => ('l', None),
                'Ł' => ('L', None),
                'ı' => ('i', None),
                'ß' => ('s', Some('s')),
                'æ' => ('a', Some('e')),
                'Æ' => ('A', Some('E')),
                'œ' => ('o', Some('e')),
                'Œ' => ('O', Some('E')),
                other => (other, None),
            };
            std::iter::once(first).chain(second)
        })
}

/// A formula without the spacing and grouping that two writings of it differ
/// in.
pub(super) fn math_key(inner: &str) -> String {
    let mut key: String = inner.chars().filter(|c| !c.is_whitespace()).collect();
    for gone in [
        "\\left",
        "\\right",
        "\\bigl",
        "\\bigr",
        "\\big",
        "\\displaystyle",
        "\\,",
        "\\;",
        "\\:",
        "\\!",
        "\\quad",
        "{",
        "}",
        "&",
        "\\ast",
    ] {
        key = key.replace(gone, if gone == "\\ast" { "*" } else { "" });
    }
    key.replace("\\leq", "\\le")
        .replace("\\geq", "\\ge")
        .trim_end_matches(['.', ','])
        .to_string()
}

/// `^{5}` or `^{[10]}`: a footnote's number.
pub(super) fn is_note_mark(inner: &str) -> bool {
    let key = math_key(inner);
    key.strip_prefix('^').is_some_and(|rest| {
        let rest = rest.trim_matches(['[', ']', '*']);
        rest.len() <= 3 && rest.bytes().all(|b| b.is_ascii_digit())
    })
}

fn is_number(inner: &str) -> bool {
    let inner = inner.trim();
    inner.contains(|c: char| c.is_ascii_digit())
        && inner
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '+' | ' ' | '%' | '\\'))
}

impl<'a> Reader<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            text,
            tokens: Vec::new(),
            word: None,
            notes: Vec::new(),
        }
    }

    fn end_word(&mut self) {
        self.tokens.extend(self.word.take());
    }

    fn push(&mut self, kind: Kind, key: impl Into<String>, start: usize, end: usize) {
        self.end_word();
        self.tokens.push(Token {
            kind,
            key: key.into(),
            start,
            end,
        });
    }

    fn letter(&mut self, letter: char, start: usize, end: usize) {
        let word = self.word.get_or_insert_with(|| Token {
            kind: Kind::Word,
            key: String::new(),
            start,
            end,
        });
        word.key.extend(folded(std::iter::once(letter)));
        word.end = end;
    }

    /// One printed character other than a letter or digit. Dashes of every
    /// length are one mark, as are both sides of a quotation.
    fn mark(&mut self, mark: char, start: usize, end: usize) {
        let key = match mark {
            '-' | '–' | '—' | '−' | '‐' | '‑' => "-",
            '“' | '”' | '„' | '"' | '«' | '»' => "\"",
            '‘' | '’' | '‚' | '\'' | '`' => "'",
            '…' => "…",
            other => return self.push(Kind::Mark, other, start, end),
        };
        self.end_word();
        // `---` and "--" are one dash.
        if let Some(last) = self.tokens.last_mut() {
            if key == "-" && last.kind == Kind::Mark && last.key == "-" && last.end == start {
                last.end = end;
                return;
            }
        }
        self.push(Kind::Mark, key, start, end);
    }

    fn formula(&mut self, inner: (usize, usize), start: usize, end: usize) {
        let text = &self.text[inner.0..inner.1];
        if is_note_mark(text) {
            self.push(Kind::Note, "note", start, end);
        } else if is_number(text) {
            self.end_word();
            let from = self.tokens.len();
            self.plain(inner.0, inner.1);
            self.end_word();
            for token in &mut self.tokens[from..] {
                // `\%` has its backslash.
                token.start -= usize::from(self.text[..token.start].ends_with('\\'));
            }
            // The dollar signs go with the number.
            if let Some(first) = self.tokens.get_mut(from) {
                first.start = start;
            }
            if let Some(last) = self.tokens[from..].last_mut() {
                last.end = end;
            }
        } else {
            self.push(Kind::Math, math_key(text), start, end);
        }
    }

    /// Letters, digits, and marks, with no commands in them.
    fn plain(&mut self, from: usize, to: usize) {
        for (at, c) in self.text[from..to].char_indices() {
            self.character(c, from + at);
        }
    }

    fn character(&mut self, c: char, at: usize) {
        let end = at + c.len_utf8();
        if c.is_alphanumeric() {
            self.letter(c, at, end);
        } else if c.is_whitespace() || c == '\u{ad}' {
            self.end_word();
        } else if c != '\\' {
            self.mark(c, at, end);
        }
    }

    /// Where the formula opened by `open` at `at` closes, past the close.
    fn closes(&self, after: usize, to: usize, close: &str) -> Option<usize> {
        let mut from = after;
        loop {
            let at = from + self.text[from..to].find(close)?;
            // `\$` inside a formula is a dollar.
            if close.starts_with('$') && self.text[..at].ends_with('\\') {
                from = at + 1;
                continue;
            }
            return Some(at + close.len());
        }
    }

    fn tex(&mut self, from: usize, to: usize) {
        let mut at = from;
        while at < to {
            let rest = &self.text[at..to];
            let c = rest.chars().next().expect("inside the text");
            match c {
                '\\' => {
                    at = self.command(at, to).max(at + 1).min(to);
                    while !self.text.is_char_boundary(at) {
                        at += 1;
                    }
                }
                '$' => {
                    let open = if rest.starts_with("$$") { "$$" } else { "$" };
                    match self.closes(at + open.len(), to, open) {
                        Some(end) => {
                            self.formula((at + open.len(), end - open.len()), at, end);
                            at = end;
                        }
                        None => at += 1,
                    }
                }
                '~' => {
                    self.end_word();
                    at += 1;
                }
                '{' | '}' => at += 1,
                '&' => {
                    self.push(Kind::Break, "", at, at + 1);
                    at += 1;
                }
                '`' | '\'' if rest[1..].starts_with(c) => {
                    self.mark('"', at, at + 2);
                    at += 2;
                }
                '.' if rest.starts_with("...") => {
                    self.mark('…', at, at + 3);
                    at += 3;
                }
                _ => {
                    self.character(c, at);
                    at += c.len_utf8();
                }
            }
        }
    }

    /// The groups and options right after a command.
    fn arguments(&self, mut at: usize) -> usize {
        loop {
            if let Some((_, end)) = group(self.text, at, b'[', b']') {
                at = end;
            } else if let Some((_, end)) = group(self.text, at, b'{', b'}') {
                at = end;
            } else {
                return at;
            }
        }
    }

    /// Read the command at `at`; returns where to go on.
    fn command(&mut self, at: usize, to: usize) -> usize {
        let text = self.text;
        let name_from = at + 1;
        let name_to = name_from
            + text[name_from..to]
                .bytes()
                .take_while(u8::is_ascii_alphabetic)
                .count();
        let name = &text[name_from..name_to];
        if name.is_empty() {
            return self.symbol(at, to);
        }
        let mut after = name_to;
        if text[after..to].starts_with('*') {
            after += 1;
        }
        if name == "begin" {
            return self.environment(at, after, to);
        }
        if matches!(
            name,
            "footnote"
                | "footnotetext"
                | "endnote"
                | "endnotetext"
                | "tablefootnote"
                | "sidenote"
                | "marginpar"
                | "marginnote"
                | "thanks"
        ) {
            let after = bracketed(text, after).map_or(after, |(_, end)| end);
            if let Some((_, end)) = braced(text, after) {
                if !name.ends_with("text") {
                    self.push(Kind::Note, "note", at, end);
                }
                self.notes
                    .push(((skip_space(text, after) + 1, end - 1), (at, end)));
                return end;
            }
            return after;
        }
        if matches!(name, "footnotemark" | "endnotemark") {
            let end = self.arguments(after);
            self.push(Kind::Note, "note", at, end);
            return end;
        }
        if name == "nocite" || QUIET.contains(&name) {
            if name != "em" {
                self.end_word();
            }
            return if name == "nocite" {
                self.arguments(after)
            } else {
                after
            };
        }
        if name.contains("cite") || (name.ends_with("ref") && name != "href") {
            if name == "hyperref" {
                return bracketed(text, after).map_or(after, |(_, end)| end);
            }
            let end = self.arguments(after);
            let key = text[at..end].split_whitespace().collect::<String>();
            self.push(Kind::Reference, key, at, end);
            return end;
        }
        if matches!(name, "href" | "textcolor" | "multicolumn" | "parbox") {
            // The arguments before the last hold no text.
            let mut end = after;
            for _ in 0..if name == "multicolumn" { 2 } else { 1 } {
                end = braced(text, end).map_or(end, |(_, end)| end);
            }
            return end;
        }
        if let Some(mark) = match name {
            "ldots" | "dots" | "textellipsis" => Some('…'),
            "textemdash" | "textendash" => Some('-'),
            "textdollar" => Some('$'),
            "S" => Some('§'),
            _ => None,
        } {
            let end = after + usize::from(text[after..to].starts_with("{}")) * 2;
            self.mark(mark, at, end);
            return end;
        }
        if let Some(letters) = match name {
            "ss" => Some("ss"),
            "o" | "O" | "i" | "j" | "l" | "L" | "ae" | "AE" | "oe" | "OE" | "aa" | "AA" => {
                Some(name)
            }
            _ => None,
        } {
            for letter in letters.chars() {
                self.letter(letter, at, after);
            }
            return skip_space(text, after).min(to);
        }
        // `\c{c}` and `\v{s}`: an accent on one letter.
        if matches!(name, "c" | "v" | "u" | "H" | "k" | "r") {
            return after;
        }
        if silent(name) || name == "index" {
            self.end_word();
            if matches!(name, "input" | "include" | "subfile" | "import" | "end") {
                self.push(Kind::Break, "", at, after);
            }
            return self.arguments(after);
        }
        if TEXT.contains(&name) {
            return bracketed(text, after).map_or(after, |(_, end)| end);
        }
        // A command the paper defines: text in its argument is read as text,
        // and a name in it, or no argument, stands for what it prints.
        match group(text, after, b'{', b'}') {
            Some((inside, _)) if inside.trim().contains(char::is_whitespace) => after,
            _ => {
                let end = self.arguments(after);
                self.push(Kind::Macro, &text[at..end], at, end);
                end
            }
        }
    }

    /// A command that is one character, such as `\%`.
    fn symbol(&mut self, at: usize, to: usize) -> usize {
        let text = self.text;
        let Some(c) = text[at + 1..to].chars().next() else {
            return to;
        };
        let end = at + 1 + c.len_utf8();
        match c {
            '%' | '$' | '&' | '#' | '_' | '{' | '}' => self.mark(c, at, end),
            '(' | '[' => {
                let close = if c == '(' { "\\)" } else { "\\]" };
                if let Some(past) = self.closes(end, to, close) {
                    self.formula((end, past - 2), at, past);
                    return past;
                }
            }
            // `\'e` and `\"{o}`: the letter follows.
            '\'' | '"' | '^' | '`' | '~' | '=' | '.' => {}
            // A hyphenation point or italic correction.
            '-' | '/' | '!' => {}
            _ => self.end_word(),
        }
        end
    }

    fn environment(&mut self, at: usize, after: usize, to: usize) -> usize {
        let text = self.text;
        let Some((name, open_end)) = braced(text, after) else {
            return after;
        };
        let math = MATH.contains(&name.trim_end_matches('*'));
        if math || CLOSED.contains(&name) {
            let close = format!("\\end{{{name}}}");
            let end = self.closes(open_end, to, &close).unwrap_or(to);
            if math {
                let inner = end.saturating_sub(close.len()).max(open_end);
                self.push(Kind::Math, math_key(&text[open_end..inner]), at, end);
            } else {
                self.push(Kind::Break, "", at, end);
            }
            return end;
        }
        self.end_word();
        if matches!(name, "figure" | "figure*" | "table" | "table*") {
            self.push(Kind::Break, "", at, open_end);
        }
        self.arguments(open_end)
    }
}

/// LaTeX with its comments blanked. Each footnote's text follows the text
/// it hangs from.
pub(super) fn tex(source: &str) -> Vec<Token> {
    let mut reader = Reader::new(source);
    reader.tex(0, source.len());
    reader.end_word();
    let mut next = 0;
    while let Some(((from, to), (start, end))) = reader.notes.get(next).copied() {
        next += 1;
        reader.push(Kind::Break, "note", start, end);
        reader.tex(from, to);
        reader.end_word();
    }
    reader.tokens
}

/// The numbers between dollar signs in `text`, each as a range of its `tokens`:
/// the first has the sign that opens it, and the last the one that closes it.
pub(super) fn numbers(text: &str, tokens: &[Token]) -> Vec<Range<usize>> {
    let written = |token: &Token| &text[token.start..token.end];
    let opens = |token: &Token| {
        matches!(token.kind, Kind::Word | Kind::Mark)
            && token.key != "$"
            && ["$", "\\(", "\\["]
                .iter()
                .any(|sign| written(token).starts_with(sign))
    };
    let closes = |token: &Token| {
        ["$", "\\)", "\\]"]
            .iter()
            .any(|sign| written(token).ends_with(sign))
    };
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(start) = (from..tokens.len()).find(|at| opens(&tokens[*at])) {
        from = (start..tokens.len())
            .find(|at| closes(&tokens[*at]))
            .unwrap_or(start)
            + 1;
        found.push(start..from);
    }
    found
}

/// A token of such a number, or all of it, without the signs around it.
pub(super) fn digits(written: &str) -> &str {
    let digit = |c: char| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '−' | '+' | '%');
    let from = written.find(digit).unwrap_or(0);
    let to = written.trim_end_matches(|c| !digit(c)).len();
    &written[from..to.max(from)]
}

/// The whole number that has the tokens `part`, unless there is more to it than
/// digits and their marks.
pub(super) fn number_around(
    text: &str,
    tokens: &[Token],
    part: Range<usize>,
) -> Option<Range<usize>> {
    let joined = |at: usize| tokens[at - 1].end == tokens[at].start;
    let mut number = part;
    while number.start > 0 && joined(number.start) {
        number.start -= 1;
    }
    while number.end < tokens.len() && joined(number.end) {
        number.end += 1;
    }
    let last = |at: usize| matches!(&*tokens[at].key, "." | "," | "-");
    while number.len() > 1 && last(number.end - 1) {
        number.end -= 1;
    }
    // A footnote's own text comes later, and starts earlier in the file.
    let all = text.get(tokens[number.start].start..tokens[number.end - 1].end)?;
    is_number(&all.replace('−', "-")).then_some(number)
}

/// Whether an odd number of backslashes comes right before `at`.
pub(super) fn is_escaped(text: &str, at: usize) -> bool {
    text[..at].bytes().rev().take_while(|b| *b == b'\\').count() % 2 == 1
}

/// How many groups close in `text` without opening there, and the reverse.
pub(super) fn unpaired(text: &str) -> (usize, usize) {
    let (mut closes, mut opens) = (0, 0);
    for (at, c) in text.char_indices() {
        match c {
            '{' if !is_escaped(text, at) => opens += 1,
            '}' if !is_escaped(text, at) && opens > 0 => opens -= 1,
            '}' if !is_escaped(text, at) => closes += 1,
            _ => {}
        }
    }
    (closes, opens)
}

/// Whether a new paragraph starts within `text`.
pub(super) fn has_empty_line(text: &str) -> bool {
    text.match_indices('\n').any(|(at, _)| {
        let line = text[at + 1..].split_once('\n');
        line.is_some_and(|(line, _)| line.trim().is_empty())
    })
}

/// The end of the HTML tag that `text` starts with. Only the tags a PDF reader
/// writes are one: "age <x and income >y" compares two things.
pub(super) fn tag(text: &str) -> Option<usize> {
    static TAG: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r#"(?xi)^</?(?:a|b|blockquote|br|caption|center|code|dd|del|div|dl|dt|em|figcaption
            |figure|font|footer|h[1-6]|header|hr|i|img|ins|li|mark|ol|p|pre|s|small|span|strike
            |strong|sub|sup|table|tbody|td|tfoot|th|thead|tr|u|ul)
            (?:\s+[a-z][a-z-]*\s*=\s*(?:"[^"<>]*"|'[^'<>]*'))*\s*/?>"#,
        )
        .expect("valid tag pattern")
    });
    TAG.find(text).map(|tag| tag.end())
}

/// Text a PDF or Word reader produced: prose with formulas between dollar
/// signs and, at times, a tag.
pub(super) fn readable(text: &str) -> Vec<Token> {
    let mut reader = Reader::new(text);
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        let c = rest.chars().next().expect("inside the text");
        if c == '$' {
            match formula(text, at).filter(|_| !is_escaped(text, at)) {
                Some((inner, end)) => {
                    reader.formula((inner.start, inner.end), at, end);
                    at = end;
                }
                None => {
                    reader.mark('$', at, at + 1);
                    at += 1;
                }
            }
            continue;
        }
        if let Some(length) = tag(rest).filter(|_| c == '<') {
            reader.end_word();
            at += length;
            continue;
        }
        if rest.starts_with("...") {
            reader.mark('…', at, at + 3);
            at += 3;
            continue;
        }
        // Emphasis marks print nothing.
        if c != '*' {
            reader.character(c, at);
        }
        at += c.len_utf8();
    }
    reader.end_word();
    reader.tokens
}
