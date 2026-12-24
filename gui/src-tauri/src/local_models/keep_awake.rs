//! Keeps the computer from sleeping while a local model works on a review, if
//! the researcher chose that. The screen can still turn off. Closing a
//! laptop's lid still puts it to sleep.

use std::sync::{Arc, LazyLock, Mutex, Weak};

/// Held while the computer should stay awake. The last one dropped lets it
/// sleep again.
#[derive(Debug)]
pub struct Awake(#[allow(dead_code)] Option<system::Hold>);

pub fn hold() -> Arc<Awake> {
    static HELD: LazyLock<Mutex<Weak<Awake>>> = LazyLock::new(Default::default);
    let mut held = HELD.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(awake) = held.upgrade() {
        return awake;
    }
    let awake = Arc::new(Awake((!cfg!(test)).then(system::hold).flatten()));
    *held = Arc::downgrade(&awake);
    awake
}

#[cfg(unix)]
mod system {
    use std::process::{Child, Command, Stdio};

    #[derive(Debug)]
    pub struct Hold(Child);

    /// The system's own command, which also ends when Pipeline does.
    pub fn hold() -> Option<Hold> {
        let mut command;
        if cfg!(target_os = "macos") {
            command = Command::new("/usr/bin/caffeinate");
            command.args(["-i", "-w", &std::process::id().to_string()]);
        } else {
            command = Command::new("systemd-inhibit");
            let wait = format!("while kill -0 {}; do sleep 20; done", std::process::id());
            command.args(["--what=sleep:idle", "--who=Pipeline"]);
            command.args(["--why=A review is using a model on this computer"]);
            command.args(["sh", "-c", &wait]);
        }
        crate::process::configure_isolation(&mut command);
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command.spawn().ok().map(Hold)
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            crate::process_tree::kill_process(self.0.id());
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

#[cfg(windows)]
mod system {
    use windows_sys::Win32::System::Power::{
        SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
    };

    /// Windows ties the request to one thread, so that thread waits here.
    #[derive(Debug)]
    pub struct Hold(#[allow(dead_code)] std::sync::mpsc::Sender<()>);

    pub fn hold() -> Option<Hold> {
        let (release, released) = std::sync::mpsc::channel();
        std::thread::Builder::new()
            .name("keep-awake".into())
            .spawn(move || {
                // SAFETY: takes flags only, and affects this thread alone.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
                let _ = released.recv();
                // SAFETY: as above. This clears the request.
                unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
            })
            .ok()?;
        Some(Hold(release))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calls_share_one_request_to_stay_awake() {
        let (one, two) = (hold(), hold());
        assert!(Arc::ptr_eq(&one, &two));
    }

    /// Asks this computer to stay awake for a moment. Run it by hand.
    #[cfg(target_os = "macos")]
    #[test]
    #[ignore]
    fn the_system_hears_the_request() {
        let asked = || {
            let list = std::process::Command::new("/usr/bin/pmset")
                .args(["-g", "assertions"])
                .output()
                .unwrap();
            String::from_utf8_lossy(&list.stdout).into_owned()
        };
        let hold = system::hold().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(
            asked().contains(&format!("process {}", std::process::id()))
                || asked().contains("caffeinate")
        );
        drop(hold);
    }
}
