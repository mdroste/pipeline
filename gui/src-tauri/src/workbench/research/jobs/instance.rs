//! Which running copy of Pipeline owns a job, and whether that copy is alive.
use super::claims::execution_active;
use super::{new_id, open_connection, Store, WorkbenchError, WorkbenchResult, HELD, INSTANCE};
use rusqlite::OptionalExtension;
use std::fs;
use std::path::PathBuf;
use std::sync::Mutex;

pub(crate) fn process_instance() -> &'static str {
    INSTANCE.get_or_init(|| new_id("instance").expect("OS randomness"))
}
/// Instance ids come back from saved rows and restored backups, so one that isn't
/// a plain id names no file.
pub(crate) fn instance_lock_path(store: &Store, id: &str) -> Option<PathBuf> {
    let plain = !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    plain.then(|| store.root_path().join(format!(".instance-{id}.lock")))
}
/// Marks this process alive in `store`. It must come before any row naming this
/// instance is written, so no other process can probe the file before it is locked.
pub(crate) fn hold_instance(store: &Store) -> WorkbenchResult<()> {
    let path = instance_lock_path(store, process_instance())
        .ok_or_else(|| WorkbenchError::invalid("Invalid process instance"))?;
    let mut held = HELD
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    // A store that moved or was removed takes its lock file with it.
    held.retain(|path, _| path.exists());
    if held.contains_key(&path) {
        return Ok(());
    }
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&path)
        .map_err(|e| WorkbenchError::storage("Failed to open the job owner file", e))?;
    file.try_lock()
        .map_err(|e| WorkbenchError::storage("Failed to lock the job owner file", e))?;
    held.insert(path, file);
    Ok(())
}

pub(super) enum Instance {
    Alive,
    /// Ended, with the lock taken on its leftover file when there is one.
    Ended(Option<(PathBuf, fs::File)>),
}
/// Anything but a clear answer counts as alive: leaving a row alone is safe, and
/// marking a live job is not.
pub(super) fn probe_instance(store: &Store, id: &str) -> Instance {
    if id == process_instance() {
        return Instance::Alive;
    }
    let Some(path) = instance_lock_path(store, id) else {
        return Instance::Ended(None);
    };
    match fs::OpenOptions::new().read(true).write(true).open(&path) {
        Ok(file) if file.try_lock().is_ok() => Instance::Ended(Some((path, file))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Instance::Ended(None),
        _ => Instance::Alive,
    }
}
pub(crate) fn instance_alive(store: &Store, id: &str) -> bool {
    matches!(probe_instance(store, id), Instance::Alive)
}
/// The instance a job's row names. The ownership row wins; a crash between
/// writing the receipt and that row leaves only the receipt's.
pub(super) const JOB_INSTANCE: &str =
    "coalesce(j.process_instance,json_extract(e.validation_json,'$.processInstance'),'')";
/// Whether a job is running here or in another open Pipeline.
pub(crate) fn execution_live(store: &Store, id: &str) -> WorkbenchResult<bool> {
    if execution_active(id) {
        return Ok(true);
    }
    let owner: Option<String> = open_connection(store)?
        .query_row(
            &format!("SELECT {JOB_INSTANCE} FROM research_executions e LEFT JOIN execution_jobs j ON j.execution_id=e.id WHERE e.id=?1"),
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(|e| WorkbenchError::storage("Failed to read job ownership", e))?;
    Ok(owner.is_some_and(|owner| owner != process_instance() && instance_alive(store, &owner)))
}
