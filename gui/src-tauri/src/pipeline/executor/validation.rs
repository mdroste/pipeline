//! Automatic Review validation. Split only the consolidated findings, never
//! the paper. Each call has independent reader limits, retries and a private
//! view. Recheck the assembled ledger against the original ordered IDs.
use super::finding_lineage::{
    add_usage, finding_lineage, validate_preserved_output, PreservedFinding,
};
use super::step_call::{StepCallFailure, StepCallResult};
use crate::models::StepOutput;
use crate::pipeline::structured::{
    FINDINGS_TAXONOMY_KEY, PRESERVE_FINDINGS_KEY, SCHEMA_REFERENCE_KEY,
};
use crate::pipeline_config::{ArtifactSelector, StepConfig};
use serde_json::{json, Value};

const GROUP_SIZE: usize = 8;
pub(super) const MAX_BATCHES: usize = 40_usize.div_ceil(GROUP_SIZE);

pub(super) const EVIDENCE_RULE: &str = "\n\nThis validation runs unattended. Do not ask the user for instructions or permission. \
Go directly to the cited pages and reuse evidence already inspected. If a read, image or tool limit prevents a required check, \
keep independently supported findings and finish the decision record. For each unresolved finding use deferred_manual_review \
and omit it from the surviving findings. In the reason, identify the claim, the pages or assets still needed and the check to make. \
A limit alone does not refute a claim. Never substitute extracted equations or independent calculations for required visual inspection.";

/// Only the designated automatic validation stage with its single synthesis
/// input has this batching contract. Other designs may need joint decisions.
pub(super) fn batches_enabled(step: &StepConfig) -> bool {
    step.id == "auto_validate"
        && step.prompt.contains("{last_output}")
        && step.output_schema.as_ref().is_some_and(|s| {
            s[PRESERVE_FINDINGS_KEY] == "auto_synthesis"
                && (crate::findings::paper::is_validation(s)
                    || s[SCHEMA_REFERENCE_KEY] == "findings-v2-validation")
        })
        && step.context.include.iter().all(|selector| {
            !matches!(selector, ArtifactSelector::Step {step, ..} if step != "auto_synthesis")
        })
}

pub(super) struct Plan<'a> {
    schema: &'a Value,
    expected: Vec<PreservedFinding>,
    pub(super) groups: Vec<StepOutput>,
}

impl<'a> Plan<'a> {
    pub(super) fn new(
        step: &StepConfig,
        schema: Option<&'a Value>,
        outputs: &[StepOutput],
    ) -> Result<Option<Self>, String> {
        if !batches_enabled(step) {
            return Ok(None);
        }
        let Some(source) = outputs
            .iter()
            .rev()
            .find(|o| o.step_id == "auto_synthesis" && !o.skipped)
        else {
            return Ok(None);
        };
        let schema = schema.ok_or("Missing validation schema")?;
        let input: Value = serde_json::from_str(&source.raw_text).map_err(|e| e.to_string())?;
        let items = input["findings"]
            .as_array()
            .ok_or("Missing consolidated findings")?;
        if items.len() <= GROUP_SIZE {
            return Ok(None);
        }
        if items.len() > GROUP_SIZE * MAX_BATCHES {
            return Err("Consolidation exceeded the Paper Review finding limit".into());
        }
        let expected =
            finding_lineage(&source.raw_text).ok_or("Missing consolidated finding IDs")?;
        let mut groups = Vec::new();
        for chunk in items.chunks(GROUP_SIZE) {
            // Comment decisions remain in the original synthesis for final
            // attribution. No batch can read or judge its siblings' findings.
            let mut subset = json!({"schema_version": input["schema_version"], "findings":chunk});
            if let Some(taxonomy) = input.get("taxonomy") {
                subset["taxonomy"] = taxonomy.clone();
            }
            renumber(&mut subset);
            groups.push(StepOutput {
                step_id: source.step_id.clone(),
                step_label: source.step_label.clone(),
                structured_json: true,
                raw_text: subset.to_string(),
                ..Default::default()
            });
        }
        Ok(Some(Self {
            schema,
            expected,
            groups,
        }))
    }

    pub(super) fn assemble(self, results: Vec<StepOutput>) -> Result<StepOutput, String> {
        if results.len() != self.groups.len() {
            return Err("Incomplete validation batches".into());
        }
        let mut root = empty_product(self.schema);
        let mut topics = Vec::new();
        let mut total = 0usize;
        for result in &results {
            total = total.saturating_add(result.raw_text.len());
            if total > crate::safety::MAX_RUN_OUTPUT_BYTES {
                return Err("Validation batches exceeded the run output limit".into());
            }
            let mut part: Value =
                serde_json::from_str(&result.raw_text).map_err(|e| e.to_string())?;
            for field in ["findings", "validation_dispositions"] {
                root[field].as_array_mut().unwrap().append(
                    part[field]
                        .as_array_mut()
                        .ok_or("Incomplete validation product")?,
                );
            }
            if let Some(labels) = part["topic_index"].as_array_mut() {
                topics.append(labels);
            }
        }
        if !topics.is_empty() && crate::findings::paper::is_validation(self.schema) {
            root["topic_index"] = Value::Array(topics);
        }
        renumber(&mut root);
        let text = validate_preserved_output(self.schema, &self.expected, &root.to_string())?;
        let mut iter = results.into_iter();
        let mut output = iter.next().ok_or("Missing validation batches")?;
        output.raw_text = text;
        for result in iter {
            add_usage(&mut output, &result);
        }
        Ok(output)
    }
}

fn renumber(product: &mut Value) {
    for (index, finding) in product["findings"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .enumerate()
    {
        finding["rank"] = (index + 1).into();
    }
}

fn empty_product(schema: &Value) -> Value {
    let mut product = json!({"schema_version": crate::findings::FINDING_SCHEMA_VERSION, "findings":[], "validation_dispositions":[]});
    if let Some(taxonomy) = schema.get(FINDINGS_TAXONOMY_KEY) {
        product["taxonomy"] = taxonomy.clone();
    }
    product
}

/// Last resort when a provider ignores the final-answer request. Never
/// promote an invalid reply or convert cancellation, billing or transport
/// failures to completed validations.
pub(super) fn handle_exhaustion(
    app: &crate::emit::EventBus,
    schema: Option<&Value>,
    expected: Option<&[PreservedFinding]>,
    prior: &[StepOutput],
    failure: StepCallFailure,
) -> Result<StepCallResult, String> {
    let Some(schema) = schema else {
        return Err(failure.error);
    };
    if !crate::pipeline::api_common::is_validation(Some(schema))
        || !failure
            .error
            .starts_with(crate::pipeline::provider_error::TOOL_LIMIT_MARKER)
    {
        return Err(failure.error);
    }
    if crate::findings::paper::is_consolidation(schema) {
        let mut rows = Vec::new();
        for output in prior.iter().filter(|o| !o.skipped) {
            let doc: Value = serde_json::from_str(&output.raw_text).map_err(|e| e.to_string())?;
            for (index, comment) in doc["findings"]
                .as_array()
                .ok_or("Missing input comments")?
                .iter()
                .enumerate()
            {
                let id = crate::findings::paper::comment_id(&output.step_id, index);
                rows.push(
                    json!({"comment_id":id, "disposition":"deferred", "finding_ids":[],
                    "reason":manual_check_reason(comment,&id)}),
                );
            }
        }
        crate::pipeline::logging::emit(
            app,
            format!(
                "The checker reached its tool limit. {} comments need manual review.",
                rows.len()
            ),
        );
        let product = json!({"schema_version":crate::findings::FINDING_SCHEMA_VERSION,"findings":[],"comment_dispositions":rows});
        let text = crate::pipeline::structured::canonicalize(schema, &product.to_string())?;
        return Ok(StepCallResult {
            text,
            ..*failure.spent
        });
    }
    let Some(expected) = expected else {
        return Err(failure.error);
    };
    let source = schema[PRESERVE_FINDINGS_KEY].as_str().unwrap_or_default();
    let original = prior
        .iter()
        .rev()
        .find(|o| !o.skipped && super::schedule::base_id(&o.step_id) == source)
        .and_then(|o| serde_json::from_str::<Value>(&o.raw_text).ok());
    let mut product = empty_product(schema);
    product["validation_dispositions"] = Value::Array(
        expected
            .iter()
            .enumerate()
            .map(|(index, item)| {
                let finding = original
                    .as_ref()
                    .map(|doc| &doc["findings"][index])
                    .filter(|f| f["id"] == item.id)
                    .unwrap_or(&Value::Null);
                json!({
                    "finding_id": item.id, "disposition":"deferred_manual_review",
                    "reason":manual_check_reason(finding,&item.id)
                })
            })
            .collect(),
    );
    let text = validate_preserved_output(schema, expected, &product.to_string())?;
    crate::pipeline::logging::emit(
        app,
        format!(
            "Validation reached its tool limit. {} findings need manual review.",
            expected.len()
        ),
    );
    Ok(StepCallResult {
        text,
        ..*failure.spent
    })
}

fn manual_check_reason(finding: &Value, id: &str) -> String {
    let title: String = finding["title"]
        .as_str()
        .unwrap_or(id)
        .chars()
        .take(250)
        .collect();
    let pages = finding["evidence"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|e| e["page"].as_u64())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .map(|n| n.to_string())
        .collect::<Vec<_>>();
    let location = match pages.as_slice() {
        [] => "the cited evidence".into(),
        [page] => format!("page {page}"),
        _ => format!("pages {}", pages.join(", ")),
    };
    format!("Check “{title}” against {location}. The validator reached its tool limit before returning a decision.")
}

#[cfg(test)]
#[path = "tests/validation.rs"]
mod tests;
