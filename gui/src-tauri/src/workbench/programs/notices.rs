//! Research-attention notices raised before the window listens.
//!
//! The monitor loop's first pass runs as the app starts, before the webview has
//! subscribed, so a check that came due while the app was closed would raise its
//! notice into an empty room. Those notices wait here and go out once, when the
//! window emits `READY` after its listeners register.
use serde_json::Value;
use std::sync::Mutex;
use tauri::{Emitter, Listener};

const EVENT: &str = "workbench-research-attention";
/// Emitted by the window (useAppNotifications) once it listens for `EVENT`.
const READY: &str = "workbench-research-listening";
/// More would only repeat what one look at the project's checks shows.
const MAX_OWED: usize = 64;

#[derive(Default)]
struct Owed {
    listening: bool,
    notices: Vec<Value>,
}

impl Owed {
    /// The notice to raise now, or `None` once it is saved for later.
    fn announce(&mut self, payload: Value) -> Option<Value> {
        if self.listening {
            return Some(payload);
        }
        if !self.notices.contains(&payload) {
            if self.notices.len() >= MAX_OWED {
                self.notices.remove(0);
            }
            self.notices.push(payload);
        }
        None
    }

    /// Hands over what is owed. Later notices go out as they are raised.
    fn listen(&mut self) -> Vec<Value> {
        self.listening = true;
        std::mem::take(&mut self.notices)
    }
}

static OWED: Mutex<Owed> = Mutex::new(Owed {
    listening: false,
    notices: Vec::new(),
});

fn owed() -> std::sync::MutexGuard<'static, Owed> {
    OWED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Raises a research-attention notice now, or keeps it for the window.
pub(crate) fn announce(app: &tauri::AppHandle, payload: Value) {
    let now = owed().announce(payload);
    if let Some(payload) = now {
        let _ = app.emit(EVENT, payload);
    }
}

/// The window is listening, so the notices it missed can go out.
fn window_listening(app: &tauri::AppHandle) {
    let notices = owed().listen();
    for payload in notices {
        let _ = app.emit(EVENT, payload);
    }
}

/// Releases the owed notices when the window says it listens. It says so after
/// every load, which also covers a reload that dropped a notice in flight.
pub(crate) fn install(app: &tauri::AppHandle) {
    let handle = app.clone();
    app.listen(READY, move |_| window_listening(&handle));
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notices_raised_before_the_window_listens_wait_for_it() {
        let mut owed = Owed::default();
        let first = json!({"workspaceId":"w","checkId":"a"});
        assert_eq!(owed.announce(first.clone()), None);
        // The same check raising twice before launch finishes is one notice.
        assert_eq!(owed.announce(first.clone()), None);
        assert_eq!(
            owed.announce(json!({"workspaceId":"w","checkId":"b"})),
            None
        );
        assert_eq!(
            owed.listen(),
            vec![first.clone(), json!({"workspaceId":"w","checkId":"b"})]
        );
        // Once listening, notices go out directly and nothing is owed twice.
        assert_eq!(owed.announce(first.clone()), Some(first));
        assert!(owed.listen().is_empty());
    }

    #[test]
    fn owed_notices_are_bounded() {
        let mut owed = Owed::default();
        for i in 0..(MAX_OWED + 5) {
            owed.announce(json!({"workspaceId":"w","checkId":i}));
        }
        let notices = owed.listen();
        assert_eq!(notices.len(), MAX_OWED);
        assert_eq!(notices[0]["checkId"], 5);
    }
}
