//! One close policy for the window, native Quit menu, and tray.
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, AtomicI32, Ordering},
    Mutex,
};
use std::time::{Duration, Instant};
use tauri::{Emitter, Manager};

/// How long the page may take to hear a quit request. A busy page answers late;
/// one still silent after this is frozen, and the next Quit goes through.
const ANSWER_LIMIT: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct CloseState {
    listeners: Mutex<HashSet<String>>,
    /// When the page was asked about quitting, until it says it heard.
    unanswered: Mutex<Option<Instant>>,
    approved: AtomicBool,
    exit_code: AtomicI32,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum CloseAction {
    Hide,
    Quit,
}

#[tauri::command]
pub(crate) fn set_app_close_guard(
    window: tauri::WebviewWindow,
    id: String,
    active: bool,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the main window can handle quitting".into());
    }
    let state = window.state::<CloseState>();
    let mut listeners = state.listeners.lock().map_err(|e| e.to_string())?;
    if active {
        listeners.insert(id);
    } else {
        listeners.remove(&id);
    }
    Ok(())
}

/// A page reload skips React cleanup, so guards from the old page would
/// otherwise block quitting and ask a page that no longer listens.
pub(crate) fn reset_guards(app: &tauri::AppHandle) {
    if let Some(state) = app.try_state::<CloseState>() {
        if let Ok(mut listeners) = state.listeners.lock() {
            listeners.clear();
        }
        state.answered();
    }
}

impl CloseState {
    /// Note a quit request at `now`. True when an earlier one was never heard,
    /// so waiting for the page would leave Pipeline impossible to quit.
    fn page_is_silent(&self, now: Instant) -> bool {
        let mut unanswered = self.unanswered.lock().unwrap_or_else(|e| e.into_inner());
        let asked = *unanswered.get_or_insert(now);
        now.duration_since(asked) >= ANSWER_LIMIT
    }

    fn answered(&self) {
        *self.unanswered.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// The page heard a quit request. It says so before it checks or asks anything.
#[tauri::command]
pub(crate) fn acknowledge_quit_request(state: tauri::State<'_, CloseState>) {
    state.answered();
}

#[tauri::command]
pub(crate) async fn app_close_hides(app: tauri::AppHandle) -> bool {
    // The setting is read when the coordinator starts, seconds after launch on
    // a large store. Wait for it so an early close does not quit by mistake.
    if !crate::orchestration::background_enabled() && tasks_store_exists() {
        if let Err(error) = crate::orchestration::manager(app).await {
            eprintln!("Could not read the background setting: {error}");
        }
    }
    crate::orchestration::background_enabled()
}

fn tasks_store_exists() -> bool {
    crate::orchestration::store::Store::default_root()
        .is_ok_and(|root| root.join("tasks.sqlite3").exists())
}

#[tauri::command]
pub(crate) fn complete_app_close(
    window: tauri::WebviewWindow,
    action: CloseAction,
) -> Result<(), String> {
    if window.label() != "main" {
        return Err("Only the main window can close Pipeline".into());
    }
    match action {
        CloseAction::Hide => {
            // If the setting changed during the request, let the user retry;
            // never convert a hide into an unconfirmed quit.
            if !crate::orchestration::background_enabled() {
                return Err("Background operation changed. Try closing the window again.".into());
            }
            window.hide().map_err(|e| e.to_string())
        }
        CloseAction::Quit => {
            let state = window.state::<CloseState>();
            state.approved.store(true, Ordering::Release);
            window
                .app_handle()
                .exit(state.exit_code.load(Ordering::Acquire));
            Ok(())
        }
    }
}

/// Bring the main window back, including one hidden by background operation:
/// from the tray, a quit confirmation, or a Dock click or relaunch on macOS.
pub(crate) fn show_main_window(app: &tauri::AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub(crate) fn on_exit_requested(
    app: &tauri::AppHandle,
    api: &tauri::ExitRequestApi,
    code: Option<i32>,
) {
    // Tauri cannot prevent a restart. Update installation has its own explicit
    // confirmation, and must retain its existing restart behavior.
    if code == Some(tauri::RESTART_EXIT_CODE) {
        return;
    }
    let state = app.state::<CloseState>();
    if state.approved.load(Ordering::Acquire)
        || state
            .listeners
            .lock()
            .map_or(true, |listeners| listeners.is_empty())
    {
        return;
    }
    if state.page_is_silent(Instant::now()) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        api.prevent_exit();
        state.exit_code.store(code.unwrap_or(0), Ordering::Release);
        // A tray Quit must make its confirmation visible even if already hidden.
        show_main_window(app);
        if let Err(error) = window.emit("app:quit-requested", ()) {
            eprintln!("Could not request quit confirmation: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_never_hears_a_quit_request_cannot_hold_the_next_one() {
        let state = CloseState::default();
        let start = Instant::now();
        assert!(!state.page_is_silent(start));
        // A held or doubled key, while a busy page has yet to answer.
        assert!(!state.page_is_silent(start + ANSWER_LIMIT / 2));
        assert!(state.page_is_silent(start + ANSWER_LIMIT));
    }

    #[test]
    fn a_page_that_answers_keeps_its_question_however_often_quit_is_pressed() {
        let state = CloseState::default();
        let start = Instant::now();
        for press in 0..5 {
            assert!(!state.page_is_silent(start + ANSWER_LIMIT * press));
            state.answered();
        }
    }
}
