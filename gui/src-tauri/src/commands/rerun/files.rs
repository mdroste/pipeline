//! Bounded retained-context and report reads for rerun and comparison.

use super::super::MAX_RUN_CONTEXT_SIZE;
use crate::models::PipelineReport;
use std::io::Read;

pub(in crate::commands) fn read_run_file(run_id: &str, rel: &str) -> Result<String, String> {
    crate::runs::validate_run_id(run_id)?;
    read_run_file_in(&crate::runs::runs_dir()?.join(run_id), rel)
}

pub(in crate::commands) fn read_run_file_in(
    run_dir: &std::path::Path,
    rel: &str,
) -> Result<String, String> {
    if rel.is_empty()
        || std::path::Path::new(rel).is_absolute()
        || rel.split(['/', '\\']).any(|part| part == "..")
    {
        return Err("Invalid run-relative path".to_string());
    }
    let run_dir = run_dir
        .canonicalize()
        .map_err(|_| "Run not found".to_string())?;
    let limit = if rel == "report.json" {
        crate::runs::MAX_REPORT_BYTES as u64
    } else {
        MAX_RUN_CONTEXT_SIZE
    };
    let oversized = || {
        format!(
            "{rel} exceeds the {} MB run-context safety limit",
            limit >> 20
        )
    };
    // A finished run may keep this file compressed.
    if let Some(stored @ crate::runs::StoredFile::Gzip(_)) =
        crate::runs::locate_run_file(&run_dir, rel)
    {
        if stored.logical_len()?.is_some_and(|len| len > limit) {
            return Err(oversized());
        }
        let (bytes, more) = stored
            .read_at_most(limit as usize)
            .map_err(|e| format!("Cannot read {rel} from run: {e}"))?;
        if more {
            return Err(oversized());
        }
        return String::from_utf8(bytes).map_err(|e| format!("{rel} is not valid UTF-8: {e}"));
    }
    let path = run_dir
        .join(rel)
        .canonicalize()
        .map_err(|e| format!("Cannot resolve {rel} from run: {e}"))?;
    if !path.starts_with(&run_dir) {
        return Err("Run-relative path resolves outside the run directory".to_string());
    }
    let file = crate::safety::open_regular_file(&path)
        .map_err(|e| format!("Cannot read {rel} from run: {e}"))?;
    let mut bytes = Vec::with_capacity(64 * 1024);
    if file
        .metadata()
        .map_err(|error| format!("Cannot inspect {rel}: {error}"))?
        .len()
        > limit
    {
        return Err(oversized());
    }
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Cannot read {rel} from run: {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(oversized());
    }
    String::from_utf8(bytes).map_err(|e| format!("{rel} is not valid UTF-8: {e}"))
}

/// Check a recorded text artifact when the parent manifest supplies its
/// identity. Early and recovered runs may have only the bounded file itself.
pub(super) fn read_captured_text(
    parent_dir: &std::path::Path,
    parent: &crate::runs::RunManifest,
    rel: &str,
) -> Result<String, String> {
    use sha2::{Digest, Sha256};
    let text = read_run_file_in(parent_dir, rel)?;
    if let Some(entry) = parent.artifacts.iter().find(|e| e.rel_path == rel) {
        let digest = format!("{:x}", Sha256::digest(text.as_bytes()));
        if entry.bytes != text.len() as u64
            || (!entry.sha256.is_empty() && entry.sha256 != digest[..16])
        {
            return Err(format!(
                "Captured artifact '{rel}' differs from its saved size or checksum."
            ));
        }
    }
    Ok(text)
}

/// The report a re-run starts from. Only a run with no report predates re-run
/// support: a report that exists keeps its real read error, and one that
/// recovery could not build reports why.
pub(super) fn read_parent_report(
    run_dir: &std::path::Path,
    recovery_error: Option<String>,
) -> Result<String, String> {
    read_run_file_in(run_dir, "report.json").map_err(|error| {
        if run_dir.join("report.json").exists() {
            return error;
        }
        recovery_error.unwrap_or_else(|| {
            "This run predates re-run support (no report.json). Re-run is only available for runs created after upgrading.".to_string()
        })
    })
}

pub(in crate::commands) fn load_run_report(run_id: &str) -> Result<PipelineReport, String> {
    crate::runs::validate_run_id(run_id)?;
    load_run_report_in(&crate::runs::runs_dir()?.join(run_id))
}

/// A run saved before edits were a product still holds their records.
pub(in crate::commands) fn ensure_edits(report: &mut PipelineReport, run_dir: &std::path::Path) {
    if report.products.edits.is_none() {
        report.products.edits = crate::pipeline::editorial::product::from_outputs(
            &report.step_outputs,
            &report.orientation,
            || read_run_file_in(run_dir, "context/document.md").ok(),
        );
    }
}

pub(in crate::commands) fn load_run_report_in(
    run_dir: &std::path::Path,
) -> Result<PipelineReport, String> {
    let json = read_run_file_in(run_dir, "report.json")
        .map_err(|_| "This run predates comparison support (no report.json).".to_string())?;
    let mut report: PipelineReport =
        serde_json::from_str(&json).map_err(|e| format!("Invalid report.json: {e}"))?;
    crate::findings::ensure_legacy_products(&mut report);
    ensure_edits(&mut report, run_dir);
    refresh_planning_notices(&mut report.quality.limitations);
    Ok(report)
}

/// Show current wording for Pipeline's own notices without rewriting saved reports.
fn refresh_planning_notices(limitations: &mut [String]) {
    use crate::pipeline::orient::{INDEXED_ORIENTATION_NOTICE, ORIENTATION_EXCERPTS_NOTICE};
    use std::sync::LazyLock;

    static BYTE_NOTICE: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"^Orientation used [0-9]+ of [0-9]+ extracted bytes; [0-9]+ bytes were outside the deterministic routing sample\.$")
            .expect("valid legacy planning notice")
    });
    for notice in limitations {
        let replacement = match notice.as_str() {
            "Orientation used excerpts to plan the review because the full document text exceeded this step’s length limit." => ORIENTATION_EXCERPTS_NOTICE,
            "Orientation indexed the whole document and read selected passages in detail to plan the review." => INDEXED_ORIENTATION_NOTICE,
            text if BYTE_NOTICE.is_match(text) => ORIENTATION_EXCERPTS_NOTICE,
            _ => continue,
        };
        *notice = replacement.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_reports_explain_planning_without_changing_other_limitations() {
        let run = tempfile::tempdir().unwrap();
        let path = run.path().join("report.json");
        let saved = serde_json::json!({"quality": {"limitations": [
            "Orientation used 183774 of 300786 extracted bytes; 117012 bytes were outside the deterministic routing sample.",
            "Page 4 was unreadable."
        ]}}).to_string();
        std::fs::write(&path, &saved).unwrap();

        let report = load_run_report_in(run.path()).unwrap();
        assert_eq!(
            report.quality.limitations,
            [
                crate::pipeline::orient::ORIENTATION_EXCERPTS_NOTICE,
                "Page 4 was unreadable.",
            ]
        );
        assert_eq!(std::fs::read_to_string(path).unwrap(), saved);
    }

    #[test]
    fn a_prose_edit_saved_before_edit_lists_opens_with_one() {
        let run = tempfile::tempdir().unwrap();
        std::fs::create_dir(run.path().join("context")).unwrap();
        std::fs::write(
            run.path().join("context/document.md"),
            "<!-- PAGE 1 -->\nTitle.\n\n<!-- PAGE 2 -->\nImportantly, wages may rise.\n",
        )
        .unwrap();
        let coverage =
            serde_json::json!({"reviewed": ["Results"], "limitations": [], "incomplete": false});
        // As version 1.8.2 saved them: no titles, and the editors' text had a
        // preamble, so its fingerprint is not the saved document's.
        let candidates = serde_json::json!({
            "stage": "consolidated-v1", "source_hash": "with-preamble", "coverage": coverage,
            "unresolved": [], "edits": [{
                "id": "declaude_editor:1", "location": "Results, p. 7",
                "anchor": {"original": "Importantly, wages may rise.", "prefix": "", "suffix": ""},
                "replacement": "Wages may rise.", "operation": "replace", "reason": "Filler.",
                "priority": "recommended", "meaning": [], "referee_ids": [], "source_ids": [],
                "requires": [], "deletion_basis": "not_deletion", "retained_at": []
            }]
        });
        let verification = serde_json::json!({
            "stage": "verified-v1", "source_hash": "with-preamble", "coverage": coverage,
            "unresolved": [], "decisions": [{
                "candidate_id": "declaude_editor:1", "decision": "accept", "reason": "Same claim.",
                "meaning": [], "interaction_check": "Independent."
            }]
        });
        let step = |id: &str, record: &serde_json::Value| {
            serde_json::json!({
                "step_id": id, "step_label": id, "phase": "sequential", "agent": "codex",
                "raw_text": record.to_string(), "structured_json": true
            })
        };
        let saved = serde_json::json!({
            "products": {"schema_version": 2, "primary_step_id": "declaude_report"},
            "step_outputs": [
                step("declaude_editor", &candidates),
                step("declaude_report", &verification)
            ]
        })
        .to_string();
        let path = run.path().join("report.json");
        std::fs::write(&path, &saved).unwrap();

        let report = load_run_report_in(run.path()).unwrap();
        let edits = report.products.edits.unwrap();
        assert_eq!(edits.edits.len(), 1);
        assert_eq!(edits.edits[0].replacement, "Wages may rise.");
        // The page is where the passage is, not where the editor said.
        assert_eq!(edits.edits[0].page, Some(2));
        assert_eq!(std::fs::read_to_string(path).unwrap(), saved);
    }

    #[test]
    fn a_parent_report_read_failure_keeps_its_real_error() {
        let run = tempfile::tempdir().unwrap();
        let report = run.path().join("report.json");
        std::fs::File::create(&report)
            .unwrap()
            .set_len(crate::runs::MAX_REPORT_BYTES as u64 + 1)
            .unwrap();
        let error = read_parent_report(run.path(), None).unwrap_err();
        assert!(error.contains("safety limit"), "{error}");

        std::fs::write(&report, [0xff, 0xfe]).unwrap();
        let error = read_parent_report(run.path(), None).unwrap_err();
        assert!(error.contains("not valid UTF-8"), "{error}");
    }

    #[test]
    fn a_run_report_is_read_only_by_a_valid_run_id() {
        for run_id in [
            "../trash/runs/x",
            r"..\trash\runs\x",
            r"C:\Users\x\other",
            "",
        ] {
            assert_eq!(
                load_run_report(run_id).unwrap_err(),
                "Invalid run id",
                "{run_id}"
            );
        }
    }

    #[test]
    fn a_missing_parent_report_says_why_it_is_missing() {
        let run = tempfile::tempdir().unwrap();
        let error = read_parent_report(run.path(), None).unwrap_err();
        assert!(error.contains("predates re-run support"), "{error}");
        let error = read_parent_report(run.path(), Some("No document".into())).unwrap_err();
        assert_eq!(error, "No document");
    }
}
