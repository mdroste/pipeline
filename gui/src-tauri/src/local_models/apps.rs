//! Whether LM Studio and Ollama are installed, and starting one when the
//! researcher asks. Starting an app loads no model.

use crate::local_models::app_routes::{LocalApp, Status};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an app may take to answer after it is started. LM Studio's command
/// waits a minute for it.
const START_LIMIT: Duration = Duration::from_secs(75);
/// How long LM Studio's word about its port is good for. Asking takes a second.
#[cfg(not(test))]
const PORT_KEPT: Duration = Duration::from_secs(20);

/// LM Studio's own command. LM Studio and Bionic both install it, and it opens
/// whichever is there, without a window.
fn lms() -> Option<PathBuf> {
    let name = if cfg!(windows) { "lms.exe" } else { "lms" };
    let own = crate::home::dir()?.join(".lmstudio").join("bin").join(name);
    own.is_file().then_some(own)
}

/// When LM Studio last said which port it uses, and what it said.
static PORT: Mutex<Option<(Instant, Option<u16>)>> = Mutex::new(None);

/// The port LM Studio says its server is using, if it is running.
#[cfg(not(test))]
pub fn lm_studio_port() -> Option<u16> {
    // One question at a time; the others wait for its answer.
    let mut last = PORT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, port)) = *last {
        if at.elapsed() < PORT_KEPT {
            return port;
        }
    }
    let port = lms().and_then(|lms| {
        let mut command = Command::new(lms);
        command.args(["server", "status", "--json", "--quiet"]);
        let limit = Duration::from_secs(5);
        let said = crate::process::run_bounded_independent(&mut command, limit, 16 * 1024);
        port_in(&said.ok()?.stdout)
    });
    *last = Some((Instant::now(), port));
    port
}

fn port_in(answer: &[u8]) -> Option<u16> {
    let answer: serde_json::Value = serde_json::from_slice(answer).ok()?;
    (answer["running"] == true).then_some(())?;
    u16::try_from(answer["port"].as_u64()?).ok()
}

/// How to open an app, or nothing when it isn't installed or Pipeline can't
/// start it.
fn opener(app: LocalApp) -> Option<Command> {
    if app == LocalApp::Pipeline {
        return None; // It has nothing to open: it loads a model when asked.
    }
    if app == LocalApp::LmStudio {
        let mut command = Command::new(lms()?);
        command.args(["server", "start"]);
        return Some(command);
    }
    if cfg!(target_os = "macos") {
        let home = crate::home::dir()?.join("Applications");
        let folders = [PathBuf::from("/Applications"), home];
        let bundle = folders.iter().map(|folder| folder.join("Ollama.app"));
        let bundle = bundle.into_iter().find(|bundle| bundle.is_dir())?;
        let mut command = Command::new("/usr/bin/open");
        // Without taking the screen from Pipeline.
        command.arg("-g").arg(bundle);
        return Some(command);
    }
    if cfg!(windows) {
        let programs = dirs::data_local_dir()?.join("Programs");
        let program = programs.join("Ollama").join("ollama app.exe");
        return program.is_file().then(|| Command::new(program));
    }
    // On Linux Ollama is a system service, which Pipeline doesn't control.
    None
}

pub fn can_start(app: LocalApp) -> bool {
    opener(app).is_some()
}

/// Whether the app is on this computer, started or not.
pub fn installed(app: LocalApp) -> bool {
    can_start(app) || (app == LocalApp::Ollama && crate::env::find_on_path("ollama").is_some())
}

/// Opens an app and waits until its server answers.
pub async fn start(app: LocalApp) -> Result<(), String> {
    let label = app.label();
    if app.status().await != Status::Stopped {
        return Ok(());
    }
    let mut command =
        opener(app).ok_or_else(|| format!("Open {label} yourself, then try again."))?;
    // The app outlives Pipeline and belongs to the researcher, so it isn't
    // among the processes Pipeline stops.
    crate::process::configure_isolation(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .map_err(|error| format!("Couldn’t open {label}: {error}"))?;
    let started = Instant::now();
    while started.elapsed() < START_LIMIT {
        // `open` and `lms` end once the app is on its way.
        if matches!(child.try_wait(), Ok(Some(status)) if !status.success()) {
            break;
        }
        if app.status().await != Status::Stopped {
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    // Its server may be on a port only LM Studio knows, so ask again.
    *PORT.lock().unwrap_or_else(|e| e.into_inner()) = None;
    if app.status().await != Status::Stopped {
        return Ok(());
    }
    Err(match app {
        LocalApp::Pipeline => "Set up Pipeline to run models in Settings → Models.".into(),
        LocalApp::Ollama => "Ollama didn’t start. Open it yourself, then try again.".into(),
        LocalApp::LmStudio => {
            "LM Studio didn’t start its server. Open LM Studio, turn the server on in its Developer tab, then try again.".into()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_port_counts_only_while_the_server_runs() {
        assert_eq!(port_in(br#"{"running":true,"port":4321}"#), Some(4321));
        for answer in [
            &br#"{"running":false}"#[..],
            br#"{"running":false,"port":1234}"#,
            br#"{"running":true,"port":99999}"#,
            b"The server is not running.",
        ] {
            assert_eq!(port_in(answer), None);
        }
    }
}
