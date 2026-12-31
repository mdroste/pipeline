//! Notes on disk that a model is loaded, so one nobody unloaded is noticed.
//!
//! The note is written before loading and removed after unloading. One from
//! this session of the computer names an engine that outlived its Pipeline,
//! which the next Pipeline ends when it starts. One from before the computer
//! last started may mean that the model brought it down, or only that Pipeline
//! ended first. The note can't tell which, so it stops the next load and says
//! no more than it knows.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Note {
    model: String,
    pid: u32,
    /// When the computer started, in seconds. It tells one session from another
    /// where the system has no name for them.
    started: u64,
    /// The system's own name for this session of the computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    session: Option<String>,
}

impl Note {
    /// Whether the computer has started again since. The start time moves when
    /// the clock is set, as after a virtual machine wakes, so the session's
    /// name decides where both are known.
    fn is_from_before(&self, session: Option<&str>, started: Option<u64>) -> bool {
        match (self.session.as_deref(), session) {
            (Some(then), Some(now)) => then != now,
            // The clock can be corrected by a little while the computer runs.
            _ => self.started > 0 && started.is_some_and(|now| now.abs_diff(self.started) > 60),
        }
    }
}

/// A model nobody unloaded before the computer last restarted.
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
        session: session(),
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
    note.is_from_before(session().as_deref(), computer_started())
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
pub(super) fn check(owner: &Ownership) -> Result<(), String> {
    if let Some(last) = interrupted() {
        return Err(format!(
            "Pipeline didn’t unload {} properly before this computer last restarted, so nothing was loaded again. If the computer froze or crashed, choose a smaller model or Context size. Then allow local models in Settings → Models.",
            last.model
        ));
    }
    tidy(owner);
    Ok(())
}

/// Ends an engine that outlived the Pipeline that started it, so its model
/// doesn't stay in memory with nothing watching it. An engine another Pipeline
/// is using has an owner, which holds the lock for as long as the model is
/// loaded, and is left alone. So is a note from before the computer restarted,
/// which the researcher answers.
pub(super) fn sweep() {
    // Nearly every start finds no note and has no need of the lock.
    if read().is_none() {
        return;
    }
    if let Ok(owner) = acquire() {
        tidy(&owner);
    }
}

/// Read again under the lock: the note seen before it may be another's by now.
fn tidy(_owner: &Ownership) {
    if interrupted().is_some() {
        return;
    }
    if let Some(note) = read() {
        end_lost(note.pid);
        clear();
    }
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

#[cfg(target_os = "macos")]
fn session() -> Option<String> {
    let mut name = [0u8; 64];
    let mut size = name.len();
    // SAFETY: `name` has room for `size` bytes, and the call writes no more.
    let result = unsafe {
        libc::sysctlbyname(
            c"kern.bootsessionuuid".as_ptr(),
            name.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    let name = std::ffi::CStr::from_bytes_until_nul(&name).ok()?;
    (result == 0 && !name.is_empty()).then(|| name.to_string_lossy().into_owned())
}

#[cfg(target_os = "linux")]
fn session() -> Option<String> {
    let name = std::fs::read_to_string("/proc/sys/kernel/random/boot_id").ok()?;
    Some(name.trim().to_owned()).filter(|name| !name.is_empty())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn session() -> Option<String> {
    None
}

// Pipeline runs models itself only on these systems.
#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::super::tests::Bench;
    use super::*;

    /// Rewrites the note as if the computer had started again since.
    fn from_an_earlier_session() {
        let mut note = read().unwrap();
        note.session = Some("an earlier session".into());
        note.started -= 5_000;
        std::fs::write(file().unwrap(), serde_json::to_vec(&note).unwrap()).unwrap();
    }

    /// A process whose command line reads as the engine's own.
    fn engine(root: &std::path::Path) -> std::process::Child {
        use std::os::unix::process::CommandExt as _;
        let mut command = std::process::Command::new("/bin/sleep");
        command.arg0(root.join("b1/llama-server")).arg("60");
        crate::process::configure_isolation(&mut command);
        command.spawn().unwrap()
    }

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
        // An earlier session. Starting Pipeline again doesn't answer for the
        // researcher.
        write("Toy", 1);
        from_an_earlier_session();
        sweep();
        assert_eq!(interrupted().unwrap().model, "Toy");
        let refused = check(&acquire().unwrap()).unwrap_err();
        // Pipeline may have ended before an ordinary restart, so the message
        // says only what is known.
        assert!(refused.contains("didn’t unload Toy properly"), "{refused}");
        assert!(!refused.contains("unexpectedly"), "{refused}");
        allow_again().unwrap();
        assert_eq!(check(&acquire().unwrap()), Ok(()));
    }

    #[tokio::test]
    async fn an_engine_left_behind_is_ended_when_pipeline_starts() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        let mut left = engine(root.path());
        write("Toy", left.id());
        super::super::end_leftover().await;
        assert!(!left.wait().unwrap().success());
        assert_eq!(read(), None);
        // The number may since belong to another program.
        let mut other = std::process::Command::new("/bin/sleep")
            .arg("60")
            .spawn()
            .unwrap();
        write("Toy", other.id());
        sweep();
        assert_eq!(read(), None);
        assert!(other.try_wait().unwrap().is_none());
        other.kill().unwrap();
        other.wait().unwrap();
    }

    #[tokio::test]
    async fn an_engine_another_pipeline_is_using_is_left_alone() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        let mut used = engine(root.path());
        let owner = acquire().unwrap();
        write("Toy", used.id());
        let note = read();
        sweep();
        assert!(used.try_wait().unwrap().is_none());
        assert_eq!(read(), note);
        drop(owner);
        sweep();
        assert!(!used.wait().unwrap().success());
        assert_eq!(read(), None);
    }

    #[test]
    fn a_clock_that_was_set_is_not_a_restart() {
        let note = |session: Option<&str>| Note {
            model: "Toy".into(),
            pid: 1,
            started: 10_000,
            session: session.map(str::to_owned),
        };
        let moved = Some(15_000);
        assert!(!note(Some("a")).is_from_before(Some("a"), moved));
        assert!(note(Some("a")).is_from_before(Some("b"), Some(10_000)));
        // A note from a version that kept only the time.
        assert!(note(None).is_from_before(Some("a"), moved));
        assert!(!note(None).is_from_before(Some("a"), Some(10_030)));
        assert!(!note(None).is_from_before(None, None));
        assert!(session().is_some() && session() == session());
        let old = r#"{"model":"Toy","pid":1,"started":10000}"#;
        assert_eq!(serde_json::from_str::<Note>(old).unwrap(), note(None));
    }
}
