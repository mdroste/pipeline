//! What a sentence reports that new wording can't lose: formulas, citations,
//! cross-references, footnotes, and numbers. One reading of them serves both
//! the check on a model's versions and the list an author writes beside.
use crate::pipeline::editorial::v2::numbers;
use std::ops::Range;
use std::sync::LazyLock;

/// Citations, cross-references, and footnotes: LaTeX commands with a key, and
/// the marks a PDF prints as "??".
static REFERENCE: LazyLock<regex::Regex> = LazyLock::new(|| {
    regex::Regex::new(
        r"\\(?:[a-zA-Z]*cite[a-zA-Z]*|[a-zA-Z]*ref)\*?(?:\[[^\]]*\])*\{[^}]*\}|\\(?:footnote|footnotemark|endnote|endnotemark|tablefootnote|sidenote|marginpar|marginnote|tnote)\b|\?\?+|\(\?\)",
    )
    .expect("valid reference pattern")
});

/// The formulas in `text` with their dollar signs. "$" opens a formula when
/// another closes it. Before a digit it can also be an amount, as in "$10, $12,
/// and $15" or "$45,000 (SD = $12,000)". Then the next sign has a digit after it
/// too, there is a space on one side only, or there are words between the two.
/// "US$ 5" is always an amount.
fn formulas(text: &str) -> Vec<Range<usize>> {
    static WORD: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"(?:^|\s)[a-z]{2,}(?:[\s,;.]|$)").expect("valid"));
    let digit = |rest: &str| rest.starts_with(|c: char| c.is_ascii_digit());
    let signs: Vec<usize> = text
        .match_indices('$')
        .map(|(at, _)| at)
        .filter(|at| {
            let (before, after) = (&text[..*at], &text[at + 1..]);
            let currency = before.ends_with(|c: char| c.is_ascii_uppercase());
            !before.ends_with('\\') && !(currency && digit(after.trim_start()))
        })
        .collect();
    let mut found = Vec::new();
    let mut next = 0;
    while next + 1 < signs.len() {
        let (open, close) = (signs[next], signs[next + 1]);
        let inside = &text[open + 1..close];
        let amount = digit(inside)
            && (digit(&text[close + 1..]) || inside.ends_with(char::is_whitespace))
            || digit(inside.trim_start()) && WORD.is_match(inside);
        if inside.trim().is_empty() || amount {
            next += 1;
        } else {
            found.push(open..close + 1);
            next += 2;
        }
    }
    found
}

/// Formulas and references, each as often as `text` has it and without spaces,
/// to compare two texts.
pub(super) fn fixed(text: &str) -> Vec<String> {
    let mut found: Vec<String> = formulas(text)
        .into_iter()
        .map(|range| &text[range])
        .chain(REFERENCE.find_iter(text).map(|part| part.as_str()))
        .map(|part| part.split_whitespace().collect())
        .collect();
    found.sort();
    found
}

/// Whether deleting `text` takes a number, a citation, a footnote, or a formula
/// with it. A cross-reference alone is no loss.
pub(super) fn holds_a_fact(text: &str) -> bool {
    static POINTER: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"^(?:\\[a-zA-Z]*ref\*?[\[{]|\?\?)").expect("valid"));
    !numbers(text).is_empty() || fixed(text).iter().any(|part| !POINTER.is_match(part))
}

/// `item`, a name and a year, without what isn't a name: "In 2010" and "March
/// 2012" have only the year, and "However, Smith (2010)" starts at the name.
/// `in_brackets` says it stands in a list such as "(Smith 2010; Lee 2011)".
fn cited(item: &str, in_brackets: bool) -> &str {
    const NOT_NAMES: &str = " after also although and april around as at august because before both but by compared december during early even february finally first following for from given however if in january july june late like march may moreover november october of on once only over recently second see september similarly since starting than that the then these this thus to under unlike until when where whereas while with ";
    let mut rest = item;
    while let Some((word, after)) = rest.split_once(' ') {
        let name = word.trim_end_matches(',').to_lowercase();
        if !NOT_NAMES.contains(&format!(" {name} ")) {
            break;
        }
        rest = after;
    }
    let name = rest.trim_end_matches(|c: char| !c.is_alphabetic() && !",.".contains(c));
    // "Ohio 2013" and "Ohio's (2013)" are a place, and "Lee, 2013" is no place.
    let cites = in_brackets
        || rest.contains('(')
        || name.ends_with(',')
        || [" et al", " and ", " & "]
            .iter()
            .any(|sign| rest.contains(sign));
    let owns = name.ends_with("'s") || name.ends_with("’s");
    if cites && !owns && rest.starts_with(|c: char| c.is_alphabetic()) {
        rest
    } else {
        let digits = rest.find(|c: char| c.is_ascii_digit()).unwrap_or(0);
        rest[digits..].trim_end_matches(')')
    }
}

/// What new wording for `text` has to keep, each once and as the document
/// writes it, numbers with their units. The interface only looks for each of
/// these in what the author types, so the rules for what counts stay here.
pub(super) fn keep(text: &str) -> Vec<String> {
    static KEEP: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(
            r"(?x)
            \\(?:[a-zA-Z]*cite[a-zA-Z]*|[a-zA-Z]*ref)\*?(?:\[[^\]]*\])*\{[^}]*\}
            | \\?\$\d(?:[\d.,]*\d)?(?:[KMB]\b|\ (?:thousand|million|billion|trillion)\b)?
            | \p{Lu}[\p{L}’'-]+(?:,?\ (?:(?:and|&)\ )?\p{Lu}[\p{L}’'-]+){0,3}(?:\ et\ al\.)?,?
              \ (?:\((?:19|20)\d\d[a-z]?(?:,\ (?:19|20)\d\d[a-z]?)*\)|(?:19|20)\d\d[a-z]?\b)
            | (?:Tables?|Figures?|Sections?|Equations?|Appendix|Panels?|Columns?)
              \ (?:\(?[A-Z]{0,2}\.?\d+(?:\.\d+)*[a-z]?\)?|\?\?|[A-Z]\b)
            | [-−]?\d(?:[\d.,]*\d)?(?:\\?%|\ (?:percent|percentage\ points?|thousand|million|billion|trillion)\b)?",
        )
        .expect("valid pattern of what to keep")
    });
    let formulas = formulas(text);
    // The rest of the text, with each formula blanked in place.
    let mut rest = text.as_bytes().to_vec();
    for range in &formulas {
        rest[range.clone()].fill(b' ');
    }
    let rest = String::from_utf8(rest).unwrap_or_default();
    let mut found: Vec<Range<usize>> = KEEP.find_iter(&rest).map(|part| part.range()).collect();
    found.extend(formulas);
    found.sort_by_key(|range| range.start);
    let mut kept: Vec<String> = Vec::new();
    for range in found {
        let before = &text[..range.start];
        // In "1990-2000" and "pre-2008" the dash is no sign.
        let sign = before
            .chars()
            .next_back()
            .is_none_or(|before| before.is_whitespace() || "([$".contains(before));
        let mut item = &text[range];
        if !sign {
            item = item.trim_start_matches(['-', '−']);
        }
        // "(4)" keeps its brackets, and "4)" has none of its own.
        if !item.contains('(') {
            item = item.trim_end_matches(')');
        }
        const EXHIBITS: [&str; 7] = [
            "Table", "Figure", "Section", "Equation", "Appendix", "Panel", "Column",
        ];
        if item.starts_with(char::is_uppercase)
            && !EXHIBITS.iter().any(|name| item.starts_with(name))
        {
            item = cited(item, before.trim_end().ends_with(['(', ';']));
        }
        if !kept.iter().any(|known| known == item) {
            kept.push(item.to_string());
        }
    }
    kept
}
