//! History listing, latest-report lookup and user metadata.
use super::known::{Known, Listed, Replies, Rows, Stamp};
use super::recovery::{
    manifest_is_foreign_but_valid, recover_broken_manifest, run_has_resume_files,
};
use super::{
    load_manifest, read_utf8_at_most, runs_dir, validate_run_id, write_manifest, RunManifest,
    RunSummary, MAX_MANIFEST_BYTES, MAX_REPORT_BYTES,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

static KNOWN: LazyLock<Known> = LazyLock::new(Known::default);

/// List every run on disk as a summary row, newest first. Unreadable or
/// malformed manifests are skipped rather than failing the whole listing.
pub fn list_runs() -> Result<Vec<RunSummary>, String> {
    list_runs_in(&runs_dir()?, listing_walk())
}

/// History is also a recovery point after cancellation. Hold the same process
/// lock as startup recovery, but decode each manifest only once for both jobs.
/// The lock is taken through this process's run lock, so a job that starts
/// during the scan is told History is busy; while any job runs, or another
/// process holds the lock, History lists without recovering.
pub(super) fn list_with_recovery() -> Result<Vec<RunSummary>, String> {
    let root = runs_dir()?;
    let maintenance = super::run_lock::try_enter_maintenance();
    list_runs_impl(&root, listing_walk(), maintenance.is_some(), &KNOWN)
}

#[cfg(test)]
pub(super) fn list_with_recovery_at(
    root: &Path,
    lock_path: &Path,
) -> Result<Vec<RunSummary>, String> {
    let lock = super::open_run_lock(lock_path).ok();
    let recover = lock.as_ref().is_some_and(|lock| lock.try_lock().is_ok());
    let result = list_runs_impl(root, listing_walk(), recover, &KNOWN);
    if recover {
        let _ = std::fs::File::unlock(lock.as_ref().expect("recovery lock"));
    }
    result
}

/// The whole store must list however slow its disk is: the entry limit bounds
/// this walk, and a time limit would turn a large synced or network folder into
/// an error in History and stop retention.
pub(super) fn listing_walk() -> crate::safety::WalkBudget {
    crate::safety::WalkBudget::new("Run history listing").without_time_limit()
}

pub(super) fn list_runs_in(
    dir: &Path,
    walk: crate::safety::WalkBudget,
) -> Result<Vec<RunSummary>, String> {
    list_runs_impl(dir, walk, false, &KNOWN)
}

fn list_runs_impl(
    dir: &Path,
    mut walk: crate::safety::WalkBudget,
    recover: bool,
    known: &Known,
) -> Result<Vec<RunSummary>, String> {
    let mut summaries = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return Ok(summaries);
    };
    let before = known.rows(dir);
    let mut rows = Rows::new();
    for entry in entries.flatten() {
        walk.entry()?;
        if !entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        if recover
            && entry
                .path()
                .join(super::recovery::DELETE_TOMBSTONE)
                .exists()
        {
            let _ = fs::remove_dir_all(entry.path());
            continue;
        }
        let manifest_path = entry.path().join("manifest.json");
        // Taken before the read, so a write in between makes the row look old.
        let stamp = Stamp::of_file(&manifest_path);
        if let (Some(listed), Some(stamp)) = (before.get(&entry.file_name()), &stamp) {
            if let Some(summary) = listed.row(&entry.path(), stamp, recover) {
                summaries.push(summary);
                rows.insert(entry.file_name(), listed.clone());
                continue;
            }
        }
        let manifest_too_large = fs::symlink_metadata(&manifest_path)
            .map(|metadata| metadata.len() > MAX_MANIFEST_BYTES as u64)
            .unwrap_or(false);
        let manifest = if manifest_too_large {
            // Never rename and replace an oversized manifest: doing so can
            // destroy a valid run index merely because an older writer
            // exceeded the newer reader's limit.
            None
        } else {
            let Some(content) = read_manifest_content_for_listing(&manifest_path) else {
                // The bytes could not be read at all: NotFound or a sharing
                // violation while a writer replaces the file on Windows, or a
                // directory without a manifest. Quarantining or synthesizing a
                // manifest without having read the bytes destructively rewrites
                // healthy runs; skip the directory for this listing pass.
                if recover && !manifest_path.exists() {
                    if let Some(manifest) = super::recovery::recover_orphan_manifest(&entry.path())
                    {
                        let mut summary = manifest.to_summary();
                        summary.resumable = run_has_resume_files(&entry.path(), &manifest);
                        summaries.push(summary);
                    }
                }
                continue;
            };
            serde_json::from_str::<RunManifest>(&content)
                .ok()
                .or_else(|| {
                    // A manifest that is valid JSON but does not deserialize as
                    // RunManifest was almost certainly written by a different
                    // app version (e.g. a field type changed). Quarantining it
                    // would convert a healthy run into a synthetic "failed" row
                    // and hide the real data on a downgrade or side-by-side
                    // install. Only recover when the read bytes are not valid
                    // JSON at all.
                    if manifest_is_foreign_but_valid(Some(content.as_str()), true) {
                        None
                    } else {
                        recover_broken_manifest(&entry.path(), true)
                    }
                })
        };
        if let Some(mut manifest) = manifest {
            let replies = recover.then(|| Replies::of_run(&entry.path())).flatten();
            let recovered = if recover {
                super::recovery::recover_resumable_run_dir(&entry.path(), &mut manifest)
            } else {
                Ok(false)
            };
            if recovered.is_err() {
                // Recovery can mutate its input before publication fails. Only
                // the durable manifest belongs in History; retry this one read.
                let Some(content) = read_manifest_content_for_listing(&manifest_path) else {
                    continue;
                };
                let Ok(saved) = serde_json::from_str(&content) else {
                    continue;
                };
                manifest = saved;
            }
            let mut summary = manifest.to_summary();
            summary.resumable = run_has_resume_files(&entry.path(), &manifest);
            // Recovery that failed is tried again next time. One that rewrote
            // the manifest leaves it with another stamp, so it is read again.
            if let (Some(stamp), Ok(_)) = (stamp, recovered) {
                let listed = Listed::new(stamp, replies, &summary, &manifest);
                rows.insert(entry.file_name(), Arc::new(listed));
            }
            summaries.push(summary);
        }
    }
    known.keep(dir, rows);
    sort_newest_first(&mut summaries, |summary| &summary.created);
    Ok(summaries)
}

/// Order by the instant each run was created, newest first. `created` keeps
/// the local offset it was written with, so its text sorts correctly only
/// within one offset. A timestamp that cannot be read sorts last.
pub(super) fn sort_newest_first<T>(items: &mut [T], created: impl Fn(&T) -> &str) {
    items.sort_by_cached_key(|item| std::cmp::Reverse(creation_order(created(item))));
}

/// True when `first` was created at an earlier instant than `second`. A
/// timestamp that cannot be read counts as the earlier one.
pub fn created_before(first: &str, second: &str) -> bool {
    creation_order(first) < creation_order(second)
}

/// Sorts creation times by instant. Their text carries the local offset, so
/// it puts reviews from two time zones in the wrong order.
pub(crate) fn creation_order(created: &str) -> (Option<chrono::DateTime<chrono::Utc>>, String) {
    let instant = chrono::DateTime::parse_from_rfc3339(created)
        .ok()
        .map(|time| time.with_timezone(&chrono::Utc));
    (instant, created.to_string())
}

/// The manifest bytes when they could actually be read, or `None` on any
/// open/read failure. Windows writers replace `manifest.json` in place, so
/// NotFound / permission / sharing-violation errors here are routinely
/// transient; only content that was fully read may be judged — and possibly
/// quarantined — by the caller. Invalid UTF-8 is read lossily so genuinely
/// corrupt bytes still fail JSON parsing rather than masquerading as an
/// unreadable file.
fn read_manifest_content_for_listing(path: &Path) -> Option<String> {
    use std::io::Read as _;
    let file = crate::safety::open_regular_file(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() > MAX_MANIFEST_BYTES {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn same_lineage(prior: &super::InputIdentity, current: &super::InputIdentity) -> bool {
    !current.lineage_id.is_empty() && current.lineage_id == prior.lineage_id
}

/// The earlier report a new one is compared with.
pub(crate) enum PriorReport {
    /// The newest one the same workflow made of this document.
    Same(Box<crate::models::PipelineReport>),
    /// Only other workflows have reported on it.
    OtherWorkflow,
    None,
}

/// The workflow a run used, however it was started. A schedule names the same
/// saved workflow in its own way.
pub(crate) struct WorkflowIdentity<'a> {
    pub profile_id: &'a str,
    pub source: &'a str,
}

impl WorkflowIdentity<'_> {
    fn matches(&self, prior: &RunManifest) -> bool {
        let source = |value: &str| value.trim().trim_start_matches("task-").to_string();
        let (mine, other) = (source(self.source), source(&prior.workflow_source));
        if mine.is_empty() || other.is_empty() {
            // Older manifests recorded only the profile.
            return self.profile_id == prior.profile_id;
        }
        mine == other
    }
}

/// Locate the newest completed report the same workflow made of the same
/// interpreted input. `handoffs` are every review copy of the same project
/// document, because each revision is reviewed from a copy of its own.
pub(crate) fn load_prior_report(
    current: &super::InputIdentity,
    handoffs: &[String],
    workflow: &WorkflowIdentity<'_>,
) -> Result<PriorReport, String> {
    prior_report_in(&runs_dir()?, current, handoffs, workflow)
}

fn prior_report_in(
    runs: &Path,
    current: &super::InputIdentity,
    handoffs: &[String],
    workflow: &WorkflowIdentity<'_>,
) -> Result<PriorReport, String> {
    let mut others = false;
    for prior in prior_reports(runs, current, handoffs)? {
        if !workflow.matches(&prior.manifest) {
            others = true;
        } else if let Some(report) = prior.report() {
            return Ok(PriorReport::Same(Box::new(report)));
        }
    }
    Ok(if others {
        PriorReport::OtherWorkflow
    } else {
        PriorReport::None
    })
}

struct PriorRun {
    dir: PathBuf,
    manifest: RunManifest,
}

impl PriorRun {
    fn report(&self) -> Option<crate::models::PipelineReport> {
        let path = self.dir.join("report.json");
        let json = read_utf8_at_most(&path, MAX_REPORT_BYTES, "Run report").ok()?;
        serde_json::from_str(&json).ok()
    }
}

/// The part of a selection inside a project document's review copy: empty for
/// the document itself, or the path of one file in a folder.
fn within_handoff(selection: &str, handoff: &str) -> Option<String> {
    let mut parts = selection
        .split(['/', '\\'])
        .skip_while(|part| *part != handoff);
    parts.next()?;
    parts.next()?;
    Some(parts.collect::<Vec<_>>().join("/"))
}

fn same_project_document(
    prior: &RunManifest,
    current: &super::InputIdentity,
    handoffs: &[String],
) -> bool {
    let (Some(mine), Some(other)) = (
        current.review_handoff_id.as_deref(),
        prior.input_identity.review_handoff_id.as_deref(),
    ) else {
        return false;
    };
    handoffs.iter().any(|id| id == other)
        && within_handoff(&current.selection_key, mine).is_some_and(|inside| {
            within_handoff(&prior.input_path, other).as_deref() == Some(inside.as_str())
        })
}

/// Completed runs of the same interpreted input, newest first.
fn prior_reports(
    runs: &Path,
    current: &super::InputIdentity,
    handoffs: &[String],
) -> Result<impl Iterator<Item = PriorRun>, String> {
    let mut candidates: Vec<PriorRun> = Vec::new();
    let mut walk = crate::safety::WalkBudget::new_cancellable(
        "Prior report discovery",
        crate::cancellation::is_cancelled,
    )
    .without_time_limit();
    for entry in fs::read_dir(runs).map_err(|e| format!("Failed to list runs: {e}"))? {
        walk.entry()?;
        let Ok(entry) = entry else { continue };
        if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            continue;
        }
        let manifest = read_utf8_at_most(
            &entry.path().join("manifest.json"),
            MAX_MANIFEST_BYTES,
            "Run manifest",
        )
        .ok()
        .and_then(|json| serde_json::from_str::<RunManifest>(&json).ok());
        let Some(manifest) = manifest else { continue };
        if manifest.status == "running"
            || manifest.status == "failed"
            || manifest.status == "cancelled"
            || manifest.status == "interrupted"
        {
            continue;
        }
        let mut prior = manifest.input_identity.clone();
        if prior.lineage_id.is_empty() && !manifest.input_path.is_empty() {
            // Older manifests predate saved identities. A file with no declared
            // interpretation is a document; a legacy folder is ambiguous.
            let interpretation = if manifest.input_interpretation.is_empty()
                && Path::new(&manifest.input_path).is_file()
            {
                "document"
            } else {
                manifest.input_interpretation.as_str()
            };
            if !interpretation.is_empty() {
                prior = super::input_identity(&manifest.input_path, interpretation, "", None);
            }
        }
        if same_lineage(&prior, current) || same_project_document(&manifest, current, handoffs) {
            candidates.push(PriorRun {
                dir: entry.path(),
                manifest,
            });
        }
    }
    sort_newest_first(&mut candidates, |candidate| &candidate.manifest.created);
    Ok(candidates.into_iter())
}

/// Update a run's user-assigned title and tags in place. Tags are trimmed and
/// de-duplicated; empties are dropped.
pub fn update_run_meta(run_id: &str, title: &str, tags: &[String]) -> Result<(), String> {
    validate_run_id(run_id)?;
    let _protection = super::retention::lock_protections()?;
    let mut manifest = load_manifest(run_id)?;
    if manifest.status == "running" {
        return Err("A running job cannot be renamed or retagged".to_string());
    }
    let title = title.trim();
    if title.len() > 500 {
        return Err("Run title cannot exceed 500 bytes".to_string());
    }
    if tags.len() > 50 || tags.iter().any(|tag| tag.trim().len() > 100) {
        return Err("Runs support at most 50 tags of 100 bytes each".to_string());
    }
    manifest.title = title.to_string();
    let mut seen = std::collections::HashSet::new();
    manifest.tags = tags
        .iter()
        .map(|t| t.trim().to_string())
        .filter(|t| !t.is_empty() && seen.insert(t.clone()))
        .collect();
    let dir = runs_dir()?.join(run_id);
    write_manifest(&dir, &manifest)
}

#[cfg(test)]
#[path = "tests/known.rs"]
mod known_tests;

#[cfg(test)]
mod lineage_tests {
    use super::*;
    #[test]
    fn revision_comparison_requires_matching_interpreted_lineage() {
        let id = |path, kind| super::super::input_identity(path, kind, "hash", None);
        assert!(!same_lineage(&id("", "none"), &id("", "none")));
        assert!(!same_lineage(
            &id("/paper", "latex_project"),
            &id("/paper", "source_tree")
        ));
        assert!(same_lineage(
            &id("/paper", "document"),
            &id("/paper", "document")
        ));
    }
    fn finished(
        runs: &Path,
        id: &str,
        day: u32,
        workflow: &str,
        input: &str,
        handoff: Option<&str>,
    ) {
        let mut writer = super::super::RunWriter::create_in(runs, id).unwrap();
        let mut identity = super::super::input_identity(input, "document", "hash", None);
        identity.review_handoff_id = handoff.map(str::to_string);
        writer
            .set_pending_meta(super::super::RunFinishMeta {
                input_path: input.into(),
                input_identity: identity,
                profile_id: workflow.into(),
                workflow_source: format!("profile:{workflow}"),
                ..Default::default()
            })
            .unwrap();
        let mut manifest = writer.current_manifest();
        manifest.status = "done".into();
        manifest.created = format!("2026-12-{day:02}T09:00:00-08:00");
        let mut report = crate::models::PipelineReport {
            orientation: serde_json::Value::Null,
            step_outputs: Vec::new(),
            stage_usage: Vec::new(),
            failed_steps: Vec::new(),
            products: Default::default(),
            quality: Default::default(),
            referee_reports: Vec::new(),
            editor: None,
            report_date: chrono::Local::now().date_naive(),
            paper_hash: String::new(),
        };
        report.paper_hash = id.into();
        let dir = writer.dir().to_owned();
        std::mem::forget(writer);
        fs::write(
            dir.join("report.json"),
            serde_json::to_vec(&report).unwrap(),
        )
        .unwrap();
        write_manifest(&dir, &manifest).unwrap();
    }

    #[test]
    fn a_project_document_is_compared_with_the_same_workflows_last_report() {
        let temp = tempfile::tempdir().unwrap();
        let runs = temp.path();
        let copy = |handoff: &str, file: &str| format!("/data/handoffs/{handoff}/{file}");
        finished(
            runs,
            "first",
            1,
            "paper",
            &copy("h1", "draft.pdf"),
            Some("h1"),
        );
        finished(
            runs,
            "references",
            2,
            "refs",
            &copy("h1", "draft.pdf"),
            Some("h1"),
        );
        finished(
            runs,
            "unrelated",
            3,
            "paper",
            &copy("h9", "other.pdf"),
            Some("h9"),
        );
        finished(
            runs,
            "chapter",
            4,
            "paper",
            &copy("h1", "book/one.pdf"),
            Some("h1"),
        );
        let current = |file: &str| {
            let mut identity =
                super::super::input_identity(&copy("h2", file), "document", "hash", None);
            identity.review_handoff_id = Some("h2".into());
            identity
        };
        let find = |file: &str, workflow: &str, handoffs: &[&str]| {
            let handoffs: Vec<String> = handoffs.iter().map(|id| id.to_string()).collect();
            let source = format!("task-profile:{workflow}");
            let workflow = WorkflowIdentity {
                profile_id: workflow,
                source: &source,
            };
            match prior_report_in(runs, &current(file), &handoffs, &workflow).unwrap() {
                PriorReport::Same(report) => report.paper_hash,
                PriorReport::OtherWorkflow => "other workflow".into(),
                PriorReport::None => "none".into(),
            }
        };
        // A renamed revision is still the same document.
        assert_eq!(find("draft v2.pdf", "paper", &["h1", "h2"]), "first");
        assert_eq!(
            find("draft v2.pdf", "slides", &["h1", "h2"]),
            "other workflow"
        );
        assert_eq!(find("draft v2.pdf", "paper", &["h2"]), "none");
        // One file of a folder is compared with that file, not another.
        assert_eq!(find("book/one.pdf", "paper", &["h1", "h2"]), "chapter");
        assert_eq!(find("book/two.pdf", "paper", &["h1", "h2"]), "none");
    }
}
