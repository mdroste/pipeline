//! Reads the issues of a collection's finished reviews from their saved reports.
use super::sync::push_warning;
use super::{
    now, report_cache, validate_evidence, ProjectIssueEvidence, ProjectIssueOccurrence,
    MAX_BODY_BYTES, MAX_EVIDENCE_PER_ISSUE, MAX_ISSUES_PER_RUN, MAX_LEDGER_OCCURRENCES,
    MAX_NOTE_BYTES, MAX_REFERENCE_BYTES, MAX_REPORT_BYTES, MAX_SCANNED_RUNS, MAX_SECTION_BYTES,
    MAX_TITLE_BYTES,
};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Component, Path};

pub(super) fn read_run_report(run_id: &str) -> Result<crate::models::PipelineReport, String> {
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
pub(super) struct Unscanned {
    /// Purged, unreadable, in Trash, or beyond the scan caps.
    pub(super) runs: HashSet<String>,
    /// The ones in Trash. They can be restored, so their issues stay active.
    pub(super) trashed: HashSet<String>,
}

pub(super) fn scan_project(
    project: &super::super::Project,
) -> (Vec<ProjectIssueOccurrence>, Vec<String>, Unscanned) {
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

pub(super) fn extract_occurrences(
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

pub(super) fn safe_artifact_path(value: &str) -> bool {
    !value.is_empty()
        && !value.starts_with('/')
        && !value.contains('\\')
        && !value.contains(':')
        && Path::new(value)
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
}

pub(super) fn bounded_text(value: &str, max_bytes: usize) -> String {
    let value = value.trim();
    if value.len() <= max_bytes {
        return value.to_string();
    }
    value[..value.floor_char_boundary(max_bytes)].to_string()
}

pub(super) fn input_name(input_path: &str) -> String {
    Path::new(input_path)
        .file_name()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .map(|value| bounded_text(value, MAX_TITLE_BYTES))
        .unwrap_or_else(|| "(no input)".to_string())
}

fn occurrence_key(run_id: &str, step_id: &str, issue_id: &str, index: usize) -> String {
    let hash = crate::sha256::hex(format!("{run_id}\0{step_id}\0{issue_id}\0{index}"));
    format!("occ-{}", &hash[..24])
}

pub(super) fn issue_id(project_id: &str, occurrence_key: &str, used: &HashSet<String>) -> String {
    let hash = crate::sha256::hex(format!("{project_id}\0{occurrence_key}"));
    let base = format!("issue-{}", &hash[..20]);
    if !used.contains(&base) {
        return base;
    }
    for suffix in 2..10_000 {
        let candidate = format!("{base}-{suffix}");
        if !used.contains(&candidate) {
            return candidate;
        }
    }
    format!("issue-{}", &crate::sha256::hex(now())[..32])
}
