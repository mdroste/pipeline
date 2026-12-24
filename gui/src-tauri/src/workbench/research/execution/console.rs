//! User-started, transient project interpreters. A command never becomes a
//! profile or evidence. The normal process runner supervises each interpreter.
//! Only an explicit continuation carrying the live ID can reuse its namespace.
//! A command claims one of the two local job places and the project's job slot
//! while it runs. An idle session holds neither, so builds and profile runs go
//! ahead between commands, and a command waits for any job in the project.
use super::{
    artifact, cancelled_executions, launch_manifest, run_profile_process, safe_relative_path,
};
use crate::workbench::{
    project,
    research::{hash_bytes, jobs, new_id},
    store::{Store, WorkbenchError, WorkbenchResult},
};
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};

/// Stata writes this one itself in batch mode, for the whole session.
const BATCH_LOG: &str = "artifact.log";
/// How long an interrupted Python has to stop its command before the session ends.
const INTERRUPT_WAIT: Duration = Duration::from_secs(5);

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Command {
    pub workspace_id: String,
    session_id: Option<String>,
    path: String,
    code: String,
    line: u32,
    python: Option<String>,
    persistent: bool,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    id: String,
    language: String,
    interpreter: String,
    busy: bool,
    stopping: bool,
    progress: Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Response {
    pub session: Option<Status>,
    success: bool,
    output: String,
    truncated: bool,
    plots: Vec<String>,
}
struct Session {
    state: Status,
    root: PathBuf,
    scratch: Arc<tempfile::TempDir>,
    sequence: u32,
    /// Where the current command begins in Stata's own batch log.
    batch_start: u64,
    previous: Vec<String>,
    exit: Arc<Mutex<Option<String>>>,
    /// Held only while a command runs.
    claim: Option<Claim>,
}
/// What a running command holds back from jobs in this and other windows.
struct Claim {
    _capacity: tokio::sync::SemaphorePermit<'static>,
    _slot: project::FileLock,
}
#[derive(Default)]
struct Registry {
    closing: bool,
    sessions: HashMap<String, Session>,
}
fn registry() -> MutexGuard<'static, Registry> {
    static LIVE: OnceLock<Mutex<Registry>> = OnceLock::new();
    LIVE.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}
pub(crate) fn status(ws: &str) -> Option<Status> {
    registry().sessions.get(ws).map(|s| s.state.clone())
}
/// Polling reads only the tail of the current command's own log. Keep disk
/// reads off the app thread and outside the session registry lock.
pub(crate) fn progress(ws: &str) -> Option<Status> {
    let (mut state, path, start) = {
        let live = registry();
        let s = live.sessions.get(ws)?;
        // A do-file can close every log but Stata's own.
        let (name, start) = match s.state.language.as_str() {
            "stata" => (BATCH_LOG.into(), s.batch_start),
            _ => (format!("{}.log", s.sequence), 0),
        };
        (s.state.clone(), s.scratch.path().join(name), start)
    };
    if state.busy {
        state.progress = artifact::read_log_since(&path, start).map(|(text, _)| text);
    }
    Some(state)
}
pub(crate) fn project_use(ws: &str) -> Option<(PathBuf, bool)> {
    registry()
        .sessions
        .get(ws)
        .map(|s| (s.root.clone(), s.state.busy || s.state.stopping))
}
pub(crate) fn has_active() -> bool {
    !registry().sessions.is_empty()
}
pub(crate) fn uses(root: &Path) -> bool {
    registry().sessions.values().any(|s| s.root == root)
}
fn signal(session: &mut Session) {
    session.state.stopping = true;
    let _ = fs::File::create_new(session.scratch.path().join("stop"));
    if session.state.busy {
        cancelled_executions()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(session.state.id.clone());
    }
}
pub(crate) fn cancel_all() {
    let mut live = registry();
    live.closing = true;
    for session in live.sessions.values_mut() {
        signal(session)
    }
}
/// Stop what the session is doing. Python stops its command and keeps the
/// session when it answers in time. Batch Stata can only end.
pub(crate) fn stop(ws: &str, id: &str) -> WorkbenchResult<()> {
    if interrupt(ws, id) {
        return Ok(());
    }
    end(ws, id)
}
/// Whether the running command stopped and left its session open.
fn interrupt(ws: &str, id: &str) -> bool {
    let running = |live: &Registry| {
        live.sessions
            .get(ws)
            .filter(|s| {
                s.state.id == id
                    && s.state.language == "python"
                    && s.state.busy
                    && !s.state.stopping
            })
            .map(|s| (s.sequence, s.scratch.clone()))
    };
    let Some((step, scratch)) = running(&registry()) else {
        return false;
    };
    let start = Instant::now();
    let mut asked = 0;
    while start.elapsed() < INTERRUPT_WAIT {
        // Ask again each second: a request that arrives before Python has read
        // the command does nothing, and a command is interrupted only once.
        if start.elapsed().as_secs() >= asked {
            asked += 1;
            #[cfg(unix)]
            super::process::request_interrupt(id);
            #[cfg(windows)]
            let _ = fs::File::create(scratch.path().join("interrupt"));
        }
        std::thread::sleep(Duration::from_millis(50));
        if running(&registry()).is_none_or(|(now, _)| now != step) {
            return true;
        }
    }
    drop(scratch);
    false
}
/// End the interpreter and discard its variables.
fn end(ws: &str, id: &str) -> WorkbenchResult<()> {
    if let Some(s) = registry().sessions.get_mut(ws).filter(|s| s.state.id == id) {
        signal(s)
    }
    let start = Instant::now();
    while status(ws).is_some_and(|s| s.id == id) {
        if start.elapsed() > Duration::from_secs(2) {
            cancelled_executions()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(id.into());
        }
        if start.elapsed() > Duration::from_secs(40) {
            return Err(WorkbenchError::conflict(
                "The interpreter is still stopping.",
            ));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
fn io(error: std::io::Error) -> WorkbenchError {
    WorkbenchError::storage("Could not prepare the interpreter", error)
}

fn start(ws: &str, root: &Path, language: &str, python: Option<&str>) -> WorkbenchResult<()> {
    jobs::ensure_project_free(ws)?;
    let id = new_id("console")?;
    let selected = python.filter(|_| language == "python").map(Path::new);
    if let Some(path) = selected {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        if !path.is_absolute()
            || !path.is_file()
            || !name
                .strip_prefix("python")
                .is_some_and(|v| v.chars().all(|c| c.is_ascii_digit() || c == '.'))
        {
            return Err(WorkbenchError::invalid(
                "Choose an installed Python interpreter by absolute path.",
            ));
        }
    }
    let (mut profile, scratch) =
        artifact::launch_profile(&id, ws, language, root, "console", b"", selected)?;
    let scratch = Arc::new(match scratch {
        Some(folder) => {
            fs::write(
                folder.path().join("artifact.do"),
                include_str!("console.do"),
            )
            .map_err(io)?;
            // The wrapper reads this again after each command, because a
            // do-file may clear every macro.
            profile.environment["PIPELINE_CONSOLE_DIR"] =
                json!(crate::file_viewer::system_path(Path::new(&profile.cwd)));
            folder
        }
        None => {
            let mut builder = tempfile::Builder::new();
            builder.prefix("pipeline-python-");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                builder.permissions(fs::Permissions::from_mode(0o700));
            }
            let folder = builder.tempdir().map_err(io)?;
            let script = folder.path().join("console.py");
            fs::write(&script, include_str!("console.py")).map_err(io)?;
            profile.argv[2] = script.to_string_lossy().into_owned();
            folder
        }
    });
    profile.timeout_seconds = 7200;
    let launch = launch_manifest(&profile)?;
    let state = Status {
        id: id.clone(),
        language: language.into(),
        interpreter: profile.argv[0].clone(),
        busy: false,
        stopping: false,
        progress: None,
    };
    let exit = Arc::new(Mutex::new(None));
    let mut live = registry();
    if live.closing || live.sessions.contains_key(ws) {
        return Err(WorkbenchError::conflict(
            "Close the existing project session first.",
        ));
    }
    live.sessions.insert(
        ws.into(),
        Session {
            state,
            scratch,
            root: root.into(),
            sequence: 0,
            batch_start: 0,
            previous: vec![],
            exit: exit.clone(),
            claim: None,
        },
    );
    let ws = ws.to_string();
    tauri::async_runtime::spawn_blocking(move || {
        let result = run_profile_process(&id, &profile, &launch);
        let message = match result {
            Ok(output) => format!(
                "Interpreter ended ({}). {}",
                output.outcome,
                artifact::output_tail(&output.stderr).0
            ),
            Err(error) => error,
        };
        *exit.lock().unwrap_or_else(|e| e.into_inner()) = Some(message);
        jobs::forget_artifact_log(&id);
        let mut live = registry();
        cancelled_executions()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        live.sessions.remove(&ws);
    });
    Ok(())
}

pub(crate) struct Pending {
    ws: String,
    id: String,
    dir: Arc<tempfile::TempDir>,
    exit: Arc<Mutex<Option<String>>>,
    step: u32,
    batch_start: u64,
    persistent: bool,
    previous: Vec<String>,
}
pub(crate) fn submit(store: &Store, cmd: Command) -> WorkbenchResult<Pending> {
    let ws = &cmd.workspace_id;
    let _guard = project::execution_lock(store, ws)?;
    let root = project::root(store, ws)?;
    safe_relative_path("Script", &cmd.path)?;
    let language = match Path::new(&cmd.path)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "py" => "python",
        "do" => "stata",
        _ => return Err(WorkbenchError::invalid("Choose a Python or Stata script.")),
    };
    if cmd.code.trim().is_empty()
        || cmd.code.len() > 2 * 1024 * 1024
        || cmd.code.contains('\0')
        || !(1..=2_000_000).contains(&cmd.line)
    {
        return Err(WorkbenchError::invalid(
            "Choose a nonempty block up to 2 MiB.",
        ));
    }
    // A busy session already holds the slot, so say that before trying it.
    if status(ws).is_some_and(|s| s.busy || s.stopping) {
        return Err(WorkbenchError::conflict(
            "The session changed or is busy. Check its status and try again.",
        ));
    }
    jobs::ensure_free_for_console(ws)?;
    let claim = Claim {
        _capacity: jobs::reserve_artifact_slot()?,
        _slot: project::job_slot(store, ws)?,
    };
    if cmd.session_id.is_none() {
        start(ws, &root, language, cmd.python.as_deref())?;
    }
    let mut live = registry();
    let session = live
        .sessions
        .get_mut(ws)
        .ok_or_else(|| WorkbenchError::conflict("The interpreter ended. Start a new session."))?;
    if session.root != root
        || session.state.language != language
        || session.state.busy
        || session.state.stopping
        || cmd
            .session_id
            .as_ref()
            .is_some_and(|id| id != &session.state.id || !cmd.persistent)
    {
        return Err(WorkbenchError::conflict(
            "The session changed or is busy. Check its status and try again.",
        ));
    }
    let step = session.sequence + 1;
    let dir = session.scratch.path();
    let batch_start = fs::metadata(dir.join(BATCH_LOG)).map_or(0, |log| log.len());
    let publish = || -> std::io::Result<()> {
        if language == "stata" {
            writeln!(
                fs::File::create_new(dir.join(format!("{step}.do")))?,
                "{}",
                cmd.code
            )?;
        }
        let mut file = fs::File::create_new(dir.join("publishing"))?;
        if language == "python" {
            write!(
                file,
                "{}",
                json!({"code":cmd.code,"path":cmd.path,"line":cmd.line,"interactive":cmd.persistent})
            )?;
        }
        drop(file);
        fs::rename(dir.join("publishing"), dir.join(format!("{step}.run")))
    };
    if let Err(error) = publish() {
        signal(session);
        return Err(io(error));
    }
    session.sequence = step;
    session.batch_start = batch_start;
    session.state.busy = true;
    session.claim = Some(claim);
    Ok(Pending {
        ws: ws.clone(),
        id: session.state.id.clone(),
        dir: session.scratch.clone(),
        step,
        batch_start,
        persistent: cmd.persistent,
        previous: session.previous.clone(),
        exit: session.exit.clone(),
    })
}

pub(crate) fn finish(p: Pending) -> WorkbenchResult<Response> {
    let started = Instant::now();
    let path = |suffix: &str| p.dir.path().join(format!("{}{suffix}", p.step));
    let batch_log = p.dir.path().join(BATCH_LOG);
    while !path(".ok").exists() && !path(".err").exists() {
        if let Some(error) = p.exit.lock().unwrap_or_else(|e| e.into_inner()).clone() {
            let log = artifact::read_batch_log(&path(".log"))
                .or_else(|| artifact::read_batch_log(&batch_log));
            return Err(WorkbenchError::invalid(format!(
                "{error}\n{}",
                log.unwrap_or_default().0
            )));
        }
        if [&path(".log"), &batch_log]
            .iter()
            .any(|file| fs::symlink_metadata(file).is_ok_and(|m| m.len() > 64 * 1024 * 1024))
        {
            end(&p.ws, &p.id)?;
            return Err(WorkbenchError::invalid(
                "The interpreter log exceeded 64 MiB. The session ended.",
            ));
        }
        if started.elapsed() > Duration::from_secs(600) {
            end(&p.ws, &p.id)?;
            return Err(WorkbenchError::invalid(
                "The command exceeded ten minutes. The session ended.",
            ));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let success = path(".ok").exists();
    // "log close _all" in a do-file closed this command's own log.
    let log = if path(".closed").exists() {
        artifact::read_log_since(&batch_log, p.batch_start)
    } else {
        artifact::read_batch_log(&path(".log"))
    };
    let (mut output, mut truncated) =
        log.unwrap_or_else(|| ("No command log was available.".into(), true));
    let mut plots = vec![];
    let mut hashes = vec![];
    let mut remaining = 12 * 1024 * 1024;
    for index in 0..6 {
        let image = path(&format!("-{index}.png"));
        let Ok(file) = crate::safety::open_regular_file(&image) else {
            break;
        };
        let mut bytes = Vec::new();
        let read = file.take(remaining + 1).read_to_end(&mut bytes);
        let _ = fs::remove_file(image);
        if read.is_err()
            || bytes.len() as u64 > remaining
            || !bytes.starts_with(b"\x89PNG\r\n\x1a\n")
        {
            truncated = true;
            output.push_str("\nA figure could not be read within the 12 MiB preview limit.");
            continue;
        }
        remaining -= bytes.len() as u64;
        let digest = hash_bytes(&bytes);
        if !p.previous.contains(&digest) {
            plots.push(base64::engine::general_purpose::STANDARD.encode(bytes));
        }
        hashes.push(digest);
    }
    for suffix in [".do", ".run", ".log", ".closed", ".ok", ".err"] {
        let _ = fs::remove_file(path(suffix));
    }
    let mut state = None;
    if let Some(s) = registry()
        .sessions
        .get_mut(&p.ws)
        .filter(|s| s.state.id == p.id)
    {
        s.previous = hashes;
        s.state.busy = false;
        s.claim = None;
        if p.persistent && !s.state.stopping {
            state = Some(s.state.clone());
        }
    }
    if !p.persistent {
        end(&p.ws, &p.id)?;
    }
    Ok(Response {
        session: state,
        success,
        output,
        truncated,
        plots,
    })
}

/// A session with no interpreter behind it, listed until the guard drops, for
/// tests of what an idle or running session holds back.
#[cfg(test)]
pub(crate) struct TestSession {
    ws: String,
    pub(crate) id: String,
}
#[cfg(test)]
impl Drop for TestSession {
    fn drop(&mut self) {
        registry().sessions.remove(&self.ws);
    }
}
#[cfg(test)]
pub(crate) fn open_test_session(ws: &str, root: &Path, busy: bool) -> TestSession {
    let id = new_id("console").unwrap();
    registry().sessions.insert(
        ws.into(),
        Session {
            state: Status {
                id: id.clone(),
                language: "python".into(),
                interpreter: "python3".into(),
                busy,
                stopping: false,
                progress: None,
            },
            root: root.into(),
            scratch: Arc::new(tempfile::tempdir().unwrap()),
            sequence: 0,
            batch_start: 0,
            previous: vec![],
            exit: Arc::new(Mutex::new(None)),
            claim: None,
        },
    );
    TestSession { ws: ws.into(), id }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::store::CreateWorkspaceRequest;

    #[test]
    fn an_idle_session_holds_nothing_and_a_command_claims_the_project_while_it_runs() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("project");
        fs::create_dir(&folder).unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let ws = store
            .create_workspace(CreateWorkspaceRequest {
                name: "Idle console".into(),
                root: Some(folder.to_string_lossy().into_owned()),
                operation_id: "idle-console-fixture".into(),
            })
            .unwrap()
            .record
            .id;
        let root = project::root(&store, &ws).unwrap();
        let session = open_test_session(&ws, &root, false);
        let command = || Command {
            workspace_id: ws.clone(),
            session_id: Some(session.id.clone()),
            path: "analysis.py".into(),
            code: "x = 1".into(),
            line: 1,
            python: None,
            persistent: true,
        };

        // Between commands nothing waits for the session, builds included.
        assert!(!jobs::workspace_busy(&ws));
        jobs::ensure_project_idle(&ws, "testing").unwrap();
        drop(project::job_slot(&store, &ws).unwrap());
        assert!(jobs::ensure_project_free(&ws).is_err());

        // A job in the project keeps the next command waiting, by name.
        let job = jobs::hold_folder_for_test(&ws, &root);
        let refused = submit(&store, command()).err().unwrap();
        assert!(refused.message.contains("\"Test job\""), "{refused:?}");
        drop(job);

        let pending = submit(&store, command()).unwrap();
        assert!(jobs::workspace_busy(&ws));
        let refused = jobs::ensure_project_idle(&ws, "testing").unwrap_err();
        assert_eq!(
            refused.message,
            "The Files interpreter session in this project is running a command. Wait for it to finish, or stop it in Files, before testing."
        );
        assert!(project::job_slot(&store, &ws).is_err());

        // The interpreter answers, and the session lets go of the project.
        let step = pending.step;
        fs::write(pending.dir.path().join(format!("{step}.log")), "done\n").unwrap();
        fs::write(pending.dir.path().join(format!("{step}.ok")), "").unwrap();
        let result = finish(pending).unwrap();
        assert!(result.success, "{}", result.output);
        assert!(result.session.is_some_and(|s| !s.busy));
        assert!(!jobs::workspace_busy(&ws));
        drop(project::job_slot(&store, &ws).unwrap());
    }
    fn exercise(path: &str, source: &str, second: &str, fail: &str) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        fs::create_dir(&root).unwrap();
        let store = Store::open_at(&temp.path().join("store")).unwrap();
        let ws = store
            .create_workspace(CreateWorkspaceRequest {
                name: "Live console".into(),
                root: Some(root.to_string_lossy().into_owned()),
                operation_id: "live-fixture".into(),
            })
            .unwrap()
            .record
            .id;
        let command = |session_id: Option<String>, code: &str| Command {
            workspace_id: ws.clone(),
            session_id,
            path: path.into(),
            code: code.into(),
            line: 12,
            python: std::env::var("PIPELINE_PROGRAM_PYTHON").ok(),
            persistent: true,
        };
        assert!(submit(&store, command(None, " ")).is_err());
        let pending = submit(&store, command(None, source)).unwrap();
        let id = Some(pending.id.clone());
        assert!(submit(&store, command(id.clone(), second)).is_err());
        let result = finish(pending).unwrap();
        assert!(result.success, "{}", result.output);
        assert!(!result.plots.is_empty(), "{}", result.output);
        let again = finish(submit(&store, command(id.clone(), second)).unwrap()).unwrap();
        assert!(again.output.contains("75"), "{}", again.output);
        assert!(again.plots.is_empty());
        assert!(submit(&store, command(Some("wrong".into()), second)).is_err());
        let error = finish(submit(&store, command(id.clone(), fail)).unwrap()).unwrap();
        assert!(!error.success, "{}", error.output);
        if path.ends_with(".py") {
            assert!(error.output.contains("line 12"), "{}", error.output);
            let save=submit(&store,command(id.clone(),"plt.figure(); plt.plot([3,1]); plt.savefig('saved.png'); plt.close()\nplt.figure(); plt.plot([5,6])")).unwrap();
            let saved = finish(save).unwrap();
            assert_eq!(saved.plots.len(), 2, "{}", saved.output);
            assert!(root.join("saved.png").is_file());
            // Stop ends the command and keeps the session with its variables.
            let waiting =
                submit(&store, command(id.clone(), "import time; time.sleep(60)")).unwrap();
            let started = Instant::now();
            let stopped = std::thread::spawn(move || finish(waiting).unwrap());
            stop(&ws, id.as_deref().unwrap()).unwrap();
            let stopped = stopped.join().unwrap();
            assert!(started.elapsed() < Duration::from_secs(5));
            assert!(!stopped.success);
            assert!(stopped.output.contains("KeyboardInterrupt"));
            assert_eq!(stopped.session.map(|s| s.id), id);
            // Code that closes its output costs only that command its output.
            let close = "import sys; sys.stdout.close()";
            finish(submit(&store, command(id.clone(), close)).unwrap()).unwrap();
            let kept = finish(submit(&store, command(id.clone(), "x")).unwrap()).unwrap();
            assert_eq!(kept.output.trim(), "72");
            // Code that ignores the request loses the session after a wait.
            let deaf = "while True:\n    try: time.sleep(60)\n    except KeyboardInterrupt: pass";
            let waiting = submit(&store, command(id.clone(), deaf)).unwrap();
            let ended = std::thread::spawn(move || finish(waiting).is_err());
            stop(&ws, id.as_deref().unwrap()).unwrap();
            assert!(ended.join().unwrap());
        } else {
            assert!(error.output.contains("r(198)"));
            // Closing every log leaves Stata's own, which has the output.
            let closed = "capture log close _all\ndisplay 40 + 2\nmacro drop _all";
            let closed = finish(submit(&store, command(id.clone(), closed)).unwrap()).unwrap();
            assert!(closed.output.contains("\n42"), "{}", closed.output);
            let rows = finish(submit(&store, command(id.clone(), "display _N")).unwrap()).unwrap();
            assert!(rows.output.contains("\n74"), "{}", rows.output);
            assert!(!rows.output.contains("\n42"));
            assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
            // A busy Stata ends at once, without the wait for a launcher.
            let busy = "forvalues i = 1/1000000000 {\nlocal z = `i'\n}";
            let waiting = submit(&store, command(id.clone(), busy)).unwrap();
            let ended = std::thread::spawn(move || finish(waiting).is_err());
            std::thread::sleep(Duration::from_secs(1));
            let started = Instant::now();
            stop(&ws, id.as_deref().unwrap()).unwrap();
            assert!(started.elapsed() < Duration::from_secs(10));
            assert!(ended.join().unwrap());
        }
        assert!(status(&ws).is_none());
        let clean = finish(
            submit(
                &store,
                Command {
                    persistent: false,
                    ..command(None, second)
                },
            )
            .unwrap(),
        )
        .unwrap();
        assert!(!clean.output.contains("75"), "{}", clean.output);
        assert!(status(&ws).is_none());
    }
    #[test]
    #[ignore = "Needs Python with Matplotlib"]
    fn live_python_console() {
        exercise(
            "figures.py",
            "import matplotlib.pyplot as plt\nx=72\nplt.plot([1,2]); plt.show(); plt.close()",
            "x+3",
            "raise ValueError('bad input')",
        )
    }
    #[test]
    #[ignore = "Needs licensed Stata"]
    fn live_stata_console() {
        exercise(
            "figures.do",
            "clear all\nmacro drop _all\nlocal x 72\nsysuse auto, clear\nscatter price mpg\nsummarize mpg",
            "display `x' + r(N) - 71",
            "error 198",
        )
    }
}
