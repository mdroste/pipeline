//! The tables and figures of a LaTeX paper: what each shows, its caption, its
//! label and its number.

use super::paper::{graphics_folders, label, AuxLabels, Document, Float, FLOATS};
use super::paths::{self, Index};
use super::tex::{self, regex};
use super::Folder;
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

/// The parts of a float that are panels of it, with captions and labels of
/// their own.
fn panels(float: &str) -> Vec<(usize, usize)> {
    static BEGIN: OnceLock<Regex> = OnceLock::new();
    static COMMAND: OnceLock<Regex> = OnceLock::new();
    let mut panels: Vec<(usize, usize)> = Vec::new();
    let begin = regex(
        &BEGIN,
        r"\\begin\{(subfigure|subtable|subcaptionblock|minipage)(\*?)\}",
    );
    for found in begin.captures_iter(float) {
        let whole = found.get(0).expect("match");
        let close = format!("\\end{{{}{}}}", &found[1], &found[2]);
        let Some(end) = float[whole.end()..].find(&close).map(|at| whole.end() + at) else {
            continue;
        };
        // Any float may be laid out with `minipage`: one is a panel when its
        // caption says so.
        if &found[1] != "minipage" || float[whole.start()..end].contains("\\subcaption") {
            panels.push((whole.start(), end));
        }
    }
    // The commands take their captions as arguments.
    let command = regex(
        &COMMAND,
        r"\\(subfloat|subfigure|subtable|subbottom|subcaptionbox)\b\*?",
    );
    for found in command.captures_iter(float) {
        let whole = found.get(0).expect("match");
        let mut at = whole.end();
        let mut groups = if &found[1] == "subcaptionbox" { 2 } else { 1 };
        while groups > 0 {
            if let Some((_, next)) = tex::bracketed(float, at) {
                at = next;
            } else if let Some((_, next)) = tex::braced(float, at) {
                at = next;
                groups -= 1;
            } else {
                break;
            }
        }
        panels.push((whole.start(), at));
    }
    panels
}

/// A LaTeX float's caption and label, and whether the label is a panel's. A
/// float's own caption and label stand outside its panels, after them as a
/// rule; one that has none goes by its first panel's.
pub(super) fn caption_and_label(float: &str) -> (Option<String>, Option<String>, bool) {
    static CAPTION: OnceLock<Regex> = OnceLock::new();
    let panels = panels(float);
    let own = |at: usize| !panels.iter().any(|(from, to)| (*from..*to).contains(&at));
    let captions: Vec<_> = regex(&CAPTION, r"\\caption\*?").find_iter(float).collect();
    let caption = captions
        .iter()
        .find(|found| own(found.start()))
        .or(captions.first())
        .and_then(|found| {
            let mut at = found.end();
            let short = tex::bracketed(float, at).map(|(short, next)| {
                at = next;
                short
            });
            let long = tex::braced(float, at).map(|(long, _)| long)?;
            let text = tex::plain(
                short
                    .filter(|short| !short.trim().is_empty())
                    .unwrap_or(long),
                160,
            );
            Some(text).filter(|text| !text.is_empty())
        });
    let labels: Vec<_> = label()
        .captures_iter(float)
        .map(|found| found.get(1).expect("group"))
        .collect();
    let first_own = labels.iter().find(|found| own(found.start()));
    let label = first_own
        .or(labels.first())
        .map(|found| found.as_str().trim().to_owned());
    let of_panel = first_own.is_none() && label.is_some();
    (caption, label, of_panel)
}

/// Whether a float without a file holds content typed into the paper: an
/// environment that is not only layout, such as `tabular` or `tikzpicture`.
pub(super) fn typed_out(float: &str, name: &str) -> bool {
    static BEGIN: OnceLock<Regex> = OnceLock::new();
    name == "longtable"
        || float.contains("\\halign")
        || regex(&BEGIN, r"\\begin\{([A-Za-z]+)\*?\}")
            .captures_iter(float)
            .skip(1)
            .any(|found| {
                !matches!(
                    &found[1],
                    "center"
                        | "minipage"
                        | "subfigure"
                        | "subtable"
                        | "subcaptionblock"
                        | "threeparttable"
                        | "measuredfigure"
                        | "tablenotes"
                        | "adjustbox"
                        | "adjustwidth"
                        | "flushleft"
                        | "flushright"
                        | "singlespace"
                        | "spacing"
                        | "footnotesize"
                        | "scriptsize"
                        | "small"
                        | "overpic"
                )
            })
}

/// The paper's tables and figures, in order.
pub(super) fn read(
    document: &Document,
    folder: &Folder<'_>,
    index: &Index<'_>,
    taken: &[(usize, usize, String)],
    root: &str,
) -> Vec<Float> {
    static GRAPHICS: OnceLock<Regex> = OnceLock::new();
    // `<2>` is the slide a graphic is on, in a source shared with a talk.
    let graphics = regex(&GRAPHICS, r"\\includegraphics\*?(?:\s*<[^<>]*>)?");
    let flat = &document.flat;
    let text = flat.text.as_str();
    let graphics_folders = graphics_folders(flat);
    let mut floats = Vec::new();
    for (start, end, name) in taken {
        if !FLOATS.contains(&name.as_str()) {
            continue;
        }
        let inside = &text[*start..*end];
        let kind = if name.contains("figure") {
            "figure"
        } else {
            "table"
        };
        let (path, line) = flat.locate(*start);
        let from = paths::folder(path).to_owned();
        let (caption, label, panel_label) = caption_and_label(inside);
        let mut files: Vec<(String, bool)> = Vec::new();
        fn add(files: &mut Vec<(String, bool)>, file: (String, bool)) {
            if !files.iter().any(|known| known.0 == file.0) {
                files.push(file);
            }
        }
        for found in graphics.find_iter(inside) {
            let mut at = found.end();
            while let Some((_, next)) = tex::bracketed(inside, at) {
                at = next;
            }
            let Some((target, _)) = tex::braced(inside, at) else {
                continue;
            };
            if let Some(file) = flat.resolve(
                index,
                target,
                &from,
                &graphics_folders,
                &["pdf", "png", "jpg", "jpeg", "eps"],
            ) {
                add(&mut files, file);
            }
        }
        for include in &flat.includes {
            if (*start..*end).contains(&include.at) {
                add(&mut files, (include.path.clone(), include.exists));
            }
        }
        // A table written whole by code: the file holds the float and nothing
        // else, so the file itself is the exhibit.
        if files.is_empty() && path != root {
            let rest = (folder.read)(path).map_or(usize::MAX, |file| {
                let visible = |text: &str| text.chars().filter(|c| !c.is_whitespace()).count();
                visible(&tex::without_comments(&file)).saturating_sub(visible(inside))
            });
            if rest < 200 {
                add(&mut files, (path.to_owned(), true));
            }
        }
        floats.push(Float {
            kind,
            label,
            panel_label,
            unread: files.is_empty() && !typed_out(inside, name),
            caption,
            path: path.to_owned(),
            line,
            at: *start,
            section: document.section_at(*start).map(str::to_owned),
            discussed: None,
            appendix: document
                .section_at(*start)
                .and_then(|id| document.sections.iter().find(|section| section.id == id))
                .is_some_and(|section| section.appendix),
            files,
            number: None,
            page: None,
            ..Float::default()
        });
    }
    floats
}

/// Number each float from LaTeX's last run, or by counting when there is none.
/// `numbered_within` is where the source starts numbering within sections.
pub(super) fn number(
    document: &mut Document,
    aux: Option<&AuxLabels>,
    numbered_within: Option<usize>,
) {
    if let Some(labels) = aux {
        for float in &mut document.floats {
            if let Some((number, page)) = float.label.as_ref().and_then(|label| labels.get(label)) {
                // A panel's number is its float's and a letter: `1a`.
                let number = match float.panel_label {
                    true => number
                        .trim_end_matches(')')
                        .trim_end_matches(|c: char| c.is_ascii_lowercase())
                        .trim_end_matches(['(', '.']),
                    false => number.as_str(),
                };
                float.number = Some(number.to_owned()).filter(|number| !number.is_empty());
                float.page = Some(page.clone()).filter(|page| !page.is_empty());
            }
        }
        return;
    }
    // Appendix exhibits are usually A1, A2, ...: a paper that resets the
    // counter there says so in its source.
    let text = document.flat.text.as_str();
    let lettered = numbered_within.is_some()
        || [
            "\\thetable",
            "\\thefigure",
            "\\setcounter{table}{0}",
            "\\setcounter{figure}{0}",
        ]
        .iter()
        .any(|command| text.contains(command));
    let mut counts: HashMap<(&'static str, String), usize> = HashMap::new();
    let sections = &document.sections;
    for float in &mut document.floats {
        let section = float
            .section
            .as_ref()
            .and_then(|id| sections.iter().find(|section| &section.id == id));
        let prefix = match section {
            Some(section) if float.appendix && lettered => {
                section.number.chars().take(1).collect::<String>()
            }
            // An unnumbered section has no number to lead with.
            Some(section)
                if numbered_within.is_some_and(|from| float.at >= from)
                    && !section.number.is_empty() =>
            {
                format!("{}.", section.number)
            }
            _ => String::new(),
        };
        let count = counts.entry((float.kind, prefix.clone())).or_insert(0);
        *count += 1;
        float.number = Some(format!("{prefix}{count}"));
    }
}
