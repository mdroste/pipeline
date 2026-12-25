//! How a model is asked for its report, and how the report is taken out of the
//! answer. A refusal is not a report.
use regex::Regex;
use std::sync::LazyLock;

// Keep this deliberately narrow. Pipeline cannot judge whether a report is
// insightful, but it can distinguish a terminal refusal from report content.
// Limiting the scan to short responses that open with explicit request/report
// language avoids rejecting a substantive review that happens to say, for
// example, that one empirical result cannot be verified, or that quotes a
// refusal from the paper. Mirrors REFUSAL_OPENING_RE in the frontend's
// reportPresentation.ts.
const REFUSAL: &str = r"\bi(?:\s+(?:cannot|can't|am\s+unable\s+to|must\s+refuse\s+to|will\s+not|won't)|'m\s+unable\s+to)\s+(?:comply(?:\s+with\s+(?:this|the)\s+request)?|(?:provide|produce|write|generate|complete)\s+(?:(?:this|the|a)\s+)?(?:requested\s+)?(?:report|review|task|request)|(?:help|assist)\s+with\s+(?:this|that|the\s+request)|follow\s+(?:these|the)\s+instructions)\b";

/// A refusal sentence at the very start of the report, after an optional apology.
static REFUSAL_OPENING_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?i)^(?:(?:(?:I'm|I\s+am)\s+sorry|sorry|unfortunately|I\s+apologi[sz]e)[,.!]?\s+(?:but\s+)?)?{REFUSAL}"
    ))
    .expect("refusal regex is invalid")
});

/// "I cannot complete the review of Appendix C" narrows the scope; it is not a
/// refusal of the whole review. The frontend writes this as a lookahead.
static NARROWED_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+(?:of|for|in|on)\s+").expect("refusal scope regex is invalid")
});
static WHOLE_WORK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s+(?:of|for|in|on)\s+(?:this|the|your)\s+(?:paper|manuscript|document|submission|article|work|request)\b")
        .expect("refusal scope regex is invalid")
});

/// Leading headings and whitespace, which a refusal may follow.
static LEADING_HEADINGS_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:#{1,6}[^\n]*(?:\n|$)|\s+)+").expect("heading regex is invalid")
});

/// Presentation instructions apply only to authored Markdown, never opaque
/// identifiers, structured data, or evidence quoted verbatim from the source.
const REPORT_MATH_FORMAT: &str = r#"For authored Markdown report text and Markdown-bearing finding fields (titles, bodies, problems, consequences, and recommended actions), use `$...$` for inline mathematics, including individual variables, and `$$` on separate lines for display equations. Use TeX for symbols, scripts, and accents, for example `$\kappa_w = c\lambda_w(1-\beta)$` and `$\hat{\sigma}_K$`. Preserve complete formulas and their delimiters through consolidation and validation. Escape literal currency dollar signs as `\$` in the decoded Markdown. Apply the response format's normal string escaping to backslashes; do not double-escape the decoded Markdown. These formatting rules do not apply to identifiers, URLs, arbitrary structured data, code, or verbatim evidence quotations; preserve those exactly."#;

/// Provider-neutral reminder for a schema-bearing artifact. The schema travels
/// through the provider's native structured-output channel and remains the
/// only source of truth for serialization and field structure.
pub fn structured_output_format(write_dir: Option<&str>) -> String {
    let artifact_note = write_dir
        .map(|dir| {
            format!(
                " Supporting files may be saved under {dir}/files/, but the schema-bearing primary artifact must be returned in the final response."
            )
        })
        .unwrap_or_default();
    format!(
        "RESPONSE CONTRACT:\n\
         Complete the requested primary artifact using every applicable field in the response schema supplied by Pipeline.{artifact_note}\n{REPORT_MATH_FORMAT}"
    )
}

/// Portable schema used when the durable artifact is text (normally
/// Markdown). The provider constrains the transport envelope; Pipeline owns
/// extraction and stores only the `content` string.
pub fn text_artifact_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "title": "Text artifact",
        "description": "Transport envelope for the complete requested text artifact.",
        "required": ["content"],
        "properties": {
            "content": {
                "type": "string",
                "description": "The complete requested text artifact, without a second transport envelope."
            }
        }
    })
}

/// Task-level reminder for a schema-backed text artifact. The native schema's
/// `content` description owns the transport detail.
pub fn text_artifact_output_format(write_dir: Option<&str>, content_kind: &str) -> String {
    let artifact_note = write_dir
        .map(|dir| {
            format!(
                " Supporting files may be saved under {dir}/files/, but the primary artifact must be returned in the final response."
            )
        })
        .unwrap_or_default();
    format!(
        "RESPONSE CONTRACT:\n\
         These instructions supersede any earlier output-only or report-file instructions. \
         Complete the {content_kind} using the response schema supplied by Pipeline; do not create a second artifact envelope.{artifact_note}\n{REPORT_MATH_FORMAT}"
    )
}

/// Strictly decode a provider-constrained text artifact. This deliberately
/// rejects fence/preamble recovery and also retains the report-level empty and
/// refusal checks that predate structured transport.
pub fn extract_text_artifact(text: &str) -> Result<String, String> {
    let canonical = crate::pipeline::structured::canonicalize(&text_artifact_schema(), text)?;
    let value: serde_json::Value = serde_json::from_str(&canonical)
        .map_err(|error| format!("failed to decode canonical text artifact: {error}"))?;
    let content = value
        .get("content")
        .and_then(serde_json::Value::as_str)
        .expect("the text artifact schema requires a string content field")
        .trim();
    if content.is_empty() {
        return Err("structured text artifact was empty".to_string());
    }
    if apparent_refusal(content) {
        return Err("structured text artifact contained an apparent refusal".to_string());
    }
    Ok(content.to_string())
}

fn apparent_refusal(report: &str) -> bool {
    if report.chars().count() > 4_000 {
        return false;
    }
    // A refusal must open the visible report: after headings and a bold or
    // italic marker, but not inside a quotation or blockquote.
    let opening = LEADING_HEADINGS_RE.replace(report.trim(), "");
    let opening = opening
        .trim_start_matches(['*', '_'])
        .chars()
        .take(300)
        .collect::<String>()
        .replace(['’', '‘'], "'");
    let Some(refusal) = REFUSAL_OPENING_RE.find(&opening) else {
        return false;
    };
    let rest = &opening[refusal.end()..];
    !NARROWED_RE.is_match(rest) || WHOLE_WORK_RE.is_match(rest)
}
