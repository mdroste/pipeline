//! Conversation events on their way to the window.
//!
//! Everything the window hears as `workbench:event` is sent from here, because
//! the pieces of a reply may wait up to `GROUP` for more of the same item. A
//! piece that follows a pause goes at once. Any other event first sends all that
//! waits, so a finished item, the end of a turn, an error, a stop and a lost
//! connection each arrive after the text that came before them.
//!
//! Only the window sees groups. What a turn keeps of its unsaved reply
//! (`turn_loop::UnsavedText`) and what is stored don't come through here.

use crate::agent_runtime::events::NormalizedEvent;
use serde::Serialize;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;
use tauri::Emitter;
use tokio::time::Instant;

const EVENT: &str = "workbench:event";
/// About two frames of a 60 Hz screen, and less than the page itself waits
/// before it draws more of a reply.
const GROUP: Duration = Duration::from_millis(33);

/// Sends an event of a running turn.
pub(crate) fn publish(app: &tauri::AppHandle, event: &NormalizedEvent) -> Result<(), String> {
    live(app).publish(event)
}

/// Sends an event that isn't a piece of a reply.
pub(crate) fn send(app: &tauri::AppHandle, event: &(impl Serialize + Clone)) -> Result<(), String> {
    live(app).send(event)
}

/// Sends what waits, ahead of news that goes to the window by another name.
pub(crate) fn flush(app: &tauri::AppHandle) {
    let live = live(app);
    live.send_waiting(&mut live.replies());
}

/// Every turn of the app shares one, so no two can pass each other.
fn live(app: &tauri::AppHandle) -> &'static Arc<LiveEvents<tauri::AppHandle>> {
    static LIVE: OnceLock<Arc<LiveEvents<tauri::AppHandle>>> = OnceLock::new();
    LIVE.get_or_init(|| LiveEvents::new(app.clone()))
}

/// Where events go: the app's windows, or a test's list.
trait Window: Send + Sync + 'static {
    fn send(&self, event: &(impl Serialize + Clone)) -> Result<(), String>;
}

impl Window for tauri::AppHandle {
    fn send(&self, event: &(impl Serialize + Clone)) -> Result<(), String> {
        self.emit(EVENT, event).map_err(|error| error.to_string())
    }
}

struct LiveEvents<W> {
    window: W,
    /// The reply each conversation is writing, by native thread. The lock is
    /// held while an event is sent, so what waits and what follows keep their
    /// order whichever task sends them.
    replies: Mutex<HashMap<String, Reply>>,
}

struct Reply {
    epoch: u64,
    turn_id: String,
    item_id: String,
    /// Text the window has not been sent.
    waiting: String,
    sent: Instant,
}

impl<W: Window> LiveEvents<W> {
    fn new(window: W) -> Arc<Self> {
        Arc::new(Self {
            window,
            replies: Mutex::default(),
        })
    }

    fn replies(&self) -> MutexGuard<'_, HashMap<String, Reply>> {
        self.replies.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn publish(self: &Arc<Self>, event: &NormalizedEvent) -> Result<(), String> {
        let NormalizedEvent::AgentMessageDelta {
            epoch,
            thread_id,
            turn_id,
            item_id,
            delta,
        } = event
        else {
            return self.send(event);
        };
        let mut replies = self.replies();
        let now = Instant::now();
        let same = |reply: &&mut Reply| {
            (reply.epoch, &reply.turn_id, &reply.item_id) == (*epoch, turn_id, item_id)
        };
        if let Some(reply) = replies.get_mut(thread_id).filter(same) {
            let first = reply.waiting.is_empty();
            reply.waiting.push_str(delta);
            let due = reply.sent + GROUP;
            if now >= due {
                return self.send_reply(thread_id, reply, now);
            }
            if first {
                self.send_when_due(thread_id, due);
            }
            return Ok(());
        }
        if let Some(mut other) = replies.remove(thread_id) {
            let _ = self.send_reply(thread_id, &mut other, now);
        }
        let mut reply = Reply {
            epoch: *epoch,
            turn_id: turn_id.clone(),
            item_id: item_id.clone(),
            waiting: delta.clone(),
            sent: now,
        };
        let sent = self.send_reply(thread_id, &mut reply, now);
        replies.insert(thread_id.clone(), reply);
        sent
    }

    fn send_when_due(self: &Arc<Self>, thread: &str, due: Instant) {
        let (live, thread) = (self.clone(), thread.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep_until(due).await;
            let mut replies = live.replies();
            let now = Instant::now();
            // What waited may be gone, and later text waits for its own time.
            if let Some(reply) = replies.get_mut(&thread).filter(|r| r.sent + GROUP <= now) {
                let _ = live.send_reply(&thread, reply, now);
            }
        });
    }

    fn send_reply(&self, thread: &str, reply: &mut Reply, now: Instant) -> Result<(), String> {
        let delta = std::mem::take(&mut reply.waiting);
        if delta.is_empty() {
            return Ok(());
        }
        reply.sent = now;
        self.window.send(&NormalizedEvent::AgentMessageDelta {
            epoch: reply.epoch,
            thread_id: thread.to_owned(),
            turn_id: reply.turn_id.clone(),
            item_id: reply.item_id.clone(),
            delta,
        })
    }

    fn send(&self, event: &(impl Serialize + Clone)) -> Result<(), String> {
        let mut replies = self.replies();
        self.send_waiting(&mut replies);
        self.window.send(event)
    }

    /// Forgets the replies too, so none outlives its turn.
    fn send_waiting(&self, replies: &mut HashMap<String, Reply>) {
        let now = Instant::now();
        for (thread, mut reply) in replies.drain() {
            let _ = self.send_reply(&thread, &mut reply, now);
        }
    }
}

#[cfg(test)]
mod tests;
