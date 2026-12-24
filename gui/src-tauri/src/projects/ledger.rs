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
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read as _, Write as _};
use std::path::{Component, Path, PathBuf};

mod absorb;
mod limits;
mod matching;
mod report_cache;
mod separate;

pub(super) use absorb::absorb_ledgers;
pub(super) use separate::before_split_path;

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

fn read_run_report(run_id: &str) -> Result<crate::models::PipelineReport, String> {
    crate::runs::validate_run_id(run_id)?;
    let path = crate::runs::runs_dir()?.join(run_id).join("report.json");
    let file = crate::safety::open_regular_file(&path)
        .map_err(|error| format!("Cannot open report.json: {error}"))?;
    let size = file
        .metadata()
        .map_err(|error| format!("Cannot inspect report.json: {error}"))?
        .len();
    if size > MAX_REPORT_BYTES {
        return Err("report.json exceeds the ledger scan limit".to_string());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(MAX_REPORT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Cannot read report.json: {error}"))?;
    if bytes.len() as u64 > MAX_REPORT_BYTES {
        return Err("report.json exceeds the ledger scan limit".to_string());
    }
    let mut report: crate::models::PipelineReport =
        serde_json::from_slice(&bytes).map_err(|error| format!("Invalid report.json: {error}"))?;
    crate::findings::ensure_legacy_products(&mut report);
    Ok(report)
}

/// Runs a refresh did not re-scan. Their prior ledger occurrences are
/// retained rather than treated as no-longer-observed.
#[derive(Debug, Default)]
struct Unscanned {
    /// Purged, unreadable, in Trash, or beyond the scan caps.
    runs: HashSet<String>,
    /// The ones in Trash. They can be restored, so their issues stay active.
    trashed: HashSet<String>,
}

fn scan_project(project: &super::Project) -> (Vec<ProjectIssueOccurrence>, Vec<String>, Unscanned) {
    let mut warnings = Vec::new();
    let mut unscanned = Unscanned::default();
    let mut manifests = Vec::new();
    for run_id in &project.run_ids {
        match crate::runs::load_manifest(run_id) {
            Ok(manifest) => manifests.push(manifest),
            Err(error) => {
                unscanned.runs.insert(run_id.clone());
                if crate::runs::is_in_trash(run_id) {
                    unscanned.trashed.insert(run_id.clone());
                }
                push_warning(
                    &mut warnings,
                    format!("Run {run_id} was skipped while refreshing the ledger: {error}"),
                );
            }
        }
    }
    manifests.sort_by_cached_key(|manifest| crate::runs::creation_order(&manifest.created));
    if manifests.len() > MAX_SCANNED_RUNS {
        let skipped = manifests.len() - MAX_SCANNED_RUNS;
        unscanned
            .runs
            .extend(manifests.drain(..skipped).map(|manifest| manifest.run_id));
        push_warning(
            &mut warnings,
            format!(
                "Only the {MAX_SCANNED_RUNS} most recent runs were scanned; {skipped} older runs remain in the project."
            ),
        );
    }

    let mut occurrences = Vec::new();
    let mut manifests = std::collections::VecDeque::from(manifests);
    while let Some(manifest) = manifests.pop_front() {
        if occurrences.len() >= MAX_LEDGER_OCCURRENCES {
            push_warning(
                &mut warnings,
                format!("Ledger refresh stopped at {MAX_LEDGER_OCCURRENCES} issue occurrences."),
            );
            unscanned.runs.insert(manifest.run_id);
            unscanned
                .runs
                .extend(manifests.drain(..).map(|manifest| manifest.run_id));
            break;
        }
        let product = match report_cache::canonical_findings(&manifest.run_id) {
            Ok(product) => product,
            Err(error) => {
                push_warning(
                    &mut warnings,
                    format!(
                        "Run {} has no readable structured report: {error}",
                        manifest.run_id
                    ),
                );
                unscanned.runs.insert(manifest.run_id.clone());
                continue;
            }
        };
        let annotations = read_annotation_map(&manifest.run_id);
        let remaining = MAX_LEDGER_OCCURRENCES - occurrences.len();
        if let Some(product) = product {
            occurrences.extend(
                extract_occurrences(&product, &manifest, &annotations)
                    .into_iter()
                    .take(remaining),
            );
        }
    }
    (occurrences, warnings, unscanned)
}

type AnnotationMap = HashMap<String, (String, String)>;

fn read_annotation_map(run_id: &str) -> AnnotationMap {
    let Ok(content) = crate::runs::read_annotations(run_id) else {
        return HashMap::new();
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return HashMap::new();
    };
    value
        .as_object()
        .map(|object| {
            object
                .iter()
                .map(|(id, annotation)| {
                    let status = bounded_text(
                        annotation
                            .get("status")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or(""),
                        20,
                    );
                    let note = bounded_text(
                        annotation
                            .get("note")
                            .and_then(serde_json::Value::as_str)
                            .unwrap_or(""),
                        MAX_NOTE_BYTES,
                    );
                    (id.clone(), (status, note))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn extract_occurrences(
    product: &crate::models::FindingSet,
    manifest: &crate::runs::RunManifest,
    annotations: &AnnotationMap,
) -> Vec<ProjectIssueOccurrence> {
    let artifact_paths = manifest
        .artifacts
        .iter()
        .map(|artifact| artifact.rel_path.as_str())
        .collect::<HashSet<_>>();
    product
        .findings
        .iter()
        .take(MAX_ISSUES_PER_RUN)
        .enumerate()
        .map(|(index, finding)| {
            let evidence = finding
                .evidence
                .iter()
                .take(MAX_EVIDENCE_PER_ISSUE)
                .map(|item| {
                    let mut artifact_path = if item.artifact_path.is_empty() {
                        resolve_artifact_path(&item.source_path, &artifact_paths)
                    } else {
                        resolve_artifact_path(&item.artifact_path, &artifact_paths)
                    };
                    // Cut paths would point elsewhere, so drop overlong ones.
                    if artifact_path.len() > MAX_REFERENCE_BYTES {
                        artifact_path.clear();
                    }
                    let source_path = bounded_text(&item.source_path, MAX_REFERENCE_BYTES);
                    let source_path = if safe_artifact_path(&source_path) {
                        source_path
                    } else {
                        String::new()
                    };
                    ProjectIssueEvidence {
                        page: item.page,
                        line_start: item.line_start,
                        line_end: item.line_end,
                        node_id: bounded_text(&item.node_id, MAX_REFERENCE_BYTES),
                        asset_id: bounded_text(&item.asset_id, MAX_REFERENCE_BYTES),
                        artifact_path,
                        source_path,
                        source_hash: bounded_text(&item.source_hash, MAX_REFERENCE_BYTES),
                        description: bounded_text(&item.description, MAX_BODY_BYTES),
                        quote: bounded_text(&item.quote, MAX_BODY_BYTES),
                    }
                })
                // One bad page or line number must not fail the whole write.
                .filter(|evidence| validate_evidence(evidence).is_ok())
                .collect();
            let (annotation_status, annotation_note) =
                annotations.get(&finding.id).cloned().unwrap_or_default();
            ProjectIssueOccurrence {
                key: occurrence_key(
                    &manifest.run_id,
                    &product.source_step_id,
                    &finding.id,
                    index,
                ),
                run_id: manifest.run_id.clone(),
                issue_id: bounded_text(&finding.id, MAX_REFERENCE_BYTES),
                source_key: bounded_text(&finding.source_key, MAX_REFERENCE_BYTES),
                document_hash: bounded_text(
                    &manifest.input_identity.content_hash,
                    MAX_REFERENCE_BYTES,
                ),
                observed_at: manifest.created.clone(),
                profile_id: bounded_text(&manifest.profile_id, MAX_REFERENCE_BYTES),
                profile_name: bounded_text(&manifest.profile_name, MAX_TITLE_BYTES),
                input_name: input_name(&manifest.input_path),
                input_mode: bounded_text(&manifest.input_mode, 100),
                input_interpretation: bounded_text(&manifest.input_interpretation, 100),
                step_id: bounded_text(&product.source_step_id, MAX_REFERENCE_BYTES),
                step_label: bounded_text(&product.source_step_label, MAX_TITLE_BYTES),
                title: bounded_text(&finding.title, MAX_TITLE_BYTES),
                severity: bounded_text(&finding.priority, 100),
                section: bounded_text(&finding.category, MAX_SECTION_BYTES),
                body: bounded_text(&finding.body, MAX_BODY_BYTES),
                evidence,
                annotation_status,
                annotation_note,
            }
        })
        .collect()
}

fn resolve_artifact_path(value: &str, artifact_paths: &HashSet<&str>) -> String {
    if !safe_artifact_path(value) {
        return String::new();
    }
    if artifact_paths.contains(value) {
        return value.to_string();
    }
    let suffix = format!("/{value}");
    let mut matches = artifact_paths
        .iter()
        .copied()
        .filter(|candidate| candidate.ends_with(&suffix));
    let first = matches.next();
    match (first, matches.next()) {
        (Some(candidate), None) => candidate.to_string(),
        _ => String::new(),
    }
}

fn safe_artifact_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.contains(':')
        && Path::new(value)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

fn bounded_text(value: &str, max_bytes: usize) -> String {
    let value = value.trim();
    if value.len() <= max_bytes {
        return value.to_string();
    }
    let mut end = max_bytes;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value[..end].to_string()
}

fn input_name(input_path: &str) -> String {
    Path::new(input_path)
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .map(|value| bounded_text(value, MAX_TITLE_BYTES))
        .unwrap_or_else(|| "(no input)".to_string())
}

fn occurrence_key(run_id: &str, step_id: &str, issue_id: &str, index: usize) -> String {
    let digest = Sha256::digest(format!("{run_id}\0{step_id}\0{issue_id}\0{index}").as_bytes());
    format!("occ-{}", hex_prefix(&digest, 24))
}

fn issue_id(project_id: &str, occurrence_key: &str, used: &HashSet<String>) -> String {
    let digest = Sha256::digest(format!("{project_id}\0{occurrence_key}").as_bytes());
    let base = format!("issue-{}", hex_prefix(&digest, 20));
    if !used.contains(&base) {
        return base;
    }
    for suffix in 2..10_000 {
        let candidate = format!("{base}-{suffix}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    format!(
        "issue-{}",
        hex_prefix(&Sha256::digest(now().as_bytes()), 32)
    )
}

fn hex_prefix(bytes: &[u8], characters: usize) -> String {
    let mut output = String::with_capacity(bytes.len().saturating_mul(2));
    for byte in bytes {
        output.push_str(&format!("{byte:02x}"));
    }
    output.truncate(characters.min(output.len()));
    output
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

fn derived_status(occurrences: &[ProjectIssueOccurrence]) -> String {
    let latest = occurrences.last();
    match latest.map(|occurrence| occurrence.annotation_status.as_str()) {
        Some("reject") => "dismissed".to_string(),
        Some("done") => "addressed".to_string(),
        _ if occurrences
            .iter()
            .take(occurrences.len().saturating_sub(1))
            .any(|occurrence| occurrence.annotation_status == "done") =>
        {
            "regressed".to_string()
        }
        _ => "open".to_string(),
    }
}

type SeenOrder = ((Option<chrono::DateTime<chrono::Utc>>, String), String);

/// Oldest review first, by the instant it was made.
fn seen_order(occurrence: &ProjectIssueOccurrence) -> SeenOrder {
    (
        crate::runs::creation_order(&occurrence.observed_at),
        occurrence.key.clone(),
    )
}

fn refresh_issue(issue: &mut ProjectIssue, changed: bool) {
    issue.occurrences.sort_by_cached_key(seen_order);
    if let Some(latest) = issue.occurrences.last() {
        issue.title = latest.title.clone();
        issue.severity = latest.severity.clone();
        issue.section = latest.section.clone();
    }
    if issue.decision_updated.is_empty() {
        issue.status = derived_status(&issue.occurrences);
    }
    if changed {
        issue.updated = now();
    }
}

fn sync_ledger(
    mut ledger: ProjectIssueLedger,
    project_id: &str,
    occurrences: Vec<ProjectIssueOccurrence>,
    mut warnings: Vec<String>,
    unscanned: &Unscanned,
) -> ProjectIssueLedger {
    let mut available = occurrences
        .into_iter()
        .map(|occurrence| (occurrence.key.clone(), occurrence))
        .collect::<HashMap<_, _>>();
    let mut issues = Vec::new();
    for mut issue in ledger.issues.drain(..) {
        let previous = issue.occurrences.clone();
        let mut observed = false;
        issue.occurrences = previous
            .iter()
            .filter_map(|occurrence| match available.remove(&occurrence.key) {
                Some(fresh) => {
                    observed = true;
                    Some(fresh)
                }
                // A run that was not actually re-scanned keeps its last-known
                // occurrences: absence of evidence from an unread run is not a
                // re-scan result.
                None if unscanned.runs.contains(&occurrence.run_id) => Some(occurrence.clone()),
                None => None,
            })
            .collect();
        // A report in Trash can still be restored, so its finding stays active.
        let restorable = issue
            .occurrences
            .iter()
            .any(|occurrence| unscanned.trashed.contains(&occurrence.run_id));
        if issue.occurrences.is_empty() {
            // Every occurrence run is gone (purged or removed from the
            // project). Retain the last-known history instead of silently
            // dropping the user's status, decision, and note.
            issue.occurrences = previous.clone();
        }
        let archived = !observed && !restorable;
        let changed = issue.occurrences != previous || issue.archived != archived;
        issue.archived = archived;
        refresh_issue(&mut issue, changed);
        issues.push(issue);
    }

    let mut pending = available.into_values().collect::<Vec<_>>();
    pending.sort_by_cached_key(seen_order);
    let mut used = issues
        .iter()
        .map(|issue| issue.id.clone())
        .collect::<HashSet<_>>();
    let mut matches = matching::IssueIndex::default();
    if !pending.is_empty() {
        for (index, issue) in issues.iter().enumerate() {
            for item in &issue.occurrences {
                matches.add(item, index);
            }
        }
    }
    for occurrence in pending {
        let existing = matches.assign(&occurrence, issues.len());
        if let Some(index) = existing {
            let issue = &mut issues[index];
            if issue.status == "addressed"
                && !issue.decision_updated.is_empty()
                && reopens(issue, &occurrence)
            {
                issue.status = "regressed".into();
            }
            issues[index].occurrences.push(occurrence);
            // A fresh observation reactivates an archived issue.
            issues[index].archived = false;
            refresh_issue(&mut issues[index], true);
            continue;
        }
        let id = issue_id(project_id, &occurrence.key, &used);
        used.insert(id.clone());
        let created = occurrence.observed_at.clone();
        let mut issue = ProjectIssue {
            id,
            title: occurrence.title.clone(),
            severity: occurrence.severity.clone(),
            section: occurrence.section.clone(),
            status: "open".to_string(),
            note: String::new(),
            created: created.clone(),
            updated: created,
            decision_updated: String::new(),
            archived: false,
            occurrences: vec![occurrence],
        };
        refresh_issue(&mut issue, false);
        issues.push(issue);
    }
    drop(matches);
    limits::fit_within_limits(&mut issues, &mut warnings);
    issues.sort_by_cached_key(|issue| {
        (
            std::cmp::Reverse(
                issue
                    .occurrences
                    .last()
                    .map(|occurrence| crate::runs::creation_order(&occurrence.observed_at)),
            ),
            issue.title.clone(),
        )
    });
    ledger.project_id = project_id.to_string();
    ledger.schema_version = LEDGER_SCHEMA_VERSION;
    ledger.updated = now();
    ledger.issues = issues;
    ledger.warnings = warnings;
    ledger
}

/// Only a genuinely later review of other document content can reopen a
/// completed revision. Importing an old report, re-reading the same run, or
/// re-running a review of the same document cannot. Without a known hash on
/// either side, the time rule alone decides.
fn reopens(issue: &ProjectIssue, occurrence: &ProjectIssueOccurrence) -> bool {
    let later = chrono::DateTime::parse_from_rfc3339(&occurrence.observed_at)
        .ok()
        .zip(chrono::DateTime::parse_from_rfc3339(&issue.decision_updated).ok())
        .is_some_and(|(review, decision)| review > decision);
    let same_document = !occurrence.document_hash.is_empty()
        && issue
            .occurrences
            .iter()
            .any(|seen| seen.document_hash == occurrence.document_hash);
    later && !same_document
}

fn push_warning(warnings: &mut Vec<String>, warning: String) {
    if warnings.len() < MAX_WARNINGS {
        warnings.push(bounded_text(&warning, MAX_WARNING_BYTES));
    }
}

fn sync_project_issue_ledger_in(
    projects_dir: &Path,
    project_id: &str,
) -> Result<ProjectIssueLedger, String> {
    let snapshot = super::load_project_from(projects_dir, project_id)?;
    let (occurrences, warnings, unscanned) = scan_project(&snapshot);
    let _lock = super::lock_projects(projects_dir)?;
    let current = super::load_project_from(projects_dir, project_id)?;
    if current.run_ids != snapshot.run_ids {
        return Err(
            "Project runs changed while the issue ledger was refreshing; retry.".to_string(),
        );
    }
    let current = load_ledger_from(projects_dir, project_id)?;
    let mut separated = current.clone();
    let split = separate::separate_counted_findings(&mut separated, separate::finished_at);
    let ledger = sync_ledger(separated, project_id, occurrences, warnings, &unscanned);
    // Opening project home refreshes every linked collection; only a real
    // change is worth a rewrite and fsync.
    if !ledger_changed(projects_dir, &current, &ledger) {
        return Ok(current);
    }
    separate::save(projects_dir, &ledger, split)?;
    Ok(ledger)
}

fn ledger_changed(
    projects_dir: &Path,
    current: &ProjectIssueLedger,
    next: &ProjectIssueLedger,
) -> bool {
    current.schema_version != next.schema_version
        || current.counters_separated != next.counters_separated
        || current.issues != next.issues
        || current.warnings != next.warnings
        || !ledger_path(projects_dir, &next.project_id).is_ok_and(|path| path.exists())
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

fn update_project_issue_in(
    dir: &Path,
    project_id: &str,
    issue_id: &str,
    status: String,
    note: String,
    expected_updated: Option<String>,
) -> Result<ProjectIssueLedger, String> {
    let _lock = super::lock_projects(dir)?;
    let _ = super::load_project_from(dir, project_id)?;
    if note.len() > MAX_NOTE_BYTES {
        return Err(format!(
            "Project issue note cannot exceed {MAX_NOTE_BYTES} bytes"
        ));
    }
    let mut ledger = load_ledger_from(dir, project_id)?;
    let issue = ledger
        .issues
        .iter_mut()
        .find(|issue| issue.id == issue_id)
        .ok_or("Project issue no longer exists")?;
    ensure_unchanged(issue, expected_updated.as_deref())?;
    issue.note = note.trim().to_string();
    if status == "automatic" {
        issue.decision_updated.clear();
        issue.status = derived_status(&issue.occurrences);
    } else if valid_status(&status) {
        issue.status = status;
        issue.decision_updated = now();
    } else {
        return Err("Invalid project issue status".to_string());
    }
    issue.updated = now();
    ledger.updated = issue.updated.clone();
    write_ledger_to(dir, &ledger)?;
    Ok(ledger)
}

/// A caller that read the issue passes its `updated` token, so a decision or
/// note saved elsewhere since then is never overwritten.
fn ensure_unchanged(issue: &ProjectIssue, expected_updated: Option<&str>) -> Result<(), String> {
    if expected_updated.is_some_and(|previous| previous != issue.updated) {
        return Err(
            "This finding changed elsewhere. Reload reviews before editing it again.".into(),
        );
    }
    Ok(())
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

fn merge_project_issues_in(
    dir: &Path,
    project_id: &str,
    source_issue_id: &str,
    target_issue_id: &str,
    [expected_source, expected_target]: [Option<String>; 2],
) -> Result<ProjectIssueLedger, String> {
    if source_issue_id == target_issue_id {
        return Err("Choose two different project issues to combine".to_string());
    }
    let _lock = super::lock_projects(dir)?;
    let _ = super::load_project_from(dir, project_id)?;
    let mut ledger = load_ledger_from(dir, project_id)?;
    // First, so the next refresh cannot take this merge for a mixed entry.
    let split = separate::separate_counted_findings(&mut ledger, separate::finished_at);
    let source_index = ledger
        .issues
        .iter()
        .position(|issue| issue.id == source_issue_id)
        .ok_or("Source project issue no longer exists")?;
    let source = ledger.issues.remove(source_index);
    ensure_unchanged(&source, expected_source.as_deref())?;
    let target = ledger
        .issues
        .iter_mut()
        .find(|issue| issue.id == target_issue_id)
        .ok_or("Target project issue no longer exists")?;
    ensure_unchanged(target, expected_target.as_deref())?;
    let mut keys = target
        .occurrences
        .iter()
        .map(|occurrence| occurrence.key.clone())
        .collect::<HashSet<_>>();
    target.occurrences.extend(
        source
            .occurrences
            .into_iter()
            .filter(|occurrence| keys.insert(occurrence.key.clone())),
    );
    if target.note.is_empty() {
        target.note = source.note;
    } else if !source.note.is_empty() && target.note != source.note {
        let combined = format!("{}\n\n{MERGED_NOTE}{}", target.note, source.note);
        if combined.len() > MAX_NOTE_BYTES {
            return Err(format!(
                "The combined note exceeds {MAX_NOTE_BYTES} bytes. Shorten the notes before combining these findings."
            ));
        }
        target.note = combined;
    }
    if target.decision_updated.is_empty() && !source.decision_updated.is_empty() {
        target.status = source.status;
        target.decision_updated = source.decision_updated;
    }
    refresh_issue(target, true);
    ledger.updated = now();
    separate::save(dir, &ledger, split)?;
    Ok(ledger)
}

#[cfg(test)]
mod tests;
