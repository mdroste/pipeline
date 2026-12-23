//! One record accounts for incoming comments, another accounts for the
//! candidates considered for publication. Join them by ID for both grouped
//! reviews and earlier consolidation and validation workflows.
use super::parse::bounded_value;
use super::{MAX_BODY_BYTES, MAX_TITLE_BYTES};
use crate::models::{
    FindingSet, PaperReviewIndex, PaperTopic, ReviewerComment, StepOutput, ValidationDisposition,
};
use crate::pipeline::structured::{
    FINDINGS_TAXONOMY_KEY, FINDINGS_VERSION_KEY, PRESERVE_FINDINGS_KEY,
};
use crate::pipeline_config::PipelineConfig;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

const SYNTHESIS: &str = "Ranked Paper Review consolidation";
const VALIDATION: &str = "Ranked Paper Review validation";

/// Use the portable, inline findings dialect. No workflow-wide list of
/// allowed topics enters either the ranking or the validation contract.
pub(crate) fn schema(validation: bool) -> Value {
    let mut schema = if validation {
        super::validation_output_schema_for_taxonomy(&[])
    } else {
        super::output_schema_for_taxonomy(&[])
    };
    schema
        .as_object_mut()
        .unwrap()
        .remove(FINDINGS_TAXONOMY_KEY);
    fn omit(object: &mut Value, field: &str) {
        object["properties"].as_object_mut().unwrap().remove(field);
        object["required"]
            .as_array_mut()
            .unwrap()
            .retain(|v| v != field);
    }
    omit(&mut schema, "taxonomy");
    omit(&mut schema["properties"]["findings"]["items"], "category");
    if validation {
        schema["title"] = json!(VALIDATION);
        schema[PRESERVE_FINDINGS_KEY] = json!("auto_synthesis");
        schema["properties"]["topic_index"] = json!({
            "type":"array", "description":"Optional navigation labels for surviving findings only.",
            "items":{"type":"object","required":["finding_id","topic","short_title"],"properties":{
                "finding_id":{"type":"string"}, "topic":{"type":"string"}, "short_title":{"type":"string"}
            }}
        });
    } else {
        schema["title"] = json!(SYNTHESIS);
        schema["required"]
            .as_array_mut()
            .unwrap()
            .push(json!("comment_dispositions"));
        schema["properties"]["comment_dispositions"] = json!({
            "type":"array","items":{"type":"object",
                "required":["comment_id","disposition","finding_ids","reason"],
                "properties":{
                    "comment_id":{"type":"string","minLength":1},
                    "disposition":{"type":"string","enum":["included","excluded","deferred","overflow"]},
                    "finding_ids":{"type":"array","uniqueItems":true,"maxItems":40,"items":{"type":"string","minLength":1}},
                    "reason":{"type":"string","minLength":1}
                }
            }
        });
    }
    schema
}

pub(crate) fn is_ranked(schema: &Value) -> bool {
    is_consolidation(schema) || is_validation(schema)
}

fn ranked_contract(schema: &Value) -> bool {
    schema.get(FINDINGS_VERSION_KEY).and_then(Value::as_u64) == Some(2)
        && schema.get(FINDINGS_TAXONOMY_KEY).is_none()
        && schema
            .pointer("/properties/findings/items/properties/category")
            .is_none()
}

pub(crate) fn is_consolidation(schema: &Value) -> bool {
    ranked_contract(schema) && schema.pointer("/properties/comment_dispositions").is_some()
}

pub(crate) fn is_validation(schema: &Value) -> bool {
    ranked_contract(schema)
        && schema
            .pointer("/properties/validation_dispositions")
            .is_some()
        && schema.pointer("/properties/topic_index").is_some()
}

/// Ignore malformed optional navigation without weakening validation of
/// findings, evidence, ranks or either decision record.
pub(crate) fn discard_invalid_index(schema: &Value, value: &mut Value) {
    if is_validation(schema)
        && value.get("topic_index").is_some_and(|index| {
            index.as_array().is_none_or(|rows| {
                rows.len() > 40
                    || rows.iter().any(|row| {
                        ["finding_id", "topic", "short_title"]
                            .iter()
                            .any(|key| !row[key].is_string())
                    })
            })
        })
    {
        value.as_object_mut().unwrap().remove("topic_index");
    }
}

#[derive(Debug)]
pub(crate) struct Input {
    id: String,
    reviewer: String,
    title: String,
}

pub(crate) fn comment_id(step_id: &str, position: usize) -> String {
    format!("{step_id}:{}", position + 1)
}

pub(crate) fn inputs<'a>(
    outputs: impl Iterator<Item = &'a StepOutput>,
    reviewers: &HashSet<String>,
) -> Result<Vec<Input>, String> {
    let mut inputs = Vec::new();
    for output in outputs.filter(|o| {
        !o.skipped && reviewers.contains(o.step_id.split('/').next().unwrap_or_default())
    }) {
        let value: Value = serde_json::from_str(&output.raw_text)
            .map_err(|e| format!("Invalid reviewer report '{}': {e}", output.step_id))?;
        let findings = value["findings"]
            .as_array()
            .ok_or_else(|| format!("Missing comments in '{}'", output.step_id))?;
        for (i, f) in findings.iter().enumerate() {
            inputs.push(Input {
                id: comment_id(&output.step_id, i),
                reviewer: output.step_id.clone(),
                title: bounded_value(f.get("title"), MAX_TITLE_BYTES),
            });
        }
    }
    Ok(inputs)
}

/// Credit each finding to the reviewers whose comments the decisions link to
/// it. The decisions are the authoritative record, and the published report
/// already takes its credits from them, so a finding that lists other
/// reviewers is corrected here instead of sending the whole answer back.
/// Anything else wrong with the decisions is left for [`check_comments`].
pub(crate) fn credit_reviewers(inputs: &[Input], text: String) -> Result<String, String> {
    let mut value: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let reviewers: HashMap<_, _> = inputs
        .iter()
        .map(|input| (input.id.as_str(), input.reviewer.as_str()))
        .collect();
    let mut credits: HashMap<String, Vec<&str>> = HashMap::new();
    for row in value["comment_dispositions"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let Some(&reviewer) = row["comment_id"].as_str().and_then(|id| reviewers.get(id)) else {
            continue;
        };
        for id in row["finding_ids"].as_array().into_iter().flatten() {
            let linked = credits
                .entry(id.as_str().unwrap_or_default().to_owned())
                .or_default();
            if !linked.contains(&reviewer) {
                linked.push(reviewer);
            }
        }
    }
    let mut changed = false;
    for finding in value["findings"].as_array_mut().into_iter().flatten() {
        let Some(linked) = finding["id"].as_str().and_then(|id| credits.get(id)) else {
            continue;
        };
        let listed: HashSet<_> = finding["reviewer_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if listed != linked.iter().copied().collect() {
            finding["reviewer_ids"] = serde_json::json!(linked);
            changed = true;
        }
    }
    Ok(if changed { value.to_string() } else { text })
}

/// Checked inside the ordinary retry/journaling boundary. A finding may
/// collect many comments and one comment may support multiple findings.
pub(crate) fn check_comments(inputs: &[Input], text: &str) -> Result<Vec<ReviewerComment>, String> {
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let rows = value["comment_dispositions"]
        .as_array()
        .ok_or("Missing reviewer comment decisions")?;
    let findings = value["findings"]
        .as_array()
        .ok_or("Missing consolidated findings")?;
    let mut by_id = HashMap::new();
    for row in rows {
        let id = row["comment_id"].as_str().ok_or("Missing comment ID")?;
        if by_id.insert(id, row).is_some() {
            return Err(format!("Duplicate decision for comment '{id}'"));
        }
    }
    let mut credits: HashMap<&str, HashSet<&str>> = HashMap::new();
    let ids: HashSet<_> = findings.iter().filter_map(|f| f["id"].as_str()).collect();
    let mut result = Vec::with_capacity(inputs.len());
    for input in inputs {
        let row = by_id
            .remove(input.id.as_str())
            .ok_or_else(|| format!("Missing decision for comment '{}'", input.id))?;
        let targets = row["finding_ids"].as_array().ok_or("Missing finding IDs")?;
        let disposition = row["disposition"].as_str().unwrap_or_default();
        let reason = bounded_value(row.get("reason"), MAX_BODY_BYTES);
        if reason.is_empty()
            || (disposition == "included") == targets.is_empty()
            || (disposition == "overflow" && findings.len() != 40)
        {
            return Err(format!(
                "Inconsistent decision or missing reason for comment '{}'",
                input.id
            ));
        }
        let mut finding_ids = Vec::new();
        for target in targets {
            let id = target.as_str().unwrap_or_default();
            if !ids.contains(id) {
                return Err(format!(
                    "Comment '{}' points to unknown finding '{id}'",
                    input.id
                ));
            }
            credits.entry(id).or_default().insert(&input.reviewer);
            finding_ids.push(id.to_owned());
        }
        result.push(ReviewerComment {
            comment_id: input.id.clone(),
            reviewer: input.reviewer.clone(),
            title: input.title.clone(),
            disposition: disposition.to_owned(),
            reason,
            finding_ids,
        });
    }
    if let Some(unknown) = by_id.keys().next() {
        return Err(format!("Unexpected comment '{unknown}'"));
    }
    for f in findings {
        let id = f["id"].as_str().unwrap_or_default();
        let reviewers: HashSet<_> = f["reviewer_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        if reviewers.is_empty() || credits.get(id) != Some(&reviewers) {
            return Err(format!(
                "Finding '{id}' must credit exactly the reports linked by comment_dispositions"
            ));
        }
    }
    Ok(result)
}

fn index(raw: &Value, set: &FindingSet) -> Option<Vec<PaperTopic>> {
    let entries = raw.get("topic_index")?.as_array()?;
    if set.findings.len() < 3 || entries.len() != set.findings.len() {
        return None;
    }
    let mut by_id = HashMap::new();
    for entry in entries {
        let mut topic: PaperTopic = serde_json::from_value(entry.clone()).ok()?;
        if [(&topic.topic, 64), (&topic.short_title, 110)]
            .into_iter()
            .any(|(s, max)| {
                s.trim().is_empty() || s.chars().count() > max || s.contains(char::is_control)
            })
        {
            return None;
        }
        topic.topic = topic.topic.trim().to_owned();
        topic.short_title = topic.short_title.trim().to_owned();
        by_id.insert(topic.finding_id.clone(), topic);
    }
    set.findings.iter().map(|f| by_id.remove(&f.id)).collect()
}

pub(super) fn attach_index(
    config: &PipelineConfig,
    outputs: &[StepOutput],
    output: &StepOutput,
    set: &mut FindingSet,
    decisions: &[ValidationDisposition],
) {
    let Some(producer) = config
        .steps
        .iter()
        .find(|s| s.id == config.outputs.findings_step)
    else {
        return;
    };
    let ranking = super::review::stage(producer) == Some(super::review::RANK);
    let source = if ranking {
        super::review::reports(producer).next()
    } else {
        producer
            .output_schema
            .as_ref()
            .filter(|s| is_validation(s))
            .and_then(|s| s.get(PRESERVE_FINDINGS_KEY))
            .and_then(Value::as_str)
    };
    let Some(source) = source else {
        return;
    };
    let mut paper = PaperReviewIndex::default();
    // Only the complete, ID-matched index supplies labels, including on
    // transports that permit extra fields in a model's response.
    set.taxonomy.clear();
    for finding in &mut set.findings {
        finding.category.clear();
    }
    if let Ok(raw) = serde_json::from_str::<Value>(&output.raw_text) {
        paper.topics = index(&raw, set).unwrap_or_default();
        if ranking {
            paper.priorities = raw["priorities"]
                .as_array()
                .into_iter()
                .flatten()
                .take(5)
                .filter_map(|id| id.as_str().map(str::to_owned))
                .collect();
        }
        for (finding, topic) in set.findings.iter_mut().zip(&paper.topics) {
            finding.category = topic.topic.trim().to_owned();
            if !set.taxonomy.contains(&finding.category) {
                set.taxonomy.push(finding.category.clone());
            }
        }
    }
    let selected = config
        .steps
        .iter()
        .find(|s| s.id == source)
        .map(|s| super::review::reports(s).collect::<HashSet<_>>())
        .unwrap_or_default();
    let reviewers = config
        .steps
        .iter()
        .filter(|s| {
            (!ranking || selected.contains(s.id.as_str()))
                && s.output_schema
                    .as_ref()
                    .is_some_and(crate::auto_review::is_specialist_schema)
        })
        .map(|s| s.id.clone())
        .collect();
    if let Some(synthesis) = super::products::declared_output(outputs, source) {
        if let Ok(comments) = inputs(outputs.iter(), &reviewers)
            .and_then(|inputs| check_comments(&inputs, &synthesis.raw_text))
        {
            // Reconstruct attribution from original inputs even when validation
            // merges two findings or a revised response omits a contributor.
            for f in &mut set.findings {
                let mut sources = Vec::new();
                for comment in &comments {
                    if comment.finding_ids.iter().any(|id| {
                        id == &f.id
                            || decisions.iter().any(|d| {
                                d.finding_id == *id
                                    && d.disposition == "merged_into"
                                    && d.merged_into == f.id
                            })
                    }) && !sources.contains(&comment.reviewer)
                    {
                        sources.push(comment.reviewer.clone())
                    }
                }
                if !sources.is_empty() {
                    f.sources = sources.clone();
                    f.reviewer_ids = sources;
                }
            }
            paper.comments = Some(comments);
        }
    }
    set.paper_review = Some(paper);
}

#[cfg(test)]
mod tests;
