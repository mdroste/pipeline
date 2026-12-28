//! Which old runs move to the Trash. A run in use is held back.
use super::{
    list_runs, load_manifest, open_run_lock, read_utf8_at_most, runs_dir, validate_run_id,
    RunPurgePreview, RunSummary, RunsDiskUsage, MAX_ANNOTATION_BYTES,
};
use std::fs;
use std::path::Path;

/// Runs in use by a review in this process: the run it is finishing and the
/// parent it is re-running from. Reviews share the run lock, so automatic
/// retention can start while one of them still needs its run on disk.
static RETENTION_HOLDS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn retention_holds() -> std::sync::MutexGuard<'static, Vec<String>> {
    RETENTION_HOLDS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Keeps one run out of automatic retention until it drops.
pub struct RetentionHold(String);

pub fn hold_from_retention(run_id: &str) -> RetentionHold {
    retention_holds().push(run_id.to_string());
    RetentionHold(run_id.to_string())
}

impl Drop for RetentionHold {
    fn drop(&mut self) {
        {
            let mut holds = retention_holds();
            if let Some(index) = holds.iter().position(|run_id| run_id == &self.0) {
                holds.swap_remove(index);
            }
        }
        // A finished run, or a re-run's parent, can now be compacted.
        super::compaction::schedule_compaction();
    }
}

/// Whether a review in this process still needs `run_id` as it is on disk.
pub(super) fn is_held(run_id: &str) -> bool {
    retention_holds().iter().any(|held| held == run_id)
}

pub(super) fn apply_retention_holds(state: &mut [(String, bool, u64)]) {
    let holds = retention_holds();
    for (run_id, protected, _) in state {
        *protected |= holds.contains(run_id);
    }
}

/// Trash each candidate unless a hold arrived after the plan was made. The
/// check and the move share the lock, so a re-run that takes its hold first
/// keeps its parent, and one that comes later finds the run gone.
pub(crate) fn trash_unheld(
    candidates: Vec<String>,
    delete: impl Fn(&str) -> Result<(), String>,
) -> usize {
    let mut removed = 0usize;
    for run_id in candidates {
        if with_unheld_run(&run_id, || delete(&run_id)).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub(super) fn with_unheld_run<T>(
    id: &str,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let holds = retention_holds();
    if holds.iter().any(|held| held == id) {
        return Err("A queued or running Review still needs this run. Cancel or finish it before moving the run to Trash.".into());
    }
    action()
}

/// Physical files already counted, so a hard link adds no bytes twice.
pub(super) type Counted = std::collections::HashSet<super::stored::FileIdentity>;

/// Runs in History and in Trash, and the bytes each occupies (best-effort
/// walk). A file shared by several runs counts once, in History first.
pub fn disk_usage() -> Result<RunsDiskUsage, String> {
    let mut counted = Counted::new();
    let (count, bytes) = run_folders_usage(&runs_dir()?, "Run storage scan", &mut counted)?;
    let (trash_count, trash_bytes) = run_folders_usage(
        &super::trash::trash_runs_dir()?,
        "Run Trash scan",
        &mut counted,
    )?;
    Ok(RunsDiskUsage {
        count,
        bytes,
        trash_count,
        trash_bytes,
    })
}

/// Count the run folders directly under `dir` and the bytes beneath them.
/// Loose files beside them, such as Trash time records, are not counted.
pub(super) fn run_folders_usage(
    dir: &Path,
    label: &'static str,
    counted: &mut Counted,
) -> Result<(u32, u64), String> {
    let mut count = 0u32;
    let mut bytes = 0u64;
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok((0, 0));
    };
    let mut listing = crate::safety::WalkBudget::new(label).without_time_limit();
    for entry in entries.flatten() {
        listing.entry()?;
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        count += 1;
        // Each run gets its own budget, as retention's scan does, so a large
        // history cannot exhaust one shared budget.
        let mut walk = crate::safety::WalkBudget::new(label).without_time_limit();
        bytes = bytes.saturating_add(dir_size(&entry.path(), &mut walk, Some(counted))?);
    }
    Ok((count, bytes))
}

fn dir_size(
    path: &Path,
    walk: &mut crate::safety::WalkBudget,
    mut counted: Option<&mut Counted>,
) -> Result<u64, String> {
    let mut total = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(d) = stack.pop() {
        let Ok(entries) = fs::read_dir(&d) else {
            continue;
        };
        for entry in entries.flatten() {
            walk.entry()?;
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                walk.directory()?;
                stack.push(entry.path());
            } else if let Some(counted) = counted.as_deref_mut() {
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                // Compaction links only files this large, so smaller ones
                // need no identity check.
                if meta.len() >= super::compaction::MIN_LINK_BYTES {
                    if let Some((identity, links)) = super::stored::file_identity(&entry.path()) {
                        if links > 1 && !counted.insert(identity) {
                            continue;
                        }
                    }
                }
                total = total.saturating_add(meta.len());
            }
        }
    }
    Ok(total)
}

/// Charge a shared file to its last possible owner under the removal order.
/// Protected runs can outlive every candidate. Of the other owners, a newer
/// one can never leave before an older one. Thus charging in this order
/// subtracts the bytes exactly once and only if every active owner leaves.
pub(super) fn size_retention_state(
    root: &Path,
    state: &mut [(String, bool, u64)],
) -> Result<(), String> {
    let mut counted = Counted::new();
    for protected in [true, false] {
        for (id, _, bytes) in state.iter_mut().filter(|(_, keep, _)| *keep == protected) {
            let mut walk =
                crate::safety::WalkBudget::new("Run retention scan").without_time_limit();
            *bytes = dir_size(&root.join(id.as_str()), &mut walk, Some(&mut counted))?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct RetentionPlan {
    pub(super) preview: RunPurgePreview,
    pub(super) candidates: Vec<String>,
}

fn retention_preview_token(
    keep: usize,
    max_bytes: u64,
    candidates: &[(String, u64)],
    remaining_count: u32,
    remaining_bytes: u64,
) -> String {
    let mut digest = crate::sha256::Hasher::new();
    digest.update(b"pipeline-run-purge-preview-v1\0");
    digest.update(u64::try_from(keep).unwrap_or(u64::MAX).to_le_bytes());
    digest.update(max_bytes.to_le_bytes());
    digest.update(
        u64::try_from(candidates.len())
            .unwrap_or(u64::MAX)
            .to_le_bytes(),
    );
    for (run_id, bytes) in candidates {
        digest.update(
            u64::try_from(run_id.len())
                .unwrap_or(u64::MAX)
                .to_le_bytes(),
        );
        digest.update(run_id.as_bytes());
        digest.update(bytes.to_le_bytes());
    }
    digest.update(remaining_count.to_le_bytes());
    digest.update(remaining_bytes.to_le_bytes());
    digest.hex()
}

pub(super) fn retention_plan_from_state(
    sized: &[(String, bool, u64)],
    keep: usize,
    max_bytes: u64,
) -> RetentionPlan {
    let mut remaining = sized.len();
    let mut remaining_bytes = sized
        .iter()
        .fold(0u64, |total, (_, _, bytes)| total.saturating_add(*bytes));
    let mut delete_bytes = 0u64;
    let mut candidates = Vec::new();

    for (index, (run_id, protected, bytes)) in sized.iter().enumerate().rev() {
        // The count limit keeps the newest `keep` runs. Protected runs
        // still count toward it, but they never push a run inside that
        // window out: when they fill the limit, history stays above it.
        let count_exceeded = keep > 0 && remaining > keep && index >= keep;
        let bytes_exceeded = max_bytes > 0 && remaining_bytes > max_bytes;
        if !count_exceeded && !bytes_exceeded {
            break;
        }
        // The newest run is never a candidate: a byte limit smaller than a
        // single run must not delete the run the moment it completes.
        if index == 0 || *protected {
            continue;
        }
        candidates.push((run_id.clone(), *bytes));
        delete_bytes = delete_bytes.saturating_add(*bytes);
        remaining = remaining.saturating_sub(1);
        remaining_bytes = remaining_bytes.saturating_sub(*bytes);
    }

    let remaining_count = remaining.min(u32::MAX as usize) as u32;
    let preview_token = retention_preview_token(
        keep,
        max_bytes,
        &candidates,
        remaining_count,
        remaining_bytes,
    );
    RetentionPlan {
        preview: RunPurgePreview {
            delete_count: candidates.len().min(u32::MAX as usize) as u32,
            delete_bytes,
            remaining_count,
            remaining_bytes,
            preview_token,
        },
        candidates: candidates.into_iter().map(|(run_id, _)| run_id).collect(),
    }
}

fn project_members() -> Result<std::collections::HashSet<String>, String> {
    let projects = crate::projects::load_projects()?;
    if !projects.warnings.is_empty() {
        return Err("Cleanup paused because some review collections could not be read.".into());
    }
    Ok(projects
        .projects
        .into_iter()
        .flat_map(|project| project.run_ids)
        .collect())
}

pub(super) fn protected(
    root: &Path,
    summary: &RunSummary,
    members: &std::collections::HashSet<String>,
) -> bool {
    let folder = root.join(&summary.run_id);
    !matches!(summary.status.as_str(), "done" | "degraded")
        || summary.resumable
        || members.contains(&summary.run_id)
        || summary.tags.iter().any(|tag| {
            matches!(
                tag.trim().to_ascii_lowercase().as_str(),
                "pinned" | "pin" | "keep" | "retain" | "retained"
            )
        })
        || !matches!(fs::symlink_metadata(folder.join(".task-pin")), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
        || !annotations_in(&folder)
            .ok()
            .and_then(|content| {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&content).ok()
            })
            .is_some_and(|annotations| annotations.is_empty())
}

fn retention_state(size: bool) -> Result<Vec<(String, bool, u64)>, String> {
    let root = runs_dir()?;
    let members = project_members()?;
    let mut state = list_runs()?
        .into_iter()
        .map(|summary| {
            let keep = protected(&root, &summary, &members);
            (summary.run_id, keep, 0)
        })
        .collect::<Vec<_>>();
    apply_retention_holds(&mut state);
    if size {
        size_retention_state(&root, &mut state)?;
    }
    Ok(state)
}

/// Notes and tags use the same cross-process lock. Take it only for the
/// commit phase of retention, never while sizing an entire library.
pub(super) fn lock_protections() -> Result<fs::File, String> {
    let lock = open_run_lock(&crate::storage::data_root()?.join("annotations.lock"))?;
    lock.lock()
        .map_err(|e| format!("Cannot lock saved decisions: {e}"))?;
    Ok(lock)
}

pub(super) fn recheck(
    mut candidates: Vec<String>,
    manual: bool,
    eligible: impl Fn(&str) -> bool,
) -> Result<Vec<String>, String> {
    let before = candidates.len();
    candidates.retain(|id| eligible(id));
    if manual && candidates.len() != before {
        return Err("Run history changed after the preview. Review the updated deletion summary before purging.".into());
    }
    Ok(candidates)
}

/// Order locks consistently: project membership, saved decisions and tags,
/// then short in-process holds. Explicit deletion does not use this policy.
fn commit_retention(candidates: Vec<String>, manual: bool) -> Result<usize, String> {
    if candidates.is_empty() {
        return Ok(0);
    }
    let _membership = crate::projects::lock_membership()?;
    let members = project_members()?;
    let _protection = lock_protections()?;
    let root = runs_dir()?;
    let candidates = recheck(candidates, manual, |id| {
        load_manifest(id).is_ok_and(|manifest| {
            manifest.run_id == id && !protected(&root, &manifest.to_summary(), &members)
        }) && !is_held(id)
    })?;
    Ok(trash_unheld(candidates, super::trash::move_to_trash))
}

/// Calculate the exact completed-run set selected by the current retention
/// limits without deleting anything. Pending/running runs are protected.
pub fn preview_purge_runs_with_limits(
    keep: usize,
    max_bytes: u64,
) -> Result<RunPurgePreview, String> {
    Ok(retention_plan_from_state(&retention_state(true)?, keep, max_bytes).preview)
}

/// Read a run's annotations (per-issue accept/reject/note), or "{}" if none.
/// Annotations live beside the run in `annotations.json` and never touch the
/// report artifact.
pub fn read_annotations(run_id: &str) -> Result<String, String> {
    validate_run_id(run_id)?;
    load_manifest(run_id)?;
    annotations_in(&runs_dir()?.join(run_id))
}

fn annotations_in(dir: &Path) -> Result<String, String> {
    let path = dir.join("annotations.json");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok("{}".to_string()),
        Err(error) => Err(format!("Cannot inspect annotations: {error}")),
        Ok(metadata) if metadata.file_type().is_symlink() => {
            Err("Annotations file cannot be a symlink".to_string())
        }
        Ok(_) => read_utf8_at_most(&path, MAX_ANNOTATION_BYTES, "Annotations file"),
    }
}

/// Only replace findings edited in this view. Repeated delivery of the same
/// edit is harmless. A concurrent edit to the same finding needs user review.
pub(super) fn merge_annotations(
    baseline: &str,
    content: &str,
    current: &str,
) -> Result<String, String> {
    let parse = |text: &str| {
        validate_annotation_content(text)?;
        serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(text)
            .map_err(|e| format!("Invalid decision data: {e}"))
    };
    let before = parse(baseline)?;
    let proposed = parse(content)?;
    let mut merged = parse(current)?;
    for key in before.keys().chain(proposed.keys()) {
        let old = before.get(key);
        let new = proposed.get(key);
        if new == old || merged.get(key) == new {
            continue;
        }
        if merged.get(key) != old {
            return Err("Another window changed this finding. Copy any unsaved notes before reloading saved decisions.".into());
        }
        if let Some(value) = new {
            merged.insert(key.clone(), value.clone());
        } else {
            merged.remove(key);
        }
    }
    let result = serde_json::to_string(&merged).map_err(|e| e.to_string())?;
    validate_annotation_content(&result)?;
    Ok(result)
}

/// Keep the read, per-finding conflict check and atomic replacement under
/// the same cross-process lock. Never create a deleted run's directory.
pub fn write_annotations(run_id: &str, content: &str, baseline: &str) -> Result<(), String> {
    validate_run_id(run_id)?;
    let _lock = lock_protections()?;
    let current = read_annotations(run_id)?;
    let content = merge_annotations(baseline, content, &current)?;
    let dir = runs_dir()?.join(run_id);
    let destination = dir.join("annotations.json");
    if fs::symlink_metadata(&destination)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err("Annotations file cannot be a symlink".to_string());
    }
    let mut temp = tempfile::NamedTempFile::new_in(&dir)
        .map_err(|e| format!("Cannot create annotation temp file: {e}"))?;
    use std::io::Write as _;
    temp.write_all(content.as_bytes())
        .map_err(|e| format!("Cannot write annotations: {e}"))?;
    temp.flush()
        .map_err(|e| format!("Cannot flush annotations: {e}"))?;
    crate::safety::sync_file(temp.as_file())
        .map_err(|e| format!("Cannot sync annotations: {e}"))?;
    crate::safety::persist_file(temp, destination)
        .map_err(|e| format!("Cannot save annotations: {}", e.error))?;
    #[cfg(unix)]
    fs::File::open(&dir)
        .and_then(|directory| crate::safety::sync_file(&directory))
        .map_err(|e| format!("Cannot sync annotations directory: {e}"))?;
    Ok(())
}

pub(super) fn validate_annotation_content(content: &str) -> Result<(), String> {
    if content.len() > MAX_ANNOTATION_BYTES {
        return Err("Annotations are too large".into());
    }
    let value = serde_json::from_str::<serde_json::Value>(content)
        .map_err(|e| format!("Annotations are not valid JSON: {e}"))?;
    if !value.is_object() {
        return Err("Annotations must be a JSON object".to_string());
    }
    Ok(())
}

/// Delete oldest completed runs until both count and byte limits hold. A zero
/// limit disables that dimension. Pending/running runs are never candidates.
pub fn purge_runs_with_limits(keep: usize, max_bytes: u64) -> Result<usize, String> {
    if keep == 0 && max_bytes == 0 {
        return Ok(0);
    }
    // Only a byte limit or a manual preview uses artifact sizes. Keep
    // manifest listing and all protection checks on the count-only path.
    let state = retention_state(max_bytes != 0)?;
    let plan = retention_plan_from_state(&state, keep, max_bytes);
    if max_bytes == 0 && !plan.candidates.is_empty() {
        // Preserve the previous veto on oversized directory trees before
        // deleting anything. No file sizing or hard-link lookup is needed.
        let root = runs_dir()?;
        for (id, _, _) in &state {
            let mut walk =
                crate::safety::WalkBudget::new("Run retention scan").without_time_limit();
            dir_size(&root.join(id), &mut walk, None)?;
        }
    }
    commit_retention(plan.candidates, false)
}

/// Apply a manually confirmed purge only when the current deletion plan still
/// matches the preview the user saw. The caller must hold the pipeline guard
/// across this rescan and deletion.
pub fn purge_runs_with_expected_preview(
    keep: usize,
    max_bytes: u64,
    expected_preview_token: &str,
) -> Result<usize, String> {
    if expected_preview_token.is_empty() {
        return Err("A purge preview is required before deleting run history".to_string());
    }
    let plan = retention_plan_from_state(&retention_state(true)?, keep, max_bytes);
    if plan.preview.preview_token != expected_preview_token {
        return Err(
            "Run history changed after the preview. Review the updated deletion summary before purging."
                .to_string(),
        );
    }

    commit_retention(plan.candidates, true)
}
