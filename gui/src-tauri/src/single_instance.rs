//! One Pipeline window on Windows and Linux. Starting the app again, such as
//! while it runs in the tray, shows the copy that is already open and quits.
//! macOS does this itself.
//!
//! The first copy holds `app.lock` for its whole life and answers on a loopback
//! port, written with a one-time word to `app.json`. A second copy that can't
//! take the lock sends the word, waits for the answer, and quits. When no answer
//! comes, the first copy is quitting, so the second waits for the lock instead:
//! nobody who starts Pipeline ends up without a window.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const ANSWER: &[u8] = b"shown";
/// How long the first copy may take to answer, or to finish quitting.
const PATIENCE: Duration = Duration::from_secs(15);
const PAUSE: Duration = Duration::from_millis(200);

#[derive(Serialize, Deserialize)]
struct Door {
    port: u16,
    word: String,
}

/// Held by the copy that owns the window.
pub(crate) struct Instance {
    _lock: File,
    listener: TcpListener,
    word: String,
    closing: Arc<AtomicBool>,
}

static CURRENT: Mutex<Option<Held>> = Mutex::new(None);

struct Held {
    _lock: File,
    closing: Arc<AtomicBool>,
}

/// Whether this build shares one window. Development builds and the end-to-end
/// tests run beside the installed app.
const fn applies() -> bool {
    !cfg!(any(target_os = "macos", debug_assertions, feature = "e2e"))
}

/// Takes the place of the running copy. `Err` means another copy has shown its
/// window and this one should quit. `Ok(None)` starts Pipeline as before.
pub(crate) fn claim() -> Result<Option<Instance>, ()> {
    if !applies() {
        return Ok(None);
    }
    let Some(folder) = dirs::home_dir().map(|home| home.join(".pipeline")) else {
        return Ok(None);
    };
    claim_in(&folder, PATIENCE)
}

fn claim_in(folder: &Path, patience: Duration) -> Result<Option<Instance>, ()> {
    let started = Instant::now();
    loop {
        match open(folder) {
            Ok(Some(instance)) => return Ok(Some(instance)),
            // Something other than a running copy is wrong. Opening twice is
            // better than not opening.
            Err(_) => return Ok(None),
            Ok(None) => {}
        }
        if ask(&folder.join("app.json")).is_some() {
            return Err(());
        }
        if started.elapsed() >= patience {
            return Ok(None);
        }
        std::thread::sleep(PAUSE);
    }
}

/// The place itself, or nothing when another copy has it.
fn open(folder: &Path) -> std::io::Result<Option<Instance>> {
    std::fs::create_dir_all(folder)?;
    let lock = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(folder.join("app.lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
        Err(std::fs::TryLockError::Error(error)) => return Err(error),
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|error| std::io::Error::other(error.to_string()))?;
    let word: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let door = serde_json::to_vec(&Door {
        port: listener.local_addr()?.port(),
        word: word.clone(),
    })?;
    crate::agent_runtime::codex::session::private_write(&folder.join("app.json"), &door)
        .map_err(std::io::Error::other)?;
    Ok(Some(Instance {
        _lock: lock,
        listener,
        word,
        closing: Arc::default(),
    }))
}

/// Asks the running copy to show its window, and says whether it did.
fn ask(door: &Path) -> Option<()> {
    let mut text = String::new();
    crate::safety::open_regular_file(door)
        .ok()?
        .take(4096)
        .read_to_string(&mut text)
        .ok()?;
    let door: Door = serde_json::from_str(&text).ok()?;
    let limit = Duration::from_secs(3);
    let address = (Ipv4Addr::LOCALHOST, door.port).into();
    let mut stream = TcpStream::connect_timeout(&address, limit).ok()?;
    stream.set_read_timeout(Some(limit)).ok()?;
    stream.set_write_timeout(Some(limit)).ok()?;
    // Windows lets only the program someone just started hand over the focus.
    #[cfg(windows)]
    // SAFETY: takes a plain value and touches no memory of ours.
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};
        AllowSetForegroundWindow(ASFW_ANY);
    }
    stream.write_all(door.word.as_bytes()).ok()?;
    let mut answer = [0u8; ANSWER.len()];
    stream.read_exact(&mut answer).ok()?;
    (answer == ANSWER).then_some(())
}

impl Instance {
    /// Answers later copies with `show` until Pipeline quits.
    pub(crate) fn serve(self, show: impl Fn() + Send + 'static) {
        let Self {
            _lock,
            listener,
            word,
            closing,
        } = self;
        *CURRENT.lock().unwrap_or_else(|e| e.into_inner()) = Some(Held {
            _lock,
            closing: closing.clone(),
        });
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if closing.load(Ordering::Acquire) {
                    return;
                }
                let Ok(mut stream) = stream else {
                    std::thread::sleep(PAUSE);
                    continue;
                };
                let limit = Some(Duration::from_secs(2));
                if stream.set_read_timeout(limit).is_err()
                    || stream.set_write_timeout(limit).is_err()
                {
                    continue;
                }
                let mut given = vec![0u8; word.len()];
                if stream.read_exact(&mut given).is_err()
                    || given != word.as_bytes()
                    || closing.load(Ordering::Acquire)
                {
                    continue;
                }
                show();
                let _ = stream.write_all(ANSWER);
            }
        });
    }
}

/// Quitting has begun: a copy started from now on waits for this one to end
/// and then opens a window of its own.
pub(crate) fn closing() {
    if let Some(held) = &*CURRENT.lock().unwrap_or_else(|e| e.into_inner()) {
        held.closing.store(true, Ordering::Release);
    }
}

/// Lets the next copy start. A restart opens it before this one has ended.
pub(crate) fn release() {
    closing();
    CURRENT.lock().unwrap_or_else(|e| e.into_inner()).take();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[test]
    fn a_second_copy_shows_the_first_and_waits_for_one_that_is_quitting() {
        let temp = tempfile::tempdir().unwrap();
        let soon = Duration::from_millis(300);
        let shown = Arc::new(AtomicUsize::new(0));
        let count = shown.clone();
        let first = claim_in(temp.path(), soon).unwrap().unwrap();
        first.serve(move || {
            count.fetch_add(1, Ordering::Relaxed);
        });
        assert!(claim_in(temp.path(), soon).is_err());
        assert_eq!(shown.load(Ordering::Relaxed), 1);

        // Another program that finds the port can't move the window.
        let door: Door =
            serde_json::from_slice(&std::fs::read(temp.path().join("app.json")).unwrap()).unwrap();
        let mut stranger = TcpStream::connect((Ipv4Addr::LOCALHOST, door.port)).unwrap();
        stranger.write_all(&[b'0'; 32]).unwrap();
        let mut answer = Vec::new();
        let _ = stranger.read_to_end(&mut answer);
        assert!(answer.is_empty());
        assert_eq!(shown.load(Ordering::Relaxed), 1);

        closing();
        let folder = temp.path().to_path_buf();
        let next = std::thread::spawn(move || claim_in(&folder, Duration::from_secs(20)));
        std::thread::sleep(Duration::from_millis(400));
        assert!(!next.is_finished(), "it waits for the first to end");
        release();
        assert!(next.join().unwrap().unwrap().is_some());
        assert_eq!(shown.load(Ordering::Relaxed), 1);
    }
}
