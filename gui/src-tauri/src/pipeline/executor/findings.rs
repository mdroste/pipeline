//! Ordered finding lineage, validation dispositions and fan-out collapse.
use super::checkpoints::OutputBudget;
use super::outputs::effective_output_schema;
use super::units::{artifact_fan_out_elements, artifact_item_suffix};
use crate::models::StepOutput;
use crate::pipeline_config::StepConfig;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PreservedFinding {
    pub(super) id: String,
    pub(super) before_hash: String,
}

/// Ordered finding ids of a canonical `{findings: [...]}` artifact. Returns
/// None when the text is not findings-shaped JSON.
pub(super) fn finding_ids(text: &str) -> Option<Vec<String>> {
    let value = serde_json::from_str::<serde_json::Value>(text.trim()).ok()?;
    let findings = value.get("findings")?.as_array()?;
    Some(
        findings
            .iter()
            .map(|finding| {
                finding
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default()
                    .to_string()
            })
            .collect(),
    )
}

pub(super) fn normalized_finding_hash(value: &serde_json::Value) -> Result<String, String> {
    use sha2::{Digest as _, Sha256};

    fn sort(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(object) => {
                object.remove("rank");
                let mut entries = std::mem::take(object).into_iter().collect::<Vec<_>>();
                entries.sort_by(|(left, _), (right, _)| left.cmp(right));
                for (key, mut child) in entries {
                    sort(&mut child);
                    object.insert(key, child);
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(sort),
            _ => {}
        }
    }

    let mut normalized = value.clone();
    sort(&mut normalized);
    let bytes = serde_json::to_vec(&normalized)
        .map_err(|error| format!("could not hash finding: {error}"))?;
    Ok(format!("sha256:{:x}", Sha256::digest(bytes)))
}

/// The artifact `step` fans out over when its schema preserves the findings
/// of that same source, so each unit validates one source finding.
pub(super) fn preserving_fan_out_source<'s>(
    step: &'s StepConfig,
    schema: &serde_json::Value,
) -> Option<&'s crate::pipeline_config::ForEachArtifact> {
    let source = step.for_each.as_ref()?.artifact.as_ref()?;
    (schema
        .get(crate::pipeline::structured::PRESERVE_FINDINGS_KEY)
        .and_then(serde_json::Value::as_str)
        == Some(source.step.as_str()))
    .then_some(source)
}

/// Every source element of a findings fan-out, across all of the source
/// step's outputs and ignoring the dispatch cap. Units and merge groups are
/// numbered by position in this list, so reassembly and merge checks both
/// read it.
pub(super) fn complete_fan_out_elements(
    step: &StepConfig,
    source: &crate::pipeline_config::ForEachArtifact,
    upstream_outputs: &[StepOutput],
    app: &crate::emit::EventBus,
) -> Result<Vec<serde_json::Value>, String> {
    let Some(for_each) = &step.for_each else {
        return Ok(Vec::new());
    };
    let sources = super::units::source_artifacts(upstream_outputs, &source.step);
    // The dispatch cap limits model work, never the preserved source ledger.
    let mut complete_source = for_each.clone();
    complete_source.max = u32::MAX;
    artifact_fan_out_elements(step, source, &complete_source, &sources, app)
        .map(|(elements, _)| elements)
}

/// The lineage a merged fan-out group (`{step}/item_NNN`) must keep: the
/// source finding that item was dispatched for.
pub(super) fn merge_group_lineage(
    step_id: &str,
    group: &str,
    elements: &Result<Vec<serde_json::Value>, String>,
) -> Result<Option<Vec<PreservedFinding>>, String> {
    let elements = elements.as_ref().map_err(Clone::clone)?;
    let index = group
        .strip_prefix(&format!("{step_id}/item_"))
        .and_then(|suffix| suffix.parse::<usize>().ok())
        .and_then(|n| n.checked_sub(1))
        .ok_or("Merge group has no original fan-out item identity")?;
    let element = elements
        .get(index)
        .ok_or("Merge group is outside the source findings")?;
    finding_lineage(&serde_json::json!({"findings":[element]}).to_string())
        .ok_or_else(|| "Original fan-out item has no finding identity".to_string())
        .map(Some)
}

pub(super) fn finding_lineage(text: &str) -> Option<Vec<PreservedFinding>> {
    let value = serde_json::from_str::<serde_json::Value>(text.trim()).ok()?;
    let findings = value.get("findings")?.as_array()?;
    findings
        .iter()
        .map(|finding| {
            Some(PreservedFinding {
                id: finding.get("id")?.as_str()?.to_string(),
                before_hash: normalized_finding_hash(finding).ok()?,
            })
        })
        .collect()
}

pub(super) fn preserved_finding_ids(
    step_id: &str,
    output_schema: Option<&serde_json::Value>,
    prior_outputs: &[StepOutput],
) -> Result<Option<Vec<PreservedFinding>>, String> {
    let Some(target) = output_schema
        .and_then(|schema| schema.get(crate::pipeline::structured::PRESERVE_FINDINGS_KEY))
        .and_then(serde_json::Value::as_str)
    else {
        return Ok(None);
    };
    let output = prior_outputs
        .iter()
        .rev()
        .find(|output| {
            !output.skipped
                && output.step_id.split('/').next().unwrap_or(&output.step_id) == target
        })
        .ok_or_else(|| {
            format!(
                "Step '{step_id}' preserves findings from '{target}', but that required artifact is unavailable"
            )
        })?;
    let ids = finding_lineage(&output.raw_text).ok_or_else(|| {
        format!(
            "Step '{step_id}' preserves findings from '{target}', but that artifact is not canonical findings JSON"
        )
    })?;
    Ok(Some(ids))
}

/// Host-owned lineage invariant for findings-filtering steps: every returned
/// finding must keep its exact input id, in the input's relative order, with
/// no additions. This is the contract the validate prompt states; enforcing it
/// here keeps id lineage (annotations, the Projects ledger) intact even when a
/// model renumbers or invents findings.
pub(super) fn check_finding_lineage(
    expected: &[PreservedFinding],
    canonical: &str,
) -> Result<(), String> {
    let Some(actual) = finding_ids(canonical) else {
        return Err("the response is not a findings artifact, so its finding ids cannot be verified against the upstream product".to_string());
    };
    let mut remaining = expected.iter().map(|finding| &finding.id);
    for id in &actual {
        if !remaining.any(|candidate| candidate == id) {
            return Err(format!(
                "finding id '{id}' does not continue the upstream findings product in order; \
                 keep every surviving finding's exact input id and original order, and do not add findings"
            ));
        }
    }
    Ok(())
}

pub(super) fn check_validation_dispositions(
    schema: &serde_json::Value,
    expected: &[PreservedFinding],
    canonical: &str,
) -> Result<String, String> {
    let mut value = serde_json::from_str::<serde_json::Value>(canonical)
        .map_err(|error| format!("validation artifact is not valid JSON: {error}"))?;
    let output_findings = value
        .get("findings")
        .and_then(serde_json::Value::as_array)
        .ok_or("validation artifact has no findings array")?;
    let output_by_id = output_findings
        .iter()
        .filter_map(|finding| Some((finding.get("id")?.as_str()?.to_string(), finding.clone())))
        .collect::<std::collections::HashMap<_, _>>();
    let dispositions = value
        .get_mut("validation_dispositions")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or("validation artifact has no validation_dispositions array")?;
    if dispositions.len() != expected.len() {
        return Err(format!(
            "validation ledger must contain exactly one disposition for each of {} input findings; it contains {}",
            expected.len(),
            dispositions.len()
        ));
    }

    let paper_review = crate::findings::paper::is_validation(schema);
    let mut seen = std::collections::HashSet::new();
    for (index, (entry, input)) in dispositions.iter_mut().zip(expected).enumerate() {
        let entry = entry
            .as_object_mut()
            .ok_or_else(|| format!("validation_dispositions[{index}] must be an object"))?;
        let id = entry
            .get("finding_id")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        if id != input.id {
            return Err(format!(
                "validation_dispositions[{index}].finding_id must be '{}' to cover every input finding in order",
                input.id
            ));
        }
        if !seen.insert(id.to_string()) {
            return Err(format!("validation ledger repeats finding id '{id}'"));
        }
        let disposition = entry
            .get("disposition")
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default();
        let output = output_by_id.get(id);
        match disposition {
            "retained" | "revised" => {
                let output = output.ok_or_else(|| {
                    format!("finding '{id}' is marked {disposition} but is absent from findings")
                })?;
                let after_hash = normalized_finding_hash(output)?;
                // Paper Review can edit citations while keeping the same objection.
                // The model decides whether it survives. The host records whether
                // its content changed, ignoring rank renumbering.
                if paper_review {
                    let actual = if after_hash == input.before_hash {
                        "retained"
                    } else {
                        "revised"
                    };
                    entry.insert("disposition".into(), actual.into());
                } else if disposition == "retained" && after_hash != input.before_hash {
                    return Err(format!(
                        "finding '{id}' changed but is marked retained; use revised"
                    ));
                } else if disposition == "revised" && after_hash == input.before_hash {
                    return Err(format!(
                        "finding '{id}' is unchanged but is marked revised; use retained"
                    ));
                }
                entry.insert(
                    "after_hash".to_string(),
                    serde_json::Value::String(after_hash),
                );
            }
            "merged_into" => {
                if output.is_some() {
                    return Err(format!(
                        "finding '{id}' is marked merged_into but still appears in findings"
                    ));
                }
                let target = entry
                    .get("merged_into")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or_default();
                if target == id || !output_by_id.contains_key(target) {
                    return Err(format!(
                        "finding '{id}' must merge into a different surviving finding id"
                    ));
                }
            }
            "deferred_manual_review" => {
                if let Some(output) = output {
                    if normalized_finding_hash(output)? != input.before_hash {
                        return Err(format!("Deferred finding '{id}' must remain unchanged"));
                    }
                }
            }
            "rejected_false_positive" | "unverified_missing_evidence" => {
                if output.is_some() {
                    return Err(format!(
                        "finding '{id}' is marked {disposition} but still appears in findings"
                    ));
                }
            }
            _ => return Err(format!("finding '{id}' has an unsupported disposition")),
        }
        entry.insert(
            "before_hash".to_string(),
            serde_json::Value::String(input.before_hash.clone()),
        );
    }
    serde_json::to_string_pretty(&value)
        .map_err(|error| format!("failed to publish validation ledger: {error}"))
}

/// Deterministically reassemble a findings-preserving artifact fan-out. Each
/// unit judged exactly one upstream element, so the step's product is the
/// ordered concatenation of unit results — no merge model involved. An
/// element whose unit failed or returned an unusable product keeps its
/// original, unvalidated finding rather than silently disappearing.
pub(super) fn collapse_findings_fan_out(
    app: &crate::emit::EventBus,
    steps: &[&StepConfig],
    upstream_outputs: &[StepOutput],
    mut outputs: Vec<StepOutput>,
    output_budget: &Arc<OutputBudget>,
) -> Vec<StepOutput> {
    for step in steps {
        let Some(for_each) = &step.for_each else {
            continue;
        };
        let Ok(Some(schema)) = effective_output_schema(step) else {
            continue;
        };
        let Some(source) = preserving_fan_out_source(step, &schema) else {
            continue;
        };
        let Ok(elements) = complete_fan_out_elements(step, source, upstream_outputs, app) else {
            continue;
        };
        if elements.is_empty() {
            continue;
        }
        // Units exist only for the elements dispatch picked under the cap.
        let dispatched = (for_each.max.max(1) as usize).min(elements.len());
        let mut capped = 0usize;

        let (units, mut kept): (Vec<StepOutput>, Vec<StepOutput>) =
            outputs.into_iter().partition(|output| {
                output.step_id.split('/').next().unwrap_or(&output.step_id) == step.id
            });

        let mut combined = Vec::new();
        let mut dispositions = Vec::new();
        let mut unvalidated = 0usize;
        for (index, element) in elements.iter().enumerate() {
            let key = format!("{}/{}", step.id, artifact_item_suffix(index));
            // Exact key first (single agent, or a merged multi-agent group);
            // otherwise the lexically first per-agent unit for determinism.
            let unit = units
                .iter()
                .filter(|unit| {
                    !unit.skipped
                        && (unit.step_id == key
                            || unit
                                .step_id
                                .strip_prefix(&key)
                                .is_some_and(|rest| rest.starts_with('/')))
                })
                .min_by(|a, b| a.step_id.cmp(&b.step_id));
            let baseline = serde_json::json!({"findings":[element]});
            let lineage = finding_lineage(&baseline.to_string()).unwrap_or_default();
            let unit_value = unit.and_then(|unit| {
                validate_preserved_output(&schema, &lineage, &unit.raw_text)
                    .ok()
                    .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            });
            let unit_findings = unit_value
                .as_ref()
                .and_then(|value| value.get("findings")?.as_array().cloned());
            match unit_findings {
                Some(findings) => {
                    combined.extend(findings);
                    // Carry each unit's validation ledger into the step product.
                    if let Some(ledger) = unit_value
                        .as_ref()
                        .and_then(|value| value.get("validation_dispositions")?.as_array())
                    {
                        dispositions.extend(ledger.iter().cloned());
                    }
                }
                None => {
                    if element.is_object() {
                        combined.push(element.clone());
                        let reason = if index >= dispatched {
                            capped += 1;
                            "not validated: the fan-out item limit was reached before this finding"
                        } else {
                            unvalidated += 1;
                            "fan-out unit produced no usable verdict"
                        };
                        if let Some(id) = element.get("id").filter(|id| id.is_string()) {
                            dispositions.push(serde_json::json!({
                                "finding_id": id,
                                "disposition": "deferred_manual_review",
                                "reason": reason
                            }));
                        }
                    }
                }
            }
        }
        if unvalidated > 0 {
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({ "line": format!(
                    "WARNING: {unvalidated} of {dispatched} dispatched fan-out unit(s) for step '{}' produced no usable verdict; their original findings are kept unvalidated.",
                    step.label
                )}),
            );
        }
        if capped > 0 {
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({ "line": format!(
                    "{capped} finding(s) beyond the item limit of step '{}' were kept unvalidated.",
                    step.label
                )}),
            );
        }
        // Assemble the root the step's contract requires (schema_version,
        // taxonomy, canonical ranks, and the ledger when the contract has one),
        // so resumes and downstream consumers read a conformant artifact.
        for (index, finding) in combined.iter_mut().enumerate() {
            if let Some(object) = finding.as_object_mut() {
                object.insert("rank".into(), serde_json::json!(index + 1));
            }
        }
        let mut root = serde_json::Map::new();
        root.insert(
            "schema_version".into(),
            serde_json::json!(crate::findings::FINDING_SCHEMA_VERSION),
        );
        root.insert(
            "taxonomy".into(),
            schema
                .get(crate::pipeline::structured::FINDINGS_TAXONOMY_KEY)
                .cloned()
                .unwrap_or_else(|| serde_json::json!(crate::findings::CATEGORIES)),
        );
        root.insert("findings".into(), serde_json::Value::Array(combined));
        if schema
            .get(crate::pipeline::structured::VALIDATION_LEDGER_KEY)
            .is_some()
        {
            root.insert(
                "validation_dispositions".into(),
                serde_json::Value::Array(dispositions),
            );
        }
        let combined_value = serde_json::Value::Object(root);
        let raw_text = match serde_json::to_string_pretty(&combined_value) {
            Ok(text) => text,
            Err(error) => {
                let _ = app.emit_event(
                    "pipeline:log",
                    serde_json::json!({ "line": format!(
                        "WARNING: could not assemble fan-out findings for step '{}' ({error}); keeping per-unit outputs.",
                        step.label
                    )}),
                );
                kept.extend(units);
                outputs = kept;
                continue;
            }
        };

        let baseline = serde_json::json!({"findings": elements});
        let checked = validate_preserved_output(
            &schema,
            &finding_lineage(&baseline.to_string()).unwrap_or_default(),
            &raw_text,
        );
        if let Err(error) = &checked {
            // Rejected products never become downstream context.
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({ "line": format!(
                    "WARNING: assembled fan-out findings for step '{}' do not satisfy its output contract ({error}); keeping per-unit outputs.",
                    step.label
                )}),
            );
            kept.extend(units);
            outputs = kept;
            continue;
        }
        let raw_text = checked.expect("checked assembled findings");
        let mut assembled = StepOutput {
            step_id: step.id.clone(),
            step_label: step.label.clone(),
            phase: "parallel".to_string(),
            raw_text,
            structured_json: true,
            ..Default::default()
        };
        for unit in &units {
            add_usage(&mut assembled, unit);
        }
        if let Some(first) = units.first() {
            assembled.agent = first.agent.clone();
            assembled.provider = first.provider.clone();
            assembled.model = first.model.clone();
            assembled.model_transport = first.model_transport.clone();
            assembled.model_policy = first.model_policy.clone();
            assembled.model_source = first.model_source.clone();
            assembled.model_catalog_updated_at = first.model_catalog_updated_at.clone();
        }
        if let Err(error) = output_budget.reserve(&assembled) {
            let _ = app.emit_event(
                "pipeline:log",
                serde_json::json!({ "line": format!(
                    "WARNING: assembled fan-out findings for step '{}' exceed the run output budget ({error}); keeping per-unit outputs.",
                    step.label
                )}),
            );
            kept.extend(units);
            outputs = kept;
            continue;
        }
        let _ = app.emit_event(
            "pipeline:log",
            serde_json::json!({ "line": format!(
                "Assembled {} finding(s) from {} fan-out unit(s) for step '{}'.",
                combined_value["findings"].as_array().map_or(0, Vec::len),
                elements.len(),
                step.label
            )}),
        );
        kept.push(assembled);
        outputs = kept;
    }
    outputs
}

/// Apply the same host-owned invariants at every replacement boundary.
pub(super) fn validate_preserved_output(
    schema: &serde_json::Value,
    expected: &[PreservedFinding],
    text: &str,
) -> Result<String, String> {
    let canonical = crate::pipeline::structured::canonicalize(schema, text)?;
    check_finding_lineage(expected, &canonical)?;
    if schema
        .get(crate::pipeline::structured::VALIDATION_LEDGER_KEY)
        .is_some()
    {
        check_validation_dispositions(schema, expected, &canonical)
    } else {
        Ok(canonical)
    }
}

/// Include all provider records, including retries and usage-limit backups.
pub(super) fn add_usage(assembled: &mut StepOutput, unit: &StepOutput) {
    assembled.duration_secs = assembled.duration_secs.saturating_add(unit.duration_secs);
    assembled.input_tokens = assembled.input_tokens.saturating_add(unit.input_tokens);
    assembled.output_tokens = assembled.output_tokens.saturating_add(unit.output_tokens);
    assembled.cached_input_tokens = assembled
        .cached_input_tokens
        .saturating_add(unit.cached_input_tokens);
    assembled.cache_write_input_tokens = assembled
        .cache_write_input_tokens
        .saturating_add(unit.cache_write_input_tokens);
    assembled.model_round_trips = assembled
        .model_round_trips
        .saturating_add(unit.model_round_trips);
    assembled.tool_calls.add_counts(unit.tool_calls);
    assembled.attempt_count = assembled.attempt_count.saturating_add(unit.attempt_count);
    assembled.calls.extend(unit.calls.iter().cloned());
}
