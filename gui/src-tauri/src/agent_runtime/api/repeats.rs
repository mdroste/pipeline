//! Notices a model going in circles: the same call, with the same arguments and
//! the same result, over and over with nothing new in between. It is told, and
//! if it goes on, its tools are turned off so that it answers with what it has.
//! Running the same check after each of several edits is not a circle.

use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};

/// Times a call may give the same result before the model is told.
const ENOUGH: u32 = 3;
/// Further repeats, of any call, before its tools are turned off.
const PATIENCE: u32 = 3;

const TOLD: &str = "You have made this exact call several times, and its result is always the same. It will not change. Do something else, or give your answer from what you have.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Seen {
    /// Nothing unusual. The result goes to the model as it is.
    New,
    /// The result is replaced by [`Repeats::note`].
    Again,
    /// The model was told and goes on: ask for its answer without tools.
    Stuck,
}

#[derive(Debug, Default)]
pub(crate) struct Repeats {
    /// Every call and result so far.
    known: HashSet<[u8; 32]>,
    /// How often each came back since the last one that was new.
    since_new: HashMap<[u8; 32], u32>,
    after_told: u32,
}

impl Repeats {
    pub(crate) fn note() -> &'static str {
        TOLD
    }

    /// Counts one finished call. A changed result, as from a file someone is
    /// editing, starts again.
    pub(crate) fn add(&mut self, name: &str, arguments: &str, result: &str) -> Seen {
        let mut hash = Sha256::new();
        for part in [name, arguments, result] {
            hash.update((part.len() as u64).to_le_bytes());
            hash.update(part.as_bytes());
        }
        let key: [u8; 32] = hash.finalize().into();
        if self.known.insert(key) {
            self.since_new.clear();
            self.after_told = 0;
        }
        let times = self.since_new.entry(key).or_insert(0);
        *times += 1;
        if *times < ENOUGH {
            return Seen::New;
        }
        self.after_told += 1;
        if self.after_told > PATIENCE {
            Seen::Stuck
        } else {
            Seen::Again
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_in_a_circle_is_told_and_then_stopped() {
        let mut repeats = Repeats::default();
        let mut call = |result: &str| repeats.add("Read", "{\"path\":\"a\"}", result);
        assert_eq!([call("x"), call("x")], [Seen::New, Seen::New]);
        // The file changed, so this is news.
        assert_eq!(call("y"), Seen::New);
        assert_eq!([call("x"), call("x")], [Seen::New, Seen::New]);
        assert_eq!([call("x"), call("x"), call("x")], [Seen::Again; 3]);
        assert_eq!(call("x"), Seen::Stuck);
    }

    #[test]
    fn two_calls_taking_turns_are_a_circle_and_a_check_after_each_edit_is_not() {
        let mut repeats = Repeats::default();
        for _ in 0..3 {
            repeats.add("Read", "a", "x");
            repeats.add("Read", "b", "y");
        }
        assert_eq!(repeats.add("Read", "a", "x"), Seen::Again);
        let mut repeats = Repeats::default();
        for edit in 0..12 {
            assert_eq!(repeats.add("Edit", &edit.to_string(), "ok"), Seen::New);
            assert_eq!(repeats.add("shell", "make test", "passed"), Seen::New);
        }
    }

    #[test]
    fn different_calls_are_never_a_circle() {
        let mut repeats = Repeats::default();
        for page in 0..50 {
            assert_eq!(repeats.add("Read", &page.to_string(), "text"), Seen::New);
        }
    }
}
