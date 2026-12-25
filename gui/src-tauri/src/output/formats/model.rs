//! The format-neutral view of one Review that every export renders.

use super::text::{markdown_to_plain, one_line, truncate_chars};
use crate::models::{
    DocumentEdit, EditChoice, EditSet, FindingEvidence, FindingSet, PipelineReport, ReportQuality,
};
use std::sync::LazyLock;

/// Host evidence-verification states as researchers read them. Unknown or
/// empty statuses are shown as "Not checked"; nothing is promoted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Verification {
    Verified,
    VerifiedWithNormalization,
    PartiallyVerified,
    NotFound,
    NotCheckable,
    #[default]
    Unchecked,
}

impl Verification {
    #[cfg(test)]
    pub const ALL: [Verification; 6] = [
        Verification::Verified,
        Verification::VerifiedWithNormalization,
        Verification::PartiallyVerified,
        Verification::NotFound,
        Verification::NotCheckable,
        Verification::Unchecked,
    ];

    pub fn from_status(status: &str) -> Self {
        match status.trim() {
            "verified" => Self::Verified,
            "verified_with_normalization" => Self::VerifiedWithNormalization,
            "partially_verified" => Self::PartiallyVerified,
            "not_found" => Self::NotFound,
            "not_checkable" => Self::NotCheckable,
            _ => Self::Unchecked,
        }
    }

    /// Stable token for HTML data attributes and CSS classes.
    pub fn slug(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::VerifiedWithNormalization => "verified-normalized",
            Self::PartiallyVerified => "partial",
            Self::NotFound => "not-found",
            Self::NotCheckable => "not-checkable",
            Self::Unchecked => "unchecked",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "Quote found",
            Self::VerifiedWithNormalization => "Quote found (formatting differs)",
            Self::PartiallyVerified => "Partial match",
            Self::NotFound => "Quote not found",
            Self::NotCheckable => "Not checkable",
            Self::Unchecked => "Not checked",
        }
    }
}

/// Run facts shown at the top of every export. Callers supply display names
/// only; absolute paths never enter an exported file.
#[derive(Debug, Clone, Default)]
pub struct ReportMetadata {
    pub title: String,
    pub input_name: String,
    pub workflow: String,
    pub date: String,
    pub status: String,
}

#[derive(Debug, Clone, Default)]
pub struct ExportEvidence {
    pub verification: Verification,
    pub page: Option<u32>,
    /// Human-readable location, for example "Page 4 · Section 4.2".
    pub locator: String,
    pub quote: String,
    /// The text an accepted edit puts here; empty when it deletes the quote.
    pub suggestion: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExportFinding {
    /// Display number, identical to the `#N` used in the Markdown report.
    pub number: usize,
    pub title: String,
    pub category: String,
    /// Normalized `high`, `medium`, `low`, another producer value, or empty.
    pub severity: String,
    pub confidence: String,
    pub problem: String,
    pub consequence: String,
    pub recommended_action: String,
    /// Markdown body. For findings-v2 it repeats the three fields above.
    pub body: String,
    pub evidence: Vec<ExportEvidence>,
}

impl ExportFinding {
    pub fn severity_label(&self) -> String {
        severity_label(&self.severity)
    }

    /// Distinct evidence states present on this finding, in a fixed order.
    pub fn verification_states(&self) -> Vec<Verification> {
        let mut states: Vec<Verification> = self
            .evidence
            .iter()
            .map(|evidence| evidence.verification)
            .collect();
        states.sort();
        states.dedup();
        states
    }

    /// Plain-text paragraphs for a Word comment or PDF note. `evidence`
    /// names the passage the note is attached to, when there is one.
    pub fn note_paragraphs(&self, evidence: Option<&ExportEvidence>) -> Vec<String> {
        let mut paragraphs = vec![self.heading_line()];
        if let Some(suggestion) = self.suggestion() {
            paragraphs.push(if suggestion.is_empty() {
                "Suggested: delete this passage.".to_string()
            } else {
                format!("Suggested: {}", truncate_chars(suggestion, 3_000))
            });
            let body = one_line(&self.body);
            if !body.is_empty() {
                paragraphs.push(truncate_chars(&body, 1_500));
            }
            return paragraphs;
        }
        if self.problem.is_empty() {
            let body = markdown_to_plain(&self.body);
            if !body.is_empty() {
                paragraphs.push(truncate_chars(&body, 3_000));
            }
        } else {
            paragraphs.push(format!(
                "Problem: {}",
                truncate_chars(&markdown_to_plain(&self.problem), 2_000)
            ));
            if !self.consequence.is_empty() {
                paragraphs.push(format!(
                    "Consequence: {}",
                    truncate_chars(&markdown_to_plain(&self.consequence), 1_500)
                ));
            }
            if !self.recommended_action.is_empty() {
                paragraphs.push(format!(
                    "Recommended action: {}",
                    truncate_chars(&markdown_to_plain(&self.recommended_action), 1_500)
                ));
            }
        }
        if let Some(evidence) = evidence {
            paragraphs.push(evidence_line(evidence));
        }
        let mut facts = Vec::new();
        if !self.confidence.is_empty() {
            facts.push(format!("Confidence: {}", self.confidence));
        }
        if !self.category.is_empty() {
            facts.push(format!("Category: {}", self.category));
        }
        if !facts.is_empty() {
            paragraphs.push(facts.join(" · "));
        }
        paragraphs
    }

    /// The new text, for a place an accepted edit changes.
    pub fn suggestion(&self) -> Option<&str> {
        self.evidence.first()?.suggestion.as_deref()
    }

    /// "#3 · High · Title" — the line that opens every note.
    pub fn heading_line(&self) -> String {
        if self.suggestion().is_some() {
            return format!("#{} · {}", self.number, one_line(&self.title));
        }
        format!(
            "#{} · {} · {}",
            self.number,
            self.severity_label(),
            one_line(&self.title)
        )
    }
}

pub(super) fn evidence_line(evidence: &ExportEvidence) -> String {
    if evidence.locator.is_empty() {
        format!("Evidence: {}", evidence.verification.label())
    } else {
        format!(
            "Evidence: {} · {}",
            evidence.verification.label(),
            evidence.locator
        )
    }
}

pub(super) fn severity_label(severity: &str) -> String {
    match severity.trim() {
        "" => "Unrated".to_string(),
        "high" => "High".to_string(),
        "medium" => "Medium".to_string(),
        "low" => "Low".to_string(),
        other => crate::output::capitalize(&one_line(other)),
    }
}

/// Everything an export needs from one completed Review.
#[derive(Debug, Clone, Default)]
pub struct ReportExport {
    pub meta: ReportMetadata,
    /// Findings in report order, numbered as in the Markdown report. Empty when the run has no structured findings.
    pub findings: Vec<ExportFinding>,
    /// The findings belong under category headings; otherwise a category is
    /// only a label.
    pub grouped: bool,
    /// The report is a text of its own, written by another step than the one
    /// that listed the findings, so it comes before them.
    pub report_first: bool,
    /// The saved report Markdown with UI-only run details removed.
    pub report_markdown: String,
    pub quality: ReportQuality,
}

impl ReportExport {
    pub fn from_report(report: &PipelineReport, markdown: &str, meta: ReportMetadata) -> Self {
        let set = crate::findings::canonical_findings(report).unwrap_or_default();
        let main_step = report.products.primary_step_id.as_str();
        let findings_step = set.source_step_id.split('/').next().unwrap_or_default();
        Self {
            meta,
            findings: ordered_findings(&set),
            grouped: crate::findings::grouped_by_category(&set),
            report_first: !set.findings.is_empty()
                && !main_step.is_empty()
                && !findings_step.is_empty()
                && main_step != findings_step,
            report_markdown: crate::output::clean_export_markdown(markdown)
                .trim()
                .to_string(),
            quality: report.quality.clone(),
        }
    }

    /// The same Review with the accepted edits in place of findings, one for
    /// each place an edit changes, numbered as the edits are on screen.
    pub fn with_edits(&self, set: &EditSet, accepted: &[EditChoice]) -> Self {
        // Wording the author wrote in a project's LaTeX, for a note in a PDF.
        let from_latex = |id: &str| {
            accepted
                .iter()
                .any(|choice| choice.edit == id && choice.source.is_some())
        };
        let places = |(number, edit): (usize, DocumentEdit)| {
            let title = [&edit.title, &edit.kind, &edit.location]
                .into_iter()
                .find(|text| !text.is_empty())
                .cloned()
                .unwrap_or_default();
            let first = (edit.page, &edit.original, &edit.replacement);
            let more = edit
                .more
                .iter()
                .map(|change| (change.page, &change.original, &change.replacement));
            std::iter::once(first)
                .chain(more)
                .map(|(page, original, replacement)| ExportFinding {
                    number,
                    title: title.clone(),
                    category: edit.kind.clone(),
                    // Why a paragraph reads as AI is for its author. This copy
                    // goes to others.
                    body: if edit.whole {
                        String::new()
                    } else {
                        edit.reason.clone()
                    },
                    evidence: vec![ExportEvidence {
                        page,
                        quote: without_formulas(original),
                        suggestion: Some(if from_latex(&edit.id) {
                            without_commands(replacement)
                        } else {
                            replacement.clone()
                        }),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .collect::<Vec<_>>()
        };
        Self {
            findings: set
                .edits
                .iter()
                .zip(set.numbers())
                .filter_map(|(edit, number)| Some((number, edit.chosen(accepted)?)))
                .flat_map(places)
                .collect(),
            ..self.clone()
        }
    }

    /// Whether the report's own text already lists the numbered findings.
    pub fn report_lists_findings(&self) -> bool {
        self.report_markdown.lines().any(|line| {
            line.strip_prefix("**#").is_some_and(|rest| {
                let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                digits > 0 && rest[digits..].starts_with(". ")
            })
        })
    }

    /// The findings' heading after a report that comes first.
    pub(super) fn findings_heading(&self) -> &'static str {
        if self.report_first && self.report_lists_findings() {
            "Findings with quote checks"
        } else {
            "Findings"
        }
    }

    /// Distinct categories in first-appearance order.
    pub fn categories(&self) -> Vec<&str> {
        let mut categories: Vec<&str> = Vec::new();
        for finding in &self.findings {
            if !categories.contains(&finding.category.as_str()) {
                categories.push(finding.category.as_str());
            }
        }
        categories
    }
}

/// A passage with each formula elided. The readable text writes formulas as
/// LaTeX, which the manuscript's own text never matches.
fn without_formulas(passage: &str) -> String {
    static FORMULA: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\$\$?\s[^$]*\$\$?|\$[^$\n]*[\\^_][^$\n]*\$").expect("formula pattern")
    });
    FORMULA.replace_all(passage, " ... ").trim().to_string()
}

/// LaTeX as a note beside a manuscript can show it: the words, with citations
/// and cross-references as their keys in brackets and footnotes in parentheses.
/// A formula stays as it is written, since without its commands it says nothing.
pub(super) fn without_commands(latex: &str) -> String {
    static FORMULA: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\$[^$]+\$").expect("valid formula pattern"));
    static KEYED: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"\\[a-zA-Z]*(?:cite[a-zA-Z]*|ref)\*?(?:\[[^\]]*\])*\{([^}]*)\}")
            .expect("valid key pattern")
    });
    static COMMAND: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\\[a-zA-Z]+\*?\s*").expect("valid command pattern"));
    static ESCAPED: LazyLock<regex::Regex> =
        LazyLock::new(|| regex::Regex::new(r"\\([%&#_])").expect("valid sign pattern"));
    // A group with none inside it, and whether it is a footnote's.
    static GROUP: LazyLock<regex::Regex> = LazyLock::new(|| {
        regex::Regex::new(r"(\x{e002})?\{([^{}]*)\}").expect("valid group pattern")
    });
    const SIGN: char = '\u{e000}';
    const HELD: char = '\u{e001}';
    const NOTE: &str = "\u{e002}";

    // A line that starts with % is the author's note to themselves.
    let lines: Vec<&str> = latex
        .lines()
        .filter(|line| !line.trim_start().starts_with('%'))
        .collect();
    let mut formulas = Vec::new();
    let text = lines.join("\n").replace("\\$", &SIGN.to_string());
    let text = FORMULA.replace_all(&text, |found: &regex::Captures| {
        formulas.push(found[0].to_string());
        HELD.to_string()
    });
    let text = KEYED.replace_all(&text, "[$1]");
    let text = text.replace("\\footnote{", &format!("{NOTE}{{"));
    let text = COMMAND.replace_all(&text, "");
    let mut text = ESCAPED.replace_all(&text, "$1").into_owned();
    for (written, printed) in [
        ("\\,", " "),
        ("\\ ", " "),
        ("~", " "),
        ("``", "“"),
        ("''", "”"),
    ] {
        text = text.replace(written, printed);
    }
    while GROUP.is_match(&text) {
        text = GROUP
            .replace_all(&text, |found: &regex::Captures| match found.get(1) {
                Some(_) => format!(" ({})", &found[2]),
                None => found[2].to_string(),
            })
            .into_owned();
    }
    let mut formulas = formulas.into_iter();
    let mut out = String::new();
    for character in text.chars() {
        match character {
            SIGN => out.push('$'),
            HELD => out.push_str(&formulas.next().unwrap_or_default()),
            other => out.push(other),
        }
    }
    one_line(&out.replace(SIGN, "\\$"))
}

fn ordered_findings(set: &FindingSet) -> Vec<ExportFinding> {
    crate::findings::display_order(set)
        .into_iter()
        .enumerate()
        .map(|(i, (category, finding))| ExportFinding {
            number: i + 1,
            title: one_line(&finding.title),
            category: one_line(category),
            severity: finding.priority.trim().to_ascii_lowercase(),
            confidence: one_line(&finding.confidence),
            problem: finding.problem.trim().to_string(),
            consequence: finding.consequence.trim().to_string(),
            recommended_action: finding.recommended_action.trim().to_string(),
            body: finding.body.trim().to_string(),
            evidence: finding.evidence.iter().map(export_evidence).collect(),
        })
        .collect()
}

fn export_evidence(evidence: &FindingEvidence) -> ExportEvidence {
    ExportEvidence {
        verification: Verification::from_status(&evidence.verification_status),
        page: evidence.page,
        locator: locator(evidence),
        quote: evidence.quote.trim().to_string(),
        suggestion: None,
    }
}

/// Human citation only. Internal artifact paths, node ids, and call ids are
/// run-layout details and stay out of shared files.
fn locator(evidence: &FindingEvidence) -> String {
    let mut parts = Vec::new();
    if let Some(page) = evidence.page {
        parts.push(format!("Page {page}"));
    }
    if !evidence.source_path.is_empty() {
        parts.push(one_line(&evidence.source_path));
    }
    match (evidence.line_start, evidence.line_end) {
        (Some(start), Some(end)) if end > start => parts.push(format!("lines {start}–{end}")),
        (Some(start), _) => parts.push(format!("line {start}")),
        _ => {}
    }
    let description = one_line(&evidence.description);
    if !description.is_empty() {
        parts.push(truncate_chars(&description, 300));
    }
    if !evidence.doi.is_empty() {
        parts.push(format!("doi:{}", one_line(&evidence.doi)));
    } else if !evidence.url.is_empty() {
        parts.push(truncate_chars(&one_line(&evidence.url), 300));
    }
    parts.join(" · ")
}
