//! Text the author typed, or an earlier draft had, as LaTeX. A sign that LaTeX
//! reads as a command, such as the $ of a price, gets its backslash.
//!
//! - A word the passage already has in the file is LaTeX, and stays as it is.
//! - `%` starts a comment only at the start of a line. Anywhere else it would
//!   hide words without a trace.
//! - Text without a command or an escaped sign may come from a PDF or Word
//!   file, so what those add is taken out or written as LaTeX too.

use super::dollars::{formula, paired};
use super::rewrite::Reason;
use super::tokens::{self, has_empty_line, is_escaped, is_note_mark, math_key, Kind};
use super::without_comments;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

/// `*very*` in text read from a PDF.
static EMPHASIS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\*{1,3})[^*\s](?:[^*]*[^*\s])?(\*{1,3})").expect("valid emphasis pattern")
});
/// A sign and what to write for it.
type Change = (Range<usize>, String);

/// The text with the comments the author typed blanked. They have a line of
/// their own.
fn without_typed_comments(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            if line.trim_start().starts_with('%') {
                let end = if line.ends_with('\n') { "\n" } else { "" };
                format!("{}{end}", " ".repeat(line.len() - end.len()))
            } else {
                line.to_string()
            }
        })
        .collect()
}

/// What the dollar signs of a text are.
#[derive(Default)]
struct Dollars {
    /// Each formula, and what is between its dollar signs.
    formulas: Vec<(Range<usize>, Range<usize>)>,
    /// Those that open or close nothing.
    signs: Vec<usize>,
    /// Of these, the ones that don't belong to an amount of money. A formula
    /// may have lost its other end there.
    doubtful: Vec<usize>,
}

/// `known` has formulas the passage already has in the file.
fn dollars(text: &str, known: &[&str]) -> Dollars {
    let mut found = Dollars::default();
    let mut at = 0;
    while let Some(next) = text[at..].find('$').map(|next| at + next) {
        at = next + 1;
        if is_escaped(text, next) {
            continue;
        }
        let same = known
            .iter()
            .filter(|known| text[next..].starts_with(**known));
        if let Some(length) = same.map(|known| known.len()).max() {
            let sign = if text[next..].starts_with("$$") { 2 } else { 1 };
            let end = next + length;
            found.formulas.push((next..end, next + sign..end - sign));
            at = end;
            continue;
        }
        if let Some((inner, end)) = formula(text, next) {
            found.formulas.push((next..end, inner));
            at = end;
            continue;
        }
        let after = text[at..].strip_prefix(' ').unwrap_or(&text[at..]);
        found.signs.push(next);
        // "$5" and "US$".
        if !after.starts_with(|c: char| c.is_ascii_digit())
            && !text[..next].ends_with(|c: char| c.is_ascii_uppercase())
        {
            found.doubtful.push(next);
        }
    }
    found
}

/// The sign at `at` of plain text as LaTeX, if it isn't the same there.
fn plain_sign(text: &str, at: usize, sign: char) -> Result<Option<&'static str>, Reason> {
    let before = text[..at].chars().next_back();
    let after = text[at + sign.len_utf8()..].chars().next();
    Ok(Some(match sign {
        '"' if before.is_none_or(|c| c.is_whitespace() || "([-–—“‘`".contains(c)) => "``",
        '"' => "''",
        '~' => {
            let inside = |c: Option<char>| c.is_some_and(|c| !c.is_whitespace());
            let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
            if inside(before) && inside(after) && !(digit(before) && digit(after)) {
                // `Table~3` is a space that doesn't break.
                return Ok(None);
            }
            "$\\sim$"
        }
        '{' | '}' => return Err(Reason::Braces),
        _ => return Ok(None),
    }))
}

/// A mark of typeset text as LaTeX writes it.
pub(super) fn mark(sign: &str) -> Option<&'static str> {
    Some(match sign {
        "“" | "«" | "„" => "``",
        "”" | "»" => "''",
        "‘" | "‚" => "`",
        "’" => "'",
        "—" => "---",
        "–" => "--",
        "−" => "$-$",
        "…" => "\\ldots{}",
        "‐" | "‑" => "-",
        _ => return None,
    })
}

/// `text` as it goes in the place of `source`, the passage's own LaTeX.
/// `formulas` has the paper's writing of each formula in it.
pub(super) fn as_tex(
    text: &str,
    source: &str,
    formulas: &HashMap<String, String>,
) -> Result<String, Reason> {
    let words: HashSet<&str> = source.split_whitespace().collect();
    let prose = without_typed_comments(text);
    let known = |at: usize| {
        let start = prose[..at].rfind(char::is_whitespace).map_or(0, |space| {
            space + prose[space..].chars().next().map_or(1, char::len_utf8)
        });
        let word = prose[start..].split_whitespace().next();
        word.is_some_and(|word| words.contains(word) || word.contains("\\verb"))
    };
    let (written, whole) = paired(source);
    let dollars = dollars(&prose, &written);
    // What is left to read, with the sign of every price out of the way.
    let mut rest = prose.clone();
    for at in &dollars.signs {
        rest.replace_range(*at..at + 1, " ");
    }
    // A command outside every formula says the text is LaTeX.
    let mut outside = rest.clone();
    for (whole, _) in &dollars.formulas {
        outside.replace_range(whole.clone(), &" ".repeat(whole.len()));
    }
    let plain = !outside.contains('\\');
    if !plain && dollars.doubtful.iter().any(|at| !known(*at)) {
        return Err(Reason::Braces);
    }

    let mut changes: Vec<Change> = dollars
        .signs
        .iter()
        .filter(|at| !known(**at))
        .map(|at| (*at..at + 1, "\\$".into()))
        .collect();
    for (at, _) in prose.match_indices('%') {
        if !is_escaped(&prose, at) {
            changes.push((at..at + 1, "\\%".into()));
        }
    }
    for token in tokens::tex(&rest) {
        let sign = &rest[token.start..token.end];
        let written = match (token.kind, sign) {
            (Kind::Break, "&") => "\\&",
            (Kind::Mark, "#") => "\\#",
            (Kind::Mark, "_") => "\\_",
            (Kind::Mark, "^") => "\\^{}",
            // Not every paper can print these as they are.
            (Kind::Mark, sign) => match mark(sign) {
                Some(written) => written,
                None => continue,
            },
            _ => continue,
        };
        if !known(token.start) {
            changes.push((token.start..token.end, written.into()));
        }
    }
    if plain {
        from_plain(
            &prose,
            source,
            &dollars.formulas,
            formulas,
            &known,
            &mut changes,
        )?;
    }
    changes.sort_by_key(|(range, _)| (range.start, range.end));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (range, written) in changes {
        // A sign inside something that was already replaced goes with it.
        if range.start < at {
            continue;
        }
        out.push_str(&text[at..range.start]);
        out.push_str(&written);
        at = range.end;
    }
    out.push_str(&text[at..]);
    // One without its partner would set the rest of the paragraph as a formula.
    if whole && !paired(&without_comments(&out)).1 {
        return Err(Reason::Braces);
    }
    Ok(out)
}

/// Whether LaTeX has no more to it than signs with their backslash.
pub(super) fn is_plain(tex: &str) -> bool {
    let mut rest = tex.to_string();
    for sign in ["\\%", "\\$", "\\&", "\\#", "\\_"] {
        rest = rest.replace(sign, "");
    }
    !rest.contains(['\\', '$', '{', '}', '~', '&'])
}

/// The ends of every `*very*` in text read from a PDF.
fn emphasis(prose: &str) -> impl Iterator<Item = [Range<usize>; 2]> + '_ {
    EMPHASIS.captures_iter(prose).filter_map(|found| {
        let (open, close) = (found.get(1)?, found.get(2)?);
        let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let apart = !letter(prose[..open.start()].chars().next_back())
            && !letter(prose[close.end()..].chars().next());
        (apart && open.len() == close.len()).then(|| [open.range(), close.range()])
    })
}

/// Whether `new`, written for the text `old` of a PDF, has what only LaTeX can
/// say: a command, a comment, or a new paragraph. A star is one more thing that
/// the text of a PDF doesn't say, since it can be emphasis there.
pub(super) fn needs_latex(new: &str, old: &str, whole: bool) -> bool {
    // A sentence can start with a percent sign; a paragraph can't.
    let lines = new.lines().skip(usize::from(!whole)).map(str::trim);
    let mut comments = lines.filter(|line| line.starts_with('%'));
    if comments.any(|line| !old.contains(line)) || has_empty_line(new) && !has_empty_line(old) {
        return true;
    }
    let mut rest = new.to_string();
    for (whole, _) in dollars(new, &[]).formulas {
        rest.replace_range(whole.clone(), &" ".repeat(whole.len()));
    }
    for range in emphasis(new).flatten() {
        rest.replace_range(range.clone(), &" ".repeat(range.len()));
    }
    let known: HashSet<&str> = old.split_whitespace().collect();
    let command = |word: &str| {
        word.match_indices('\\').any(|(at, _)| {
            !is_escaped(word, at) && !word[at + 1..].starts_with(['%', '$', '&', '#', '_'])
        })
    };
    rest.split_whitespace()
        .any(|word| (word.contains('*') || command(word)) && !known.contains(word))
}

/// The further changes that text from a PDF or Word file needs.
fn from_plain(
    prose: &str,
    source: &str,
    maths: &[(Range<usize>, Range<usize>)],
    formulas: &HashMap<String, String>,
    known: &dyn Fn(usize) -> bool,
    changes: &mut Vec<Change>,
) -> Result<(), Reason> {
    for (whole, inner) in maths {
        let (written, inner) = (&prose[whole.clone()], &prose[inner.clone()]);
        if source.contains(written) {
            continue;
        }
        if is_note_mark(inner) {
            return Err(Reason::Note);
        }
        // As the paper writes it, or without the spaces a PDF reader adds.
        let known = formulas.get(&math_key(inner)).cloned();
        let tidy = known.or_else(|| {
            let one = !written.starts_with("$$") && !inner.contains('%');
            (one && inner != inner.trim()).then(|| format!("${}$", inner.trim()))
        });
        changes.extend(tidy.map(|tidy| (whole.clone(), tidy)));
    }
    let in_formula = |at: usize| maths.iter().any(|(whole, _)| whole.contains(&at));
    for (at, _) in prose.match_indices('<') {
        let Some(length) = tokens::tag(&prose[at..]).filter(|_| !in_formula(at) && !known(at))
        else {
            continue;
        };
        let end = at + length;
        // The number of a footnote that isn't in the text.
        let number = prose[end..].starts_with(|c: char| c.is_ascii_digit());
        if number && prose[at..end].eq_ignore_ascii_case("<sup>") {
            return Err(Reason::Note);
        }
        changes.push((at..end, String::new()));
    }
    for ends in emphasis(prose).filter(|[open, _]| !in_formula(open.start)) {
        changes.extend(ends.map(|end| (end, String::new())));
    }
    for (at, sign) in prose.char_indices() {
        let written = plain_sign(prose, at, sign);
        if matches!(written, Ok(None)) || in_formula(at) || known(at) {
            continue;
        }
        if let Some(written) = written? {
            changes.push((at..at + sign.len_utf8(), written.into()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A command makes it LaTeX.
    const LATEX: &str = "\\emph{Costs} ";

    fn typed(text: &str) -> Result<String, Reason> {
        as_tex(text, "", &HashMap::new())
    }

    #[test]
    fn a_price_is_not_a_formula() {
        for (text, written) in [
            ("$5 per pupil", "\\$5 per pupil"),
            (
                "$5 in towns and $6 in cities",
                "\\$5 in towns and \\$6 in cities",
            ),
            (
                "$5-$6, or $5, $6, and $7",
                "\\$5-\\$6, or \\$5, \\$6, and \\$7",
            ),
            (
                "$5 (and $6) where $n = 12$",
                "\\$5 (and \\$6) where $n = 12$",
            ),
            ("US$ 5 and A$ 6 a year", "US\\$ 5 and A\\$ 6 a year"),
            ("US$ per class, $x_1$", "US\\$ per class, $x_1$"),
            ("costs $5. $x$ is small", "costs \\$5. $x$ is small"),
            ("$5$ to $6$ and $2nd$", "$5$ to $6$ and $2nd$"),
            (
                "$3 \\times 4$ and $\\hat\\beta = 0.4$",
                "$3 \\times 4$ and $\\hat\\beta = 0.4$",
            ),
            ("$2 \\text{ for } x > 0$", "$2 \\text{ for } x > 0$"),
            ("$$ y = x $$", "$$ y = x $$"),
        ] {
            for start in ["", LATEX] {
                let text = format!("{start}{text}");
                assert_eq!(typed(&text), Ok(format!("{start}{written}")), "{text}");
            }
        }
        // A sign inside a footnote isn't the end of one before it.
        assert_eq!(
            typed("$5-$6 more.\\footnote{$x$ is small.}"),
            Ok("\\$5-\\$6 more.\\footnote{$x$ is small.}".into())
        );
        // A formula that lost its other end.
        assert_eq!(typed("\\emph{Costs} of $x rise."), Err(Reason::Braces));
    }

    #[test]
    fn signs_stay_where_latex_needs_them() {
        let latex = "\\emph{A} \\citep{lee_2020} \\Result{drop_rate} \\url{a.org/b_c#d} $x_1^2$ \\begin{tabular}{l} a & b \\end{tabular} \\footnote{R\\&D, \\#3} caf\\'e \\^o";
        assert_eq!(typed(latex), Ok(latex.into()));
        assert_eq!(
            typed("\\emph{R&D} \\footnote{a_b, #3, x^2, 5%} “−4” — so"),
            Ok("\\emph{R\\&D} \\footnote{a\\_b, \\#3, x\\^{}2, 5\\%} ``$-$4'' --- so".into())
        );
        // What the file already has is right there.
        let known = as_tex(
            "A {AER} “paper” new_word",
            "The {AER} “paper”",
            &HashMap::new(),
        );
        assert_eq!(known, Ok("A {AER} “paper” new\\_word".into()));
        assert_eq!(typed("A {AER} paper"), Err(Reason::Braces));
    }

    #[test]
    fn what_a_pdf_reader_adds_is_taken_out() {
        assert_eq!(
            typed("A *very* \"large\" <b>gain</b> of ~5 pupils, * p < 0.1, in Table~3"),
            Ok("A very ``large'' gain of $\\sim$5 pupils, * p < 0.1, in Table~3".into())
        );
        assert_eq!(typed("It rose.<sup>5</sup>"), Err(Reason::Note));
    }

    #[test]
    fn two_inequalities_are_not_a_tag() {
        let text = "We keep towns with age <x and income >y, and <ten of a<b and c>d.";
        assert_eq!(typed(text), Ok(text.into()));
        assert_eq!(
            typed("It<br/> rose by m<sub>2</sub> in <span class=\"x\">towns</span>."),
            Ok("It rose by m2 in towns.".into())
        );
        // What the file has is its own.
        let known = as_tex(
            "A <b>new</b> <i>gain</i>.",
            "A <b>new</b> loss.",
            &HashMap::new(),
        );
        assert_eq!(known, Ok("A <b>new</b> gain.".into()));
    }

    #[test]
    fn a_price_right_before_a_formula_is_not_part_of_one() {
        for (text, written) in [
            ("$5 ($t = 2.1$) in towns", "\\$5 ($t = 2.1$) in towns"),
            ("$5-$x$ or $5/$x$ a year", "\\$5-$x$ or \\$5/$x$ a year"),
            (
                "$5 [$x$], $3 (p < 0.05) or $2",
                "\\$5 [$x$], \\$3 (p < 0.05) or \\$2",
            ),
            (
                "$5 million (p < 0.05).$^{a}$",
                "\\$5 million (p < 0.05).$^{a}$",
            ),
            ("$0 < ab < 1$, as before", "$0 < ab < 1$, as before"),
            (
                "$0 \\leq age \\leq 5$ and $[0, 1)$",
                "$0 \\leq age \\leq 5$ and $[0, 1)$",
            ),
        ] {
            for start in ["", LATEX] {
                let text = format!("{start}{text}");
                assert_eq!(typed(&text), Ok(format!("{start}{written}")), "{text}");
            }
        }
        // A formula of the file is one, whatever it looks like.
        let source = "The share is $5 per class$ in towns.";
        let new = "The share is $5 per class$, or $6 a year.";
        assert_eq!(
            as_tex(new, source, &HashMap::new()),
            Ok(new.replace("$6", "\\$6"))
        );
        // Without its partner a sign would open one.
        let half = as_tex(
            "A gap $x in towns.",
            "A gap $x + y$ in towns.",
            &HashMap::new(),
        );
        assert_eq!(half, Err(Reason::Braces));
    }
}
