//! One live audio operation in the main window. The channel belongs to a
//! single listen or playback, never to the conversation store or model client.
//! Only text crosses IPC. The channel ID scopes both callbacks and Stop.
use std::ffi::{c_char, CStr, CString};
use std::sync::Mutex;
use tauri::ipc::Channel;

#[derive(serde::Serialize)]
pub(crate) struct VoiceEvent {
    kind: String,
    text: String,
}

type Listener = Channel<VoiceEvent>;
static CURRENT: Mutex<Option<Listener>> = Mutex::new(None);

unsafe extern "C" {
    fn pipeline_voice_start(
        id: u32,
        text: *const c_char,
        notify: extern "C" fn(u32, *const c_char, *const c_char),
    );
    fn pipeline_voice_stop(id: u32);
}

fn listener(id: u32, finished: bool) -> Option<Listener> {
    let mut current = CURRENT.lock().ok()?;
    if current.as_ref()?.id() != id {
        return None;
    }
    if finished {
        current.take()
    } else {
        current.clone()
    }
}

extern "C" fn notify(id: u32, kind: *const c_char, text: *const c_char) {
    // Both strings are borrowed from NSString for this callback only.
    let (kind, text) = unsafe {
        (
            CStr::from_ptr(kind).to_string_lossy().into_owned(),
            CStr::from_ptr(text).to_string_lossy().into_owned(),
        )
    };
    let finished = !matches!(kind.as_str(), "listening" | "partial");
    if let Some(channel) = listener(id, finished) {
        if channel.send(VoiceEvent { kind, text }).is_err() && !finished {
            stop(id);
        }
    }
}

fn playback_text(text: String) -> Result<CString, String> {
    if text.trim().is_empty() || text.len() > 64 * 1024 {
        return Err("Choose a shorter reply to read aloud.".into());
    }
    CString::new(text).map_err(|_| "This reply cannot be read aloud.".into())
}

#[tauri::command]
pub(crate) fn workbench_voice_start(
    window: tauri::WebviewWindow,
    events: Listener,
    text: Option<String>,
) -> Result<(), String> {
    if window.label() != crate::main_window::LABEL || !window.is_focused().unwrap_or(false) {
        return Err("Open the conversation to use voice chat.".into());
    }
    let text = text.map(playback_text).transpose()?;
    let id = events.id();
    let previous = CURRENT
        .lock()
        .map_err(|_| "Voice chat is unavailable.")?
        .replace(events);
    drop(previous);
    // The native service copies text before returning. Null means listen.
    unsafe {
        pipeline_voice_start(
            id,
            text.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()),
            notify,
        );
    }
    Ok(())
}

fn stop(id: u32) {
    if listener(id, true).is_some() {
        // Only a matching operation can be stopped, including during consent.
        unsafe { pipeline_voice_stop(id) };
    }
}

#[tauri::command]
pub(crate) fn workbench_voice_stop(window: tauri::WebviewWindow, id: u32) {
    if window.label() == crate::main_window::LABEL {
        stop(id);
    }
}

pub(crate) fn reset() {
    let id = CURRENT
        .lock()
        .ok()
        .and_then(|slot| slot.as_ref().map(Channel::id));
    if let Some(id) = id {
        stop(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_matching_callbacks_can_finish_a_listener() {
        let channel = Channel::new(|_| Ok(()));
        let id = channel.id();
        CURRENT.lock().unwrap().replace(channel);
        assert!(listener(id.wrapping_add(1), true).is_none());
        assert!(listener(id, false).is_some());
        assert!(listener(id, true).is_some());
        assert!(listener(id, true).is_none());
    }

    #[test]
    fn bounds_playback_before_copying_to_native_audio() {
        assert!(playback_text("A short answer.".into()).is_ok());
        for invalid in [" ".into(), "a\0b".into(), "é".repeat(32769)] {
            assert!(playback_text(invalid).is_err());
        }
    }
}
