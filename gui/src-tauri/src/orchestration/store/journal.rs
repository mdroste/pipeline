//! The files an action leaves behind, so that a restart can tell what it did.
//! Recovery reads them by these names: never change one.
use super::Store;
use std::path::{Path, PathBuf};

/// The folder of one operation's files, `<root>/actions/<operation>`. It builds
/// paths and creates nothing.
pub struct ActionJournal(PathBuf);

impl ActionJournal {
    /// The folder that holds every operation's folder.
    pub const FOLDER: &'static str = "actions";

    pub fn of(root: &Path, operation: &str) -> Self {
        Self(root.join(Self::FOLDER).join(operation))
    }

    pub fn dir(&self) -> &Path {
        &self.0
    }

    /// The finished result, which recovery adopts instead of running the step again.
    pub fn result(&self) -> PathBuf {
        self.0.join("result.json")
    }

    /// What the step started elsewhere: a conversation's turn, or a check.
    pub fn child(&self) -> PathBuf {
        self.0.join("child.json")
    }

    /// Written just before the step is sent.
    pub fn dispatch(&self) -> PathBuf {
        self.0.join("dispatch.json")
    }

    /// Written when the step is known not to have been sent.
    pub fn unsent(&self) -> PathBuf {
        self.0.join("unsent.json")
    }

    /// What a Review reads.
    pub fn review_input(&self) -> PathBuf {
        self.0.join("review-input.json")
    }

    /// A Review's own result, before it becomes the step's.
    pub fn review_raw(&self) -> PathBuf {
        self.0.join("review-raw.json")
    }

    /// Which saved Review the step started.
    pub fn review_run(&self) -> PathBuf {
        self.0.join("review-run.json")
    }

    /// A saved version of a file.
    pub fn snapshot(&self) -> PathBuf {
        self.0.join("snapshot.json")
    }

    /// An idea team's result.
    pub fn team_result(&self) -> PathBuf {
        self.0.join("team-result.json")
    }

    /// What an idea team has reported so far.
    pub fn progress(&self) -> PathBuf {
        self.0.join("progress.json")
    }
}

impl Store {
    pub fn journal(&self, operation: &str) -> ActionJournal {
        ActionJournal::of(&self.root, operation)
    }
}
