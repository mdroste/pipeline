//! How each local model did when Pipeline last tried it. The trial itself is in
//! `model_catalog/local_check.rs`.
//!
//! A result belongs to one model with one window, and says nothing about how good
//! the model's judgment is.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// Found one number near the start of a long text.
    pub finds: bool,
    /// Called a tool it needed, and used what came back.
    pub uses_tools: bool,
    /// Answered with the JSON asked for.
    pub keeps_format: bool,
    pub window: Option<u64>,
}

type All = BTreeMap<String, Checked>;
static KNOWN: Mutex<Option<All>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> {
    Some(super::engine::install::root()?.join("checks.json"))
}

fn known<T>(work: impl FnOnce(&mut All) -> T) -> T {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    work(known.get_or_insert_with(|| {
        let saved = file().and_then(|path| std::fs::read(path).ok());
        saved
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }))
}

/// The last result for each model, by its saved name.
pub fn results() -> All {
    known(|all| all.clone())
}

/// Keeps a result, in place of the last one for this model.
pub fn record(model: &str, checked: &Checked) {
    known(|all| {
        all.insert(model.to_owned(), checked.clone());
        if let (Some(path), Ok(text)) = (file(), serde_json::to_string_pretty(all)) {
            let _ = crate::device_key::atomic_write(&path, &text);
        }
    });
}
