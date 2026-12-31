//! Ended turns with messages or steps that Codex's history has not given back
//! yet. The store keeps the list, so a later event of the thread, a new
//! connection or the next launch can try again.
use crate::workbench::store::{Store, WorkbenchResult};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Reads of the history before a turn is given up. One round makes up to three.
const TRIES: u32 = 12;
const MAX_TURNS: usize = 32;

/// Turn ids, with the reads made for each.
type Owed = BTreeMap<String, u32>;

fn key(thread_id: &str) -> String {
    format!(
        "codex-turns-to-repair-{}",
        crate::sha256::hex(thread_id.as_bytes())
    )
}

fn load(store: &Store, thread_id: &str) -> WorkbenchResult<Owed> {
    let saved = store.preference(&key(thread_id))?;
    Ok(saved
        .and_then(|saved| serde_json::from_value(saved).ok())
        .unwrap_or_default())
}

fn change(store: &Store, thread_id: &str, edit: impl FnOnce(&mut Owed)) -> WorkbenchResult<Owed> {
    // A thread's worker and a reconnection can both be here.
    static CHANGING: Mutex<()> = Mutex::new(());
    let _changing = CHANGING.lock().unwrap_or_else(|error| error.into_inner());
    let saved = load(store, thread_id)?;
    let mut owed = saved.clone();
    edit(&mut owed);
    if owed != saved {
        store.set_preference(&key(thread_id), &json!(owed))?;
    }
    Ok(owed)
}

pub(super) fn add(store: &Store, thread_id: &str, turn_id: &str) -> WorkbenchResult<()> {
    change(store, thread_id, |owed| {
        if owed.len() < MAX_TURNS {
            owed.entry(turn_id.into()).or_default();
        }
    })
    .map(drop)
}

pub(super) fn settle(store: &Store, thread_id: &str, turn_id: &str) -> WorkbenchResult<()> {
    change(store, thread_id, |owed| {
        owed.remove(turn_id);
    })
    .map(drop)
}

/// The turns to read again now. Counts this read, and drops the turns that
/// have had all of theirs.
pub(super) fn next(store: &Store, thread_id: &str) -> WorkbenchResult<Vec<String>> {
    let owed = change(store, thread_id, |owed| {
        owed.retain(|_, tries| {
            *tries += 1;
            *tries <= TRIES
        });
    })?;
    Ok(owed.into_keys().collect())
}

pub(super) fn any(store: &Store, thread_id: &str) -> WorkbenchResult<bool> {
    Ok(!load(store, thread_id)?.is_empty())
}

/// Whether the conversation's present thread has such a turn.
pub(crate) fn turns_owed(store: &Store, session_id: &str) -> WorkbenchResult<bool> {
    match store.active_binding(session_id)? {
        Some(binding) => any(store, &binding.provider_thread_id),
        None => Ok(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_is_owed_until_it_is_repaired_or_has_had_its_tries() {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open_at(root.path()).unwrap();
        add(&store, "thread", "repaired").unwrap();
        add(&store, "thread", "lost").unwrap();
        add(&store, "other", "elsewhere").unwrap();
        assert_eq!(next(&store, "thread").unwrap(), ["lost", "repaired"]);
        settle(&store, "thread", "repaired").unwrap();
        for _ in 1..TRIES {
            assert_eq!(next(&store, "thread").unwrap(), ["lost"]);
        }
        assert!(next(&store, "thread").unwrap().is_empty());
        assert!(!any(&store, "thread").unwrap());
        assert!(any(&store, "other").unwrap());
    }
}
