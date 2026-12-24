//! Deterministic host analyzers for Reviews. Each analyzer reads run inputs
//! and products and records what it checked; none calls a model or edits
//! model text.
//!
//! - `quotes` verifies quoted evidence after every Review.
//! - `prose` reads a document's prose: its paragraphs, its repeats, and the
//!   signs of model-written text. `editorial::v3` runs the steps built on it.
//! - `references`, `replication`, and `paper_code` run as analyzer workflow
//!   steps, listed in `registry`.

pub mod fold;
pub mod paper_code;
pub mod prose;
pub mod quotes;
pub mod references;
pub mod registry;
pub mod replication;

use crate::pipeline_config::AnalyzerSpec;
use serde_json::Value;

/// A product key holding the check's report as Markdown. The step records
/// it as the output's rendered view, not in the JSON.
pub const REPORT_MARKDOWN_KEY: &str = "report_markdown";

/// The report of a step this analyzer step selects, read as JSON.
#[derive(Debug, Clone, Default)]
pub struct UpstreamReport {
    /// The step that wrote it.
    pub step: String,
    /// For a step that runs once per item, the item this report is for.
    pub item: Option<String>,
    pub value: Value,
}

/// Run inputs available to an analyzer step.
pub struct AnalyzerContext<'a> {
    pub document_bundle_path: &'a str,
    pub paper_text_path: &'a str,
    pub source_path: &'a str,
    pub crossref_api: &'a str,
    /// Captured named inputs by key: a folder or a file.
    pub named_sources: &'a std::collections::HashMap<String, String>,
    /// The extracted text of each named document by key, as a file.
    pub named_texts: &'a std::collections::HashMap<String, String>,
    /// Reports of the steps this step selects, in run order.
    pub upstream: &'a [UpstreamReport],
    /// The most items a step that runs once per item of this step's product
    /// may run.
    pub fan_out_limit: Option<usize>,
    /// The review's ID, or empty outside one.
    pub run: &'a str,
}

fn read_bounded(path: &str, max: u64) -> Option<Vec<u8>> {
    if path.trim().is_empty() {
        return None;
    }
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > max {
        return None;
    }
    std::fs::read(path).ok()
}

/// How the document was read, which decides how its text is laid out.
fn extraction_method(context: &AnalyzerContext<'_>) -> String {
    read_bounded(
        context.document_bundle_path,
        crate::document_bundle::MAX_DOCUMENT_BUNDLE_BYTES as u64,
    )
    .and_then(|bytes| serde_json::from_slice::<crate::document_bundle::DocumentBundle>(&bytes).ok())
    .map(|bundle| bundle.extraction.method)
    .unwrap_or_default()
}

/// Runs one analyzer step and returns its JSON product.
pub async fn run(spec: &AnalyzerSpec, context: &AnalyzerContext<'_>) -> Result<Value, String> {
    let info = registry::find(&spec.id, spec.version)
        .ok_or_else(|| format!("Unknown analyzer '{}' version {}", spec.id, spec.version))?;
    match info.id {
        registry::REFERENCE_AUDIT => {
            let bundle = read_bounded(
                context.document_bundle_path,
                crate::document_bundle::MAX_DOCUMENT_BUNDLE_BYTES as u64,
            )
            .and_then(|bytes| {
                serde_json::from_slice::<crate::document_bundle::DocumentBundle>(&bytes).ok()
            });
            let text = read_bounded(context.paper_text_path, 16 * 1024 * 1024)
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
                .unwrap_or_default();
            references::run(
                bundle.as_ref(),
                &text,
                context.source_path,
                &spec.options,
                context.crossref_api,
            )
            .await
        }
        registry::REPLICATION_STATIC => {
            let root = std::path::PathBuf::from(context.source_path);
            let options = spec.options.clone();
            crate::run_scope::spawn_blocking(move || replication::run(&root, &options))
                .await
                .map_err(|error| format!("Replication package check stopped: {error}"))?
        }
        registry::PAPER_CODE_MAP | registry::PAPER_CODE_PLAN => {
            let paper = std::path::PathBuf::from(context.source_path);
            let code = context
                .named_sources
                .get(paper_code::code_input(&spec.options))
                .map(std::path::PathBuf::from);
            let upstream = context.upstream.to_vec();
            let limit = context.fan_out_limit;
            let map = info.id == registry::PAPER_CODE_MAP;
            crate::run_scope::spawn_blocking(move || {
                if map {
                    paper_code::run_map(&paper, code.as_deref())
                } else {
                    paper_code::run_plan(&paper, code.as_deref(), &upstream, limit)
                }
            })
            .await
            .map_err(|error| format!("Paper and Code Check stopped: {error}"))?
        }
        registry::PAPER_CODE_REPORT => paper_code::run_report(context.upstream),
        registry::PROSE_FIND
        | registry::PROSE_VERDICTS
        | registry::PROSE_MARKS
        | registry::PROSE_VERSIONS
        | registry::PROSE_REPORT => {
            let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES as u64;
            let source = read_bounded(context.paper_text_path, limit)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or("The document’s readable text isn’t available")?;
            let document = prose::layout::document(&source);
            let source =
                prose::layout::by_method(document, &extraction_method(context)).unwrap_or(source);
            let upstream = context.upstream.to_vec();
            let fan_out = context.fan_out_limit;
            let options = spec.options.clone();
            // An earlier draft is a help, so one that can't be read is no draft.
            let earlier = crate::pipeline::editorial::v3::earlier_input(&options)
                .and_then(|key| context.named_texts.get(key))
                .and_then(|path| read_bounded(path, limit))
                .and_then(|bytes| String::from_utf8(bytes).ok());
            crate::run_scope::spawn_blocking(move || {
                crate::pipeline::editorial::v3::run(
                    info.id,
                    &options,
                    &source,
                    earlier.as_deref(),
                    &upstream,
                    fan_out,
                )
            })
            .await
            .map_err(|error| format!("Deslopify stopped: {error}"))?
        }
        registry::PANGRAM_CHECK => {
            let limit = crate::safety::MAX_EXPANDED_PROMPT_BYTES as u64;
            let source = read_bounded(context.paper_text_path, limit)
                .and_then(|bytes| String::from_utf8(bytes).ok())
                .ok_or("The document’s readable text isn’t available")?;
            let method = extraction_method(context);
            crate::pangram::run_check(&spec.options, &source, &method, context.run).await
        }
        other => Err(format!("Analyzer '{other}' has no implementation")),
    }
}
