//! Code chunks of a Quarto or R Markdown file: where each starts and ends,
//! its language, and the few options the map reads. `code` gives the file as
//! the script its chunks make up, for `code.rs` to read like any other.

use super::expr;
use super::tex::regex;
use regex::Regex;
use std::sync::OnceLock;

/// A line that opens a fenced block: its marker, how many of it, and the
/// text after them.
pub(super) fn opens(line: &str) -> Option<(u8, usize, &str)> {
    let trimmed = line.trim_start();
    let marker = *trimmed.as_bytes().first()?;
    if marker != b'`' && marker != b'~' {
        return None;
    }
    let length = trimmed.bytes().take_while(|byte| *byte == marker).count();
    let info = trimmed[length..].trim();
    // Backticks later on the line make it inline code, not a fence.
    (length >= 3 && !(marker == b'`' && info.contains('`'))).then_some((marker, length, info))
}

pub(super) fn closes(line: &str, marker: u8, length: usize) -> bool {
    let trimmed = line.trim();
    trimmed.len() >= length && trimmed.bytes().all(|byte| byte == marker)
}

/// What a chunk's header and its `#|` lines say.
#[derive(Debug, Default, Clone)]
pub(super) struct Options {
    pub language: String,
    pub label: Option<String>,
    pub fig_cap: Option<String>,
    pub tbl_cap: Option<String>,
    /// It makes several panels, so Quarto labels each: `fig-plots-1`.
    pub panels: bool,
    /// Child documents knitr reads in place of the chunk.
    pub children: Vec<String>,
    /// `eval` is off, so the chunk's code never runs.
    pub skipped: bool,
}

fn quoted(value: &str) -> Option<String> {
    let value = value.trim();
    ['"', '\'']
        .into_iter()
        .find(|quote| value.len() >= 2 && value.starts_with(*quote) && value.ends_with(*quote))
        .map(|_| value[1..value.len() - 1].to_owned())
        .filter(|inner| !inner.trim().is_empty())
}

fn strings(value: &str) -> Vec<String> {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r#""([^"\n]+)"|'([^'\n]+)'"#)
        .captures_iter(value)
        .filter_map(|found| found.get(1).or(found.get(2)))
        .map(|found| found.as_str().to_owned())
        .collect()
}

impl Options {
    /// One option. `bare` values are YAML, where text needs no quotes.
    fn set(&mut self, key: &str, value: &str, bare: bool) {
        let text = || {
            quoted(value).or_else(|| {
                let value = value.trim();
                (bare && !value.is_empty() && !value.starts_with(['|', '>', '[', '!']))
                    .then(|| value.to_owned())
            })
        };
        match key.trim() {
            "label" => self.label = text().or_else(|| Some(value.trim().to_owned())),
            "fig.cap" | "fig-cap" => self.fig_cap = text(),
            "tbl-cap" | "tbl.cap" | "tab.cap" => self.tbl_cap = text(),
            "fig-subcap" | "tbl-subcap" | "layout-ncol" | "layout-nrow" | "layout" => {
                self.panels = true;
            }
            "child" => {
                self.children = strings(value);
                if self.children.is_empty() && bare && !value.trim().is_empty() {
                    self.children.push(value.trim().to_owned());
                }
            }
            "eval" => {
                self.skipped = matches!(
                    value.trim().to_ascii_lowercase().as_str(),
                    "false" | "f" | "no"
                )
            }
            _ => {}
        }
    }

    /// An option line inside the chunk, as in `#| label: fig-event`.
    pub(super) fn line(&mut self, line: &str) -> bool {
        let line = line.trim_start();
        let Some(rest) = ["#|", "//|", "%%|", "*|", "--|"]
            .iter()
            .find_map(|mark| line.strip_prefix(mark))
        else {
            return false;
        };
        if let Some((key, value)) = rest.split_once(':') {
            self.set(key, value, true);
        }
        true
    }
}

/// The header of a chunk that runs: `{r label, fig.cap="..."}` or `{python}`.
/// A plain code block (`r`, `{.r}`) and a raw block (`{=latex}`) are `None`.
pub(super) fn header(info: &str) -> Option<Options> {
    let inside = info.strip_prefix('{')?;
    let inside = &inside[..inside.rfind('}')?];
    let end = inside
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .unwrap_or(inside.len());
    if end == 0 {
        return None;
    }
    let mut options = Options {
        language: inside[..end].to_ascii_lowercase(),
        ..Options::default()
    };
    for (place, piece) in expr::split_top(&inside[end..], b',')
        .into_iter()
        .enumerate()
    {
        let piece = piece.trim();
        match expr::split_top(piece, b'=').as_slice() {
            [key, value, ..] => options.set(key, value, false),
            // knitr takes the first bare word as the chunk's label.
            [label] if place == 0 && !label.trim().is_empty() => {
                options.label = Some(label.trim().trim_matches(['"', '\'']).to_owned());
            }
            _ => {}
        }
    }
    Some(options)
}

/// The name `code.rs` uses for a chunk's language, when it reads that language.
fn language(name: &str) -> Option<&'static str> {
    Some(match name {
        "r" => "r",
        "python" => "python",
        "julia" => "julia",
        "stata" => "stata",
        "matlab" | "octave" => "matlab",
        _ => return None,
    })
}

/// Stata and MATLAB each read alone; R, Python and Julia calls read alike.
fn family(language: &str) -> u8 {
    match language {
        "stata" => 1,
        "matlab" => 2,
        _ => 0,
    }
}

/// The file as a script: its chunks' code where it stands, and every other
/// byte a space, so a line number means the same in both. Returns the
/// language most of the code is in, or `None` when no chunk runs code this
/// map reads. Chunks in a language read differently from that one are blanked.
pub(super) fn code(text: &str) -> Option<(&'static str, String)> {
    /// The open fence: its character, its length, and where its body starts
    /// with the body's language, when the chunk runs code.
    type Fence = (u8, usize, Option<(usize, &'static str)>);
    // Each chunk body: where it starts and ends, and its language.
    let mut bodies: Vec<(usize, usize, &'static str)> = Vec::new();
    let mut open: Option<Fence> = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        match open {
            Some((marker, length, body)) => {
                if closes(line, marker, length) {
                    bodies.extend(body.map(|(from, language)| (from, start, language)));
                    open = None;
                }
            }
            None => {
                if let Some((marker, length, info)) = opens(line) {
                    let runs = header(info)
                        .filter(|options| !options.skipped)
                        .and_then(|options| language(&options.language));
                    open = Some((marker, length, runs.map(|language| (offset, language))));
                }
            }
        }
    }
    // A chunk the file never closes runs to its end.
    if let Some((_, _, Some((from, language)))) = open {
        bodies.push((from, text.len(), language));
    }
    let size = |wanted: &str| -> usize {
        bodies
            .iter()
            .filter(|(_, _, language)| *language == wanted)
            .map(|(from, to, _)| to - from)
            .sum()
    };
    let main = ["r", "python", "julia", "stata", "matlab"]
        .into_iter()
        .filter(|language| size(language) > 0)
        .max_by_key(|language| size(language))?;
    let mut out: Vec<u8> = text
        .bytes()
        .map(|byte| {
            if matches!(byte, b'\n' | b'\r') {
                byte
            } else {
                b' '
            }
        })
        .collect();
    for (from, to, language) in &bodies {
        if family(language) == family(main) {
            out[*from..*to].copy_from_slice(&text.as_bytes()[*from..*to]);
        }
    }
    // Whole lines were kept and every other byte is a space or a line break.
    String::from_utf8(out).ok().map(|code| (main, code))
}
