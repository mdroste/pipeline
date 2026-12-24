//! Notices an edit that the LaTeX already has. Every accepted edit is planned
//! each time, so after the first time most are there. One that is makes no
//! change, and isn't left for the author to make either.
//!
//! The new text has to read word for word as the edit has it. Where the old
//! passage is gone, the words around the place have to agree as well, unless
//! the new text is too long to be there by chance.

use super::align::{align, Fate, Match};
use super::rewrite::{Reason, Text};
use super::tokens::{self, Kind, Token};
use super::{own, without_comments, AcceptedChange, Corpus, Reading, CONTEXT};
use std::collections::HashSet;
use std::ops::Range;

/// New text with this many words isn't there by chance.
const TELLING: usize = 8;
/// How much better the text around one place has to agree than around another.
const CLEAR: f32 = 0.2;
/// How much of the text around a passage agrees where nothing has changed.
const ITS_OWN: f32 = 0.9;
/// The same for a copy that may not be the one meant.
const MEANT: f32 = 0.85;
/// The least that the text around a place has to agree.
const AGREES: f32 = 0.35;
/// Less than a word or mark that differs costs.
const SAME: f32 = 0.3;
/// Tokens on each side of a cut that have to be there as they were.
const EDGE: usize = 3;

/// Where a change's old text is now.
pub(super) struct Old {
    /// Its tokens.
    pub span: Range<usize>,
    /// How many of them differ.
    pub faults: usize,
    /// Every place the files have it, this one included unless words differ.
    pub copies: Vec<Range<usize>>,
}

/// The new text of a change.
struct New<'a> {
    /// With what is around it, once with every other change in and once without.
    sides: [Reading<'a>; 2],
    /// Where the files have it.
    places: Vec<Range<usize>>,
}

impl New<'_> {
    fn cut(&self) -> bool {
        self.sides[0].old.tokens.is_empty()
    }

    /// How many copies of the passage are left. One inside the new text isn't.
    fn left(&self, old: &Old) -> usize {
        let inside = |copy: &&Range<usize>| self.places.iter().any(|new| covers(new, copy));
        old.copies.len() - old.copies.iter().filter(inside).count()
    }
}

fn covers(whole: &Range<usize>, part: &Range<usize>) -> bool {
    whole.start <= part.start && part.end <= whole.end
}

fn flat(text: &str, tex: bool) -> String {
    let clean = if tex {
        without_comments(text)
    } else {
        text.to_string()
    };
    clean.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A change among all that are planned with it.
pub(super) struct Among<'a> {
    pub changes: &'a [AcceptedChange],
    pub number: usize,
    /// The Review read LaTeX.
    pub tex: bool,
}

impl Among<'_> {
    /// The text on each side of the change once all of them are in. Of a passage
    /// that is there more than once it isn't clear which one changes.
    fn later(&self) -> [Vec<Token>; 2] {
        let (change, tex) = (&self.changes[self.number], self.tex);
        let mut sides = [flat(&change.before, tex), flat(&change.after, tex)];
        for other in self.changes.iter().filter(|other| other.copies < 2) {
            let old = flat(&other.original, tex);
            for side in &mut sides {
                if old.is_empty() || !side.contains(&old) {
                    continue;
                }
                let new = side.replace(&old, &flat(&other.replacement, tex));
                if !new.trim().is_empty() {
                    *side = new;
                }
            }
        }
        let [before, after] = sides;
        let changed = AcceptedChange {
            before,
            after,
            ..Default::default()
        };
        let reading = Reading::new(&changed, "", tex);
        [reading.before, reading.after]
    }

    /// How many of them change a copy of the same passage, this one included.
    fn twins(&self) -> usize {
        let old = &self.changes[self.number].original;
        let same = |other: &&AcceptedChange| other.original == *old;
        self.changes.iter().filter(same).count()
    }
}

fn is_word(token: &&Token) -> bool {
    token.kind == Kind::Word
}

/// Whether `part` is a stretch of `all`.
fn within(part: &[Token], all: &[Token]) -> bool {
    all.windows(part.len().max(1))
        .any(|run| run.iter().zip(part).all(|(a, b)| a.same(b)))
}

/// Whether what citations and macros print in `new` is what they print in
/// `old`: "Table 2" isn't there because the file has another `\ref`.
fn prints_the_same(old: &[Token], new: &[Token], found: &Match) -> bool {
    let before = |tokens: &[Token], at: usize| {
        at.checked_sub(1)
            .map(|before| tokens[before].key.to_lowercase())
    };
    let mut at = 0;
    while at < new.len() {
        let Fate::Inside(token) = found.fates[at] else {
            at += 1;
            continue;
        };
        let start = at;
        while found.fates.get(at) == Some(&Fate::Inside(token)) {
            at += 1;
        }
        let run = &new[start..at];
        let known = old.windows(run.len()).enumerate().any(|(from, other)| {
            other.iter().zip(run).all(|(a, b)| a.same(b))
                && (run.len() > 2 || before(old, from) == before(new, start))
        });
        if !known {
            return false;
        }
    }
    true
}

/// Whether `token` can be part of what `source` prints: "Lee and Park (2020)"
/// or "4.2", but no other words.
fn printable(source: &Token, token: &Token) -> bool {
    const JOINING: [&str; 4] = ["and", "et", "al", "see"];
    let telling = token.key.starts_with(|c: char| c.is_ascii_digit())
        || source.kind == Kind::Reference
            && (token.key.starts_with(char::is_uppercase) || JOINING.contains(&&*token.key));
    source.kind != Kind::Math && (token.kind == Kind::Mark || telling)
}

impl Corpus<'_> {
    /// How many tokens differ between a passage and the place found for it.
    pub(super) fn faults(&self, passage: &[Token], found: &Match) -> usize {
        let there: HashSet<usize> = found.fates.iter().filter_map(|fate| fate.at()).collect();
        let differs = |(token, fate): &(&Token, &Fate)| match fate {
            Fate::Same(_) => false,
            Fate::Inside(at) => !printable(&self.tokens[*at], token),
            Fate::Near(_) | Fate::Lost => true,
        };
        let extra = |at: &usize| self.tokens[*at].kind != Kind::Note && !there.contains(at);
        passage.iter().zip(&found.fates).filter(differs).count()
            + found.span.clone().filter(extra).count()
    }

    /// Whether the files already have `change`. `old` is where its passage is
    /// now, or why it wasn't found, and `latex` says its new text is LaTeX.
    pub(super) fn has(
        &self,
        change: &Reading,
        old: &Result<Old, Reason>,
        latex: bool,
        among: &Among,
    ) -> Result<bool, Reason> {
        let tokens = if latex {
            tokens::tex(&without_comments(change.new.raw))
        } else {
            change.new.tokens.clone()
        };
        let cut = tokens.is_empty();
        match old {
            // Copies of the passage are still there.
            Err(Reason::Several) => return Ok(false),
            Err(_) if cut && change.copies > 1 => return Ok(false),
            _ => {}
        }
        let mut places = if latex && !cut {
            self.places(change.new.raw)
        } else {
            self.readings(change)
        };
        if let Ok(Old {
            span,
            faults,
            copies,
        }) = old
        {
            let there = if latex {
                places.iter().any(|place| covers(place, span))
            } else {
                let place = self.reads(change, span, *faults);
                place.is_some_and(|place| covers(&place, span))
            };
            if there {
                return Ok(true);
            }
            if change.copies < 2 && *faults == 0 {
                return Ok(false);
            }
            // What an edit leaves of a passage is in every copy of it.
            places.retain(|place| !copies.iter().any(|copy| covers(copy, place)));
        }

        // The other changes may be in as well, or not yet.
        let [before, after] = among.later();
        let reading = |before: &[Token], after: &[Token]| Reading {
            old: Text {
                raw: change.new.raw,
                tokens: tokens.clone(),
            },
            new: Text {
                raw: "",
                tokens: Vec::new(),
            },
            before: before.to_vec(),
            after: after.to_vec(),
            beside: Default::default(),
            copies: 1,
            whole: change.whole,
        };
        let new = New {
            sides: [
                reading(&before, &after),
                reading(&change.before, &change.after),
            ],
            places,
        };
        let place = new.sides.iter().find_map(|side| {
            if cut {
                return self.closed(&side.before, &side.after);
            }
            self.meant(side, new.places.clone(), Range::clone)?.ok()
        });
        match (old, place) {
            (Ok(old), None) if change.copies > 1 => self.is_its_own(change, &new, old),
            (_, None) => Ok(false),
            (Ok(old), Some(place)) => self.instead(change, &new, old, &place, among),
            // Mostly made of citations, a passage can be there and not be found.
            (Err(_), Some(_)) if self.is_anywhere(&change.old.tokens) => Ok(false),
            (Err(_), Some(_)) if cut => Ok(true),
            // That much of a passage is there without the edit too.
            (Err(_), Some(place)) => {
                let telling = tokens.iter().filter(is_word).count() >= TELLING;
                Ok((telling || self.score(&new.sides, &place) >= AGREES)
                    && (!within(&tokens, &change.old.tokens) || self.is_beside(&new.sides, &place)))
            }
        }
    }

    /// Whether a passage is somewhere in the files word for word. Only around
    /// its rarest word, since every edit that is in gets here.
    fn is_anywhere(&self, passage: &[Token]) -> bool {
        let same = |token: &Token| -> Vec<usize> {
            let all = self.tokens.iter().enumerate();
            all.filter(|(_, other)| other.same(token))
                .map(|(at, _)| at)
                .collect()
        };
        let words = passage.iter().enumerate();
        let rarest = words
            .filter(|(_, token)| is_word(token) && token.key.starts_with(char::is_lowercase))
            .map(|(at, token)| (at, same(token)))
            .min_by_key(|(_, places)| places.len());
        let Some((at, places)) = rarest else {
            return true;
        };
        places.into_iter().any(|place| {
            let start = place.saturating_sub(at + EDGE);
            let end = (place + passage.len() - at + EDGE).min(self.tokens.len());
            align(passage, &self.tokens[start..end], start)
                .is_some_and(|found| self.faults(passage, &found) == 0)
        })
    }

    /// False when the copy found at `old` is the passage that changes. The new
    /// text isn't anywhere it is known to belong.
    fn is_its_own(&self, change: &Reading, new: &New, old: &Old) -> Result<bool, Reason> {
        let gone = new.left(old) < change.copies;
        let unknown = gone && (new.cut() || !new.places.is_empty());
        if unknown || !self.is_between(&new.sides, &old.span) {
            return Err(Reason::Several);
        }
        Ok(false)
    }

    /// Whether the new text at `place` is there instead of the passage, and the
    /// one found at `old` is another copy or only like it.
    fn instead(
        &self,
        change: &Reading,
        new: &New,
        old: &Old,
        place: &Range<usize>,
        among: &Among,
    ) -> Result<bool, Reason> {
        let (span, copies) = (&old.span, change.copies);
        let left = new.left(old);
        if copies > 1 && left >= copies {
            return self.is_its_own(change, new, old);
        }
        // One cut from beside its copy leaves the same as one that wasn't.
        let touch = place.start <= span.end && span.start <= place.end;
        if touch && new.cut() && copies > 1 {
            return Err(Reason::Several);
        }
        if place.start < span.end && span.start < place.end {
            // The passage found begins or ends with words that aren't its own,
            // or differs in those the edit takes out.
            let there = self.is_beside(&new.sides, place);
            return there.then_some(true).ok_or(Reason::NotFound);
        }
        let (here, there) = (self.score(&new.sides, place), self.score(&new.sides, span));
        // Of two copies to change, one may have.
        let all = copies < 2 || copies - left >= among.twins();
        let stays = there - here >= CLEAR || there >= here && there >= ITS_OWN;
        if here - there >= CLEAR && all {
            Ok(true)
        } else if copies < 2 && stays {
            Ok(false)
        } else {
            Err(Reason::Several)
        }
    }

    /// How much of the text around `span` agrees, with the other changes in or
    /// without them.
    fn score(&self, sides: &[Reading], span: &Range<usize>) -> f32 {
        let scores = sides.iter().map(|side| self.surroundings(side, span));
        scores.fold(0.0, f32::max)
    }

    /// Whether the text on each side of `span` agrees, with the other changes in
    /// or without them.
    fn is_between(&self, sides: &[Reading], span: &Range<usize>) -> bool {
        let near = [
            span.start.saturating_sub(CONTEXT * 2)..span.start,
            span.end..(span.end + CONTEXT * 2).min(self.tokens.len()),
        ];
        near.into_iter().enumerate().all(|(end, near)| {
            let text = |side: &'_ Reading| [&side.before, &side.after][end].clone();
            let agrees = |text: Vec<Token>| {
                align(&text, &self.tokens[near.clone()], near.start).is_some_and(|found| {
                    // A citation can print anything, so it says little.
                    let same = |fate: &&Fate| matches!(fate, Fate::Same(_));
                    let known = found.fates.iter().filter(same).count();
                    known * 2 >= text.len()
                        && self.faults(&text, &found) as f32 <= text.len() as f32 * (1.0 - MEANT)
                })
            };
            sides.iter().all(|side| text(side).is_empty())
                || sides.iter().any(|side| agrees(text(side)))
        })
    }

    /// Every place the files have a passage as they have it at `found`. None is
    /// known to be it where a word differs.
    pub(super) fn copies(&self, passage: &[Token], found: &Match) -> Vec<Range<usize>> {
        if self.faults(passage, found) > 0 {
            return Vec::new();
        }
        let mut longest = 0..0;
        let mut start = 0;
        for (at, fate) in found.fates.iter().enumerate() {
            if !matches!(fate, Fate::Same(_)) {
                start = at + 1;
            } else if at + 1 - start > longest.len() {
                longest = start..at + 1;
            }
        }
        // Each place has the longest stretch that reads the same at this one.
        let part = &passage[longest.clone()];
        let last = self.tokens.len();
        let runs = self.tokens.windows(part.len().max(1)).enumerate();
        runs.filter(|(_, run)| run.iter().zip(part).all(|(a, b)| a.same(b)))
            .filter_map(|(at, _)| {
                let slack = found.span.len().abs_diff(passage.len()) + EDGE;
                let start = at.saturating_sub(longest.start + slack);
                let end = (at + passage.len() - longest.start + slack).min(last);
                let other = align(passage, &self.tokens[start..end], start)?;
                (other.cost < found.cost + SAME).then_some(other.span)
            })
            .collect()
    }

    /// Every place the files have `tex`, as tokens.
    fn places(&self, tex: &str) -> Vec<Range<usize>> {
        let files = self.files.iter().enumerate();
        files
            .flat_map(|(index, file)| {
                own::find(file.raw, &file.clean, tex)
                    .into_iter()
                    .map(move |found| self.tokens_in(index, &found.range()))
            })
            .collect()
    }

    /// The same for text of a PDF.
    fn readings(&self, change: &Reading) -> Vec<Range<usize>> {
        let new = &change.new.tokens;
        let mut found = Vec::new();
        let mut windows = self.index.candidates(new, self.tokens.len());
        while let Some(window) = windows.pop() {
            let Some(reading) = align(new, &self.tokens[window.clone()], window.start) else {
                continue;
            };
            let same = self.faults(new, &reading) == 0
                && prints_the_same(&change.old.tokens, new, &reading);
            if !same || found.contains(&reading.span) {
                continue;
            }
            // A copy can be right beside it.
            let beside = [
                window.start..reading.span.start,
                reading.span.end..window.end,
            ];
            windows.extend(beside.into_iter().filter(|w| w.len() >= new.len()));
            found.push(reading.span);
        }
        found
    }

    /// Where text of a PDF is around `old`, if it differs there in no more
    /// than the old text does.
    fn reads(&self, change: &Reading, old: &Range<usize>, faults: usize) -> Option<Range<usize>> {
        let new = &change.new.tokens;
        let window =
            old.start.saturating_sub(new.len())..(old.end + new.len()).min(self.tokens.len());
        let found = align(new, &self.tokens[window.clone()], window.start)?;
        let same =
            self.faults(new, &found) <= faults && prints_the_same(&change.old.tokens, new, &found);
        same.then_some(found.span)
    }

    /// Where the text before a passage runs into the text after it, with
    /// nothing in between.
    fn closed(&self, before: &[Token], after: &[Token]) -> Option<Range<usize>> {
        let edge = before.len();
        if edge < EDGE || after.len() < EDGE {
            return None;
        }
        let joined = Reading {
            old: Text {
                raw: "",
                tokens: [before, after].concat(),
            },
            new: Text {
                raw: "",
                tokens: Vec::new(),
            },
            before: Vec::new(),
            after: Vec::new(),
            beside: Default::default(),
            copies: 1,
            whole: false,
        };
        let found = self.find(&joined).ok()?;
        let same = |fate: &Fate| matches!(fate, Fate::Same(_) | Fate::Inside(_));
        let (last, next) = (found.fates[edge - 1].at()?, found.fates[edge].at()?);
        let empty = last < next
            && self.tokens[last + 1..next]
                .iter()
                .all(|token| matches!(token.kind, Kind::Mark | Kind::Note));
        (empty && found.fates[edge - EDGE..edge + EDGE].iter().all(same)).then_some(last + 1..next)
    }

    /// Whether what is right before and after `place` is what the change has
    /// there.
    fn is_beside(&self, sides: &[Reading], place: &Range<usize>) -> bool {
        sides.iter().any(|side| self.beside(side, place))
    }

    fn beside(&self, change: &Reading, place: &Range<usize>) -> bool {
        let same = |context: Vec<&Token>, there: Vec<&Token>| {
            let prints = |(text, source): &(&&Token, &&Token)| {
                matches!(source.kind, Kind::Reference | Kind::Macro) && printable(source, text)
            };
            // As far as a citation, which prints more than one of them.
            let pairs = || context.iter().zip(&there);
            let known = pairs().position(|pair| prints(&pair));
            let enough = known.is_some() || !context.is_empty() && context.len() == there.len();
            enough
                && pairs()
                    .take(known.unwrap_or(EDGE))
                    .all(|(text, source)| text.same(source))
        };
        let text = |token: &&Token| token.kind != Kind::Note;
        let (before, after) = (change.before.iter(), change.after.iter());
        let before: Vec<&Token> = before.rev().filter(text).take(EDGE).collect();
        let after: Vec<&Token> = after.filter(text).take(EDGE).collect();
        let earlier = self.tokens[..place.start].iter().rev().filter(text);
        let later = self.tokens[place.end..].iter().filter(text);
        let (earlier, later) = (earlier.take(before.len()), later.take(after.len()));
        same(before, earlier.collect()) && same(after, later.collect())
    }
}
