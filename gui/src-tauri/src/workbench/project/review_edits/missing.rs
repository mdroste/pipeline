//! What a paragraph had to keep and the author's own wording doesn't have. It
//! refuses nothing: the author may have dropped it on purpose.
//!
//! The list to keep names things as the document prints them, such as "Table 3"
//! or "Lee (2020)", while the author may have written LaTeX. So each is looked
//! up in the LaTeX they started from first: what printed it there is what has to
//! be in the new text.

use super::align::{align, Fate};
use super::rewrite::Text;
use super::tokens::{Kind, Token};
use std::ops::Range;

/// The keys a citation or cross-reference names.
fn keys(reference: &Token) -> Vec<&str> {
    reference
        .key
        .rsplit_once('{')
        .map_or(&*reference.key, |(_, keys)| keys)
        .trim_end_matches('}')
        .split(',')
        .collect()
}

/// The keys of `reference` that print one item, such as "Lee, 2020" of a
/// citation to several papers. All of them when the keys don't say.
fn keys_for<'a>(reference: &'a Token, item: &str) -> Vec<&'a str> {
    let names: Vec<String> = item
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| word.len() > 1 && word.starts_with(char::is_uppercase))
        .map(str::to_lowercase)
        .collect();
    let all = keys(reference);
    let named: Vec<&str> = all
        .iter()
        .copied()
        .filter(|key| {
            let key = key.to_lowercase();
            names.iter().any(|name| key.contains(name))
        })
        .collect();
    if named.is_empty() {
        all
    } else {
        named
    }
}

/// The numbers in `text`, such as "1,204" and "0.4".
fn numbers(text: &Text) -> Vec<(Range<usize>, String)> {
    let digits = |token: &Token| {
        token.kind == Kind::Word && token.key.starts_with(|c: char| c.is_ascii_digit())
    };
    let joined = |a: &Token, b: &Token| {
        text.raw
            .get(a.end..b.start)
            .is_some_and(|gap| gap.chars().all(|c| matches!(c, '{' | '}')))
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < text.tokens.len() {
        if !digits(&text.tokens[at]) {
            at += 1;
            continue;
        }
        let start = at;
        let mut number = text.tokens[at].key.clone();
        while let [last, mark, next, ..] = &text.tokens[at..] {
            let point = mark.kind == Kind::Mark && matches!(&*mark.key, "." | ",");
            if !point || !digits(next) || !joined(last, mark) || !joined(mark, next) {
                break;
            }
            number.push_str(&mark.key);
            number.push_str(&next.key);
            at += 2;
        }
        at += 1;
        found.push((start..at, number));
    }
    found
}

/// Where `keep`, one item of the list, is in `old`: outside every longer item,
/// so the 2 of "Table 2" isn't taken for a 2 of its own.
fn place(old: &Text, all: &[String], keep: &str) -> Option<Range<usize>> {
    let inside = |at: usize| {
        all.iter()
            .filter(|other| other.len() > keep.len())
            .any(|other| {
                old.raw
                    .match_indices(other.as_str())
                    .any(|(start, _)| start <= at && at + keep.len() <= start + other.len())
            })
    };
    let whole = |at: usize| {
        let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
        let (first, last) = (keep.chars().next(), keep.chars().next_back());
        !(word(first) && word(old.raw[..at].chars().next_back())
            || word(last) && word(old.raw[at + keep.len()..].chars().next()))
    };
    let places: Vec<usize> = old
        .raw
        .match_indices(keep)
        .map(|(at, _)| at)
        .filter(|at| whole(*at))
        .collect();
    let at = *places.iter().find(|at| !inside(**at)).or(places.first())?;
    Some(at..at + keep.len())
}

/// The items of `keep` that `new` lacks. `old` is the paragraph as the document
/// has it, and `from` the text the author started from.
pub(super) fn missing(keep: &[String], old: &Text, from: &Text, new: &Text) -> Vec<String> {
    let fates = align(&old.tokens, &from.tokens, 0).map_or_else(Vec::new, |found| found.fates);
    let has = |token: &Token| new.tokens.iter().any(|other| other.same(token));
    let has_key = |key: &str| {
        new.tokens
            .iter()
            .any(|other| other.kind == Kind::Reference && keys(other).contains(&key))
    };
    let (known, given) = (numbers(old), numbers(new));
    let mut found: Vec<String> = Vec::new();
    for item in keep {
        let Some(place) = place(old, keep, item) else {
            continue;
        };
        let tokens: Vec<usize> = (0..old.tokens.len())
            .filter(|at| {
                let token = &old.tokens[*at];
                token.start < place.end && place.start < token.end && token.kind != Kind::Note
            })
            .collect();
        // What prints it in the LaTeX.
        let printed = |at: usize| match fates.get(at) {
            Some(Fate::Same(from_at) | Fate::Near(from_at) | Fate::Inside(from_at)) => {
                Some(&from.tokens[*from_at])
            }
            _ => None,
        };
        let mut gone_keys: Vec<&str> = Vec::new();
        let mut gone = false;
        let mut stands = false;
        for at in &tokens {
            let Some(token) = printed(*at) else { continue };
            match token.kind {
                Kind::Reference => {
                    stands = true;
                    for key in keys_for(token, item) {
                        if !has_key(key) && !gone_keys.contains(&key) {
                            gone_keys.push(key);
                        }
                    }
                }
                Kind::Macro | Kind::Math => {
                    stands = true;
                    gone |= !has(token);
                }
                _ => {}
            }
        }
        if !stands {
            // Typed out: its numbers have to be there, and an author's name.
            let year = |number: &str| {
                number.len() >= 4 && ["19", "20"].iter().any(|start| number.starts_with(start))
            };
            let mine: Vec<&String> = known
                .iter()
                .filter(|(run, _)| tokens.contains(&run.start))
                .map(|(_, number)| number)
                .collect();
            gone = mine
                .iter()
                .any(|number| !given.iter().any(|(_, other)| other == *number));
            let cites = item.starts_with(char::is_uppercase) && mine.iter().any(|n| year(n));
            let exhibit = [
                "Table", "Figure", "Section", "Equation", "Appendix", "Panel", "Column",
            ]
            .iter()
            .any(|name| item.starts_with(name));
            if cites && !exhibit {
                gone |= tokens.iter().map(|at| &old.tokens[*at]).any(|token| {
                    token.kind == Kind::Word
                        && token.key.starts_with(char::is_uppercase)
                        && !has(token)
                });
            }
        }
        if !gone_keys.is_empty() && (item.contains("??") || item.starts_with('\\')) {
            // The document prints no more than this, or the keys themselves.
            for key in gone_keys {
                if !found.iter().any(|other| other == key) {
                    found.push(key.to_string());
                }
            }
        } else if gone || !gone_keys.is_empty() {
            found.push(item.clone());
        }
    }
    let notes = |text: &Text| {
        text.tokens
            .iter()
            .filter(|token| token.kind == Kind::Note)
            .count()
    };
    if notes(new) < notes(from) {
        found.push("a footnote".into());
    }
    found
}
