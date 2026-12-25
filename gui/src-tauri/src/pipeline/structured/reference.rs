//! Replaces a schema's reference to one of Pipeline's own contracts with the
//! contract itself.

use super::{validate_schema, FINDINGS_TAXONOMY_KEY, SCHEMA_REFERENCE_KEY};

/// Resolve a step schema's live contract reference, carrying every other root
/// `x-pipeline-*` marker (for example the preserve-findings lineage marker)
/// onto the resolved contract. Schemas without the marker return unchanged.
pub fn resolve_schema_reference(schema: &serde_json::Value) -> Result<serde_json::Value, String> {
    // Validate before resolution so structural siblings cannot disappear when
    // the live contract replaces the stored reference. Every caller (save,
    // preview, rerun, and dispatch) consequently gets the same fail-closed
    // behavior.
    validate_schema(schema)?;
    let Some(reference) = schema.get(SCHEMA_REFERENCE_KEY) else {
        return Ok(schema.clone());
    };
    let reference = reference
        .as_str()
        .ok_or_else(|| format!("$.{SCHEMA_REFERENCE_KEY}: expected a string"))?;
    use crate::findings::review;
    if matches!(reference, review::COMMENTS | review::CHECK | review::RANK)
        && schema.as_object().unwrap().keys().any(|k| {
            k.starts_with("x-pipeline-")
                && k != SCHEMA_REFERENCE_KEY
                && k != review::SIZE
                && k != review::MODE
        })
    {
        return Err("A review stage cannot combine different schema contracts".into());
    }
    let mut resolved = match reference {
        review::COMMENTS => {
            review::comment_schema(schema.get(review::MODE).and_then(|m| m.as_str()))
        }
        review::CHECK => review::checked_schema(),
        review::RANK => review::ranked_schema(),
        "findings-v1" => crate::findings::legacy_output_schema(),
        "findings-v2" => {
            let taxonomy = schema
                .get(FINDINGS_TAXONOMY_KEY)
                .and_then(serde_json::Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_else(|| crate::findings::CATEGORIES.map(str::to_string).to_vec());
            crate::findings::output_schema_for_taxonomy(&taxonomy)
        }
        "findings-v2-validation" => {
            let taxonomy = schema
                .get(FINDINGS_TAXONOMY_KEY)
                .and_then(serde_json::Value::as_array)
                .map(|values| {
                    values
                        .iter()
                        .filter_map(serde_json::Value::as_str)
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_else(|| crate::findings::CATEGORIES.map(str::to_string).to_vec());
            crate::findings::validation_output_schema_for_taxonomy(&taxonomy)
        }
        other => {
            return Err(format!(
                "$.{SCHEMA_REFERENCE_KEY}: unknown Pipeline schema reference '{other}'"
            ))
        }
    };
    if let (Some(source), Some(target)) = (schema.as_object(), resolved.as_object_mut()) {
        for (key, value) in source {
            if key.starts_with("x-pipeline-")
                && key != SCHEMA_REFERENCE_KEY
                && key != review::SIZE
                && key != review::MODE
            {
                target.insert(key.clone(), value.clone());
            }
        }
    }
    validate_schema(&resolved)?;
    Ok(resolved)
}
