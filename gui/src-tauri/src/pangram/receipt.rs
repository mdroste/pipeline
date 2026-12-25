//! What Pipeline has sent to Pangram, so that nothing is paid for twice.
//!
//! New review shows a price and issues an approval with it. An approval pays
//! for one check: its receipt is written before the text goes out, and again
//! with Pangram's task number. A resumed or repeated review carries the same
//! approval, finds the receipt, and collects that result instead of sending
//! the text again. A receipt holds no document text.

use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const MAX_FILE: u64 = 16 * 1024;
/// Newest receipts kept. An unfinished one is never dropped.
const KEEP: usize = 400;
const ERROR: &str =
    "Couldn’t record this check on this computer, so nothing was sent. Check disk space and permissions.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    /// Written before the request. If this is all there is, Pipeline can't
    /// tell whether Pangram received the text.
    Sending,
    /// Pangram gave a task number.
    Sent,
    /// The result is in the review's report.
    Done,
    /// Pangram refused or failed the check.
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Receipt {
    pub approval: String,
    pub state: State,
    #[serde(default)]
    pub task: String,
    /// SHA-256 of the sent text.
    pub text: String,
    pub words: usize,
    pub appendices: bool,
    /// The review that sent it, or that saved the result.
    #[serde(default)]
    pub run: String,
    pub created: String,
}

/// An approval is 32 hexadecimal digits, so it is safe as a file name.
pub(super) fn is_approval(value: &str) -> bool {
    value.len() == 32 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

pub(super) fn new_approval() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Couldn’t prepare this check. Try again.")?;
    Ok(format!("{:032x}", u128::from_be_bytes(bytes)))
}

pub(super) struct Receipts {
    folder: PathBuf,
}

impl Receipts {
    pub fn on_this_computer() -> Result<Self, String> {
        Ok(Self::at(
            &crate::storage::local_root()?
                .join("providers")
                .join("pangram-checks"),
        ))
    }

    pub fn at(folder: &Path) -> Self {
        Self {
            folder: folder.to_path_buf(),
        }
    }

    fn path(&self, approval: &str) -> Result<PathBuf, String> {
        if !is_approval(approval) {
            return Err("Start this check from New review, which shows its price first.".into());
        }
        Ok(self.folder.join(format!("{approval}.json")))
    }

    pub fn find(&self, approval: &str) -> Result<Option<Receipt>, String> {
        let path = self.path(approval)?;
        match fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(_) => return Err(ERROR.into()),
            Ok(_) => {}
        }
        // An unreadable receipt could hide a check already paid for.
        read(&path)
            .map(Some)
            .ok_or_else(|| "Couldn’t read the record of this check, so nothing was sent. Start a new review to check the text again.".into())
    }

    pub fn save(&self, receipt: &Receipt) -> Result<(), String> {
        let path = self.path(&receipt.approval)?;
        fs::create_dir_all(&self.folder).map_err(|_| ERROR)?;
        let text = serde_json::to_string_pretty(receipt).map_err(|_| ERROR)?;
        crate::device_key::atomic_write(&path, &text).map_err(|_| ERROR.to_string())
    }

    /// Nothing was sent, so the approval is unused.
    pub fn forget(&self, approval: &str) {
        if let Ok(path) = self.path(approval) {
            let _ = fs::remove_file(path);
        }
    }

    /// Every readable receipt, newest first.
    pub fn all(&self) -> Vec<Receipt> {
        let Ok(entries) = fs::read_dir(&self.folder) else {
            return Vec::new();
        };
        let mut receipts: Vec<Receipt> = entries
            .flatten()
            .filter_map(|entry| read(&entry.path()))
            .collect();
        receipts.sort_by(|a, b| b.created.cmp(&a.created));
        receipts
    }

    /// Drops the oldest finished receipts past the limit.
    pub fn prune(&self) {
        for receipt in self
            .all()
            .into_iter()
            .skip(KEEP)
            .filter(|receipt| matches!(receipt.state, State::Done | State::Failed))
        {
            if let Ok(path) = self.path(&receipt.approval) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn read(path: &Path) -> Option<Receipt> {
    let mut text = String::new();
    crate::safety::open_regular_file(path)
        .ok()?
        .take(MAX_FILE)
        .read_to_string(&mut text)
        .ok()?;
    serde_json::from_str(&text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(approval: &str, state: State, created: &str) -> Receipt {
        Receipt {
            approval: approval.into(),
            state,
            task: String::new(),
            text: "hash".into(),
            words: 120,
            appendices: false,
            run: "run".into(),
            created: created.into(),
        }
    }

    #[test]
    fn a_receipt_is_found_by_its_approval() {
        let folder = tempfile::tempdir().unwrap();
        let receipts = Receipts::at(&folder.path().join("checks"));
        let approval = new_approval().unwrap();
        assert!(is_approval(&approval));
        assert_ne!(approval, new_approval().unwrap());
        assert_eq!(receipts.find(&approval).unwrap(), None);
        let mut saved = receipt(&approval, State::Sending, "2026-01-01");
        receipts.save(&saved).unwrap();
        assert_eq!(receipts.find(&approval).unwrap(), Some(saved.clone()));
        saved.state = State::Sent;
        saved.task = "task-1".into();
        receipts.save(&saved).unwrap();
        assert_eq!(receipts.find(&approval).unwrap().unwrap().task, "task-1");
    }

    #[test]
    fn a_damaged_receipt_stops_the_check_instead_of_paying_again() {
        let folder = tempfile::tempdir().unwrap();
        let receipts = Receipts::at(folder.path());
        let approval = new_approval().unwrap();
        fs::write(folder.path().join(format!("{approval}.json")), "{").unwrap();
        assert!(receipts
            .find(&approval)
            .unwrap_err()
            .contains("nothing was sent"));
        assert!(receipts.find("../settings").is_err());
        assert!(receipts.find("").is_err());
    }

    #[test]
    fn receipts_are_listed_newest_first_and_unfinished_ones_are_kept() {
        let folder = tempfile::tempdir().unwrap();
        let receipts = Receipts::at(folder.path());
        for index in 0..KEEP + 3 {
            let state = if index == 0 { State::Sent } else { State::Done };
            let name = format!("{index:032x}");
            receipts
                .save(&receipt(&name, state, &format!("{index:05}")))
                .unwrap();
        }
        receipts.prune();
        let all = receipts.all();
        assert_eq!(all.len(), KEEP + 1);
        assert_eq!(all[0].created, format!("{:05}", KEEP + 2));
        assert_eq!(all.last().unwrap().state, State::Sent);
    }
}
