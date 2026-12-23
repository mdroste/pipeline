//! Private per-call receipts under ~/.pipeline/providers/workflows/attempts/.
//!
//! A receipt holds the exact prompt, instructions, roots and runtime version, so
//! it can contain unpublished research; receipts stay local and out of exports.
//! An unfinished receipt blocks new Workflow model calls until the researcher
//! checks the saved result (a `thread/read`, never a new turn) or acknowledges
//! it. Acknowledging records abandonment; it doesn't erase usage or imply the
//! request never ran. Settled receipts need no further attention, so connection
//! startup keeps only the newest of them; an unfinished receipt is never pruned.

use crate::agent_runtime::codex::session::private_write;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::Path;

const MAX_RECORD_BYTES: u64 = 64 * 1024 * 1024;
/// Unfinished receipts the researcher can reasonably work through.
const MAX_UNRESOLVED_RECORDS: usize = 4096;
const MAX_UNRESOLVED_BYTES: u64 = 1024 * 1024 * 1024;
/// Settled receipts kept for inspection, newest first. Each repeats a whole
/// prompt, so the byte limit usually decides.
const MAX_SETTLED_RECORDS: usize = 1024;
const MAX_SETTLED_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnresolvedAttempt {
    pub id: String,
    pub label: String,
    pub state: String,
}

fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut file = crate::safety::open_regular_file(path)?;
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_RECORD_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_RECORD_BYTES {
        return Err("Workflow attempt record exceeds its size limit".into());
    }
    Ok(bytes)
}

pub(super) fn read(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&read_bytes(path)?)
        .map_err(|e| format!("Invalid Workflow attempt record: {e}"))
}

/// The receipt fields a startup scan needs. The prompt, instructions and
/// output are skipped rather than copied for every receipt.
#[derive(Deserialize)]
struct Head {
    id: Option<Value>,
    label: Option<Value>,
    state: Option<Value>,
    cleanup: Option<Value>,
    thread_id: Option<Value>,
    native_thread_deleted: Option<Value>,
    /// The later attempt that continued this one's thread and now owns it.
    native_thread_kept_by: Option<Value>,
    /// Never on disk, and gone with the process that ran it.
    native_thread_ephemeral: Option<Value>,
}

fn text(value: &Option<Value>) -> Option<&str> {
    value.as_ref().and_then(Value::as_str)
}

fn read_head(path: &Path) -> Result<Head, String> {
    serde_json::from_slice(&read_bytes(path)?)
        .map_err(|e| format!("Invalid Workflow attempt record: {e}"))
}

fn settled(record: &Head) -> bool {
    matches!(
        text(&record.state).unwrap_or("unknown"),
        "completed"
            | "completed_reconciled"
            | "failed"
            | "interrupted"
            | "rejected"
            | "abandoned"
            | "prepared"
            | "not_submitted"
    ) || matches!(
        text(&record.cleanup),
        Some("interrupted_terminal_observed" | "terminal_reconciled")
    )
}

/// Remove settled receipts beyond the newest kept ones. A file that cannot be
/// removed now is retried at the next startup.
fn prune_settled(mut records: Vec<(std::time::SystemTime, std::path::PathBuf, u64)>) {
    records.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    let mut kept_bytes = 0u64;
    for (index, (_, path, bytes)) in records.iter().enumerate() {
        kept_bytes = kept_bytes.saturating_add(*bytes);
        if index >= MAX_SETTLED_RECORDS || kept_bytes > MAX_SETTLED_BYTES {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// A settled receipt whose native thread may still be on disk.
pub(super) struct StaleThread {
    /// The receipt, which may already be pruned.
    pub receipt: std::path::PathBuf,
    pub thread_id: String,
}

pub(super) struct Startup {
    pub unresolved: Vec<UnresolvedAttempt>,
    /// Native threads to delete, collected before pruning so a pruned receipt
    /// doesn't leave its thread behind for good.
    pub stale_threads: Vec<StaleThread>,
}

#[cfg(test)]
pub(super) fn unresolved(directory: &Path) -> Result<Vec<UnresolvedAttempt>, String> {
    startup(directory).map(|startup| startup.unresolved)
}

/// Only run at connection startup, under the connection's exclusive lock.
/// Current-process attempts are separately owned by their live invocation
/// guards and must not block sibling calls.
pub(super) fn startup(directory: &Path) -> Result<Startup, String> {
    scan(directory, true)
}

/// The unfinished receipts on disk, for a status read with no live
/// connection. Prunes nothing and treats a missing directory as empty, so it
/// is safe without the connection's lock and before the first connection.
pub(super) fn list_unresolved(directory: &Path) -> Result<Vec<UnresolvedAttempt>, String> {
    match std::fs::symlink_metadata(directory) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
        Ok(_) => {}
    }
    scan(directory, false).map(|scan| scan.unresolved)
}

fn scan(directory: &Path, prune: bool) -> Result<Startup, String> {
    let mut result = Vec::new();
    let mut stale_threads = Vec::new();
    let mut settled_records = Vec::new();
    let mut total = 0u64;
    for entry in std::fs::read_dir(directory).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry
            .path()
            .extension()
            .is_none_or(|extension| extension != "json")
        {
            continue;
        }
        let metadata = entry.metadata().map_err(|e| e.to_string())?;
        let record = read_head(&entry.path())?;
        if settled(&record) {
            if let Some(thread) = text(&record.thread_id) {
                if record.native_thread_deleted != Some(Value::Bool(true))
                    && record.native_thread_kept_by.is_none()
                    && record.native_thread_ephemeral != Some(Value::Bool(true))
                {
                    stale_threads.push(StaleThread {
                        receipt: entry.path(),
                        thread_id: thread.to_string(),
                    });
                }
            }
            settled_records.push((
                metadata.modified().map_err(|e| e.to_string())?,
                entry.path(),
                metadata.len(),
            ));
            continue;
        }
        total = total.saturating_add(metadata.len());
        if result.len() >= MAX_UNRESOLVED_RECORDS || total > MAX_UNRESOLVED_BYTES {
            return Err(
                "Too many Workflow calls are waiting for a saved-result check; check or acknowledge them before continuing"
                    .into(),
            );
        }
        let id = text(&record.id).ok_or("Attempt record has no identity")?;
        validate_id(id)?;
        if entry.file_name().to_str() != Some(&format!("{id}.json")) {
            return Err("Attempt record identity does not match its filename".into());
        }
        result.push(UnresolvedAttempt {
            id: id.into(),
            label: text(&record.label).unwrap_or("Workflow call").into(),
            state: text(&record.state).unwrap_or("unknown").into(),
        });
    }
    if prune {
        prune_settled(settled_records);
    }
    Ok(Startup {
        unresolved: result,
        stale_threads,
    })
}

/// Note in a retained receipt that its native thread is gone. A pruned
/// receipt needs no note.
pub(super) fn mark_thread_deleted(path: &Path) {
    let Ok(mut record) = read(path) else {
        return;
    };
    record["native_thread_deleted"] = json!(true);
    if let Ok(bytes) = serde_json::to_vec_pretty(&record) {
        let _ = private_write(path, &bytes);
    }
}

pub(super) fn validate_id(id: &str) -> Result<(), String> {
    if id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err("Invalid Workflow attempt identity".into())
    }
}

/// The saved receipt for `id`, for showing in the file manager. Only an
/// identity is accepted, so the path can't leave the receipts folder, and the
/// receipt must be a regular file rather than a link to somewhere else.
pub(super) fn record_path(directory: &Path, id: &str) -> Result<std::path::PathBuf, String> {
    validate_id(id)?;
    let path = directory.join(format!("{id}.json"));
    let metadata = std::fs::symlink_metadata(&path)
        .map_err(|_| "The saved record for this review call no longer exists".to_string())?;
    if !metadata.file_type().is_file() {
        return Err("The saved record for this review call is not a regular file".into());
    }
    Ok(path)
}

pub(super) fn acknowledge(directory: &Path, id: &str) -> Result<(), String> {
    validate_id(id)?;
    let path = directory.join(format!("{id}.json"));
    let mut record = read(&path)?;
    record["previous_state"] = record["state"].clone();
    record["state"] = json!("abandoned");
    record["acknowledged_at"] = json!(chrono::Utc::now().to_rfc3339());
    private_write(
        &path,
        &serde_json::to_vec_pretty(&record).map_err(|e| e.to_string())?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn record_path_accepts_only_an_existing_receipt_by_identity() {
        let directory = tempfile::tempdir().unwrap();
        let id = "0123456789abcdef0123456789abcdef";
        let path = directory.path().join(format!("{id}.json"));
        assert!(record_path(directory.path(), id).is_err());
        std::fs::write(&path, b"{}").unwrap();
        assert_eq!(record_path(directory.path(), id).unwrap(), path);
        assert!(record_path(directory.path(), "../outside").is_err());
        assert!(record_path(directory.path(), &id[..31]).is_err());
        std::fs::create_dir(directory.path().join(format!("{}.json", "f".repeat(32)))).unwrap();
        assert!(record_path(directory.path(), &"f".repeat(32)).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn record_path_refuses_a_linked_receipt() {
        let directory = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let id = "0123456789abcdef0123456789abcdef";
        std::os::unix::fs::symlink(outside.path(), directory.path().join(format!("{id}.json")))
            .unwrap();
        assert!(record_path(directory.path(), id).is_err());
    }
    #[test]
    fn restart_requires_acknowledgement_only_for_uncertain_submissions() {
        let directory = tempfile::tempdir().unwrap();
        let id = "00000000000000000000000000000001";
        let path = directory.path().join(format!("{id}.json"));
        std::fs::write(
            &path,
            json!({"id":id,"state":"accepted","label":"Review"}).to_string(),
        )
        .unwrap();
        assert_eq!(unresolved(directory.path()).unwrap().len(), 1);
        acknowledge(directory.path(), id).unwrap();
        assert!(unresolved(directory.path()).unwrap().is_empty());
        assert!(acknowledge(directory.path(), "../secret").is_err());
    }

    fn write_record(directory: &Path, id: &str, state: &str) {
        std::fs::write(
            directory.join(format!("{id}.json")),
            json!({"id":id,"state":state,"label":"Review"}).to_string(),
        )
        .unwrap();
    }

    fn set_age(directory: &Path, id: &str, hours: u64) {
        std::fs::File::options()
            .write(true)
            .open(directory.join(format!("{id}.json")))
            .unwrap()
            .set_modified(
                std::time::SystemTime::now() - std::time::Duration::from_secs(hours * 3600),
            )
            .unwrap();
    }

    #[test]
    fn startup_survives_a_full_archive_and_prunes_only_settled_receipts() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..=MAX_UNRESOLVED_RECORDS {
            write_record(directory.path(), &format!("{index:032x}"), "completed");
        }
        let old = format!("{:032x}", 0);
        let recent = format!("{:032x}", 1);
        set_age(directory.path(), &old, 48);
        set_age(directory.path(), &recent, 0);
        let waiting = "f0000000000000000000000000000000";
        write_record(directory.path(), waiting, "accepted");
        set_age(directory.path(), waiting, 72);

        let pending = unresolved(directory.path()).unwrap();

        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, waiting);
        let remaining = std::fs::read_dir(directory.path()).unwrap().count();
        assert_eq!(remaining, MAX_SETTLED_RECORDS + 1);
        assert!(directory.path().join(format!("{waiting}.json")).exists());
        assert!(!directory.path().join(format!("{old}.json")).exists());
        // A second startup finds nothing further to prune.
        unresolved(directory.path()).unwrap();
        assert_eq!(
            std::fs::read_dir(directory.path()).unwrap().count(),
            remaining
        );
    }

    #[test]
    fn startup_lists_settled_threads_that_were_not_deleted() {
        let directory = tempfile::tempdir().unwrap();
        let write = |id: &str, record: Value| {
            std::fs::write(
                directory.path().join(format!("{id}.json")),
                record.to_string(),
            )
            .unwrap()
        };
        let settled = format!("{:032x}", 1);
        let deleted = format!("{:032x}", 2);
        let waiting = format!("{:032x}", 3);
        let no_thread = format!("{:032x}", 4);
        let handed_over = format!("{:032x}", 5);
        let unsaved = format!("{:032x}", 6);
        write(
            &settled,
            json!({"id":settled,"state":"completed","thread_id":"t-settled"}),
        );
        write(
            &deleted,
            json!({"id":deleted,"state":"failed","thread_id":"t-deleted","native_thread_deleted":true}),
        );
        write(
            &waiting,
            json!({"id":waiting,"state":"accepted","thread_id":"t-waiting"}),
        );
        write(&no_thread, json!({"id":no_thread,"state":"not_submitted"}));
        write(
            &unsaved,
            json!({"id":unsaved,"state":"completed","thread_id":"t-unsaved","native_thread_ephemeral":true}),
        );
        // Its thread was continued by the call that is still unresolved.
        write(
            &handed_over,
            json!({"id":handed_over,"state":"completed","thread_id":"t-waiting","native_thread_kept_by":waiting}),
        );

        let startup = startup(directory.path()).unwrap();

        let threads: Vec<_> = startup
            .stale_threads
            .iter()
            .map(|stale| stale.thread_id.as_str())
            .collect();
        assert_eq!(
            threads,
            ["t-settled"],
            "an unresolved receipt keeps its thread"
        );
        assert_eq!(startup.unresolved.len(), 1);
        mark_thread_deleted(&startup.stale_threads[0].receipt);
        assert!(super::startup(directory.path())
            .unwrap()
            .stale_threads
            .is_empty());
    }

    #[test]
    fn listing_without_a_connection_prunes_nothing_and_accepts_a_missing_folder() {
        let directory = tempfile::tempdir().unwrap();
        assert!(list_unresolved(&directory.path().join("attempts"))
            .unwrap()
            .is_empty());
        for index in 0..=MAX_SETTLED_RECORDS {
            write_record(directory.path(), &format!("{index:032x}"), "completed");
        }
        let waiting = "f0000000000000000000000000000000";
        write_record(directory.path(), waiting, "outcome_unknown");
        let pending = list_unresolved(directory.path()).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].id, waiting);
        assert_eq!(
            std::fs::read_dir(directory.path()).unwrap().count(),
            MAX_SETTLED_RECORDS + 2,
            "a status read never prunes"
        );
    }

    #[test]
    fn a_receipt_settled_by_a_saved_result_check_no_longer_blocks() {
        let directory = tempfile::tempdir().unwrap();
        let id = format!("{:032x}", 7);
        std::fs::write(
            directory.path().join(format!("{id}.json")),
            json!({"id":id,"state":"outcome_unknown","label":"Review","cleanup":"terminal_reconciled","prompt":"x".repeat(4096)})
                .to_string(),
        )
        .unwrap();
        assert!(list_unresolved(directory.path()).unwrap().is_empty());
    }

    #[test]
    fn startup_stops_only_when_unfinished_receipts_fill_the_limit() {
        let directory = tempfile::tempdir().unwrap();
        for index in 0..=MAX_UNRESOLVED_RECORDS {
            write_record(directory.path(), &format!("{index:032x}"), "accepted");
        }
        let error = unresolved(directory.path()).err().unwrap();
        assert!(error.contains("acknowledge"), "{error}");
        assert_eq!(
            std::fs::read_dir(directory.path()).unwrap().count(),
            MAX_UNRESOLVED_RECORDS + 1,
            "unfinished receipts are never pruned"
        );
    }
}
