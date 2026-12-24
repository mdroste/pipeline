//! Figures and tables in LaTeX source. Sources and the document overview that
//! reviews are planned from both read them here.

use super::exhibits::ExhibitKind;
use regex::Regex;
use std::sync::LazyLock;

pub(crate) struct LatexFloat<'a> {
    pub kind: ExhibitKind,
    /// TeX numbers floats in order, so the number is known until the source
    /// starts an appendix or changes the numbering itself.
    pub number: Option<usize>,
    pub appendix: bool,
    /// The caption as written. Empty without one.
    pub caption: String,
    /// What stands between its `\begin` and `\end`.
    pub body: &'a str,
}

static FLOAT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\begin\{(?:sideways|wrap)?(figure|table|longtable)\*?\}|\\(appendix)\b|\\begin\{(appendices)\}|(\\(?:counterwithin|numberwithin|setcounter)\*?\s*\{(?:figure|table)\}|\\thefigure|\\thetable)")
        .unwrap()
});
static CAPTION: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\\caption(\*?)").unwrap());
static PANEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)\\begin\{sub(?:figure|table)\}.*?\\end\{sub(?:figure|table)\}").unwrap()
});

/// The floats of `source`, which is without its comments, in order.
pub(crate) fn latex_floats(source: &str) -> Vec<LatexFloat<'_>> {
    let mut found = Vec::new();
    let (mut figures, mut tables) = (0usize, 0usize);
    let (mut numbered, mut appendix) = (true, false);
    let mut from = 0;
    while let Some(opening) = FLOAT.captures_at(source, from) {
        let whole = opening.get(0).expect("a match has a whole");
        from = whole.end();
        let Some(environment) = opening.get(1) else {
            numbered = false;
            appendix |= opening.get(2).or(opening.get(3)).is_some();
            continue;
        };
        let name = whole.as_str().trim_start_matches("\\begin");
        let Some(length) = source[from..].find(&format!("\\end{name}")) else {
            continue;
        };
        let body = &source[from..from + length];
        from += length;
        let (kind, count) = if environment.as_str() == "figure" {
            (ExhibitKind::Figure, &mut figures)
        } else {
            (ExhibitKind::Table, &mut tables)
        };
        // A subfigure's caption letters a panel; it takes no number.
        let outer = PANEL.replace_all(body, "");
        let captions: Vec<(bool, &str)> = CAPTION
            .captures_iter(&outer)
            .filter_map(|caption| {
                let text = braced(&outer[caption.get(0)?.end()..])?;
                Some((caption[1].is_empty(), text))
            })
            .collect();
        let first = *count + 1;
        *count += captions.iter().filter(|(counted, _)| *counted).count();
        let counted = captions.first().is_some_and(|(counted, _)| *counted);
        found.push(LatexFloat {
            kind,
            number: (numbered && counted).then_some(first),
            appendix,
            caption: captions
                .first()
                .map_or_else(String::new, |(_, text)| text.trim().to_string()),
            body,
        });
    }
    found
}

/// The braced argument `text` starts with, after an optional bracketed one.
pub(crate) fn braced(text: &str) -> Option<&str> {
    let mut text = text.trim_start();
    if text.starts_with('[') {
        text = text[text.find(']')? + 1..].trim_start();
    }
    if !text.starts_with('{') {
        return None;
    }
    let mut depth = 0usize;
    let mut escaped = false;
    for (index, character) in text.char_indices() {
        match character {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(&text[1..index]);
                }
            }
            _ => {}
        }
    }
    None
}
