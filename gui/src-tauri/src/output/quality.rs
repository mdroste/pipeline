//! Whether a review read the whole paper and finished every step, and the notes
//! that say so in its report.

use crate::document_bundle::DocumentBundle;
use crate::models::{ExtractionResult, ReportQuality, RunProducts, StepFailure, StepOutput};
use crate::pipeline::orient::{
    OrientationSample, INDEXED_ORIENTATION_NOTICE, ORIENTATION_EXCERPTS_NOTICE,
};
use crate::pipeline_config::PipelineConfig;
use std::collections::BTreeSet;

/// How two notes from reading a PDF start. Neither limits what a review covers:
/// a blank page has nothing to lose, and withheld image text leaves a figure as
/// complete as any chart, whose text is never recognized.
pub(crate) const BLANK_PAGES_NOTE: &str = "Blank pages with nothing to read: ";
pub(crate) const WITHHELD_IMAGE_TEXT_NOTE: &str = "Image text withheld as unverified";
/// How the note that names the file a LaTeX review read starts. Every LaTeX
/// review carries it, so it says what was read and never that something was lost.
pub(crate) const MAIN_TEX_FILE_NOTE: &str = "Main TeX file: ";

/// Whether a note says how the document was read, not that part of it was lost.
/// INFORMATIONAL_EXTRACTION_NOTES in reportPresentation.ts must list the same
/// openings.
pub(crate) fn is_informational_extraction_note(note: &str) -> bool {
    [
        BLANK_PAGES_NOTE,
        WITHHELD_IMAGE_TEXT_NOTE,
        MAIN_TEX_FILE_NOTE,
    ]
    .iter()
    .any(|start| note.starts_with(start))
}

/// The researcher-facing name of a stored run status. `degraded` stays the
/// stored value, but it also covers a single misquotation or a retry that
/// succeeded, so only a problem with the reading of the document is announced
/// as a limitation. reportStatusDisplay in reportPresentation.ts must agree.
pub fn status_label(quality: &ReportQuality, status: &str) -> String {
    match status {
        "done" => "Completed".to_string(),
        "degraded" if coverage_limited(quality) => "Completed with limitations".to_string(),
        "degraded" => "Completed".to_string(),
        other => crate::output::capitalize(other),
    }
}

/// What a reader should check in a report with a `degraded` status, if anything.
pub fn status_notes(quality: &ReportQuality, status: &str) -> Vec<String> {
    if status != "degraded" {
        return Vec::new();
    }
    let mut notes = Vec::new();
    if reading_limited(quality) {
        notes.push("Part of the document may be incomplete.".to_string());
    }
    if !quality.coverage_notes.is_empty() {
        notes.push("Some files or items were not read.".to_string());
    }
    let quotes = quality.partially_verified_evidence + quality.unverified_evidence;
    if quotes > 0 {
        notes.push(if quotes == 1 {
            "1 quote needs checking.".to_string()
        } else {
            format!("{quotes} quotes need checking.")
        });
    }
    if quality.manual_review_items > 0 {
        notes.push(if quality.manual_review_items == 1 {
            "1 comment needs manual review.".to_string()
        } else {
            format!(
                "{} comments need manual review.",
                quality.manual_review_items
            )
        });
    }
    notes
}

/// Whether automations may rely on this review. A misquotation is flagged on its
/// own comment and a retry that succeeded changes nothing, so neither sends an
/// automation back for another paid pass. A reading problem, or a comment left
/// for a person, still does.
pub fn review_is_complete(quality: &ReportQuality) -> bool {
    match quality.status.as_str() {
        "done" => true,
        "degraded" => !coverage_limited(quality) && quality.manual_review_items == 0,
        _ => false,
    }
}

fn reading_limited(quality: &ReportQuality) -> bool {
    quality
        .extraction_notes
        .iter()
        .any(|note| !is_informational_extraction_note(note))
}

fn coverage_limited(quality: &ReportQuality) -> bool {
    reading_limited(quality) || !quality.coverage_notes.is_empty()
}

/// Build the provider-independent report quality ledger from durable inputs.
pub fn build_report_quality(
    extraction: &ExtractionResult,
    bundle: Option<&DocumentBundle>,
    orientation_sample: &OrientationSample,
    config: &PipelineConfig,
    outputs: &[StepOutput],
    failures: &[StepFailure],
    products: &RunProducts,
) -> ReportQuality {
    let completed_steps = unique_sorted(
        outputs
            .iter()
            .filter(|output| !output.skipped && !output.raw_text.trim().is_empty())
            .map(|output| output.step_id.clone()),
    );
    let skipped_steps = unique_sorted(
        outputs
            .iter()
            .filter(|output| output.skipped)
            .map(|output| output.step_id.clone()),
    );
    let failed_steps = unique_sorted(failures.iter().map(|failure| failure.step_id.clone()));
    let requested_capabilities = unique_sorted(
        config
            .steps
            .iter()
            .filter(|step| step.enabled)
            .flat_map(|step| step.tools.iter().cloned()),
    );

    let mut observed = BTreeSet::new();
    let mut providers = BTreeSet::new();
    let mut schema_retry_events = 0u32;
    for output in outputs.iter().filter(|output| !output.skipped) {
        if output.tool_calls.text_file > 0 {
            observed.insert("Read".to_string());
        }
        if output.tool_calls.image > 0 {
            observed.insert("Image".to_string());
        }
        if output.tool_calls.web > 0 {
            observed.insert("WebSearch".to_string());
        }
        if output.tool_calls.shell_or_other > 0 {
            observed.insert("Other".to_string());
        }
        if output.tool_calls.unknown > 0 {
            observed.insert("Unknown".to_string());
        }
        if !output.provider.trim().is_empty() {
            providers.insert(output.provider.clone());
        }
        // attempt_count sums every provider call of the step (agents, merge,
        // fan-out units); only per-call retries are schema retries.
        let retries = if output.calls.is_empty() {
            output.attempt_count.saturating_sub(1)
        } else {
            output.calls.iter().fold(0u32, |total, call| {
                total.saturating_add(call.attempt_count.saturating_sub(1))
            })
        };
        schema_retry_events = schema_retry_events.saturating_add(retries);
    }

    let mut verified_evidence = 0u32;
    let mut partially_verified_evidence = 0u32;
    let mut unverified_evidence = 0u32;
    let mut not_checkable_evidence = 0u32;
    if let Some(findings) = products.findings.as_ref() {
        for evidence in findings
            .findings
            .iter()
            .flat_map(|finding| finding.evidence.iter())
        {
            match evidence.verification_status.as_str() {
                "verified" | "verified_with_normalization" => {
                    verified_evidence = verified_evidence.saturating_add(1)
                }
                "partially_verified" | "partial" => {
                    partially_verified_evidence = partially_verified_evidence.saturating_add(1)
                }
                "not_checkable" => {
                    not_checkable_evidence = not_checkable_evidence.saturating_add(1)
                }
                _ => unverified_evidence = unverified_evidence.saturating_add(1),
            }
        }
    }
    let manual_review_items = products
        .validation_dispositions
        .iter()
        .filter(|entry| {
            matches!(
                entry.disposition.as_str(),
                "unverified_missing_evidence" | "deferred_manual_review"
            )
        })
        .count() as u32;

    let mut extraction_notes = extraction.quality_notes.clone();
    if let Some(bundle) = bundle {
        // Extraction-scoped bundle notes restate `extraction.quality_notes`;
        // leaving them unprefixed lets the dedup below remove the copies.
        extraction_notes.extend(bundle.quality.iter().map(|note| {
            if note.scope.trim().is_empty() || note.scope == "extraction" {
                note.message.clone()
            } else {
                format!("{}: {}", note.scope, note.message)
            }
        }));
    }
    extraction_notes.sort();
    extraction_notes.dedup();

    let coverage_notes = unique_sorted(
        outputs
            .iter()
            .filter_map(|output| output.coverage_note.clone()),
    );
    let mut limitations = Vec::new();
    if orientation_sample.omitted_bytes > 0 {
        limitations.push(ORIENTATION_EXCERPTS_NOTICE.to_string());
    }
    for note in &extraction_notes {
        limitations.push(format!("Extraction: {note}"));
    }
    limitations.extend(coverage_notes.iter().cloned());
    if !failed_steps.is_empty() {
        limitations.push(format!(
            "Failed or dependency-blocked steps: {}.",
            failed_steps.join(", ")
        ));
    }
    if !skipped_steps.is_empty() {
        limitations.push(format!(
            "Conditionally skipped steps: {}.",
            skipped_steps.join(", ")
        ));
    }
    if schema_retry_events > 0 {
        limitations.push(format!(
            "Provider responses required {schema_retry_events} additional attempt(s)."
        ));
    }
    if partially_verified_evidence > 0 || unverified_evidence > 0 {
        limitations.push(format!(
            "Evidence requiring caution: {partially_verified_evidence} partially verified and {unverified_evidence} unverified item(s)."
        ));
    }
    if not_checkable_evidence > 0 {
        limitations.push(if not_checkable_evidence == 1 {
            "Pipeline could not automatically check 1 citation.".to_string()
        } else {
            format!("Pipeline could not automatically check {not_checkable_evidence} citations.")
        });
    }
    if manual_review_items > 0 {
        limitations.push(format!(
            "{manual_review_items} finding(s) were deferred for manual review or lacked verifiable evidence."
        ));
    }

    let status = if failures.is_empty() {
        if extraction_notes
            .iter()
            .all(|note| is_informational_extraction_note(note))
            && coverage_notes.is_empty()
            && schema_retry_events == 0
            && partially_verified_evidence == 0
            && unverified_evidence == 0
            && manual_review_items == 0
        {
            "done"
        } else {
            "degraded"
        }
    } else if completed_steps.is_empty() {
        "failed"
    } else {
        "partial"
    }
    .to_string();

    let reproducibility_hash = reproducibility_hash(
        &extraction.paper_hash,
        config,
        orientation_sample,
        outputs,
        products,
    );
    ReportQuality {
        schema_version: 1,
        status,
        extraction_method: extraction.method.clone(),
        input_bytes: extraction.text.len() as u64,
        orientation_included_bytes: orientation_sample.included_bytes as u64,
        orientation_omitted_bytes: orientation_sample.omitted_bytes as u64,
        recovered_pages: bundle.map_or(0, |value| value.pages.len() as u32),
        recovered_blocks: bundle.map_or(0, |value| value.nodes.len() as u32),
        recovered_assets: bundle.map_or(0, |value| value.assets.len() as u32),
        extraction_notes,
        coverage_notes,
        completed_steps,
        failed_steps,
        skipped_steps,
        requested_capabilities,
        observed_capabilities: observed.into_iter().collect(),
        external_providers: providers.into_iter().collect(),
        schema_retry_events,
        verified_evidence,
        partially_verified_evidence,
        unverified_evidence,
        not_checkable_evidence,
        manual_review_items,
        limitations,
        reproducibility_hash,
    }
}

pub(crate) fn describe_orientation(quality: &mut ReportQuality, orientation: &serde_json::Value) {
    if orientation["orientation_indexed"].as_bool() == Some(true) {
        if let Some(notice) = quality
            .limitations
            .iter_mut()
            .find(|notice| notice.as_str() == ORIENTATION_EXCERPTS_NOTICE)
        {
            *notice = INDEXED_ORIENTATION_NOTICE.to_string();
        }
    }
    if orientation["orientation_follow_up_incomplete"].as_bool() == Some(true) {
        quality.limitations.push("Pipeline could not finish the additional document reading. It used the initial review plan.".into());
    }
}

fn unique_sorted(values: impl Iterator<Item = String>) -> Vec<String> {
    values.collect::<BTreeSet<_>>().into_iter().collect()
}

fn reproducibility_hash(
    paper_hash: &str,
    config: &PipelineConfig,
    sample: &OrientationSample,
    outputs: &[StepOutput],
    products: &RunProducts,
) -> String {
    let payload = serde_json::json!({
        "paper_hash": paper_hash,
        "workflow": config,
        "orientation_ranges": sample.ranges,
        "outputs": outputs,
        "products": products,
    });
    let bytes = serde_json::to_vec(&payload).unwrap_or_default();
    crate::sha256::hex(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quality_is_deterministic_and_exposes_unverified_evidence() {
        let extraction = ExtractionResult {
            text: "input".into(),
            method: "test".into(),
            source_path: "input.md".into(),
            paper_hash: "abc".into(),
            quality_notes: Vec::new(),
        };
        let sample = crate::pipeline::orient::orientation_sample(&extraction.text);
        let products = RunProducts {
            schema_version: 2,
            primary_step_id: "review".into(),
            findings: Some(crate::models::FindingSet {
                findings: vec![crate::models::Finding {
                    evidence: vec![crate::models::FindingEvidence {
                        verification_status: "unverified".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }),
            validation_dispositions: Vec::new(),
            named: Vec::new(),
            ..Default::default()
        };
        let config = crate::pipeline_config::workflow_template().unwrap().config;
        let first = build_report_quality(&extraction, None, &sample, &config, &[], &[], &products);
        let second = build_report_quality(&extraction, None, &sample, &config, &[], &[], &products);
        assert_eq!(first, second);
        assert_eq!(first.status, "degraded");
        assert_eq!(first.unverified_evidence, 1);
    }

    #[test]
    fn not_checkable_evidence_is_reported_without_degrading_the_run() {
        let extraction = ExtractionResult {
            text: "input".into(),
            method: "test".into(),
            source_path: "input.md".into(),
            paper_hash: "abc".into(),
            quality_notes: Vec::new(),
        };
        let sample = crate::pipeline::orient::orientation_sample(&extraction.text);
        let products = |statuses: &[&str]| RunProducts {
            schema_version: 2,
            primary_step_id: "review".into(),
            findings: Some(crate::models::FindingSet {
                findings: vec![crate::models::Finding {
                    evidence: statuses
                        .iter()
                        .map(|status| crate::models::FindingEvidence {
                            verification_status: (*status).into(),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                }],
                ..Default::default()
            }),
            validation_dispositions: Vec::new(),
            named: Vec::new(),
            ..Default::default()
        };
        let config = crate::pipeline_config::workflow_template().unwrap().config;
        let quality = |statuses: &[&str]| {
            build_report_quality(
                &extraction,
                None,
                &sample,
                &config,
                &[],
                &[],
                &products(statuses),
            )
        };

        let checked = quality(&["verified", "not_checkable", "not_checkable"]);
        assert_eq!(checked.status, "done");
        assert_eq!(checked.not_checkable_evidence, 2);
        assert_eq!(checked.unverified_evidence, 0);
        assert!(checked
            .limitations
            .contains(&"Pipeline could not automatically check 2 citations.".to_string()));

        // A missing quote and a wrong page are still real evidence problems.
        for status in ["not_found", "partially_verified"] {
            assert_eq!(quality(&["not_checkable", status]).status, "degraded");
        }
    }

    #[test]
    fn extraction_notes_mirrored_by_the_bundle_are_reported_once() {
        let note = "Page 45: recovered incomplete layout recognition.";
        let extraction = ExtractionResult {
            text: "input".into(),
            method: "test".into(),
            source_path: "input.md".into(),
            paper_hash: "abc".into(),
            quality_notes: vec![note.into()],
        };
        let run = tempfile::tempdir().unwrap();
        let bundle = crate::document_bundle::build(&extraction, run.path())
            .unwrap()
            .bundle;
        let sample = crate::pipeline::orient::orientation_sample(&extraction.text);
        let products = RunProducts {
            schema_version: 2,
            primary_step_id: "review".into(),
            findings: None,
            validation_dispositions: Vec::new(),
            named: Vec::new(),
            ..Default::default()
        };
        let config = crate::pipeline_config::workflow_template().unwrap().config;
        let quality = build_report_quality(
            &extraction,
            Some(&bundle),
            &sample,
            &config,
            &[],
            &[],
            &products,
        );
        assert_eq!(quality.extraction_notes, vec![note.to_string()]);
        assert_eq!(
            quality
                .limitations
                .iter()
                .filter(|limitation| limitation.contains(note))
                .count(),
            1
        );
    }

    #[test]
    fn multi_call_steps_count_retries_per_call_not_per_step() {
        let extraction = ExtractionResult {
            text: "input".into(),
            method: "test".into(),
            source_path: "input.md".into(),
            paper_hash: "abc".into(),
            quality_notes: Vec::new(),
        };
        let sample = crate::pipeline::orient::orientation_sample(&extraction.text);
        let products = RunProducts {
            schema_version: 2,
            primary_step_id: "review".into(),
            findings: None,
            validation_dispositions: Vec::new(),
            named: Vec::new(),
            ..Default::default()
        };
        let config = crate::pipeline_config::workflow_template().unwrap().config;
        let call = |attempt_count: u32| crate::models::StepCallRecord {
            attempt_count,
            ..Default::default()
        };
        let first_try = StepOutput {
            step_id: "review".into(),
            raw_text: "merged".into(),
            attempt_count: 3,
            calls: vec![call(1), call(1), call(1)],
            ..Default::default()
        };
        let quality = build_report_quality(
            &extraction,
            None,
            &sample,
            &config,
            &[first_try],
            &[],
            &products,
        );
        assert_eq!(quality.schema_retry_events, 0);
        assert_eq!(quality.status, "done");
        let retried = StepOutput {
            step_id: "review".into(),
            raw_text: "merged".into(),
            attempt_count: 4,
            calls: vec![call(2), call(1), call(1)],
            ..Default::default()
        };
        let quality = build_report_quality(
            &extraction,
            None,
            &sample,
            &config,
            &[retried],
            &[],
            &products,
        );
        assert_eq!(quality.schema_retry_events, 1);
    }

    #[test]
    fn withheld_image_text_is_listed_without_degrading_the_run() {
        let note = "Image text withheld as unverified: 2 image region(s) on page(s) 74 returned the kind of data the recognizer makes up for plots.";
        let quality = |notes: &[&str]| {
            let extraction = ExtractionResult {
                text: "input".into(),
                method: "test".into(),
                source_path: "input.md".into(),
                paper_hash: "abc".into(),
                quality_notes: notes.iter().map(|note| (*note).to_string()).collect(),
            };
            let sample = crate::pipeline::orient::orientation_sample(&extraction.text);
            let products = RunProducts {
                schema_version: 2,
                primary_step_id: "review".into(),
                findings: None,
                validation_dispositions: Vec::new(),
                named: Vec::new(),
                ..Default::default()
            };
            let config = crate::pipeline_config::workflow_template().unwrap().config;
            build_report_quality(&extraction, None, &sample, &config, &[], &[], &products)
        };

        let withheld = quality(&[note]);
        assert_eq!(withheld.status, "done");
        assert_eq!(withheld.extraction_notes, vec![note.to_string()]);
        assert!(withheld
            .limitations
            .contains(&format!("Extraction: {note}")));

        // Any other extraction note still marks the run.
        let recovered = "Page 45: recovered incomplete layout recognition.";
        assert_eq!(quality(&[note, recovered]).status, "degraded");
    }

    #[test]
    fn naming_the_main_tex_file_leaves_a_latex_review_complete() {
        for note in [
            "Main TeX file: main.tex",
            "Main TeX file: paper_final.tex (also found: fig1.tex, slides.tex)",
        ] {
            let extraction = ExtractionResult {
                text: "input".into(),
                method: "latex".into(),
                source_path: "paper".into(),
                paper_hash: "abc".into(),
                quality_notes: vec![note.to_string()],
            };
            let sample = crate::pipeline::orient::orientation_sample(&extraction.text);
            let products = RunProducts {
                schema_version: 2,
                primary_step_id: "review".into(),
                ..Default::default()
            };
            let config = crate::pipeline_config::workflow_template().unwrap().config;
            let quality =
                build_report_quality(&extraction, None, &sample, &config, &[], &[], &products);

            assert_eq!(quality.status, "done", "{note}");
            assert_eq!(quality.extraction_notes, vec![note.to_string()]);
            assert!(review_is_complete(&quality), "{note}");
            // A report stored before this note counted as information still
            // reads as complete.
            assert_eq!(status_label(&quality, "degraded"), "Completed");
            assert!(status_notes(&quality, "degraded").is_empty());
            assert!(review_is_complete(&ReportQuality {
                status: "degraded".into(),
                ..quality
            }));
        }
    }

    #[test]
    fn automations_rely_on_a_review_despite_a_misquotation_or_a_retry() {
        let degraded = |overrides: ReportQuality| ReportQuality {
            status: "degraded".into(),
            ..overrides
        };

        assert!(review_is_complete(&ReportQuality {
            status: "done".into(),
            ..Default::default()
        }));
        assert!(review_is_complete(&degraded(ReportQuality {
            partially_verified_evidence: 1,
            unverified_evidence: 2,
            schema_retry_events: 1,
            extraction_notes: vec!["Image text withheld as unverified: 1 region.".into()],
            ..Default::default()
        })));

        assert!(!review_is_complete(&degraded(ReportQuality {
            extraction_notes: vec!["Page 45: recovered incomplete layout.".into()],
            ..Default::default()
        })));
        assert!(!review_is_complete(&degraded(ReportQuality {
            manual_review_items: 1,
            ..Default::default()
        })));
        for status in ["partial", "failed", "cancelled", ""] {
            assert!(!review_is_complete(&ReportQuality {
                status: status.into(),
                ..Default::default()
            }));
        }
    }

    #[test]
    fn status_wording_separates_reading_problems_from_single_comments() {
        let quality = |notes: &[&str], partial, unverified, manual| ReportQuality {
            extraction_notes: notes.iter().map(|note| note.to_string()).collect(),
            partially_verified_evidence: partial,
            unverified_evidence: unverified,
            manual_review_items: manual,
            ..Default::default()
        };

        let misquote = quality(&[], 1, 1, 0);
        assert_eq!(status_label(&misquote, "degraded"), "Completed");
        assert_eq!(
            status_notes(&misquote, "degraded"),
            ["2 quotes need checking."]
        );

        // A retry that succeeded leaves nothing for the reader to check.
        let retried = quality(&[], 0, 0, 0);
        assert_eq!(status_label(&retried, "degraded"), "Completed");
        assert!(status_notes(&retried, "degraded").is_empty());

        let withheld = quality(
            &["Image text withheld as unverified: 1 image region(s)."],
            0,
            1,
            1,
        );
        assert_eq!(status_label(&withheld, "degraded"), "Completed");
        assert_eq!(
            status_notes(&withheld, "degraded"),
            ["1 quote needs checking.", "1 comment needs manual review."]
        );

        let unreadable = quality(&["Page 45: recovered incomplete layout."], 0, 1, 0);
        assert_eq!(
            status_label(&unreadable, "degraded"),
            "Completed with limitations"
        );
        assert_eq!(
            status_notes(&unreadable, "degraded"),
            [
                "Part of the document may be incomplete.",
                "1 quote needs checking."
            ]
        );

        assert_eq!(status_label(&retried, "done"), "Completed");
        assert_eq!(status_label(&retried, "partial"), "Partial");
        assert!(status_notes(&unreadable, "partial").is_empty());
    }
}
