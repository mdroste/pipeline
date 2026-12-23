//! One loaded copy of a review's shared material for all the calls that start
//! from it.
//!
//! Every thread has a prompt cache of its own, so reviewers who open with the
//! same paper would each pay for it in full. An ephemeral fork keeps its
//! parent's cache identity (a saved fork gets a new one). So the first call to
//! need some material loads it on a thread, and it and every later call with
//! the same model, effort, instructions, tools and response schema fork that
//! thread and send only their own task.
//!
//! Loading is worthwhile only when several calls share it, so the executor
//! says how many to expect. Any trouble with it falls back to an ordinary
//! thread with the full prompt; it never fails a call. The loading turn's
//! answer means nothing, so an uncertain outcome needs nobody's attention.
//!
//! A fork isn't saved. Its events come through a registration that can't lag,
//! but if the app stops during the call, its answer can't be looked up later.

use super::attempt::KeptThread;
use crate::pipeline::correction::CorrectionSlot;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// Marks the receipt of a loading turn.
pub(super) const PURPOSE: &str = "shared_material";
/// Below this, a second copy costs less than the extra request.
const MIN_SHARED_BYTES: usize = 24 * 1024;

/// What the loading turn asks for after the material itself.
const LOAD: &str = "\n\n<LOAD>\nThis message only loads the shared material for the tasks that follow. \
     Do not analyze it yet and do not use any tool. Give the shortest reply the response schema allows. \
     It will be discarded.";
/// Keeps the empty loading reply from reading as a first opinion.
const FORKED: &str =
    "The shared material above has loaded. The reply before this message only confirmed that and \
     says nothing about the work under review.\n\n<TASK>\n";

pub(super) fn load_prompt(material: &str) -> String {
    format!("{material}{LOAD}")
}

pub(super) fn task_prompt(task: &str) -> String {
    format!("{FORKED}{task}")
}

#[derive(Default)]
enum Loaded {
    #[default]
    Untried,
    Ready(Arc<KeptThread>),
    /// Loading failed or didn't pay off; later calls use their own threads.
    Unavailable,
}

type LoadSlot = Arc<tokio::sync::Mutex<Loaded>>;

/// The loaded threads of one shared context. Dropping it deletes them.
#[derive(Default)]
pub(crate) struct SharedThreads {
    /// Expected calls by response schema, the one part of a thread's setup
    /// that separates a wave's reviewers from the steps around them.
    readers: Mutex<HashMap<String, usize>>,
    threads: Mutex<HashMap<String, LoadSlot>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn schema_key(schema: Option<&Value>) -> String {
    schema.map(Value::to_string).unwrap_or_default()
}

impl SharedThreads {
    /// `readers` calls answering in `schema` are about to start from this
    /// material.
    pub(crate) fn expect(&self, schema: Option<&Value>, readers: usize) {
        let mut expected = locked(&self.readers);
        let known = expected.entry(schema_key(schema)).or_default();
        *known = (*known).max(readers);
    }

    pub(super) fn worthwhile(&self, schema: Option<&Value>, bytes: usize) -> bool {
        bytes >= MIN_SHARED_BYTES
            && locked(&self.readers)
                .get(&schema_key(schema))
                .is_some_and(|readers| *readers > 1)
    }

    /// The loaded thread for `contract`, loading it with `load` if this is the
    /// first call to ask. Later callers wait for that one attempt.
    pub(super) async fn get<F>(
        &self,
        connection: &Arc<super::connection::Connection>,
        contract: &Value,
        load: impl FnOnce(CorrectionSlot) -> F,
    ) -> Option<Arc<KeptThread>>
    where
        F: std::future::Future<Output = Result<(), String>>,
    {
        let slot = locked(&self.threads)
            .entry(contract.to_string())
            .or_default()
            .clone();
        // A cancelled loader drops this guard, and the next caller loads.
        let mut loaded = slot.lock().await;
        if let Loaded::Ready(thread) = &*loaded {
            if thread.fits(connection, contract) {
                return Some(thread.clone());
            }
            // Either the connection was replaced and took its threads with it,
            // or copies turned out not to share the cache.
            *loaded = if thread.copies_miss() {
                Loaded::Unavailable
            } else {
                Loaded::Untried
            };
        }
        if let Loaded::Untried = &*loaded {
            let kept = CorrectionSlot::default();
            *loaded = match load(kept.clone()).await.map(|()| kept.take()) {
                Ok(Some(thread)) => Loaded::Ready(Arc::new(thread)),
                _ => Loaded::Unavailable,
            };
        }
        match &*loaded {
            Loaded::Ready(thread) => Some(thread.clone()),
            _ => None,
        }
    }

    /// Stop offering a thread whose forks don't get what they came for.
    pub(super) async fn give_up(&self, contract: &Value) {
        let slot = locked(&self.threads).get(&contract.to_string()).cloned();
        if let Some(slot) = slot {
            *slot.lock().await = Loaded::Unavailable;
        }
    }

    /// Delete the loaded threads now that no call will fork them again.
    pub(crate) async fn release(&self) {
        let slots = std::mem::take(&mut *locked(&self.threads));
        for slot in slots.into_values() {
            let loaded = std::mem::take(&mut *slot.lock().await);
            if let Loaded::Ready(thread) = loaded {
                if let Ok(thread) = Arc::try_unwrap(thread) {
                    thread.delete().await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn material_is_loaded_only_when_several_calls_will_share_it() {
        let threads = SharedThreads::default();
        let (reviewers, other) = (json!({"type":"object"}), json!({"type":"array"}));
        assert!(!threads.worthwhile(Some(&reviewers), 1 << 20));
        threads.expect(Some(&reviewers), 9);
        threads.expect(Some(&reviewers), 1);
        threads.expect(Some(&other), 1);
        assert!(threads.worthwhile(Some(&reviewers), 1 << 20));
        assert!(!threads.worthwhile(Some(&reviewers), 1_000), "too small");
        assert!(!threads.worthwhile(Some(&other), 1 << 20), "one reader");
        assert!(!threads.worthwhile(None, 1 << 20));
    }
}
