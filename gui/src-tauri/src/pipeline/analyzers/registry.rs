//! The host analyzers a workflow step may run, with their declared inputs,
//! network use, and options. Ids and versions are pinned in saved workflows;
//! a changed behavior gets a new version rather than altering an old one.
//! `code` tells a resumed review when even a small change made a saved result
//! out of date.

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalyzerInfo {
    pub id: &'static str,
    pub version: u32,
    pub label: &'static str,
    pub description: &'static str,
    /// Run inputs the analyzer reads.
    pub reads: &'static [&'static str],
    /// Services contacted when the step's `network` option is true.
    pub network_services: &'static [&'static str],
    /// What leaves the computer when the network is used.
    pub network_payload: &'static str,
    /// Only prepares or tidies what the steps around it use, in no time. The
    /// run page and the review details leave such a step out unless it fails.
    pub bookkeeping: bool,
}

pub const REFERENCE_AUDIT: &str = "reference_audit";
pub const REPLICATION_STATIC: &str = crate::replication::ID;
pub const PAPER_CODE_MAP: &str = super::paper_code::MAP;
pub const PAPER_CODE_PLAN: &str = super::paper_code::PLAN;
pub const PAPER_CODE_REPORT: &str = super::paper_code::REPORT;
pub const PROSE_FIND: &str = crate::pipeline::editorial::v3::FIND;
pub const PROSE_VERDICTS: &str = crate::pipeline::editorial::v3::VERDICTS;
pub const PROSE_MARKS: &str = crate::pipeline::editorial::v3::MARKS;
pub const PROSE_VERSIONS: &str = crate::pipeline::editorial::v3::VERSIONS;
pub const PROSE_REPORT: &str = crate::pipeline::editorial::v3::REPORT;

pub const PANGRAM_CHECK: &str = crate::pangram::ANALYZER;

pub const ANALYZERS: &[AnalyzerInfo] = &[
    AnalyzerInfo {
        id: REFERENCE_AUDIT,
        version: 1,
        label: "Reference check",
        description: "Finds the bibliography and, when network lookups are enabled, checks each reference against Crossref: whether it can be found, whether its details match, whether another version exists, and whether it was retracted or corrected.",
        reads: &["Extracted document", "Bibliography files (.bib) beside a LaTeX source"],
        network_services: &["Crossref"],
        network_payload: "Each reference's text as written in the bibliography (titles, authors, years, venues, DOIs). No other manuscript text.",
        bookkeeping: false,
    },
    AnalyzerInfo {
        id: REPLICATION_STATIC,
        version: 1,
        label: "Replication package check",
        description: "Checks a replication package folder against common data-editor requirements: README sections, a main script, hard-coded or backslash paths, package installation, random seeds, files referenced by code but missing, exported tables and figures, and very large files.",
        reads: &["Source folder"],
        network_services: &[],
        network_payload: "",
        bookkeeping: false,
    },
    AnalyzerInfo {
        id: PAPER_CODE_MAP,
        version: 1,
        label: "Paper and code map",
        description: "Reads the paper's source and a code folder, lists each table and figure with its notes and the sentences that describe it, and ties it to the script that writes the file it shows. Records what it could not tie, and why.",
        reads: &["Paper source", "Code folder (named input)"],
        network_services: &[],
        network_payload: "",
        bookkeeping: false,
    },
    AnalyzerInfo {
        id: PAPER_CODE_PLAN,
        version: 1,
        label: "Paper and code comparison list",
        description: "Chooses the tables and figures to compare with their code. Pipeline's own links stand; links a model proposed fill only what Pipeline could not tie and are labelled. Main-text tables and figures come first, up to the limit of the step that compares them.",
        reads: &["Paper and code map", "Model links", "Code folder (named input)"],
        network_services: &[],
        network_payload: "",
        bookkeeping: false,
    },
    AnalyzerInfo {
        id: PAPER_CODE_REPORT,
        version: 1,
        label: "Paper and code report",
        description: "Writes the coverage table (each table and figure, its script, who made the link, and whether it was checked) followed by the checked findings.",
        reads: &["Comparison list", "Comparisons", "Checked findings"],
        network_services: &[],
        network_payload: "",
        bookkeeping: false,
    },
    AnalyzerInfo {
        id: PROSE_FIND,
        version: 1,
        label: "Paragraphs to read",
        description: "Numbers the document's paragraphs, footnotes, and exhibit notes, and divides a document too long for one reader, up to the limit of the step that reads it.",
        reads: &["Extracted document"],
        network_services: &[],
        network_payload: "",
        bookkeeping: true,
    },
    AnalyzerInfo {
        id: PROSE_VERDICTS,
        version: 1,
        label: "Paragraphs that read as AI",
        description: "Matches the reader's answers to the document's paragraphs, scores the reader on passages of known origin, and chooses the paragraphs to edit. A reader that can't tell AI prose from human prose gives no verdicts.",
        reads: &[
            "Extracted document",
            "Earlier draft (named input)",
            "Paragraphs to read",
            "Readings",
        ],
        network_services: &[],
        network_payload: "",
        bookkeeping: true,
    },
    AnalyzerInfo {
        id: PROSE_MARKS,
        version: 1,
        label: "Check the marks",
        description: "Keeps a mark only when the document has its sentence and the sentence has the words said to give it away, and groups the marks for the step that rewrites them. Joins the marks that different searches put on one sentence.",
        reads: &["Extracted document", "Paragraphs to read", "Marks"],
        network_services: &[],
        network_payload: "",
        bookkeeping: true,
    },
    AnalyzerInfo {
        id: PROSE_VERSIONS,
        version: 1,
        label: "Check the versions",
        description: "Leaves out a version that loses a number, a reference, or a formula, or that cites a source the document doesn't have.",
        reads: &["Extracted document", "Checked marks", "Versions"],
        network_services: &[],
        network_payload: "",
        bookkeeping: true,
    },
    AnalyzerInfo {
        id: PROSE_REPORT,
        version: 1,
        label: "Deslopify report",
        description: "Lists the marked sentences with the versions that kept their meaning, and the sentences the document repeats word for word.",
        reads: &["Extracted document", "Checked versions", "Meaning checks"],
        network_services: &[],
        network_payload: "",
        bookkeeping: true,
    },
    AnalyzerInfo {
        id: PANGRAM_CHECK,
        version: 1,
        label: "Pangram Check",
        description: "Sends the document's prose to Pangram on your account and shows which passages it labels as AI-generated or AI-assisted.",
        reads: &["Extracted document"],
        network_services: &["Pangram"],
        network_payload: "The paragraphs and footnotes of the text you chose, without the title page's names, tables, figures, equations, or references. No file name.",
        bookkeeping: false,
    },
];

pub fn find(id: &str, version: u32) -> Option<&'static AnalyzerInfo> {
    ANALYZERS
        .iter()
        .find(|info| info.id == id && info.version == version)
}

/// Identifies the code behind a check. A resumed review reuses a result only
/// while this is the same, because a later step reads it with today's code.
/// `build.rs` lists the files; a check it doesn't cover changes with each
/// version of Pipeline.
pub(crate) fn code(id: &str) -> &'static str {
    match id {
        REFERENCE_AUDIT => env!("PIPELINE_CHECK_REFERENCES"),
        REPLICATION_STATIC => env!("PIPELINE_CHECK_REPLICATION"),
        PANGRAM_CHECK => env!("PIPELINE_CHECK_PANGRAM"),
        _ if id.starts_with("paper_code_") => env!("PIPELINE_CHECK_PAPER_CODE"),
        _ if id.starts_with("prose_") => env!("PIPELINE_CHECK_PROSE"),
        _ => env!("CARGO_PKG_VERSION"),
    }
}

/// Whether a step's options turn on the analyzer's declared network use.
pub fn uses_network(info: &AnalyzerInfo, options: &Value) -> bool {
    !info.network_services.is_empty()
        && options
            .get("network")
            .and_then(Value::as_bool)
            .unwrap_or(false)
}

fn check_bool(options: &serde_json::Map<String, Value>, key: &str) -> Result<(), String> {
    match options.get(key) {
        None | Some(Value::Bool(_)) => Ok(()),
        Some(_) => Err(format!("option '{key}' must be true or false")),
    }
}

fn check_count(
    options: &serde_json::Map<String, Value>,
    key: &str,
    range: std::ops::RangeInclusive<u64>,
) -> Result<(), String> {
    match options.get(key) {
        None => Ok(()),
        Some(value) => match value.as_u64() {
            Some(count) if range.contains(&count) => Ok(()),
            _ => Err(format!(
                "option '{key}' must be a whole number from {} to {}",
                range.start(),
                range.end()
            )),
        },
    }
}

pub fn validate_options(info: &AnalyzerInfo, options: &Value) -> Result<(), String> {
    let empty = serde_json::Map::new();
    let map = match options {
        Value::Null => &empty,
        Value::Object(map) => map,
        _ => return Err("options must be an object".to_string()),
    };
    let allowed: &[&str] = match info.id {
        REFERENCE_AUDIT => &["network", "check_retractions", "max_references"],
        REPLICATION_STATIC => &["max_files"],
        PAPER_CODE_MAP | PAPER_CODE_PLAN => &["code_input"],
        PANGRAM_CHECK => &["network", "approval", "max_words", "appendices"],
        PROSE_FIND => &[
            crate::pipeline::editorial::v3::PART_WORDS_OPTION,
            crate::pipeline::editorial::v3::TEST_OPTION,
        ],
        PROSE_VERDICTS => &[crate::pipeline::editorial::v3::EARLIER_OPTION],
        _ => &[],
    };
    if let Some(unknown) = map.keys().find(|key| !allowed.contains(&key.as_str())) {
        return Err(format!("unknown option '{unknown}'"));
    }
    match info.id {
        REFERENCE_AUDIT => {
            check_bool(map, "network")?;
            check_bool(map, "check_retractions")?;
            check_count(map, "max_references", 1..=400)
        }
        REPLICATION_STATIC => check_count(map, "max_files", 1..=20_000),
        PAPER_CODE_MAP | PAPER_CODE_PLAN => check_key(map, "code_input"),
        PROSE_FIND => {
            check_bool(map, crate::pipeline::editorial::v3::TEST_OPTION)?;
            check_count(
                map,
                crate::pipeline::editorial::v3::PART_WORDS_OPTION,
                500..=100_000,
            )
        }
        PROSE_VERDICTS => check_key(map, crate::pipeline::editorial::v3::EARLIER_OPTION),
        PANGRAM_CHECK => {
            check_bool(map, "network")?;
            check_bool(map, "appendices")?;
            check_key(map, "approval")?;
            check_count(map, "max_words", 1..=2_000_000)
        }
        _ => Ok(()),
    }
}

/// A named input's key: 1–64 ASCII letters, numbers, or underscores.
fn check_key(options: &serde_json::Map<String, Value>, key: &str) -> Result<(), String> {
    match options.get(key) {
        None => Ok(()),
        Some(Value::String(text))
            if !text.is_empty()
                && text.len() <= 64
                && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') =>
        {
            Ok(())
        }
        Some(_) => Err(format!("option '{key}' must name a named input")),
    }
}

/// What one enabled analyzer step of a workflow reads and sends, for the
/// run preview.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct HostCheck {
    pub step_id: String,
    pub step_label: String,
    pub analyzer: &'static str,
    pub reads: &'static [&'static str],
    pub network_services: &'static [&'static str],
    pub network_payload: &'static str,
}

pub fn host_checks(config: &crate::pipeline_config::PipelineConfig) -> Vec<HostCheck> {
    config
        .steps
        .iter()
        .filter(|step| step.enabled)
        .filter_map(|step| {
            let spec = step.analyzer.as_ref()?;
            let info = find(&spec.id, spec.version)?;
            let network = uses_network(info, &spec.options);
            Some(HostCheck {
                step_id: step.id.clone(),
                step_label: step.label.clone(),
                analyzer: info.label,
                reads: info.reads,
                network_services: if network { info.network_services } else { &[] },
                network_payload: if network { info.network_payload } else { "" },
            })
        })
        .collect()
}

/// The analyzers a workflow may use, for the designer.
#[tauri::command]
pub fn list_analyzers() -> Vec<AnalyzerInfo> {
    ANALYZERS.to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn analyzers_are_found_only_by_exact_version() {
        assert!(find(REFERENCE_AUDIT, 1).is_some());
        assert!(find(REFERENCE_AUDIT, 2).is_none());
        assert!(find("unknown", 1).is_none());
    }

    #[test]
    fn every_check_is_identified_by_its_own_code() {
        for info in ANALYZERS {
            assert_eq!(code(info.id).len(), 64, "{} is not in build.rs", info.id);
        }
        assert_ne!(code(REFERENCE_AUDIT), code(PROSE_FIND));
        assert_eq!(code(PROSE_FIND), code(PROSE_MARKS));
    }

    #[test]
    fn options_are_closed_and_typed() {
        let audit = find(REFERENCE_AUDIT, 1).unwrap();
        assert!(validate_options(audit, &Value::Null).is_ok());
        assert!(validate_options(audit, &json!({"network": true, "max_references": 50})).is_ok());
        assert!(validate_options(audit, &json!({"network": "yes"})).is_err());
        assert!(validate_options(audit, &json!({"max_references": 0})).is_err());
        assert!(validate_options(audit, &json!({"shell": true})).is_err());
        assert!(validate_options(audit, &json!([1])).is_err());
    }

    #[test]
    fn the_paper_and_code_steps_name_their_code_input() {
        let map = find(PAPER_CODE_MAP, 1).unwrap();
        let plan = find(PAPER_CODE_PLAN, 1).unwrap();
        let report = find(PAPER_CODE_REPORT, 1).unwrap();
        assert!(validate_options(map, &json!({"code_input": "replication"})).is_ok());
        assert!(validate_options(plan, &Value::Null).is_ok());
        assert!(validate_options(map, &json!({"code_input": "../code"})).is_err());
        assert!(validate_options(map, &json!({"code_input": 3})).is_err());
        assert!(validate_options(report, &json!({"code_input": "code"})).is_err());
        assert!(!uses_network(map, &json!({"network": true})));
    }

    #[test]
    fn network_requires_both_a_service_and_an_opt_in() {
        let audit = find(REFERENCE_AUDIT, 1).unwrap();
        let package = find(REPLICATION_STATIC, 1).unwrap();
        assert!(!uses_network(audit, &Value::Null));
        assert!(uses_network(audit, &json!({"network": true})));
        assert!(!uses_network(package, &json!({"network": true})));
    }
}
