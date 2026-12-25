//! Durable, report-type-neutral issue tracking for projects.
//!
//! A ledger occurrence is provenance from one immutable run. Project-level
//! status and notes live separately from run annotations so a decision can
//! survive subsequent document, source-tree, or no-input reviews.
//!
//! An addressed issue reopens as regressed only when a later review of a
//! different document reports it again. A re-run of the same document content
//! (same `document_hash`, the run's input content hash) never reopens it.
//!
//! An issue is archived when no report read in the last refresh contains it
//! and none of its reports is in Trash. A finding whose reports were all
//! moved to Trash stays active, so the Revision list and the Overview keep it
//! until Trash deletes them permanently. Only runs/ decides what is in Trash.

use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};

mod absorb;
mod edits;
mod limits;
mod matching;
mod report_cache;
mod scan;
mod separate;
mod sync;

pub(super) use absorb::absorb_ledgers;
use edits::{merge_project_issues_in, update_project_issue_in};
#[cfg(test)]
use scan::{extract_occurrences, Unscanned};
use scan::{issue_id, read_run_report, safe_artifact_path};
pub(super) use separate::before_split_path;
#[cfg(test)]
use sync::sync_ledger;
use sync::{push_warning, refresh_issue, seen_order, sync_project_issue_ledger_in};

const LEDGER_SCHEMA_VERSION: u32 = 2;
const MAX_LEDGER_BYTES: u64 = 32 * 1024 * 1024;
const MAX_LEDGER_ISSUES: usize = 10_000;
const MAX_LEDGER_OCCURRENCES: usize = 20_000;
const MAX_SCANNED_RUNS: usize = 500;
const MAX_ISSUES_PER_RUN: usize = 1_000;
const MAX_EVIDENCE_PER_ISSUE: usize = 50;
const MAX_TITLE_BYTES: usize = 1_000;
const MAX_SECTION_BYTES: usize = 1_000;
const MAX_BODY_BYTES: usize = 20_000;
const MAX_NOTE_BYTES: usize = 20_000;
const MAX_REFERENCE_BYTES: usize = 1_000;
const MAX_SOURCE_LINE: u32 = 10_000_000;
const MAX_WARNING_BYTES: usize = 2_000;
const MAX_WARNINGS: usize = 100;
const MAX_REPORT_BYTES: u64 = 64 * 1024 * 1024;
/// Precedes the other finding's note after two findings are combined by hand.
const MERGED_NOTE: &str = "Merged note: ";

fn default_schema_version() -> u32 {
    LEDGER_SCHEMA_VERSION
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectIssueEvidence {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_start: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_end: Option<u32>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub node_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub asset_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub artifact_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_path: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_hash: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub quote: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectIssueOccurrence {
    pub key: String,
    pub run_id: String,
    pub issue_id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source_key: String,
    /// Content hash of the reviewed input; a re-run inherits its parent's.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub document_hash: String,
    pub observed_at: String,
    pub profile_id: String,
    pub profile_name: String,
    pub input_name: String,
    pub input_mode: String,
    pub input_interpretation: String,
    pub step_id: String,
    pub step_label: String,
    pub title: String,
    pub severity: String,
    pub section: String,
    pub body: String,
    #[serde(default)]
    pub evidence: Vec<ProjectIssueEvidence>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub annotation_status: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub annotation_note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectIssue {
    pub id: String,
    pub title: String,
    pub severity: String,
    pub section: String,
    /// "open" | "addressed" | "dismissed" | "regressed".
    pub status: String,
    #[serde(default)]
    pub note: String,
    pub created: String,
    pub updated: String,
    /// Empty means the status follows run-level annotations. A timestamp means
    /// the user made an explicit project-level decision.
    #[serde(default)]
    pub decision_updated: String,
    /// True when the issue was not observed in any readable run during the
    /// last refresh and none of its runs is in Trash (its runs were deleted
    /// permanently, are unreadable, or were removed from the project). The
    /// last-known occurrences are retained as history so the user's decision
    /// and notes survive run retention.
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub occurrences: Vec<ProjectIssueOccurrence>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProjectIssueLedger {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub project_id: String,
    pub updated: String,
    #[serde(default)]
    pub issues: Vec<ProjectIssue>,
    #[serde(default)]
    pub warnings: Vec<String>,
    /// Set once `separate` has split the findings that earlier releases joined
    /// by number. Older releases ignore it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub counters_separated: bool,
}

fn now() -> String {
    chrono::Local::now().to_rfc3339()
}

fn empty_ledger(project_id: &str) -> ProjectIssueLedger {
    ProjectIssueLedger {
        schema_version: LEDGER_SCHEMA_VERSION,
        project_id: project_id.to_string(),
        updated: now(),
        issues: Vec::new(),
        warnings: Vec::new(),
        counters_separated: true,
    }
}

fn ledger_dir(projects_dir: &Path) -> PathBuf {
    projects_dir.join("ledgers")
}

fn ensure_ledger_dir(projects_dir: &Path) -> Result<PathBuf, String> {
    let dir = ledger_dir(projects_dir);
    fs::create_dir_all(&dir)
        .map_err(|error| format!("Failed to create project-ledger directory: {error}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))
            .map_err(|error| format!("Failed to secure project-ledger directory: {error}"))?;
    }
    Ok(dir)
}

pub(super) fn ledger_path(projects_dir: &Path, project_id: &str) -> Result<PathBuf, String> {
    super::validate_project_id(project_id)?;
    Ok(ledger_dir(projects_dir).join(format!("{project_id}.json")))
}

pub(super) fn delete_ledger_from(projects_dir: &Path, project_id: &str) -> Result<(), String> {
    for path in [
        ledger_path(projects_dir, project_id)?,
        before_split_path(projects_dir, project_id)?,
    ] {
        match fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(format!("Failed to delete project issue ledger: {error}"));
            }
            _ => {}
        }
    }
    Ok(())
}

fn load_ledger_from(projects_dir: &Path, project_id: &str) -> Result<ProjectIssueLedger, String> {
    let Some(bytes) = saved_ledger(projects_dir, project_id)? else {
        return Ok(empty_ledger(project_id));
    };
    let ledger: ProjectIssueLedger = serde_json::from_slice(&bytes)
        .map_err(|error| format!("Project issue ledger is invalid: {error}"))?;
    validate_ledger(&ledger, project_id)?;
    Ok(ledger)
}

/// The ledger's saved bytes, or `None` when it has not been saved yet.
fn saved_ledger(projects_dir: &Path, project_id: &str) -> Result<Option<Vec<u8>>, String> {
    let path = ledger_path(projects_dir, project_id)?;
    match fs::symlink_metadata(&path) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("Failed to inspect project issue ledger: {error}")),
    }
    let file = crate::safety::open_regular_file(&path)
        .map_err(|error| format!("Failed to open project issue ledger: {error}"))?;
    let size = file
        .metadata()
        .map_err(|error| format!("Failed to inspect project issue ledger: {error}"))?
        .len();
    if size > MAX_LEDGER_BYTES {
        return Err("Project issue ledger exceeds the storage limit".to_string());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_LEDGER_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read project issue ledger: {error}"))?;
    if bytes.len() as u64 > MAX_LEDGER_BYTES {
        return Err("Project issue ledger exceeds the storage limit".to_string());
    }
    Ok(Some(bytes))
}

fn write_ledger_to(projects_dir: &Path, ledger: &ProjectIssueLedger) -> Result<(), String> {
    validate_ledger(ledger, &ledger.project_id)?;
    let dir = ensure_ledger_dir(projects_dir)?;
    let destination = ledger_path(projects_dir, &ledger.project_id)?;
    let bytes = serde_json::to_vec_pretty(ledger)
        .map_err(|error| format!("Failed to serialize project issue ledger: {error}"))?;
    if bytes.len() as u64 > MAX_LEDGER_BYTES {
        return Err("Project issue ledger exceeds the storage limit".to_string());
    }
    save_beside(&dir, &destination, &bytes)
}

fn save_beside(dir: &Path, destination: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut temp = tempfile::NamedTempFile::new_in(dir)
        .map_err(|error| format!("Failed to create project-ledger staging file: {error}"))?;
    temp.write_all(bytes)
        .map_err(|error| format!("Failed to stage project issue ledger: {error}"))?;
    crate::safety::sync_file(temp.as_file())
        .map_err(|error| format!("Failed to flush project issue ledger: {error}"))?;
    crate::safety::persist_file(temp, destination)
        .map_err(|error| format!("Failed to save project issue ledger: {}", error.error))?;
    Ok(())
}

fn validate_ledger(ledger: &ProjectIssueLedger, project_id: &str) -> Result<(), String> {
    if ledger.project_id != project_id {
        return Err("Project issue ledger has mismatched metadata".to_string());
    }
    if ledger.schema_version > LEDGER_SCHEMA_VERSION {
        return Err("Project issue ledger was created by a newer Pipeline version".to_string());
    }
    if ledger.issues.len() > MAX_LEDGER_ISSUES {
        return Err("Project issue ledger contains too many issues".to_string());
    }
    if ledger.warnings.len() > MAX_WARNINGS
        || ledger
            .warnings
            .iter()
            .any(|warning| warning.len() > MAX_WARNING_BYTES)
    {
        return Err("Project issue ledger warnings exceed their limit".to_string());
    }
    let mut issue_ids = HashSet::new();
    let mut occurrence_keys = HashSet::new();
    let mut occurrence_count = 0usize;
    for issue in &ledger.issues {
        if !valid_internal_id(&issue.id, "issue-") || !issue_ids.insert(&issue.id) {
            return Err("Project issue ledger contains an invalid issue id".to_string());
        }
        if !valid_status(&issue.status)
            || issue.title.len() > MAX_TITLE_BYTES
            || issue.section.len() > MAX_SECTION_BYTES
            || issue.note.len() > MAX_NOTE_BYTES
        {
            return Err("Project issue ledger contains invalid issue metadata".to_string());
        }
        occurrence_count = occurrence_count.saturating_add(issue.occurrences.len());
        for occurrence in &issue.occurrences {
            if !valid_internal_id(&occurrence.key, "occ-")
                || !occurrence_keys.insert(&occurrence.key)
            {
                return Err("Project issue ledger contains an invalid occurrence key".to_string());
            }
            crate::runs::validate_run_id(&occurrence.run_id)?;
            if occurrence.title.len() > MAX_TITLE_BYTES
                || occurrence.source_key.len() > MAX_REFERENCE_BYTES
                || occurrence.document_hash.len() > MAX_REFERENCE_BYTES
                || occurrence.section.len() > MAX_SECTION_BYTES
                || occurrence.body.len() > MAX_BODY_BYTES
                || occurrence.annotation_note.len() > MAX_NOTE_BYTES
                || occurrence.evidence.len() > MAX_EVIDENCE_PER_ISSUE
            {
                return Err("Project issue occurrence exceeds its limit".to_string());
            }
            for evidence in &occurrence.evidence {
                validate_evidence(evidence)?;
            }
        }
    }
    if occurrence_count > MAX_LEDGER_OCCURRENCES {
        return Err("Project issue ledger contains too many occurrences".to_string());
    }
    Ok(())
}

fn valid_internal_id(value: &str, prefix: &str) -> bool {
    value.starts_with(prefix)
        && value.len() <= 96
        && value
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '-')
}

fn valid_status(value: &str) -> bool {
    matches!(value, "open" | "addressed" | "dismissed" | "regressed")
}

fn validate_evidence(evidence: &ProjectIssueEvidence) -> Result<(), String> {
    if evidence.page.is_some_and(|page| page == 0 || page > 5_000)
        || evidence
            .line_start
            .is_some_and(|line| line == 0 || line > MAX_SOURCE_LINE)
        || evidence
            .line_end
            .is_some_and(|line| line == 0 || line > MAX_SOURCE_LINE)
        || (evidence.line_end.is_some() && evidence.line_start.is_none())
        || matches!((evidence.line_start, evidence.line_end), (Some(start), Some(end)) if end < start)
        || evidence.node_id.len() > MAX_REFERENCE_BYTES
        || evidence.asset_id.len() > MAX_REFERENCE_BYTES
        || evidence.artifact_path.len() > MAX_REFERENCE_BYTES
        || evidence.source_path.len() > MAX_REFERENCE_BYTES
        || evidence.source_hash.len() > MAX_REFERENCE_BYTES
        || evidence.description.len() > MAX_BODY_BYTES
        || evidence.quote.len() > MAX_BODY_BYTES
        || (!evidence.artifact_path.is_empty() && !safe_artifact_path(&evidence.artifact_path))
        || (!evidence.source_path.is_empty() && !safe_artifact_path(&evidence.source_path))
    {
        return Err("Project issue evidence is invalid".to_string());
    }
    Ok(())
}

impl ProjectIssue {
    fn planned(&self) -> bool {
        self.status == "regressed"
            || (self.status == "open"
                && (!self.decision_updated.is_empty()
                    || self
                        .occurrences
                        .last()
                        .is_some_and(|o| o.annotation_status == "accept")))
    }
}

/// The Overview totals active decisions and selects the most severe title.
/// Keep occurrence histories, evidence, and private notes at the ledger owner.
/// Occurrence keys, the decision time, and whether a note exists let the
/// Overview count a finding held in two lists once, as the Revision list does.
#[derive(Serialize)]
pub struct OverviewIssue {
    planned: bool,
    title: String,
    status: String,
    severity: String,
    occurrence_keys: Vec<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    decision_updated: String,
    has_note: bool,
}

impl OverviewIssue {
    fn from_issue(issue: ProjectIssue) -> Self {
        Self {
            planned: issue.planned(),
            occurrence_keys: issue.occurrences.into_iter().map(|o| o.key).collect(),
            has_note: !issue.note.is_empty(),
            decision_updated: issue.decision_updated,
            title: issue.title,
            status: issue.status,
            severity: issue.severity,
        }
    }
}
#[derive(Serialize)]
#[serde(untagged)]
pub enum LedgerRead {
    Full(ProjectIssueLedger),
    Overview {
        project_id: String,
        issues: Vec<OverviewIssue>,
        warnings: Vec<String>,
    },
}

#[tauri::command]
pub async fn sync_project_issue_ledger(
    project_id: String,
    overview: Option<bool>,
) -> Result<LedgerRead, String> {
    tokio::task::spawn_blocking(move || {
        let dir = super::projects_dir()?;
        let ledger = sync_project_issue_ledger_in(&dir, &project_id)?;
        if !overview.unwrap_or(false) {
            return Ok(LedgerRead::Full(ledger));
        }
        let issues = ledger
            .issues
            .into_iter()
            .filter(|i| !i.archived)
            .map(OverviewIssue::from_issue)
            .collect();
        Ok(LedgerRead::Overview {
            project_id,
            issues,
            warnings: ledger.warnings,
        })
    })
    .await
    .map_err(|error| format!("Project issue-ledger task failed: {error}"))?
}

#[tauri::command]
pub async fn update_project_issue(
    project_id: String,
    issue_id: String,
    status: String,
    note: String,
    expected_updated: Option<String>,
) -> Result<ProjectIssueLedger, String> {
    tokio::task::spawn_blocking(move || {
        let dir = super::projects_dir()?;
        update_project_issue_in(&dir, &project_id, &issue_id, status, note, expected_updated)
    })
    .await
    .map_err(|error| format!("Project issue-ledger task failed: {error}"))?
}

#[tauri::command]
pub async fn merge_project_issues(
    project_id: String,
    source_issue_id: String,
    target_issue_id: String,
    expected_source_updated: Option<String>,
    expected_target_updated: Option<String>,
) -> Result<ProjectIssueLedger, String> {
    tokio::task::spawn_blocking(move || {
        let dir = super::projects_dir()?;
        let expected = [expected_source_updated, expected_target_updated];
        merge_project_issues_in(
            &dir,
            &project_id,
            &source_issue_id,
            &target_issue_id,
            expected,
        )
    })
    .await
    .map_err(|error| format!("Project issue-ledger task failed: {error}"))?
}

#[cfg(test)]
mod tests;
