//! The report: a coverage table of every table and figure, what each
//! comparison covered, and the findings that survived checking.

use super::plan::Row;
use serde::Serialize;
use serde_json::Value;

const MAX_CELL_CHARS: usize = 90;

/// One line of the finished coverage table.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub(super) struct Covered {
    pub id: String,
    pub name: String,
    pub script: String,
    /// `check`, `model`, or empty.
    pub linked_by: String,
    /// `checked`, `partial`, `not_tied`, `typed`, or `not_checked`.
    pub status: String,
    pub detail: String,
}

fn cell(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = flat.chars().take(MAX_CELL_CHARS).collect();
    if flat.chars().count() > MAX_CELL_CHARS {
        short.push('…');
    }
    short.replace('|', "\\|")
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|values| {
            values
                .iter()
                .filter_map(|value| {
                    // What could not be checked is an object: what, and why.
                    let what = value
                        .as_str()
                        .or_else(|| value.get("what").and_then(Value::as_str))?
                        .trim();
                    let why = value
                        .get("why")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    (!what.is_empty()).then(|| {
                        if why.is_empty() {
                            what.to_owned()
                        } else {
                            format!("{what} ({why})")
                        }
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

fn link_words(row: &Row) -> String {
    match (row.linked_by.as_str(), row.matched.as_str()) {
        ("model", _) => "Model".to_owned(),
        ("check", "path") => "Pipeline, by path".to_owned(),
        ("check", "file_name") => "Pipeline, by file name".to_owned(),
        ("check", "pattern") => "Pipeline, by name pattern".to_owned(),
        ("check", _) => "Pipeline".to_owned(),
        _ => "—".to_owned(),
    }
}

/// The finished line for each planned row, given the comparisons that ran.
pub(super) fn covered(rows: &[Row], comparisons: &[Value]) -> Vec<Covered> {
    rows.iter()
        .map(|row| {
            let comparison = comparisons.iter().find(|value| {
                value.get("item_id").and_then(Value::as_str) == Some(row.id.as_str())
            });
            let (status, detail) = match (row.outcome.as_str(), comparison) {
                ("compare", Some(comparison)) => {
                    let open = strings(comparison.get("could_not_check")).len();
                    let any = !strings(comparison.get("checked")).is_empty();
                    (
                        if !any {
                            "not_checked"
                        } else if open > 0 {
                            "partial"
                        } else {
                            "checked"
                        },
                        if !any && open == 0 {
                            "No comparison was reported.".to_owned()
                        } else if open == 0 {
                            String::new()
                        } else {
                            format!(
                                "{open} thing{} could not be checked",
                                if open == 1 { "" } else { "s" }
                            )
                        },
                    )
                }
                ("compare", None) => ("not_checked", "The comparison did not finish.".to_owned()),
                ("over_limit", _) => ("not_checked", row.reason.clone()),
                ("typed", _) => ("typed", String::new()),
                _ => ("not_tied", row.reason.clone()),
            };
            Covered {
                id: row.id.clone(),
                name: row.name.clone(),
                script: row.script.clone(),
                linked_by: row.linked_by.clone(),
                status: status.to_owned(),
                detail,
            }
        })
        .collect()
}

fn status_words(covered: &Covered) -> String {
    let words = match covered.status.as_str() {
        "checked" => "Checked",
        "partial" => "Partly checked",
        "typed" => "Typed in the paper",
        "not_checked" => "Not checked",
        _ => "Not tied to code",
    };
    if covered.detail.is_empty() {
        words.to_owned()
    } else {
        format!("{words}: {}", covered.detail)
    }
}

fn count(total: usize, one: &str, many: &str) -> String {
    format!("{total} {}", if total == 1 { one } else { many })
}

fn evidence_line(evidence: &Value) -> Option<String> {
    let quote = evidence.get("quote").and_then(Value::as_str)?;
    if quote.trim().is_empty() {
        return None;
    }
    let path = evidence
        .get("source_path")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let line = evidence.get("line_start").and_then(Value::as_u64);
    // A quote from the paper's own LaTeX source is the paper's side.
    let paper_source = [".tex", ".ltx"]
        .iter()
        .any(|suffix| path.to_ascii_lowercase().ends_with(suffix));
    let from_code = !paper_source
        && (!path.is_empty()
            || evidence.get("evidence_type").and_then(Value::as_str) == Some("source"));
    Some(if paper_source {
        let place = match line {
            Some(line) => format!("`{path}`, line {line}"),
            None => format!("`{path}`"),
        };
        format!("- Paper ({place}): \u{201c}{quote}\u{201d}")
    } else if from_code {
        let place = match line {
            Some(line) => format!("`{path}`, line {line}"),
            None => format!("`{path}`"),
        };
        let width = quote.split(|c| c != '`').map(str::len).max().unwrap_or(0) + 1;
        if quote.contains(['\n', '\r', '\t']) || quote.trim() != quote {
            let fence = "`".repeat(width.max(3));
            let body = quote
                .replace("\r\n", "\n")
                .replace('\r', "\n")
                .replace('\n', "\n  ");
            format!("- Code ({place}):\n\n  {fence}\n  {body}\n  {fence}")
        } else {
            let fence = "`".repeat(width);
            let pad = if quote.starts_with('`') || quote.ends_with('`') {
                " "
            } else {
                ""
            };
            format!("- Code ({place}): {fence}{pad}{quote}{pad}{fence}")
        }
    } else {
        let place = match (evidence.get("page").and_then(Value::as_u64), line) {
            (Some(page), _) => format!(" (page {page})"),
            (None, Some(line)) => format!(" (line {line})"),
            _ => String::new(),
        };
        format!("- Paper{place}: \u{201c}{quote}\u{201d}")
    })
}

fn findings_markdown(findings: &[Value]) -> String {
    let field = |finding: &Value, key: &str| -> String {
        finding
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned()
    };
    let mut categories: Vec<String> = Vec::new();
    for finding in findings {
        let category = field(finding, "category");
        if !categories.contains(&category) {
            categories.push(category);
        }
    }
    let mut markdown = String::new();
    let mut number = 0usize;
    for category in categories {
        markdown.push_str(&format!(
            "### {}\n\n",
            if category.is_empty() {
                "Other"
            } else {
                &category
            }
        ));
        for finding in findings
            .iter()
            .filter(|finding| field(finding, "category") == category)
        {
            number += 1;
            let severity = field(finding, "severity");
            markdown.push_str(&format!("**#{number}. {}**", field(finding, "title")));
            if !severity.is_empty() {
                markdown.push_str(&format!(" ({severity})"));
            }
            markdown.push_str("\n\n");
            let problem = field(finding, "problem");
            if !problem.is_empty() {
                markdown.push_str(&format!("{problem}\n\n"));
            }
            let quotes: Vec<String> = finding
                .get("evidence")
                .and_then(Value::as_array)
                .map(|evidence| evidence.iter().filter_map(evidence_line).collect())
                .unwrap_or_default();
            if !quotes.is_empty() {
                markdown.push_str(&quotes.join("\n"));
                markdown.push_str("\n\n");
            }
            let consequence = field(finding, "consequence");
            if !consequence.is_empty() {
                markdown.push_str(&format!("{consequence}\n\n"));
            }
            let action = field(finding, "recommended_action");
            if !action.is_empty() {
                markdown.push_str(&format!("**Suggested change:** {action}\n\n"));
            }
        }
    }
    markdown
}

/// The report as Markdown: coverage first, findings after.
pub(super) fn markdown(
    rows: &[Row],
    covered: &[Covered],
    comparisons: &[Value],
    findings: Option<&[Value]>,
    notes: &[String],
) -> String {
    let mut out = String::from("## Coverage\n\n");
    out.push_str(
        "Each table and figure, the script that writes it, who tied the two, and what this review did with it. Nothing was run. **Pipeline** links come from the file paths in the paper and the code. **Model** links were proposed by a model from the paper's text, captions, and the code; Pipeline did not make them.\n\n",
    );
    if covered.is_empty() {
        out.push_str("No table or figure was found in the paper.\n\n");
    } else {
        out.push_str("| Table or figure | Script | Link | Status |\n| --- | --- | --- | --- |\n");
        for (row, line) in rows.iter().zip(covered) {
            let name = match row
                .caption
                .as_deref()
                .filter(|caption| !caption.trim().is_empty())
            {
                Some(caption) => format!("{}: {}", row.name, caption),
                None => row.name.clone(),
            };
            out.push_str(&format!(
                "| {}{} | {} | {} | {} |\n",
                cell(&name),
                if row.listed_by == "model" {
                    " (listed by the model)"
                } else {
                    ""
                },
                if row.script.is_empty() {
                    "—".to_owned()
                } else {
                    format!("`{}`", row.script.replace('|', "\\|"))
                },
                link_words(row),
                cell(&status_words(line)),
            ));
        }
        out.push('\n');
        let of = |status: &str| covered.iter().filter(|line| line.status == status).count();
        let mut parts = vec![format!(
            "{} of {} checked",
            of("checked"),
            count(covered.len(), "table or figure", "tables and figures")
        )];
        for (status, words) in [
            ("partial", "partly checked"),
            ("not_tied", "not tied to code"),
            ("typed", "typed in the paper"),
            ("not_checked", "not checked"),
        ] {
            if of(status) > 0 {
                parts.push(format!("{} {words}", of(status)));
            }
        }
        let by_model = rows.iter().filter(|row| row.linked_by == "model").count();
        if by_model > 0 {
            parts.push(format!(
                "{} made by the model",
                count(by_model, "link", "links")
            ));
        }
        out.push_str(&format!("{}.\n\n", parts.join("; ")));
    }
    for note in notes.iter().filter(|note| !note.trim().is_empty()) {
        out.push_str(&format!("- {}\n", note.trim()));
    }
    if notes.iter().any(|note| !note.trim().is_empty()) {
        out.push('\n');
    }

    let compared: Vec<(&Row, &Value)> = rows
        .iter()
        .filter_map(|row| {
            let comparison = comparisons.iter().find(|value| {
                value.get("item_id").and_then(Value::as_str) == Some(row.id.as_str())
            })?;
            Some((row, comparison))
        })
        .collect();
    if !compared.is_empty() {
        out.push_str("## What was compared\n\n");
        for (row, comparison) in compared {
            let checked = strings(comparison.get("checked"));
            let open = strings(comparison.get("could_not_check"));
            out.push_str(&format!("**{}.** ", row.name));
            out.push_str(&if checked.is_empty() {
                "Nothing was reported as checked.".to_owned()
            } else {
                format!("Checked: {}.", checked.join("; "))
            });
            if !open.is_empty() {
                out.push_str(&format!(" Could not check: {}.", open.join("; ")));
            }
            out.push_str("\n\n");
        }
    }

    out.push_str("## Findings\n\n");
    match findings {
        None => out.push_str("The findings were not available when this report was written.\n"),
        Some([]) if !covered.iter().any(|c| matches!(c.status.as_str(),"checked"|"partial")) => out.push_str("No table or figure was compared. The check is inconclusive.\n"),
        Some([]) => out.push_str(
            "No mismatch between the paper and the code was found in what was compared. This covers only what each comparison lists as checked.\n",
        ),
        Some(findings) => out.push_str(&findings_markdown(findings)),
    }
    out.trim_end().to_owned()
}

#[test]
fn quoted_code_survives_markdown_rendering() {
    use pulldown_cmark::{Event, Parser};
    for quote in [
        "reg y x if year >= `start'",
        "`odd name`",
        "x `` y",
        "  x\n```\n y  ",
    ] {
        let md =
            evidence_line(&serde_json::json!({"source_path":"main.do","quote":quote})).unwrap();
        let mut block = false;
        let mut rendered = String::new();
        for event in Parser::new(&md) {
            match event {
                Event::Start(pulldown_cmark::Tag::CodeBlock(_)) => {
                    block = true;
                    rendered.clear();
                }
                Event::Code(text) => rendered = text.to_string(),
                Event::Text(text) if block => rendered.push_str(&text),
                _ => {}
            }
        }
        assert_eq!(rendered.trim_end_matches('\n'), quote, "{md}");
    }
}
