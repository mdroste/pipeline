//! Which words and numbers of a suggestion are the ones that a citation, a
//! cross-reference, or a macro prints. Each of those keeps its command wherever
//! it goes, and a number that is spelled out never gets one: the 2 of "2 of 9
//! schools" isn't the 2 of "Table 2".

use super::align::{Fate, Match, NAMES};
use super::rewrite::{Reason, Source, Text};
use super::tokens::{Kind, Token};
use std::ops::Range;

/// What a citation, cross-reference, or macro in the passage prints.
struct Printed {
    /// Its tokens in the passage.
    run: Range<usize>,
    kind: Kind,
    /// Its writing in the source.
    written: String,
}

/// For a token, the thing that prints it and which of its tokens it is.
type Origin = Option<(usize, usize)>;

/// What the source prints in a passage, and where the passage and the
/// suggestion for it have that.
pub(super) struct Origins {
    known: Vec<Printed>,
    old: Vec<Origin>,
    new: Vec<Origin>,
}

fn printed(source: &Source, old: &Text, found: &Match) -> Vec<Printed> {
    let mut all: Vec<(usize, Range<usize>)> = Vec::new();
    for (at, fate) in found.fates.iter().enumerate() {
        let Fate::Inside(token) = fate else { continue };
        match all.last_mut() {
            Some((last, run)) if last == token && run.end == at => run.end += 1,
            _ => all.push((*token, at..at + 1)),
        }
    }
    // A mark alone, such as the stop after it, says nothing.
    let says = |token: &Token| token.kind == Kind::Word || token.key == "?";
    all.into_iter()
        .filter(|(_, run)| old.tokens[run.clone()].iter().any(says))
        .map(|(token, run)| {
            let token = &source.tokens[token];
            let mut written = source.raw[token.start..token.end].to_string();
            if written.ends_with(|c: char| c.is_ascii_alphabetic()) {
                // A bare command would swallow the space after it.
                written.push_str("{}");
            }
            Printed {
                run,
                kind: token.kind,
                written,
            }
        })
        .collect()
}

fn is_number(token: &Token) -> bool {
    token.kind == Kind::Word && token.key.starts_with(|c: char| c.is_ascii_digit())
}

/// Whether the number at the start or the end of `run` goes on outside it, as
/// the 1 of "1.7" does.
fn goes_on(tokens: &[Token], run: &Range<usize>) -> (bool, bool) {
    let point = |first: usize| {
        tokens.get(first..first + 3).is_some_and(|three| {
            is_number(&three[0])
                && matches!(&*three[1].key, "." | ",")
                && is_number(&three[2])
                && three[0].end == three[1].start
                && three[1].end == three[2].start
        })
    };
    (
        run.start.checked_sub(2).is_some_and(point),
        run.end.checked_sub(1).is_some_and(point),
    )
}

fn alike(a: &Token, b: &Token) -> bool {
    a.kind == b.kind && a.key.eq_ignore_ascii_case(&b.key)
}

/// How many tokens before and after two places are the same. Two places that
/// both start the text have all before them in common.
fn around(a: (&[Token], &Range<usize>), b: (&[Token], &Range<usize>)) -> (usize, usize) {
    const ALL: usize = 3;
    let before = a.0[..a.1.start].iter().rev();
    let before = before.zip(b.0[..b.1.start].iter().rev());
    let left = before.take_while(|(a, b)| alike(a, b)).count();
    let after = a.0[a.1.end..].iter().zip(&b.0[b.1.end..]);
    let right = after.take_while(|(a, b)| alike(a, b)).count();
    let start = left == a.1.start && left == b.1.start;
    let end = a.1.end + right == a.0.len() && b.1.end + right == b.0.len();
    (
        left + if start { ALL } else { 0 },
        right + if end { ALL } else { 0 },
    )
}

/// What the number at `at` belongs to, as in "Tables 2", "Fig. 2", and
/// "equation (2)", and whether it is in brackets.
fn named(tokens: &[Token], at: usize) -> Option<(bool, String)> {
    // Any number can follow these.
    const PLAIN: [&str; 14] = [
        "and", "or", "to", "in", "of", "by", "from", "see", "the", "at", "on", "with", "for", "as",
    ];
    let mut before = tokens[..at].iter().rev();
    let mut token = before.next()?;
    let bracket = matches!(&*token.key, "(" | "[");
    let stop = token.key == ".";
    if bracket || stop {
        token = before.next()?;
    }
    let word = token.key.to_lowercase();
    let name = match &*word {
        "fig" | "figs" | "figures" => "figure",
        "tab" | "tabs" | "tables" => "table",
        "sec" | "secs" | "sections" => "section",
        "eq" | "eqs" | "equations" => "equation",
        "app" | "appendices" => "appendix",
        other if token.kind != Kind::Word || stop || PLAIN.contains(&other) => return None,
        other => other,
    };
    Some((bracket, name.to_string()))
}

/// Whether the token at `at`, typed as it is, would stand in for a citation or
/// cross-reference.
pub(super) fn stands_for_reference(tokens: &[Token], at: usize) -> bool {
    let token = &tokens[at];
    let key = |at: usize| tokens.get(at).map_or("", |token| token.key.as_str());
    if token.key == "?" {
        let opened = at > 0 && key(at - 1) == "(";
        return key(at + 1) == "?" || opened && key(at + 1) == ")";
    }
    if token.kind != Kind::Word || !token.key.contains(|c: char| c.is_ascii_digit()) {
        return false;
    }
    let refers = |at: usize| {
        named(tokens, at).is_some_and(|(bracket, name)| {
            NAMES.contains(&&*name) && (!bracket || matches!(key(at + 1), ")" | "]"))
        })
    };
    // "Tables 1 and 2".
    let listed = at > 2
        && matches!(key(at - 1), "and" | "or" | "-")
        && is_number(&tokens[at - 2])
        && key(at - 3).ends_with('s');
    refers(at) || listed && refers(at - 2)
}

impl Origins {
    /// An error says that it can't be told which of two a number is.
    pub fn new(source: &Source, old: &Text, new: &Text, found: &Match) -> Result<Self, Reason> {
        let known = printed(source, old, found);
        let mut origins = Self {
            old: vec![None; old.tokens.len()],
            new: vec![None; new.tokens.len()],
            known,
        };
        for (index, item) in origins.known.iter().enumerate() {
            for (offset, at) in item.run.clone().enumerate() {
                origins.old[at] = Some((index, offset));
            }
        }
        let mut at = 0;
        while at < new.tokens.len() {
            let Some(index) = origins.at(&old.tokens, &new.tokens, at)? else {
                at += 1;
                continue;
            };
            for offset in 0..origins.known[index].run.len() {
                origins.new[at] = Some((index, offset));
                at += 1;
            }
        }
        // A macro's number that is there once more may be another number.
        for item in origins.known.iter().filter(|item| item.kind == Kind::Macro) {
            let number = old.tokens[item.run.clone()].iter().any(is_number);
            if number && origins.count(&origins.new, item) > origins.count(&origins.old, item) {
                return Err(Reason::Macro);
            }
        }
        Ok(origins)
    }

    /// How often `all` has what `item` prints.
    fn count(&self, all: &[Origin], item: &Printed) -> usize {
        let same = |origin: &&Origin| {
            origin.is_some_and(|(index, offset)| {
                offset == 0 && self.known[index].written == item.written
            })
        };
        all.iter().filter(same).count()
    }

    /// Whether the suggestion has as often what prints token `old`.
    pub fn stays(&self, old: usize) -> bool {
        self.old[old].is_some_and(|(index, _)| {
            let item = &self.known[index];
            self.count(&self.new, item) >= self.count(&self.old, item)
        })
    }

    /// What prints the words of the suggestion that start at `at`.
    fn at(&self, old: &[Token], new: &[Token], at: usize) -> Result<Option<usize>, Reason> {
        let place = |tokens: &[Token], at: usize, item: &Printed| {
            let run = at..at + item.run.len();
            let same = tokens.get(run.clone()).is_some_and(|tokens| {
                let printed = &old[item.run.clone()];
                printed.iter().zip(tokens).all(|(a, b)| a.same(b))
            });
            (same && goes_on(tokens, &run) == goes_on(old, &item.run)).then_some(run)
        };
        // Where the passage spells the same out.
        let spelled = |item: &Printed| -> Vec<Range<usize>> {
            (0..old.len())
                .filter_map(|at| place(old, at, item))
                .filter(|run| self.old[run.clone()].iter().all(Option::is_none))
                .collect()
        };
        // "Table 2" is the table whatever comes after it.
        let belongs = |item: &Printed, at: usize, run: &Range<usize>| {
            item.kind == Kind::Reference
                && named(old, run.start).is_some_and(|name| named(new, at) == Some(name))
        };
        let seen = |item: &Printed, place: &Range<usize>| {
            let (left, right) = around((old, place), (new, &(at..at + place.len())));
            (belongs(item, at, place), left, right)
        };
        type Seen = (bool, usize, usize);
        // Text that is the same on both sides, or on one and no less on the other.
        let wins = |a: &Seen, b: &Seen| match (a.0, b.0) {
            (true, false) => true,
            (false, true) => false,
            _ => a != b && a.1 >= b.1 && a.2 >= b.2,
        };
        let mut likely: Vec<(Seen, usize)> = Vec::new();
        let mut rivals: Vec<Seen> = Vec::new();
        for (index, item) in self.known.iter().enumerate() {
            if place(new, at, item).is_none() {
                continue;
            }
            let here = seen(item, &item.run);
            let tokens = &old[item.run.clone()];
            let name = |token: &Token| {
                token.kind == Kind::Word
                    && token.key.len() > 1
                    && !token.key.contains(|c: char| c.is_ascii_digit())
            };
            let elsewhere =
                || (0..new.len()).any(|other| other != at && place(new, other, item).is_some());
            let spelled = spelled(item);
            let (belongs, left, right) = here;
            if tokens.iter().any(name)
                || tokens.iter().any(|token| token.key == "?")
                || left > 2
                || match item.kind {
                    Kind::Reference => belongs,
                    _ => {
                        left > 0
                            || right > 0
                            || tokens.len() > 2
                            || spelled.is_empty() && !elsewhere()
                    }
                }
            {
                rivals.extend(spelled.iter().map(|place| seen(item, place)));
                likely.push((here, index));
            }
        }
        let Some((_, first)) = likely.first() else {
            return Ok(None);
        };
        let written = |index: usize| &self.known[index].written;
        let best = likely.iter().find(|(here, index)| {
            rivals.iter().all(|rival| wins(here, rival))
                && likely
                    .iter()
                    .all(|(there, other)| written(*other) == written(*index) || wins(here, there))
        });
        let spelled = |rival: &Seen| likely.iter().all(|(there, _)| wins(rival, there));
        match best {
            Some((_, index)) => Ok(Some(*index)),
            None if rivals.iter().any(spelled) => Ok(None),
            None => Err(self.reason(*first)),
        }
    }

    fn reason(&self, index: usize) -> Reason {
        match self.known[index].kind {
            Kind::Macro => Reason::Macro,
            Kind::Math => Reason::Formula,
            _ => Reason::Reference,
        }
    }

    /// Whether the two tokens are the same thing, and not only the same digits.
    pub fn same(&self, old: usize, new: usize) -> bool {
        match (self.old[old], self.new[new]) {
            (None, None) => true,
            (Some((a, here)), Some((b, there))) => {
                here == there && self.known[a].written == self.known[b].written
            }
            _ => false,
        }
    }

    /// Whether something prints token `old` of the passage.
    pub fn prints_old(&self, old: usize) -> bool {
        self.old[old].is_some()
    }

    /// Whether something prints token `new` of the suggestion.
    pub fn prints(&self, new: usize) -> bool {
        self.new[new].is_some()
    }

    /// What the tokens at `at` stand for and how many they are, None when they
    /// are spelled out. Only a part of it can't be written.
    pub fn whole(&self, at: usize, end: usize) -> Result<Option<(&str, usize)>, Reason> {
        let Some((index, offset)) = self.new[at] else {
            return Ok(None);
        };
        let item = &self.known[index];
        if offset > 0 || at + item.run.len() > end {
            return Err(self.reason(index));
        }
        Ok(Some((&item.written, item.run.len())))
    }
}

#[cfg(test)]
mod tests {
    use super::super::{plan, AcceptedChange};
    use super::*;

    /// `source` after one change to text read from its PDF.
    fn after(source: &str, old: &str, new: &str) -> Result<String, Reason> {
        let change = AcceptedChange {
            original: old.into(),
            replacement: new.into(),
            copies: 1,
            ..Default::default()
        };
        let made = plan(&[("a.tex".into(), source.into())], &[change], false);
        match made.unplaced.first() {
            Some(row) => Err(row.reason),
            None => Ok(made.files[0].content.clone()),
        }
    }

    #[test]
    fn a_reference_keeps_its_number_and_no_other_gets_it() {
        for (source, old, new, made) in [
            (
                "Table~\\ref{t} shows that 2 of 9 schools closed in 2012.",
                "Table 2 shows that 2 of 9 schools closed in 2012.",
                "2 of 9 schools closed in 2012 (Table 2).",
                "2 of 9 schools closed in 2012 (Table \\ref{t}).",
            ),
            (
                "Table~\\ref{t} shows that 1.7\\% of pupils left school in 2012.",
                "Table 1 shows that 1.7% of pupils left school in 2012.",
                "1.7% of pupils left school in 2012 (Table 1).",
                "1.7\\% of pupils left school in 2012 (Table \\ref{t}).",
            ),
            (
                "About 1.7\\% of pupils left towns (Table~\\ref{t}).",
                "About 1.7% of pupils left towns (Table 1).",
                "In Table 1 about 1.7% of pupils left towns.",
                "In Table \\ref{t} about 1.7\\% of pupils left towns.",
            ),
            (
                "Pupils in 2 classes left, as in Table~\\ref{t} for towns.",
                "Pupils in 2 classes left, as in Table 2 for towns.",
                "Pupils in 9, as in Table 2, classes left for towns.",
                "Pupils in 9, as in Table~\\ref{t}, classes left for towns.",
            ),
            // The same thing under another name, and in brackets.
            (
                "Schools close early in towns, as Fig.~\\ref{a} shows.",
                "Schools close early in towns, as Fig. 2 shows.",
                "Schools close early in towns, as Figure 2 shows.",
                "Schools close early in towns, as Figure \\ref{a} shows.",
            ),
            (
                "Pupils stay home in winter, as equation (\\ref{e}) says.",
                "Pupils stay home in winter, as equation (3) says.",
                "Equation (3) says that pupils stay home in winter.",
                "Equation (\\ref{e}) says that pupils stay home in winter.",
            ),
            (
                "\\citet{lee} finds that schools close early in towns.",
                "Lee (2020) finds that schools close early in towns.",
                "Schools close early in towns, according to Lee (2020).",
                "Schools close early in towns, according to \\citet{lee}.",
            ),
        ] {
            assert_eq!(after(source, old, new).as_deref(), Ok(made), "{new}");
        }
        let (source, old) = (
            "Tables \\ref{a} and \\ref{b} show the gap in towns.",
            "Tables 1 and 2 show the gap in towns.",
        );
        for new in [
            "Tables 1, 2, and 3 show the gap in towns.",
            "Tables 1 and 3 show the gap in towns.",
            "The gap in towns is 2 percent.",
        ] {
            assert_eq!(after(source, old, new), Err(Reason::Reference), "{new}");
        }
        let cited = after(
            "Schools close early in towns \\citep{lee}.",
            "Schools close early in towns (Lee, 2020).",
            "Schools close early in towns (Kim, 2021).",
        );
        assert_eq!(cited, Err(Reason::Reference));
    }

    #[test]
    fn a_macro_is_told_from_the_same_number_spelled_out() {
        let source = "The share rose by \\Result{a}\\% in towns and by 12\\% in villages.";
        let old = "The share rose by 12% in towns and by 12% in villages.";
        for (new, made) in [
            (
                "The share grew by 12% in towns and by 12% in villages.",
                Ok("The share grew by \\Result{a}\\% in towns and by 12\\% in villages.".into()),
            ),
            (
                "By 12% in villages, the share rose.",
                Ok("By 12\\% in villages, the share rose.".into()),
            ),
            // Which is which can't be told.
            ("The share rose by 12% in villages.", Err(Reason::Macro)),
            (
                "The share rose by 12% in all, 12% of it in towns.",
                Err(Reason::Macro),
            ),
        ] {
            assert_eq!(after(source, old, new), made, "{new}");
        }
    }
}
