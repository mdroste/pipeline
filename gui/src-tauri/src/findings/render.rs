//! Findings as text, and the order and labels they are shown in.
use super::parse::normalize_priority;
use crate::models::{Finding, FindingSet};

const UNRATED: u8 = 3;

/// Where a severity sorts, most severe first. Anything else is unrated.
pub(crate) fn severity_rank(severity: &str) -> u8 {
    match normalize_priority(severity).as_str() {
        "high" => 0,
        "medium" => 1,
        "low" => 2,
        _ => UNRATED,
    }
}

/// What a report prints after a finding's title: "(high · Data)". The reader
/// recognizes this form (`printedLabels` in reportNavigation.ts) and shows it
/// as labels; exports keep it as text.
pub(crate) fn printed_labels(severity: &str, category: &str) -> String {
    let severity = ["high", "medium", "low", "unrated"][usize::from(severity_rank(severity))];
    let category = category.split_whitespace().collect::<Vec<_>>().join(" ");
    if category.is_empty() {
        return format!(" ({severity})");
    }
    // Escaped, so that the label stays one run of plain text.
    let mut plain = String::with_capacity(category.len());
    let mut before = None;
    let mut characters = category.chars().peekable();
    while let Some(character) = characters.next() {
        let inside_word = before.is_some_and(char::is_alphanumeric)
            && characters
                .peek()
                .is_some_and(|c: &char| c.is_alphanumeric());
        if matches!(character, '*' | '`' | '<' | '$') || (character == '_' && !inside_word) {
            plain.push('\\');
        }
        plain.push(character);
        before = Some(character);
    }
    format!(" ({severity} · {plain})")
}

/// Lists a new report's findings by importance: most severe first, in the
/// reviewer's own order within a level. A set without severities has nothing
/// to order by and stays grouped by category. Saved sets never come through
/// here, so their numbers keep matching the report they were printed in.
pub(super) fn order_by_importance(set: &mut FindingSet) {
    if set
        .findings
        .iter()
        .all(|finding| severity_rank(&finding.priority) == UNRATED)
    {
        return;
    }
    set.findings
        .sort_by_key(|finding| severity_rank(&finding.priority));
    for (index, finding) in set.findings.iter_mut().enumerate() {
        finding.rank = index as u32 + 1;
    }
    set.by_importance = true;
}

/// Whether a report puts its findings under category headings. Where the
/// order is by importance, a category is a label and can recur.
pub(crate) fn grouped_by_category(set: &FindingSet) -> bool {
    set.paper_review.is_none() && !set.by_importance
}

/// All exports use the same numbers as the reader. Paper topics are only
/// labels, as are categories in a set listed by importance. Other products
/// group by first appearance.
pub(crate) fn display_order(set: &FindingSet) -> Vec<(&str, &Finding)> {
    let mut rows: Vec<_> = set
        .findings
        .iter()
        .map(|finding| (finding.category.trim(), finding))
        .collect();
    if grouped_by_category(set) {
        let mut categories = Vec::new();
        for (category, _) in &mut rows {
            if category.is_empty() {
                *category = "Findings";
            }
            if !categories.contains(category) {
                categories.push(*category);
            }
        }
        rows.sort_by_key(|(category, _)| categories.iter().position(|key| key == category));
    }
    rows
}

pub fn render_markdown(findings: &FindingSet) -> String {
    if findings.findings.is_empty() {
        return "No findings.".to_string();
    }
    let mut markdown = String::new();
    let grouped = grouped_by_category(findings);
    let mut previous = None;
    for (index, (category, finding)) in display_order(findings).into_iter().enumerate() {
        if grouped && previous != Some(category) {
            if previous.is_some() {
                markdown.push('\n');
            }
            markdown.push_str(&format!("## {category}\n\n"));
            previous = Some(category);
        }
        markdown.push_str(&format!(
            "**#{}. {}**{}\n\n{}\n\n",
            index + 1,
            finding.title.trim(),
            if findings.by_importance {
                printed_labels(&finding.priority, category)
            } else {
                String::new()
            },
            finding.body.trim()
        ));
    }
    markdown.trim().to_string()
}
