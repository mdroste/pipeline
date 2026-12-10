//! What the paper says about one table or figure: the notes printed with it
//! and the sentences that refer to it, each with its file and line. Read from
//! the paper's LaTeX source; the model reads the paper itself for the rest.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;

const MAX_NOTES: usize = 6;
const MAX_MENTIONS: usize = 12;
const MAX_QUOTE_CHARS: usize = 900;
/// How far a float is searched for its end.
const MAX_FLOAT_LINES: usize = 400;

/// Text of the paper at one place.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct Quote {
    pub path: String,
    pub line: usize,
    pub text: String,
}

fn float_begin() -> &'static Regex {
    static FOUND: OnceLock<Regex> = OnceLock::new();
    FOUND.get_or_init(|| {
        Regex::new(r"\\begin\{((?:sideways)?(?:table|figure)\*?|longtable)\}")
            .expect("a valid pattern")
    })
}

fn reference() -> &'static Regex {
    static FOUND: OnceLock<Regex> = OnceLock::new();
    FOUND.get_or_init(|| Regex::new(r"\\[A-Za-z]*ref\*?\{([^}]*)\}").expect("a valid pattern"))
}

fn note_command() -> &'static Regex {
    static FOUND: OnceLock<Regex> = OnceLock::new();
    FOUND.get_or_init(|| {
        Regex::new(
            r"\\(?:floatfoot|fignotes?|tabnotes?|figurenotes?|tablenotes?|notes?|legend|caption\*)\s*\{|\\begin\{tablenotes\}",
        )
        .expect("a valid pattern")
    })
}

fn layout_command() -> &'static Regex {
    static FOUND: OnceLock<Regex> = OnceLock::new();
    FOUND.get_or_init(|| {
        Regex::new(r"\\multicolumn\{[^}]*\}\{[^}]*\}|\\[A-Za-z]+\*?|[{}\[\]&$]")
            .expect("a valid pattern")
    })
}

/// The line without its LaTeX comment.
fn uncommented(line: &str) -> &str {
    let bytes = line.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'%' && (index == 0 || bytes[index - 1] != b'\\') {
            return &line[..index];
        }
    }
    line
}

fn squeezed(text: &str) -> String {
    let joined = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if joined.chars().count() <= MAX_QUOTE_CHARS {
        return joined;
    }
    let mut cut: String = joined.chars().take(MAX_QUOTE_CHARS).collect();
    cut.push('…');
    cut
}

/// The first and last line (1-based) of the float that holds `line`.
pub(super) fn float_range(lines: &[&str], line: usize) -> (usize, usize) {
    let at = line.clamp(1, lines.len().max(1));
    let mut start = at;
    let mut environment = None;
    for number in (at.saturating_sub(80).max(1)..=at).rev() {
        let Some(text) = lines.get(number - 1) else {
            continue;
        };
        if let Some(found) = float_begin().captures(uncommented(text)) {
            start = number;
            environment = Some(found[1].to_owned());
            break;
        }
    }
    let last = lines.len().min(start + MAX_FLOAT_LINES);
    let end = environment
        .and_then(|name| {
            let close = format!("\\end{{{name}}}");
            (at..=last).find(|number| {
                lines
                    .get(number - 1)
                    .is_some_and(|text| uncommented(text).contains(&close))
            })
        })
        .unwrap_or_else(|| lines.len().min(at + 40));
    (start, end.max(at))
}

/// Whether a line opens a note: a notes command, or text that begins
/// "Notes:" or "Source:" once its layout commands are set aside.
fn opens_note(line: &str) -> bool {
    let line = uncommented(line);
    if note_command().is_match(line) {
        return true;
    }
    let plain = layout_command().replace_all(line, " ");
    let plain = plain.trim_start().to_ascii_lowercase();
    ["notes", "note", "sources", "source"].iter().any(|word| {
        plain
            .strip_prefix(word)
            .is_some_and(|rest| rest.starts_with(':') || rest.starts_with('.'))
    })
}

/// Notes among `lines[from..=to]`, each as one passage.
pub(super) fn notes(path: &str, lines: &[&str], from: usize, to: usize) -> Vec<Quote> {
    let mut found = Vec::new();
    let mut number = from.max(1);
    while number <= to.min(lines.len()) && found.len() < MAX_NOTES {
        if !opens_note(lines[number - 1]) {
            number += 1;
            continue;
        }
        // The note runs to a blank line, the end of its environment, or the
        // end of the float, and no further than a dozen lines.
        let in_notes = uncommented(lines[number - 1]).contains("\\begin{tablenotes}");
        let mut end = number;
        while end < to.min(lines.len()) && end - number < 12 {
            let next = uncommented(lines[end]);
            let stops = if in_notes {
                uncommented(lines[end - 1]).contains("\\end{tablenotes}")
            } else {
                next.trim().is_empty()
                    || next.contains("\\end{")
                    || next.contains("\\begin{")
                    || next.contains("\\label{")
            };
            if stops {
                break;
            }
            end += 1;
        }
        let text = squeezed(
            &lines[number - 1..end]
                .iter()
                .map(|line| uncommented(line))
                .collect::<Vec<_>>()
                .join(" "),
        );
        if !text.is_empty() {
            found.push(Quote {
                path: path.to_owned(),
                line: number,
                text,
            });
        }
        number = end + 1;
    }
    found
}

/// What finds an exhibit in running text.
pub(super) struct Target {
    label: Option<String>,
    named: Option<Regex>,
}

impl Target {
    pub fn new(kind: &str, number: Option<&str>, label: Option<&str>) -> Self {
        let words = if kind == "figure" {
            r"figures?|figs?\."
        } else {
            r"tables?|tabs?\."
        };
        let named = number
            .map(str::trim)
            .filter(|number| !number.is_empty())
            .and_then(|number| {
                Regex::new(&format!(
                    r"(?i)\b(?:{words})[~\s]+{}(?:[^0-9A-Za-z.]|\.\s|\.?$)",
                    regex::escape(number)
                ))
                .ok()
            });
        Self {
            label: label.map(str::to_owned).filter(|label| !label.is_empty()),
            named,
        }
    }

    /// Where in the line the exhibit is referred to.
    fn found(&self, line: &str) -> Option<usize> {
        if let Some(label) = &self.label {
            for reference in reference().captures_iter(line) {
                let whole = reference.get(0).expect("the whole match");
                if reference[1].split(',').any(|name| name.trim() == label) {
                    return Some(whole.start());
                }
            }
        }
        self.named
            .as_ref()
            .and_then(|named| named.find(line))
            .map(|found| found.start())
    }
}

/// The sentence around byte `at` of `text`.
fn sentence(text: &str, at: usize) -> &str {
    let bytes = text.as_bytes();
    let ends = |index: usize| {
        matches!(bytes[index], b'.' | b'?' | b'!')
            && bytes.get(index + 1).is_some_and(u8::is_ascii_whitespace)
            && text[index + 1..]
                .trim_start()
                .chars()
                .next()
                .is_some_and(|next| next.is_uppercase() || next == '\\')
    };
    let start = (0..at.min(bytes.len()))
        .rev()
        .find(|index| ends(*index))
        .map_or(0, |index| index + 1);
    let end = (at..bytes.len())
        .find(|index| ends(*index))
        .map_or(bytes.len(), |index| index + 1);
    text[start..end].trim()
}

/// Sentences in one file of the paper that refer to the exhibit. Lines
/// `skip` are the exhibit's own float, which names itself.
pub(super) fn mentions(
    path: &str,
    lines: &[&str],
    target: &Target,
    skip: Option<(usize, usize)>,
    found: &mut Vec<Quote>,
) {
    for (index, raw) in lines.iter().enumerate() {
        if found.len() >= MAX_MENTIONS {
            return;
        }
        let number = index + 1;
        if skip.is_some_and(|(from, to)| (from..=to).contains(&number)) {
            continue;
        }
        let line = uncommented(raw);
        let Some(at) = target.found(line) else {
            continue;
        };
        // The paragraph around the line, so a sentence broken over lines is whole.
        let mut first = index;
        while first > 0 && index - first < 6 && !uncommented(lines[first - 1]).trim().is_empty() {
            first -= 1;
        }
        let mut last = index;
        while last + 1 < lines.len()
            && last - index < 6
            && !uncommented(lines[last + 1]).trim().is_empty()
        {
            last += 1;
        }
        let mut paragraph = String::new();
        let mut offset = 0;
        for (row, text) in lines[first..=last].iter().enumerate() {
            if first + row == index {
                offset = paragraph.len() + at;
            }
            paragraph.push_str(uncommented(text));
            paragraph.push(' ');
        }
        let text = squeezed(sentence(&paragraph, offset));
        if text.is_empty() || found.iter().any(|other| other.text == text) {
            continue;
        }
        found.push(Quote {
            path: path.to_owned(),
            line: number,
            text,
        });
    }
}
