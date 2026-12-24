//! The paper as one text: the main file with every `\input` put where it is
//! written, and a record of which file and line each part came from.
//!
//! A macro of the paper that includes a file, shows a graphic or sets a label
//! is written out where it is used, so `\esttable{t1}` reads as the `\input`
//! it stands for. No other macro is expanded.

use super::paths::{self, Index};
use super::tex::{self, regex};
use super::{Coverage, Folder, Skipped, MAX_SOURCE_BYTES, MAX_TEX_FILES};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

/// A run of the flat text that came from one file without interruption.
struct Segment {
    start: usize,
    file: usize,
    /// The line of `file` this run starts on, from 1.
    line: usize,
}

/// A file the paper includes, and where its content would begin.
pub(super) struct Include {
    pub at: usize,
    pub path: String,
    pub exists: bool,
}

/// A `TODO` or similar, by where it is in the flat text.
pub(super) struct Mark {
    pub at: usize,
    pub kind: String,
    pub text: String,
}

#[derive(Default)]
pub(super) struct Flat {
    /// Comments, and what LaTeX leaves out or prints as typed, are blanked.
    /// Nothing else is changed.
    pub text: String,
    segments: Vec<Segment>,
    /// Files read, in the order first reached; the main file is first.
    pub files: Vec<String>,
    pub includes: Vec<Include>,
    pub marks: Vec<Mark>,
    /// TeX includes that could not be found, so labels may be missing.
    pub unresolved: usize,
    /// A macro or an environment this reading does not follow is used, and
    /// sets a label or includes a file, so labels may be missing.
    pub unfollowed: bool,
    /// Path macros such as `\newcommand{\tabdir}{../output/tables}`.
    macros: HashMap<String, String>,
    root_folder: String,
}

/// A macro that includes a file, shows a graphic or sets a label.
#[derive(Clone)]
struct Wrapper {
    /// How many arguments it takes, the optional one included.
    arguments: usize,
    /// What the first argument is when `[...]` is left out, if it may be.
    default: Option<String>,
    body: String,
    /// It sets a label or includes a file, itself or by another macro.
    labels: bool,
}

impl Flat {
    /// An empty text for a reader of another format to fill with `append`.
    /// `root` is the paper's main file.
    pub(super) fn assembled(root: &str) -> Flat {
        Flat {
            root_folder: paths::folder(root).to_owned(),
            ..Flat::default()
        }
    }

    /// Add `text`, which is `path` from its line `line` on. The file is noted
    /// even when the text is empty.
    pub(super) fn append(&mut self, path: &str, line: usize, text: &str) {
        let file = match self.files.iter().position(|known| known == path) {
            Some(file) => file,
            None => {
                self.files.push(path.to_owned());
                self.files.len() - 1
            }
        };
        if text.is_empty() {
            return;
        }
        self.segments.push(Segment {
            start: self.text.len(),
            file,
            line,
        });
        self.text.push_str(text);
    }

    /// The file and line that produced the flat text at `at`.
    pub(super) fn locate(&self, at: usize) -> (&str, usize) {
        let index = self
            .segments
            .partition_point(|segment| segment.start <= at)
            .saturating_sub(1);
        let Some(segment) = self.segments.get(index) else {
            return ("", 1);
        };
        let upto = at.min(self.text.len());
        let lines = self.text.as_bytes()[segment.start.min(upto)..upto]
            .iter()
            .filter(|&&byte| byte == b'\n')
            .count();
        (&self.files[segment.file], segment.line + lines)
    }

    /// The file lines the flat text from `from` up to `to` came from: one
    /// `(path, first line, last line)` for each uninterrupted stretch of a file.
    pub(super) fn lines(&self, from: usize, to: usize) -> Vec<(&str, usize, usize)> {
        let to = to.min(self.text.len());
        let mut found = Vec::new();
        for (index, segment) in self.segments.iter().enumerate() {
            let end = self
                .segments
                .get(index + 1)
                .map_or(self.text.len(), |next| next.start);
            let start = segment.start.max(from);
            let stop = end.min(to);
            if start >= stop {
                continue;
            }
            let (path, first) = self.locate(start);
            // The last character of the stretch, so a closing newline does
            // not reach into the next line.
            let (_, last) = self.locate(stop - 1);
            found.push((path, first, last.max(first)));
        }
        found
    }

    /// The folder of the main file, `""` at the top level. LaTeX resolves
    /// relative paths from here.
    pub(super) fn root_folder(&self) -> &str {
        &self.root_folder
    }

    /// `target` with known path macros written out, or `None` when a macro or
    /// argument remains that this reading cannot follow.
    pub(super) fn written_out(&self, target: &str) -> Option<String> {
        let mut text = target.trim().trim_matches('"').to_owned();
        for _ in 0..4 {
            if !text.contains('\\') {
                break;
            }
            let mut out = String::with_capacity(text.len());
            let bytes = text.as_bytes();
            let mut at = 0;
            let mut changed = false;
            while at < bytes.len() {
                if bytes[at] != b'\\' {
                    let next = text[at..].find('\\').map_or(text.len(), |i| at + i);
                    out.push_str(&text[at..next]);
                    at = next;
                    continue;
                }
                let mut end = at + 1;
                while bytes
                    .get(end)
                    .is_some_and(|b| b.is_ascii_alphabetic() || *b == b'@')
                {
                    end += 1;
                }
                match self.macros.get(&text[at + 1..end]) {
                    Some(value) => {
                        out.push_str(value);
                        changed = true;
                        // `\tabdir/` and `\tabdir /` both end the name.
                        at = end;
                    }
                    None => {
                        out.push_str(&text[at..end.max(at + 1)]);
                        at = end.max(at + 1);
                    }
                }
            }
            text = out;
            if !changed {
                break;
            }
        }
        (!text.contains('\\') && !text.contains('#') && !text.trim().is_empty())
            .then(|| text.trim().to_owned())
    }

    /// The project file a TeX path names. `from` is the folder of the file
    /// holding the command; `folders` are extra places to look, relative to
    /// the main file; `extensions` are tried when the name alone is no file.
    /// Returns the path and whether the file exists; a missing file gets the
    /// most likely path.
    pub(super) fn resolve(
        &self,
        index: &Index<'_>,
        target: &str,
        from: &str,
        folders: &[String],
        extensions: &[&str],
    ) -> Option<(String, bool)> {
        let target = self.written_out(target)?;
        let mut bases = vec![self.root_folder.clone()];
        for folder in folders {
            bases.extend(paths::join_folder(&self.root_folder, folder));
        }
        if !bases.iter().any(|base| base == from) {
            bases.push(from.to_owned());
        }
        let mut guess = None;
        for base in &bases {
            let Some(plain) = paths::join(base, &target) else {
                continue;
            };
            if let Some(found) = index.exact(&plain) {
                return Some((found.to_owned(), true));
            }
            for extension in extensions {
                if let Some(found) = index.exact(&format!("{plain}.{extension}")) {
                    return Some((found.to_owned(), true));
                }
            }
            guess.get_or_insert_with(|| {
                match (paths::extension(&plain).is_empty(), extensions.first()) {
                    (true, Some(extension)) => format!("{plain}.{extension}"),
                    _ => plain,
                }
            });
        }
        guess.map(|path| (path, false))
    }
}

fn comment_mark() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"%[^\n]*?\b(TODO|FIXME|XXX)\b:?[ \t]*([^\n]*)")
}

fn command_mark() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\(todo|fixme)\b\s*(?:\[[^\]]*\])?\s*\{([^{}]*)\}",
    )
}

/// Files that are TeX source when included, and so are read in place.
fn inlined(path: &str) -> bool {
    matches!(paths::extension(path).as_str(), "tex" | "ltx" | "")
}

struct Flattener<'a> {
    folder: &'a Folder<'a>,
    index: &'a Index<'a>,
    coverage: &'a mut Coverage,
    flat: Flat,
    /// Files being read now, outermost first, so a file cannot include itself.
    stack: Vec<String>,
    read: usize,
    wrappers: HashMap<String, Wrapper>,
    /// Macros and environments that set a label or include a file, and whose
    /// use cannot be read.
    unfollowed: HashSet<String>,
    /// How much text macros have been written out to so far.
    written: usize,
}

/// One file's text, or a macro's written out, as it is put in place.
#[derive(Clone, Copy)]
struct Source<'a> {
    file: usize,
    /// The folder of the file.
    folder: &'a str,
    /// The text with its comments, and without them. Offsets are the same.
    raw: &'a str,
    text: &'a str,
    /// The line `text` starts on.
    line: usize,
    /// How many macros deep it is.
    depth: usize,
}

/// The most text macros are written out to, and how deep one may lie in
/// another, so a macro that uses itself comes to an end.
const MAX_WRITTEN: usize = 4 * 1024 * 1024;
const MAX_DEPTH: usize = 5;

/// Read `root` and everything it includes.
pub(super) fn flatten(
    folder: &Folder<'_>,
    index: &Index<'_>,
    root: &str,
    coverage: &mut Coverage,
) -> Flat {
    let mut flattener = Flattener {
        folder,
        index,
        coverage,
        flat: Flat {
            root_folder: paths::folder(root).to_owned(),
            ..Flat::default()
        },
        stack: Vec::new(),
        read: 0,
        wrappers: HashMap::new(),
        unfollowed: HashSet::new(),
        written: 0,
    };
    flattener.expand(root);
    flattener.flat
}

/// Commands that put a file in place.
fn includes(name: &str) -> bool {
    matches!(
        name,
        "input" | "include" | "subfile" | "import" | "subimport" | "@@input"
    )
}

/// Commands that start a definition `define` reads.
fn defines(name: &str) -> bool {
    matches!(
        name,
        "newcommand"
            | "renewcommand"
            | "providecommand"
            | "DeclareRobustCommand"
            | "NewDocumentCommand"
            | "RenewDocumentCommand"
            | "ProvideDocumentCommand"
            | "DeclareDocumentCommand"
            | "def"
            | "edef"
            | "gdef"
            | "xdef"
            | "let"
    )
}

impl Flattener<'_> {
    fn skip(&mut self, path: &str, reason: &str) {
        self.flat.unresolved += 1;
        self.coverage.complete = false;
        if self.coverage.skipped.len() < 50 {
            self.coverage.skipped.push(Skipped {
                path: path.to_owned(),
                reason: reason.to_owned(),
            });
        }
    }

    fn expand(&mut self, path: &str) {
        if self.stack.iter().any(|open| open == path) {
            return;
        }
        if self.stack.len() >= 10 || self.read >= MAX_TEX_FILES {
            self.flat.unresolved += 1;
            self.coverage.complete = false;
            return;
        }
        if self
            .index
            .size(path)
            .is_some_and(|size| size > MAX_SOURCE_BYTES)
        {
            self.skip(path, "Larger than 2 MB");
            return;
        }
        let Some(raw) = (self.folder.read)(path) else {
            self.skip(path, "Could not be read as text");
            return;
        };
        self.read += 1;
        let mut text = tex::without_inactive(tex::without_comments(&raw));
        if !self.stack.is_empty() {
            text = self.own_body(text);
        }
        let file = match self.flat.files.iter().position(|known| known == path) {
            Some(file) => file,
            None => {
                self.flat.files.push(path.to_owned());
                self.flat.files.len() - 1
            }
        };
        self.stack.push(path.to_owned());
        self.walk(Source {
            file,
            folder: paths::folder(path),
            raw: &raw,
            text: &text,
            line: 1,
            depth: 0,
        });
        self.stack.pop();
    }

    /// An included file that also compiles alone, as `subfiles` and
    /// `standalone` files do: only what is between its `\begin{document}` and
    /// `\end{document}` is part of the paper. The rest is blanked, once its
    /// macros are known.
    fn own_body(&mut self, text: String) -> String {
        const OPEN: &str = "\\begin{document}";
        let Some(from) = text.find(OPEN) else {
            return text;
        };
        let body = from + OPEN.len();
        let Some(to) = text[body..].find("\\end{document}").map(|at| body + at) else {
            return text;
        };
        let mut read = 0;
        for (name, start, after) in tex::commands(&text[..from]) {
            if start >= read && defines(name) {
                read = self
                    .define(&text[..from], name, after, true)
                    .unwrap_or(after);
            }
        }
        let end = text.len();
        tex::blanked(text, &[(0, body), (to, end)])
    }

    /// Put `source` in place, and what it includes where it is included.
    fn walk(&mut self, source: Source<'_>) {
        let text = source.text;
        // What has been put in place, the line that is on, and what has been
        // read: a definition is read whole, and put in place with what follows.
        let mut cursor = 0;
        let mut line = source.line;
        let mut read = 0;
        for (name, start, after) in tex::commands(text) {
            if start < read {
                continue;
            }
            if defines(name) {
                read = self.define(text, name, after, false).unwrap_or(after);
            } else if matches!(name, "newenvironment" | "renewenvironment") {
                read = self.define_environment(text, after).unwrap_or(after);
            } else if name == "begin" && !self.unfollowed.is_empty() {
                self.flat.unfollowed |= tex::braced(text, after)
                    .is_some_and(|(name, _)| self.unfollowed.contains(&format!("begin {name}")));
            } else if self.unfollowed.contains(name) {
                self.flat.unfollowed = true;
            } else if includes(name) {
                let Some((target, end, beside_file)) = include_target(text, name, after) else {
                    continue;
                };
                // An argument of a definition this reading does not follow.
                if target.contains('#') {
                    continue;
                }
                self.push(source, cursor, start, line);
                line += breaks(&text[cursor..end]);
                (cursor, read) = (end, end);
                self.include(&target, beside_file, source.folder);
            } else if let Some(wrapper) = self.wrappers.get(name) {
                if source.depth >= MAX_DEPTH {
                    continue;
                }
                let use_of = write_out(wrapper, text, after);
                let Some((written, end)) = use_of.filter(|_| self.written < MAX_WRITTEN) else {
                    // What it includes or labels is not known.
                    self.flat.unfollowed |= wrapper.labels;
                    continue;
                };
                self.written += written.len() + 1;
                self.push(source, cursor, start, line);
                let (at, noted) = (self.flat.text.len(), self.flat.marks.len());
                self.comment_marks(&source.raw[start..end]);
                for mark in &mut self.flat.marks[noted..] {
                    mark.at = at;
                }
                // On one line, so all of it is where the macro is used.
                self.walk(Source {
                    raw: &written,
                    text: &written,
                    line: line + breaks(&text[cursor..start]),
                    depth: source.depth + 1,
                    ..source
                });
                line += breaks(&text[cursor..end]);
                (cursor, read) = (end, end);
            }
        }
        self.push(source, cursor, text.len(), line);
    }

    /// The file `target` names, in place. `from` is the folder of the file
    /// that includes it.
    fn include(&mut self, target: &str, beside_file: bool, from: &str) {
        // `\subimport` is relative to the file holding it; the rest are
        // relative to the main file, which `resolve` tries first.
        let resolved = if beside_file {
            self.flat
                .written_out(target)
                .and_then(|target| paths::join(from, &target))
                .map(|plain| match self.index.exact(&plain) {
                    Some(found) => (found.to_owned(), true),
                    None => match self.index.exact(&format!("{plain}.tex")) {
                        Some(found) => (found.to_owned(), true),
                        None => (plain, false),
                    },
                })
        } else {
            self.flat.resolve(self.index, target, from, &[], &["tex"])
        };
        let Some((resolved, exists)) = resolved else {
            self.skip(target, "Included source could not be resolved");
            return;
        };
        self.flat.includes.push(Include {
            at: self.flat.text.len(),
            path: resolved.clone(),
            exists,
        });
        if !inlined(&resolved) {
            return;
        }
        if exists {
            self.expand(&resolved);
            self.flat.text.push('\n');
        } else {
            self.skip(&resolved, "Included source is missing");
        }
    }

    /// Read the definition a command starts, and keep it when it is a path or
    /// a wrapper. `after` is just past the command; the end of the definition
    /// is returned. With `keep`, a macro already known stays as it is.
    fn define(&mut self, text: &str, command: &str, after: usize, keep: bool) -> Option<usize> {
        let at = after + usize::from(text[after..].starts_with('*'));
        // `{\name}` or `\name`.
        let (name, mut at) = match tex::braced(text, at) {
            Some((name, end)) => (name.trim().strip_prefix('\\')?, end),
            None => {
                let start = tex::skip_space(text, at);
                if !text[start..].starts_with('\\') {
                    return None;
                }
                tex::command(text, start)
            }
        };
        if name.is_empty() {
            return None;
        }
        let known = self.wrappers.contains_key(name) || self.flat.macros.contains_key(name);
        let keep =
            known && (keep || command.starts_with("provide") || command.starts_with("Provide"));
        if command == "let" {
            // `\let\estinput=\input`, or without the sign.
            let mut start = tex::skip_space(text, at);
            if text[start..].starts_with('=') {
                start = tex::skip_space(text, start + 1);
            }
            if !text[start..].starts_with('\\') {
                return Some(at);
            }
            let (other, end) = tex::command(text, start);
            let wrapper = match other {
                "input" | "include" | "@@input" => Some(Wrapper {
                    arguments: 1,
                    default: None,
                    body: "\\input{#1}".into(),
                    labels: true,
                }),
                other => self.wrappers.get(other).cloned(),
            };
            if let Some(wrapper) = wrapper.filter(|_| !keep && !built_in(name)) {
                self.wrappers.insert(name.to_owned(), wrapper);
            }
            return Some(end);
        }
        let mut arguments = 0;
        let mut default = None;
        // Whether a use could be read: not one with delimiters or options
        // beyond a first one.
        let mut plain = true;
        if command.ends_with("DocumentCommand") {
            let (spec, end) = tex::braced(text, at)?;
            at = end;
            let mut spec = spec.trim();
            if let Some(rest) = spec.strip_prefix('o') {
                (default, arguments, spec) = (Some(String::new()), 1, rest);
            } else if let Some((given, end)) =
                spec.strip_prefix('O').and_then(|rest| tex::braced(rest, 0))
            {
                (default, arguments, spec) = (Some(given.to_owned()), 1, &spec[1 + end..]);
            }
            let mandatory = spec.replace([' ', '+', '\n'], "");
            plain = mandatory.bytes().all(|byte| byte == b'm');
            arguments += mandatory.len();
        } else if command.ends_with("def") {
            let brace = at + text[at..].find('{')?;
            let parameters = text[at..brace].trim();
            arguments = parameters.matches('#').count();
            plain = (1..=arguments).map(|n| format!("#{n}")).collect::<String>() == parameters;
            at = brace;
        } else {
            if let Some((count, end)) = tex::bracketed(text, at) {
                arguments = count.trim().parse().ok()?;
                at = end;
                if let Some((given, end)) = tex::bracketed(text, at) {
                    default = Some(given.to_owned());
                    at = end;
                }
            }
        }
        let (body, end) = tex::braced(text, at)?;
        if keep || built_in(name) {
            return Some(end);
        }
        self.wrappers.remove(name);
        self.unfollowed.remove(name);
        let labels = self.sets_labels(body);
        let wraps = labels
            || tex::commands(body)
                .any(|(name, _, _)| name == "includegraphics" || self.wrappers.contains_key(name));
        if wraps && plain && arguments <= 9 && body.len() <= 20_000 {
            self.wrappers.insert(
                name.to_owned(),
                Wrapper {
                    arguments,
                    default,
                    body: body.to_owned(),
                    labels,
                },
            );
        } else if arguments == 0 && body.len() <= 200 && !body.contains(['{', '}', '#']) {
            self.flat
                .macros
                .insert(name.to_owned(), body.trim().to_owned());
        } else if labels {
            self.unfollowed.insert(name.to_owned());
        }
        Some(end)
    }

    /// Whether `body` sets a label or includes a file, itself or by a macro.
    fn sets_labels(&self, body: &str) -> bool {
        tex::commands(body).any(|(name, _, _)| {
            includes(name)
                || name == "label"
                || self.unfollowed.contains(name)
                || self.wrappers.get(name).is_some_and(|known| known.labels)
        })
    }

    /// Read the definition of an environment, whose uses are not written out.
    fn define_environment(&mut self, text: &str, after: usize) -> Option<usize> {
        let at = after + usize::from(text[after..].starts_with('*'));
        let (name, mut at) = tex::braced(text, at)?;
        while let Some((_, end)) = tex::bracketed(text, at) {
            at = end;
        }
        let (begin, end) = tex::braced(text, at)?;
        let (_, end) = tex::braced(text, end)?;
        let name = format!("begin {}", name.trim());
        if self.sets_labels(begin) {
            self.unfollowed.insert(name);
        } else {
            self.unfollowed.remove(&name);
        }
        Some(end)
    }

    /// Append `text[from..to]` of `source`, which is on `line` there, and
    /// note its markers.
    fn push(&mut self, source: Source<'_>, from: usize, to: usize, line: usize) {
        if to <= from {
            return;
        }
        let start = self.flat.text.len();
        self.flat.segments.push(Segment {
            start,
            file: source.file,
            line,
        });
        let text = &source.text[from..to];
        if source.depth == 0 {
            self.comment_marks(&source.raw[from..to]);
        }
        for mark in command_mark().captures_iter(text) {
            self.flat.marks.push(Mark {
                at: start + mark.get(0).expect("match").start(),
                kind: mark[1].to_ascii_uppercase(),
                text: tex::clip(mark[2].trim(), 160),
            });
        }
        self.flat.text.push_str(text);
    }

    /// Note the markers in comments of `raw`, which is about to be put in
    /// place.
    fn comment_marks(&mut self, raw: &str) {
        let start = self.flat.text.len();
        for mark in comment_mark().captures_iter(raw) {
            self.flat.marks.push(Mark {
                at: start + mark.get(0).expect("match").start(),
                kind: mark[1].to_owned(),
                text: tex::clip(mark[2].trim(), 160),
            });
        }
    }
}

/// Commands this reading knows by name, whatever the paper makes of them.
fn built_in(name: &str) -> bool {
    includes(name)
        || defines(name)
        || matches!(
            name,
            "begin"
                | "end"
                | "includegraphics"
                | "label"
                | "caption"
                | "ref"
                | "cite"
                | "chapter"
                | "section"
                | "subsection"
                | "appendix"
                | "title"
                | "author"
        )
}

fn breaks(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}

/// What a use of a wrapper stands for, on one line, and where the use ends.
/// `after` is just past the macro's name. `None` when an argument could not
/// be read.
fn write_out(wrapper: &Wrapper, text: &str, after: usize) -> Option<(String, usize)> {
    let mut at = after;
    let mut arguments: Vec<&str> = Vec::with_capacity(wrapper.arguments);
    if let Some(default) = &wrapper.default {
        match tex::bracketed(text, at) {
            Some((given, end)) => {
                arguments.push(given);
                at = end;
            }
            None => arguments.push(default),
        }
    }
    while arguments.len() < wrapper.arguments {
        let (given, end) = tex::braced(text, at)?;
        arguments.push(given);
        at = end;
    }
    let mut out = String::with_capacity(wrapper.body.len() + 64);
    let mut rest = wrapper.body.as_str();
    while let Some(mark) = rest.find('#') {
        out.push_str(&rest[..mark]);
        rest = &rest[mark + 1..];
        let number = rest.bytes().next().filter(u8::is_ascii_digit);
        if let Some(argument) =
            number.and_then(|digit| arguments.get(usize::from(digit).checked_sub(49)?))
        {
            // `\@@input#1` ends its name where the argument starts.
            let name = out.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '@');
            if name.len() < out.len() && name.ends_with('\\') {
                out.push(' ');
            }
            out.push_str(argument);
            rest = &rest[1..];
        } else {
            out.push('#');
        }
    }
    out.push_str(rest);
    Some((out.replace(['\n', '\r'], " "), at))
}

/// The path an include command names, the offset past the command, and
/// whether the path is relative to the file holding the command.
fn include_target(text: &str, command: &str, after: usize) -> Option<(String, usize, bool)> {
    match command {
        "import" | "subimport" => {
            let (folder, next) = tex::braced(text, after)?;
            let (file, end) = tex::braced(text, next)?;
            let folder = folder.trim().trim_end_matches('/');
            let path = if folder.is_empty() {
                file.trim().to_owned()
            } else {
                format!("{folder}/{}", file.trim())
            };
            Some((path, end, command == "subimport"))
        }
        _ => {
            if let Some((path, end)) = tex::braced(text, after) {
                return Some((path.trim().to_owned(), end, false));
            }
            // The plain TeX form: `\input name`, ended by a space.
            if !matches!(command, "input" | "@@input") {
                return None;
            }
            let start = tex::skip_space(text, after);
            // `\@@input#1` takes its argument with no space before it.
            if start == after && command == "input" {
                return None;
            }
            let end = text[start..]
                .find(|c: char| c.is_whitespace() || c == '\\' || c == '}')
                .map_or(text.len(), |i| start + i);
            (end > start).then(|| (text[start..end].to_owned(), end, false))
        }
    }
}
