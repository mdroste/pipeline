//! Which jobs are waiting or running, and whether a folder, a copy or a project is
//! free of them.
use super::{active, console, ExecutionProfile, WorkbenchError, WorkbenchResult};
use std::fs;
use std::path::{Path, PathBuf};

/// What a queued or running job has claimed in its project.
#[derive(Clone)]
pub(super) struct ActiveJob {
    pub(super) workspace_id: String,
    pub(super) name: String,
    pub(super) cwd: PathBuf,
    declared: Vec<PathBuf>,
}
impl ActiveJob {
    pub(super) fn new(profile: &ExecutionProfile) -> Self {
        let cwd = resolved(Path::new(&profile.cwd));
        Self {
            workspace_id: profile.workspace_id.clone(),
            name: profile.name.clone(),
            declared: profile
                .inputs
                .iter()
                .chain(&profile.outputs)
                .map(|path| folded(&cwd.join(path)))
                .collect(),
            cwd: folded(&cwd),
        }
    }
    fn claims(&self, target: &Path) -> bool {
        self.declared
            .iter()
            .any(|path| path.starts_with(target) || target.starts_with(path))
    }
}
fn resolved(path: &Path) -> PathBuf {
    fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}
/// Most Mac and Windows volumes ignore case. On the others a false match only
/// asks a researcher to wait for the job.
fn folded(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().to_lowercase())
}
/// The jobs and Artifacts scripts queued or running in `ws`.
fn queued_or_running(ws: &str) -> Vec<ActiveJob> {
    let mut jobs: Vec<_> = active()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .values()
        .filter(|job| job.workspace_id == ws)
        .cloned()
        .collect();
    if let Some((folder, name)) = super::super::artifact_runs::active_in_project(ws) {
        let cwd = folded(&folder);
        jobs.push(ActiveJob {
            workspace_id: ws.into(),
            name,
            declared: vec![cwd.clone()],
            cwd,
        });
    }
    jobs
}
/// Everything working in `ws`, including a Files interpreter session. An idle
/// session runs nothing, so it claims no files.
fn jobs_in(ws: &str) -> Vec<ActiveJob> {
    let mut jobs = queued_or_running(ws);
    if let Some((folder, busy)) = console::project_use(ws) {
        let cwd = folded(&folder);
        jobs.push(ActiveJob {
            workspace_id: ws.into(),
            name: "Files interpreter session".into(),
            declared: if busy { vec![cwd.clone()] } else { vec![] },
            cwd,
        });
    }
    jobs
}
fn console_busy(ws: &str) -> bool {
    console::project_use(ws).is_some_and(|(_, busy)| busy)
}
/// Lists a job working in `cwd` until the returned guard drops, without
/// running anything, for tests of what a running job holds back.
#[cfg(test)]
pub(crate) fn hold_folder_for_test(ws: &str, cwd: &Path) -> impl Drop {
    struct Held(String);
    impl Drop for Held {
        fn drop(&mut self) {
            active()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&self.0);
        }
    }
    let key = format!("test-hold-{ws}");
    let cwd = folded(&resolved(cwd));
    active().lock().unwrap_or_else(|e| e.into_inner()).insert(
        key.clone(),
        ActiveJob {
            workspace_id: ws.into(),
            name: "Test job".into(),
            cwd: cwd.clone(),
            declared: vec![cwd.join("declared.out")],
        },
    );
    Held(key)
}
fn in_use(job: &ActiveJob, what: &str) -> WorkbenchError {
    WorkbenchError::conflict(format!(
        "The local job \"{}\" is using {what}. Wait for it to finish or stop it, then try again.",
        job.name
    ))
}
/// Refuse a write under `root` to a file that a queued or running job declares.
pub(crate) fn ensure_paths_free<'a>(
    ws: &str,
    root: &Path,
    paths: impl IntoIterator<Item = &'a str>,
) -> WorkbenchResult<()> {
    let jobs = jobs_in(ws);
    if jobs.is_empty() {
        return Ok(());
    }
    let root = resolved(root);
    for path in paths {
        let target = folded(&root.join(path));
        if let Some(job) = jobs.iter().find(|job| job.claims(&target)) {
            return Err(in_use(job, path));
        }
    }
    Ok(())
}
/// Refuse to read or change a whole working copy while a job works inside it.
pub(crate) fn ensure_copy_free(ws: &str, copy: &Path) -> WorkbenchResult<()> {
    let target = folded(&resolved(copy));
    match jobs_in(ws)
        .iter()
        .find(|job| job.cwd.starts_with(&target) || job.claims(&target))
    {
        Some(job) => Err(in_use(job, "this working copy")),
        None => Ok(()),
    }
}
/// Refuse a change that could reach any file in the project, such as a Git branch
/// switch, while a job is queued or running there.
pub(crate) fn ensure_project_free(ws: &str) -> WorkbenchResult<()> {
    match jobs_in(ws).first() {
        Some(job) => Err(in_use(job, "this project's files")),
        None => Ok(()),
    }
}

pub(crate) fn execution_active(id: &str) -> bool {
    active()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .contains_key(id)
}
/// Whether anything runs or waits to run in the project. An idle Files
/// interpreter session runs nothing and claims no files, so it does not count:
/// conversations, assistant edits, file locks and builds go ahead beside it.
pub(crate) fn workspace_busy(ws: &str) -> bool {
    !queued_or_running(ws).is_empty() || console_busy(ws)
}
/// Refuses while the project is busy, naming what keeps it busy. `before`
/// ends the sentence, as in "before deleting this project".
pub(crate) fn ensure_project_idle(ws: &str, before: &str) -> WorkbenchResult<()> {
    let message = if let Some(job) = queued_or_running(ws).first() {
        format!(
            "The local job \"{}\" in this project has not finished. Wait for it to finish or stop it before {before}.",
            job.name
        )
    } else if console_busy(ws) {
        format!("The Files interpreter session in this project is running a command. Wait for it to finish, or stop it in Files, before {before}.")
    } else {
        return Ok(());
    };
    let mut error = WorkbenchError::conflict(message);
    // The refusal clears on its own; the record-editing advice would mislead.
    error.recovery = None;
    Err(error)
}
/// Refuses a Files interpreter command while a job or Artifacts script is
/// queued or running in the project. Between commands the session holds
/// nothing, so a job can start then.
pub(crate) fn ensure_free_for_console(ws: &str) -> WorkbenchResult<()> {
    match queued_or_running(ws).first() {
        Some(job) => Err(in_use(job, "this project's files")),
        None => Ok(()),
    }
}
/// Tests wait on this until the queue lets go of a project.
#[cfg(test)]
pub(crate) fn workspace_active(ws: &str) -> bool {
    !jobs_in(ws).is_empty()
}
pub(crate) fn has_active() -> bool {
    console::has_active()
        || super::super::artifact_runs::has_active()
        || !active()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
}
