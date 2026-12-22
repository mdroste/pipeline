//! Reading "Figure 4. Title" lines: which text is a caption, and its parts.
//! A caption is known by its wording. The layout model's label only decides
//! how strict to be, because it often calls a caption a page header or text.

use super::ExhibitKind;
use regex::Regex;
use std::sync::LazyLock;

/// A caption longer than this in an ordinary text block is a paragraph.
const MAX_UNLABELED_CAPTION_CHARS: usize = 300;
const MAX_TITLE_CHARS: usize = 300;
const MAX_PANEL_TITLE_CHARS: usize = 160;

static CAPTION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?ix)^[\s*_\#>(\[]*
        (?:(?P<prefix>(?:(?:online|internet|web|supplementary|supplemental)\s+)?appendix
            |online|supplementary|supplemental|extended\s+data)\s+)?
        (?P<kind>fig(?:ure)?\.?|table)\s+
        (?:(?P<number>[a-z]{0,3}(?:[.-]?\d+)+[a-z]?)|(?P<roman>(?-i:[IVXL]+)))
        (?P<rest>[^\w].*|$)",
    )
    .expect("caption regex must compile")
});
static NOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^[\s*_]*(?:notes?|sources?)[\s*_]*[:.]").unwrap());
static INLINE_NOTE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\s*_]+(?:Notes?|Sources?|NOTES?|SOURCES?)[\s*_]*:").unwrap());
static PANEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:(?i:panel)\s+\(?([A-Za-z]|\d{1,2}|[ivx]+)\)?\s*[.:)—–-]?|\(([A-Za-z]|[ivx]+)\)|([A-Z])[.:)])\s*(|\D.*)$")
        .unwrap()
});
static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<[^<>]{1,400}>").unwrap());
static TEX_ESCAPE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([%$&#_])").unwrap());
static INLINE_MATH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\$([^$]{1,200})\$").unwrap());
static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[A-Za-z]{3,}").unwrap());
static TEX_COMMAND: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\([A-Za-z]+)\*?").unwrap());

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Caption {
    pub kind: ExhibitKind,
    /// "Appendix" in "Appendix Figure II", as printed.
    pub prefix: Option<String>,
    /// As printed: "4", "A1", "IV".
    pub number: String,
    pub title: String,
    /// Notes printed in the same block as the title.
    pub notes: String,
}

impl Caption {
    /// "Appendix Figure II".
    pub fn label(&self) -> String {
        let label = format!("{} {}", self.kind.noun(), self.number);
        match &self.prefix {
            Some(prefix) => format!("{prefix} {label}"),
            None => label,
        }
    }

    /// Whether two captions name the same exhibit, title aside.
    pub fn same_exhibit(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.number.eq_ignore_ascii_case(&other.number)
            && self.prefix == other.prefix
    }

    /// "(continued)" or "cont.", but not "Contributions by sector".
    pub fn is_continuation(&self) -> bool {
        let title = self.title.to_ascii_lowercase();
        let first = title
            .split(|c: char| !c.is_alphabetic())
            .find(|word| !word.is_empty());
        matches!(first, Some("continued" | "cont" | "contd"))
    }

    /// Numbered apart from the main text: "A1", "B.2", "Appendix Figure I".
    pub fn in_appendix(&self) -> bool {
        self.prefix.is_some()
            || (self.number.starts_with(|c: char| c.is_ascii_alphabetic())
                && self.number.contains(|c: char| c.is_ascii_digit()))
    }
}

/// The caption `text` opens with. `labeled` says the layout model already
/// calls the block a title, so a missing separator is forgiven. A sentence
/// such as "Figure 3 shows the response" is never a caption.
pub(super) fn parse_caption(text: &str, labeled: bool) -> Option<Caption> {
    let text = plain_text(text);
    let found = CAPTION.captures(&text)?;
    let roman = found.name("roman");
    let number = found.name("number").or(roman)?.as_str();
    let rest = found.name("rest").map_or("", |rest| rest.as_str());
    let rest = rest.trim_start_matches(['*', '_', ')', ']']).trim_start();
    let separated = rest.is_empty() || rest.starts_with(['.', ':', '—', '–', '-', '|']);
    if !separated {
        let opens_a_title = rest
            .starts_with(|c: char| c.is_uppercase() || c.is_ascii_digit() || "(\"“‘'".contains(c));
        if !labeled || roman.is_some() || !opens_a_title {
            return None;
        }
    }
    if !labeled && text.chars().count() > MAX_UNLABELED_CAPTION_CHARS {
        return None;
    }
    let title = rest
        .trim_start_matches(|c: char| ".:—–-|*_".contains(c) || c.is_whitespace())
        .trim();
    let (title, notes) = match INLINE_NOTE.find(title) {
        Some(note) => (&title[..note.start()], title[note.start()..].trim()),
        None if is_note(title) => ("", title),
        None => (title, ""),
    };
    Some(Caption {
        kind: if found["kind"].to_ascii_lowercase().starts_with("fig") {
            ExhibitKind::Figure
        } else {
            ExhibitKind::Table
        },
        prefix: found
            .name("prefix")
            .map(|prefix| title_case(prefix.as_str())),
        number: printed_number(number),
        title: clip(title.trim_end_matches(['*', '_', ' ']), MAX_TITLE_CHARS),
        notes: notes.trim_matches(['*', '_', ' ']).to_string(),
    })
}

/// "a1" prints as "A1", but the panel letter of "3b" stays lower case.
fn printed_number(number: &str) -> String {
    let digit = number
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(number.len());
    format!(
        "{}{}",
        number[..digit].to_ascii_uppercase(),
        &number[digit..]
    )
}

pub(super) fn is_note(text: &str) -> bool {
    NOTE.is_match(text.trim_start())
}

/// The letter and title of a panel heading: "Panel A: Men", "(b) Women",
/// "C. Investment".
pub(super) fn parse_panel(text: &str) -> Option<(String, String)> {
    let text = plain_text(text);
    let text = text.trim_matches(['*', '_', '#', ' ']);
    if text.is_empty() || text.chars().count() > MAX_PANEL_TITLE_CHARS || is_note(text) {
        return None;
    }
    let found = PANEL.captures(text)?;
    let letter = (1..=3).find_map(|group| found.get(group))?.as_str();
    Some((
        letter.to_ascii_uppercase(),
        found[4].trim_matches(['*', '_', ' ']).to_string(),
    ))
}

/// Recognized text without its HTML, Markdown emphasis or TeX markup, on one
/// line. Titles are shown and compared as plain words.
pub(crate) fn plain_text(text: &str) -> String {
    let text = TAG.replace_all(text, " ");
    let text = TEX_ESCAPE.replace_all(&text, |found: &regex::Captures| {
        // A printed dollar sign is set aside so it cannot open a formula.
        match &found[1] {
            "$" => "\u{1}".to_string(),
            other => other.to_string(),
        }
    });
    let text = TEX_COMMAND.replace_all(&text, |found: &regex::Captures| {
        tex_symbol(&found[1]).to_string()
    });
    let text = INLINE_MATH.replace_all(&text, |found: &regex::Captures| {
        // The parser sets inline math apart with spaces: "$ F_{1} $". Words
        // between two dollar signs are amounts, not math.
        if WORD.find_iter(&found[1]).nth(1).is_some() {
            return found[0].to_string();
        }
        found[1]
            .chars()
            .filter(|character| !matches!(character, ' ' | '^' | '_' | '{' | '}'))
            .collect()
    });
    let text = text.replace(['{', '}'], "").replace(['~', '\\'], " ");
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("**", "")
        .replace("( ", "(")
        .replace(" )", ")")
        .replace('\u{1}', "$")
}

fn tex_symbol(command: &str) -> &'static str {
    match command {
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "Delta" => "Δ",
        "epsilon" | "varepsilon" => "ε",
        "eta" => "η",
        "theta" => "θ",
        "lambda" => "λ",
        "mu" => "μ",
        "pi" => "π",
        "rho" => "ρ",
        "sigma" => "σ",
        "tau" => "τ",
        "phi" | "varphi" => "φ",
        "omega" => "ω",
        "times" => "×",
        "leq" | "le" => "≤",
        "geq" | "ge" => "≥",
        "ldots" | "dots" => "…",
        _ => "",
    }
}

/// The letters and digits of `text` in lower case, for comparing text that
/// two readers spaced and marked up differently.
pub(super) fn comparable(text: &str) -> String {
    plain_text(text)
        .chars()
        .filter(|character| character.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

pub(super) fn clip(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let cut: String = text.chars().take(limit).collect();
    let end = cut.rfind(' ').unwrap_or(cut.len());
    format!("{}…", cut[..end].trim_end())
}

fn title_case(text: &str) -> String {
    text.split_whitespace()
        .map(|word| {
            let mut letters = word.chars();
            letters
                .next()
                .map(|first| {
                    first.to_uppercase().collect::<String>() + &letters.as_str().to_lowercase()
                })
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Captions printed on each page, read from `pdftotext -layout` output. They
/// stand in for captions the parser dropped.
pub(in crate::pipeline::extract) fn printed_captions(text: &str) -> Vec<Vec<String>> {
    text.split('\u{0C}')
        .map(|page| {
            page.lines()
                .map(str::trim)
                .filter(|line| parse_caption(line, false).is_some_and(|c| !c.title.is_empty()))
                .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect()
        })
        .collect()
}
