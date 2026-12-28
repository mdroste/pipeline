//! Notes on disk that a model is loaded, so an unexpected restart is noticed.
//!
//! The note is written before loading and removed after unloading. One left
//! from before the computer last started means it went down with a model
//! loaded. One from this session is a process Pipeline lost track of.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    model: String,
    pid: u32,
    /// When the computer started, in seconds. It tells one run from another.
    started: u64,
}

/// A model that was loaded when the computer went down.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Interrupted {
    pub model: String,
}

fn file() -> Option<PathBuf> {
    Some(super::install::root()?.join("loaded.json"))
}

fn read() -> Option<Note> {
    serde_json::from_slice(&std::fs::read(file()?).ok()?).ok()
}

pub(super) fn write(model: &str, pid: u32) {
    let note = Note {
        model: model.to_owned(),
        pid,
        started: computer_started().unwrap_or(0),
    };
    if let (Some(file), Ok(bytes)) = (file(), serde_json::to_vec(&note)) {
        use std::io::Write as _;
        // Forced to disk, because the note matters most if the power goes.
        let _ = std::fs::File::create(file)
            .and_then(|mut out| out.write_all(&bytes).and_then(|()| out.sync_all()));
    }
}

pub(super) fn clear() {
    if let Some(file) = file() {
        let _ = std::fs::remove_file(file);
    }
}

pub fn interrupted() -> Option<Interrupted> {
    let note = read()?;
    let now = computer_started()?;
    // The clock can be corrected by a little while the computer runs.
    (note.started > 0 && now.abs_diff(note.started) > 60)
        .then_some(Interrupted { model: note.model })
}

/// Held from before orphan recovery until the server has been reaped and
/// its note removed. Never unlink the lock file while clients may have it open.
pub(super) struct Ownership {
    _lock: std::fs::File,
}

pub(super) fn acquire() -> Result<Ownership, String> {
    let root = super::install::root().ok_or("Pipeline couldn’t find its data folder.")?;
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("engine.lock"))
        .map_err(|e| e.to_string())?;
    lock.try_lock().map_err(|e| match e {
        std::fs::TryLockError::WouldBlock => "Another Pipeline window or command is using the local engine. Wait for it to finish and unload its model.".to_owned(),
        std::fs::TryLockError::Error(error) => error.to_string(),
    })?;
    Ok(Ownership { _lock: lock })
}

/// The researcher read what happened and wants to use local models again.
pub fn allow_again() -> Result<(), String> {
    let _owner = acquire()?;
    if interrupted().is_some() {
        clear();
    }
    Ok(())
}

/// Whether anything may be loaded, after tidying up what a crash of Pipeline
/// itself left behind.
pub(super) fn check(_owner: &Ownership) -> Result<(), String> {
    if let Some(last) = interrupted() {
        return Err(format!(
            "This computer restarted unexpectedly while Pipeline had {} loaded, so nothing was loaded again. Choose a smaller model or Context size, then allow local models in Settings → Models.",
            last.model
        ));
    }
    if let Some(note) = read() {
        end_lost(note.pid);
        clear();
    }
    Ok(())
}

/// Ends an engine process from this session that no longer has an owner. The
/// number may since belong to another program, so its command is checked.
fn end_lost(pid: u32) {
    #[cfg(unix)]
    {
        let Some(root) = super::install::root() else {
            return;
        };
        let mut command = std::process::Command::new("/bin/ps");
        command.args(["-o", "command=", "-p", &pid.to_string()]);
        let limit = std::time::Duration::from_secs(5);
        let said = crate::process::run_bounded_independent(&mut command, limit, 16 * 1024);
        let ours = said.is_ok_and(|said| {
            let command = String::from_utf8_lossy(&said.stdout).into_owned();
            command.starts_with(&*root.to_string_lossy())
        });
        if ours {
            crate::process_tree::kill_process(pid);
        }
    }
    #[cfg(not(unix))]
    let _ = pid;
}

#[cfg(target_os = "macos")]
fn computer_started() -> Option<u64> {
    let mut time = libc::timeval {
        tv_sec: 0,
        tv_usec: 0,
    };
    let mut size = std::mem::size_of::<libc::timeval>();
    // SAFETY: `time` is `size` bytes of plain data, and the name is a
    // terminated string.
    let result = unsafe {
        libc::sysctlbyname(
            c"kern.boottime".as_ptr(),
            std::ptr::from_mut(&mut time).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0).then(|| u64::try_from(time.tv_sec).ok())?
}

#[cfg(target_os = "linux")]
fn computer_started() -> Option<u64> {
    let all = std::fs::read_to_string("/proc/stat").ok()?;
    let line = all.lines().find_map(|line| line.strip_prefix("btime "))?;
    line.trim().parse().ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn computer_started() -> Option<u64> {
    None
}

// Pipeline runs models itself only on these systems.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::super::tests::Bench;
    use super::*;

    #[tokio::test]
    async fn a_restart_with_a_model_loaded_stops_the_next_load() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        assert_eq!(check(&acquire().unwrap()), Ok(()));
        // This session: Pipeline crashed, the computer didn't.
        write("Toy", u32::MAX - 9);
        assert_eq!(interrupted(), None);
        assert_eq!(check(&acquire().unwrap()), Ok(()));
        assert_eq!(read(), None);
        // An earlier session.
        write("Toy", 1);
        let mut note = read().unwrap();
        note.started -= 5_000;
        std::fs::write(file().unwrap(), serde_json::to_vec(&note).unwrap()).unwrap();
        assert_eq!(interrupted().unwrap().model, "Toy");
        assert!(check(&acquire().unwrap())
            .unwrap_err()
            .contains("restarted unexpectedly while Pipeline had Toy"));
        allow_again().unwrap();
        assert_eq!(check(&acquire().unwrap()), Ok(()));
    }
}
