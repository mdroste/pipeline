//! The paper as one text: the main file with every `\input` put where it is
//! written, and a record of which file and line each part came from.

use super::paths::{self, Index};
use super::tex::{self, regex};
use super::{Coverage, Folder, Skipped, MAX_SOURCE_BYTES, MAX_TEX_FILES};
use regex::Regex;
use std::collections::HashMap;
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
    /// Comments are blanked; nothing else is changed.
    pub text: String,
    segments: Vec<Segment>,
    /// Files read, in the order first reached; the main file is first.
    pub files: Vec<String>,
    pub includes: Vec<Include>,
    pub marks: Vec<Mark>,
    /// TeX includes that could not be found, so labels may be missing.
    pub unresolved: usize,
    /// Path macros such as `\newcommand{\tabdir}{../output/tables}`.
    macros: HashMap<String, String>,
    root_folder: String,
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

fn include_command() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\\(input|include|subfile|import|subimport)\b")
}

fn definition() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"\\(?:(?:re|provide)?newcommand\*?\s*\{?\s*|def\s*)\\([A-Za-z@]+)\s*\}?\s*\{([^{}#]{1,200})\}",
    )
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
}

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
    };
    flattener.expand(root);
    flattener.flat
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
        let text = tex::without_comments(&raw);
        let file = match self.flat.files.iter().position(|known| known == path) {
            Some(file) => file,
            None => {
                self.flat.files.push(path.to_owned());
                self.flat.files.len() - 1
            }
        };
        self.stack.push(path.to_owned());
        let from = paths::folder(path).to_owned();
        let mut cursor = 0;
        let mut line = 1;
        for command in include_command().captures_iter(&text) {
            let whole = command.get(0).expect("match");
            if whole.start() < cursor {
                continue;
            }
            let Some((target, end, beside_file)) = include_target(&text, &command[1], whole.end())
            else {
                continue;
            };
            self.push(file, &raw, &text, cursor, whole.start(), line);
            line += text[cursor..end].matches('\n').count();
            cursor = end;
            // `\subimport` is relative to the file holding it; the rest are
            // relative to the main file, which `resolve` tries first.
            let base = if beside_file {
                from.clone()
            } else {
                String::new()
            };
            let resolved = if beside_file {
                self.flat
                    .written_out(&target)
                    .and_then(|target| paths::join(&base, &target))
                    .map(|plain| match self.index.exact(&plain) {
                        Some(found) => (found.to_owned(), true),
                        None => match self.index.exact(&format!("{plain}.tex")) {
                            Some(found) => (found.to_owned(), true),
                            None => (plain, false),
                        },
                    })
            } else {
                self.flat.resolve(self.index, &target, &from, &[], &["tex"])
            };
            let Some((resolved, exists)) = resolved else {
                self.skip(&target, "Included source could not be resolved");
                continue;
            };
            self.flat.includes.push(Include {
                at: self.flat.text.len(),
                path: resolved.clone(),
                exists,
            });
            if !inlined(&resolved) {
                continue;
            }
            if exists {
                self.expand(&resolved);
                self.flat.text.push('\n');
            } else {
                self.skip(&resolved, "Included source is missing");
            }
        }
        self.push(file, &raw, &text, cursor, text.len(), line);
        self.stack.pop();
    }

    /// Append `text[from..to]` of one file, noting its markers and macros.
    fn push(&mut self, file: usize, raw: &str, text: &str, from: usize, to: usize, line: usize) {
        if to <= from {
            return;
        }
        let start = self.flat.text.len();
        self.flat.segments.push(Segment { start, file, line });
        // Blanking comments keeps every offset, so `raw` and `text` line up.
        let (raw, text) = (&raw[from..to], &text[from..to]);
        for mark in comment_mark().captures_iter(raw) {
            self.flat.marks.push(Mark {
                at: start + mark.get(0).expect("match").start(),
                kind: mark[1].to_owned(),
                text: tex::clip(mark[2].trim(), 160),
            });
        }
        for mark in command_mark().captures_iter(text) {
            self.flat.marks.push(Mark {
                at: start + mark.get(0).expect("match").start(),
                kind: mark[1].to_ascii_uppercase(),
                text: tex::clip(mark[2].trim(), 160),
            });
        }
        for definition in definition().captures_iter(text) {
            self.flat
                .macros
                .insert(definition[1].to_owned(), definition[2].trim().to_owned());
        }
        self.flat.text.push_str(text);
    }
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
            if command != "input" {
                return None;
            }
            let start = tex::skip_space(text, after);
            if start == after {
                return None;
            }
            let end = text[start..]
                .find(|c: char| c.is_whitespace() || c == '\\' || c == '}')
                .map_or(text.len(), |i| start + i);
            (end > start).then(|| (text[start..end].to_owned(), end, false))
        }
    }
}
