//! Which commits were made on top of which.
//!
//! A commit's date does not say what it was made from: a coauthor's change
//! dated Monday may reach a branch after a table committed on Tuesday, and a
//! rebase dates every commit it moves alike.

use std::cell::RefCell;
use std::collections::HashMap;

/// The commits of the project's repositories, each by its place here.
#[derive(Debug, Default)]
pub struct Lineage {
    parents: Vec<Vec<usize>>,
    /// Where each repository's commits start.
    starts: Vec<usize>,
    /// For each commit asked about, the commits it holds.
    held: RefCell<HashMap<usize, Vec<bool>>>,
}

impl Lineage {
    /// Add one repository's commits, each with its parents by their place in
    /// `parents`. Returns what to add to those places to find them here.
    pub(super) fn add(&mut self, parents: Vec<Vec<usize>>) -> usize {
        let start = self.parents.len();
        self.starts.push(start);
        self.parents.extend(
            parents
                .into_iter()
                .map(|parents| parents.into_iter().map(|parent| parent + start).collect()),
        );
        start
    }

    fn repository(&self, commit: usize) -> usize {
        self.starts.partition_point(|start| *start <= commit)
    }

    /// Whether `commit` is `earlier` or was made on top of it. `None` when the
    /// two are of different repositories, or not known.
    pub(super) fn holds(&self, commit: Option<usize>, earlier: Option<usize>) -> Option<bool> {
        let (commit, earlier) = (commit?, earlier?);
        if self.repository(commit) != self.repository(earlier) || commit >= self.parents.len() {
            return None;
        }
        let mut held = self.held.borrow_mut();
        let held = held.entry(commit).or_insert_with(|| {
            let mut held = vec![false; self.parents.len()];
            let mut pending = vec![commit];
            while let Some(commit) = pending.pop() {
                if !std::mem::replace(&mut held[commit], true) {
                    pending.extend(&self.parents[commit]);
                }
            }
            held
        });
        held.get(earlier).copied()
    }
}
