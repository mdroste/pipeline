use crate::models::{Finding, FindingSet};

/// All exports use the same numbers as the reader. Paper topics are only
/// labels. Historical and taxonomy-based products group by first appearance.
pub(crate) fn display_order(set: &FindingSet) -> Vec<(&str, &Finding)> {
    let mut rows: Vec<_> = set
        .findings
        .iter()
        .map(|finding| (finding.category.trim(), finding))
        .collect();
    if set.paper_review.is_none() {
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
    let mut previous = None;
    for (index, (category, finding)) in display_order(findings).into_iter().enumerate() {
        if findings.paper_review.is_none() && previous != Some(category) {
            if previous.is_some() {
                markdown.push('\n');
            }
            markdown.push_str(&format!("## {category}\n\n"));
            previous = Some(category);
        }
        markdown.push_str(&format!(
            "**#{}. {}**\n\n{}\n\n",
            index + 1,
            finding.title.trim(),
            finding.body.trim()
        ));
    }
    markdown.trim().to_string()
}
