//! Checks a schema against the dialect Pipeline accepts, before any provider
//! sees it. Its messages are shown in the workflow designer.

use super::{
    json_type, type_matches, FINDINGS_TAXONOMY_KEY, FINDINGS_VERSION_KEY, MAX_SCHEMA_DEPTH,
    PRESERVE_FINDINGS_KEY, SCHEMA_REFERENCE_KEY, VALIDATION_LEDGER_KEY,
};

const SUPPORTED_TYPES: &[&str] = &[
    "object", "array", "string", "number", "integer", "boolean", "null",
];

const SUPPORTED_KEYWORDS: &[&str] = &[
    crate::pipeline::editorial::STAGE_KEY,
    "type",
    "enum",
    "minItems",
    "maxItems",
    "minLength",
    "uniqueItems",
    "title",
    "description",
    "required",
    "properties",
    "items",
    "x-pipeline-contract",
    "x-pipeline-catalog",
    "x-pipeline-catalog-policy",
    "x-pipeline-adaptive-agent-count",
    FINDINGS_VERSION_KEY,
    FINDINGS_TAXONOMY_KEY,
    VALIDATION_LEDGER_KEY,
    PRESERVE_FINDINGS_KEY,
    SCHEMA_REFERENCE_KEY,
    crate::findings::review::SIZE,
    crate::findings::review::MODE,
];

/// Validate the portable schema dialect. Artifact roots must be objects and
/// unknown keywords are rejected rather than silently ignored.
pub fn validate_schema(schema: &serde_json::Value) -> Result<(), String> {
    validate_schema_at(schema, "$", 0)
}

fn validate_schema_at(schema: &serde_json::Value, path: &str, depth: usize) -> Result<(), String> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err(format!(
            "{path}: schema nesting exceeds the {MAX_SCHEMA_DEPTH}-level safety limit"
        ));
    }
    let object = schema
        .as_object()
        .ok_or_else(|| format!("{path}: schema must be a JSON object"))?;
    for keyword in object.keys() {
        if !SUPPORTED_KEYWORDS.contains(&keyword.as_str()) {
            return Err(format!(
                "{path}.{keyword}: unsupported keyword in Pipeline's portable schema dialect"
            ));
        }
    }
    let declared_type = match object.get("type") {
        Some(serde_json::Value::String(ty)) if SUPPORTED_TYPES.contains(&ty.as_str()) => {
            Some(ty.as_str())
        }
        Some(serde_json::Value::String(ty)) => {
            return Err(format!("{path}.type: unsupported type '{ty}'"));
        }
        Some(_) => return Err(format!("{path}.type: expected a string")),
        None => None,
    };
    if depth == 0 && declared_type != Some("object") {
        return Err(format!(
            "{path}.type: artifact schema root must explicitly be 'object' for all-provider portability"
        ));
    }

    for keyword in ["title", "description"] {
        if object.get(keyword).is_some_and(|value| !value.is_string()) {
            return Err(format!("{path}.{keyword}: expected a string"));
        }
    }
    check_pipeline_markers(object, path, depth, declared_type)?;

    if let Some(values) = object.get("enum") {
        let values = values
            .as_array()
            .ok_or_else(|| format!("{path}.enum: expected a non-empty array"))?;
        if values.is_empty() {
            return Err(format!("{path}.enum: expected a non-empty array"));
        }
        let mut seen = std::collections::HashSet::new();
        for (index, value) in values.iter().enumerate() {
            let encoded = serde_json::to_string(value)
                .map_err(|error| format!("{path}.enum[{index}]: {error}"))?;
            if !seen.insert(encoded) {
                return Err(format!("{path}.enum: duplicate value at index {index}"));
            }
            if let Some(ty) = declared_type {
                if !type_matches(ty, value) {
                    return Err(format!(
                        "{path}.enum[{index}]: expected type {ty}, got {}",
                        json_type(value)
                    ));
                }
            }
        }
    }

    if let Some(required) = object.get("required") {
        if declared_type.is_some_and(|ty| ty != "object") {
            return Err(format!("{path}.required: only valid for an object schema"));
        }
        let required = required
            .as_array()
            .ok_or_else(|| format!("{path}.required: expected an array of unique strings"))?;
        let mut seen = std::collections::HashSet::new();
        for (index, key) in required.iter().enumerate() {
            let key = key
                .as_str()
                .ok_or_else(|| format!("{path}.required[{index}]: expected a string"))?;
            if !seen.insert(key) {
                return Err(format!("{path}.required: duplicate property '{key}'"));
            }
        }
    }

    if let Some(properties) = object.get("properties") {
        if declared_type.is_some_and(|ty| ty != "object") {
            return Err(format!(
                "{path}.properties: only valid for an object schema"
            ));
        }
        let properties = properties
            .as_object()
            .ok_or_else(|| format!("{path}.properties: expected an object"))?;
        for (key, child) in properties {
            validate_schema_at(child, &format!("{path}.properties.{key}"), depth + 1)?;
        }
    }

    if let Some(items) = object.get("items") {
        if declared_type.is_some_and(|ty| ty != "array") {
            return Err(format!("{path}.items: only valid for an array schema"));
        }
        validate_schema_at(items, &format!("{path}.items"), depth + 1)?;
    }
    for keyword in ["minItems", "maxItems"] {
        if let Some(limit) = object.get(keyword) {
            if declared_type.is_some_and(|ty| ty != "array") {
                return Err(format!("{path}.{keyword}: only valid for an array schema"));
            }
            if limit.as_u64().is_none() {
                return Err(format!("{path}.{keyword}: expected a non-negative integer"));
            }
        }
    }
    if let Some(limit) = object.get("minLength") {
        // Host-owned like uniqueItems: enforced on the returned value and
        // deliberately not projected into provider schemas.
        if declared_type.is_some_and(|ty| ty != "string") {
            return Err(format!("{path}.minLength: only valid for a string schema"));
        }
        if limit.as_u64().is_none() {
            return Err(format!("{path}.minLength: expected a non-negative integer"));
        }
    }
    if let (Some(min), Some(max)) = (
        object.get("minItems").and_then(|value| value.as_u64()),
        object.get("maxItems").and_then(|value| value.as_u64()),
    ) {
        if min > max {
            return Err(format!("{path}: minItems cannot exceed maxItems"));
        }
    }
    if let Some(unique) = object.get("uniqueItems") {
        if declared_type.is_some_and(|ty| ty != "array") {
            return Err(format!(
                "{path}.uniqueItems: only valid for an array schema"
            ));
        }
        if !unique.is_boolean() {
            return Err(format!("{path}.uniqueItems: expected a boolean"));
        }
    }
    Ok(())
}

/// Pipeline's own `x-pipeline-*` markers on one schema node. The order of the
/// checks decides which mistake the workflow designer reports first.
fn check_pipeline_markers(
    object: &serde_json::Map<String, serde_json::Value>,
    path: &str,
    depth: usize,
    declared_type: Option<&str>,
) -> Result<(), String> {
    for keyword in [
        "x-pipeline-contract",
        "x-pipeline-catalog",
        "x-pipeline-catalog-policy",
        PRESERVE_FINDINGS_KEY,
        SCHEMA_REFERENCE_KEY,
        VALIDATION_LEDGER_KEY,
    ] {
        if object.get(keyword).is_some_and(|value| !value.is_string()) {
            return Err(format!("{path}.{keyword}: expected a string"));
        }
    }
    if let Some(stage) = object.get(crate::pipeline::editorial::STAGE_KEY) {
        if depth != 0
            || !stage
                .as_str()
                .is_some_and(crate::pipeline::editorial::is_stage)
        {
            return Err(format!(
                "{path}: unsupported or nested editorial contract stage"
            ));
        }
    }
    if depth > 0 {
        for keyword in [
            "x-pipeline-contract",
            "x-pipeline-catalog-policy",
            "x-pipeline-adaptive-agent-count",
            FINDINGS_VERSION_KEY,
            FINDINGS_TAXONOMY_KEY,
            VALIDATION_LEDGER_KEY,
            PRESERVE_FINDINGS_KEY,
            SCHEMA_REFERENCE_KEY,
        ] {
            if object.contains_key(keyword) {
                return Err(format!("{path}.{keyword}: only valid at the schema root"));
            }
        }
    }
    use crate::findings::review;
    if let Some(mode) = object.get(review::MODE) {
        if depth != 0
            || !matches!(
                (
                    object.get(SCHEMA_REFERENCE_KEY).and_then(|k| k.as_str()),
                    mode.as_str()
                ),
                (
                    Some(review::COMMENTS),
                    Some("compact" | "challenge" | "sources")
                ) | (Some(review::CHECK), Some("focused" | "selective"))
            )
        {
            return Err(format!("{path}: invalid review mode for this stage"));
        }
    }
    if let Some(size) = object.get(crate::findings::review::SIZE) {
        if depth != 0
            || object.get(SCHEMA_REFERENCE_KEY).and_then(|s| s.as_str())
                != Some(crate::findings::review::CHECK)
            || !matches!(size.as_u64(), Some(1..=24))
        {
            return Err(format!(
                "{path}: group size must be 1–24 on checked-findings"
            ));
        }
    }
    if object.contains_key(SCHEMA_REFERENCE_KEY) {
        // A reference stands in for the whole contract; structural keywords
        // beside it would be silently discarded on resolution.
        if let Some(extra) = object.keys().find(|key| {
            !key.starts_with("x-pipeline-")
                && !matches!(key.as_str(), "type" | "title" | "description")
        }) {
            return Err(format!(
                "{path}.{extra}: a schema reference replaces the whole contract; remove structural keywords or the {SCHEMA_REFERENCE_KEY} marker"
            ));
        }
    }
    if let Some(contract) = object
        .get("x-pipeline-contract")
        .and_then(serde_json::Value::as_str)
    {
        if contract != crate::auto_review::AUTO_REVIEW_CONTRACT {
            return Err(format!(
                "{path}.x-pipeline-contract: unsupported contract '{contract}'"
            ));
        }
    }
    if let Some(catalog) = object
        .get("x-pipeline-catalog")
        .and_then(serde_json::Value::as_str)
    {
        if declared_type != Some("string") {
            return Err(format!(
                "{path}.x-pipeline-catalog: catalog-backed values must have type 'string'"
            ));
        }
        if ![
            crate::auto_review::SUBJECT_CATALOG,
            crate::auto_review::METHOD_CATALOG,
            crate::auto_review::GENRE_CATALOG,
        ]
        .contains(&catalog)
        {
            return Err(format!(
                "{path}.x-pipeline-catalog: unknown Pipeline catalog '{catalog}'"
            ));
        }
    }
    if object
        .get("x-pipeline-catalog-policy")
        .and_then(serde_json::Value::as_str)
        .is_some_and(|policy| policy != "live")
    {
        return Err(format!(
            "{path}.x-pipeline-catalog-policy: only 'live' is supported"
        ));
    }
    if object
        .get("x-pipeline-adaptive-agent-count")
        .is_some_and(|value| value.as_u64().is_none())
    {
        return Err(format!(
            "{path}.x-pipeline-adaptive-agent-count: expected a non-negative integer"
        ));
    }
    if object
        .get(FINDINGS_VERSION_KEY)
        .is_some_and(|value| value.as_u64().is_none())
    {
        return Err(format!(
            "{path}.{FINDINGS_VERSION_KEY}: expected a non-negative integer"
        ));
    }
    if let Some(taxonomy) = object.get(FINDINGS_TAXONOMY_KEY) {
        let taxonomy = taxonomy
            .as_array()
            .ok_or_else(|| format!("{path}.{FINDINGS_TAXONOMY_KEY}: expected an array"))?;
        if taxonomy.is_empty()
            || taxonomy
                .iter()
                .any(|value| value.as_str().is_none_or(|value| value.trim().is_empty()))
        {
            return Err(format!(
                "{path}.{FINDINGS_TAXONOMY_KEY}: expected non-empty strings"
            ));
        }
        let unique = taxonomy
            .iter()
            .filter_map(serde_json::Value::as_str)
            .collect::<std::collections::HashSet<_>>();
        if unique.len() != taxonomy.len() {
            return Err(format!(
                "{path}.{FINDINGS_TAXONOMY_KEY}: taxonomy values must be unique"
            ));
        }
    }
    Ok(())
}
