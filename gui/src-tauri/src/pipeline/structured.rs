//! Pipeline's deliberately small, provider-portable JSON Schema dialect.
//!
//! Artifact schemas have an object root and may use `type`, `enum`, `required`,
//! `properties`, `items`, `minItems`, `maxItems`, `uniqueItems`, `title`, and
//! `description`, plus the documented `x-pipeline-*` extensions. The validator
//! fails closed on every other keyword: accepting a constraint that is later
//! discarded by a provider would make the editor promise an unenforced contract.

mod dialect;
mod provider;
mod reference;

pub use dialect::validate_schema;
pub use provider::{
    anthropic_schema, codex_schema, prepare_codex_schema_file, provider_schema,
    provider_schema_json, strip_optional_nulls, MAX_PROVIDER_SCHEMA_BYTES,
};
pub use reference::resolve_schema_reference;

const MAX_SCHEMA_DEPTH: usize = 32;

/// Root-only marker resolving to a live host-owned contract at dispatch, the
/// way catalog references resolve to live enums. A profile stores only the
/// reference, so host contract improvements reach saved workflows without a
/// migration. `findings-v1` remains readable for legacy workflows;
/// `findings-v2` is the strict release contract.
pub const SCHEMA_REFERENCE_KEY: &str = "x-pipeline-schema";
pub const FINDINGS_VERSION_KEY: &str = "x-pipeline-findings-version";
pub const FINDINGS_TAXONOMY_KEY: &str = "x-pipeline-findings-taxonomy";
pub const VALIDATION_LEDGER_KEY: &str = "x-pipeline-validation-ledger";

/// Root-only marker on a step output schema naming an upstream step whose
/// findings ids the response must preserve as an ordered subsequence. The
/// check is host-owned: providers never see the keyword, and a violating
/// response is rejected and retried like any schema failure.
pub const PRESERVE_FINDINGS_KEY: &str = "x-pipeline-preserve-findings-from";

/// Pull a JSON value out of a model's text response: the whole string, any
/// fenced block, or any object/array embedded in prose. Candidates are tried
/// in source order, so malformed prose before a valid payload cannot hide it.
pub fn extract_json(text: &str) -> Option<serde_json::Value> {
    let trimmed = text.trim();
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return Some(v);
    }
    // Fenced blocks also support primitive JSON values, which do not start
    // with an object/array delimiter.
    for inner in fenced_blocks(trimmed) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(inner.trim()) {
            return Some(v);
        }
    }
    // `StreamDeserializer` consumes exactly one value and handles nesting,
    // strings, and mixed object/array delimiters without a hand-written parser.
    for (offset, ch) in trimmed.char_indices() {
        if matches!(ch, '{' | '[') {
            let mut stream = serde_json::Deserializer::from_str(&trimmed[offset..])
                .into_iter::<serde_json::Value>();
            if let Some(Ok(v)) = stream.next() {
                return Some(v);
            }
        }
    }
    None
}

fn fenced_blocks(mut text: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    while let Some(start) = text.find("```") {
        let after = &text[start + 3..];
        let body_start = after.find('\n').map_or(0, |i| i + 1);
        let body = &after[body_start..];
        let Some(end) = body.find("```") else {
            break;
        };
        blocks.push(&body[..end]);
        text = &body[end + 3..];
    }
    blocks
}

/// Validate `value` against the supported subset of `schema`. Returns Ok(()) or
/// a human-readable reason on the first violation.
pub fn validate(schema: &serde_json::Value, value: &serde_json::Value) -> Result<(), String> {
    validate_schema(schema)?;
    validate_at(schema, value, "$")?;
    crate::findings::validate_v2_semantics(schema, value)
}

fn validate_at(
    schema: &serde_json::Value,
    value: &serde_json::Value,
    path: &str,
) -> Result<(), String> {
    if let Some(ty) = schema.get("type").and_then(|t| t.as_str()) {
        if !type_matches(ty, value) {
            return Err(format!(
                "{path}: expected type {ty}, got {}",
                json_type(value)
            ));
        }
    }
    if let Some(allowed) = schema.get("enum").and_then(|entry| entry.as_array()) {
        if !allowed.iter().any(|candidate| candidate == value) {
            return Err(format!("{path}: value is not in the allowed enum"));
        }
    }
    if let (Some(minimum), Some(text)) = (
        schema.get("minLength").and_then(|entry| entry.as_u64()),
        value.as_str(),
    ) {
        if (text.chars().count() as u64) < minimum {
            return Err(format!(
                "{path}: expected at least {minimum} characters, got {}",
                text.chars().count()
            ));
        }
    }
    match value {
        serde_json::Value::Object(map) => {
            if let Some(req) = schema.get("required").and_then(|r| r.as_array()) {
                for key in req.iter().filter_map(|k| k.as_str()) {
                    if !map.contains_key(key) {
                        return Err(format!("{path}: missing required property '{key}'"));
                    }
                }
            }
            if let Some(props) = schema.get("properties").and_then(|p| p.as_object()) {
                for (key, subschema) in props {
                    if let Some(v) = map.get(key) {
                        validate_at(subschema, v, &format!("{path}.{key}"))?;
                    }
                }
            }
        }
        serde_json::Value::Array(items) => {
            if let Some(minimum) = schema.get("minItems").and_then(|entry| entry.as_u64()) {
                if (items.len() as u64) < minimum {
                    return Err(format!(
                        "{path}: expected at least {minimum} items, got {}",
                        items.len()
                    ));
                }
            }
            if let Some(maximum) = schema.get("maxItems").and_then(|entry| entry.as_u64()) {
                if (items.len() as u64) > maximum {
                    return Err(format!(
                        "{path}: expected at most {maximum} items, got {}",
                        items.len()
                    ));
                }
            }
            if schema
                .get("uniqueItems")
                .and_then(|entry| entry.as_bool())
                .unwrap_or(false)
            {
                let mut seen = std::collections::HashSet::new();
                for (index, item) in items.iter().enumerate() {
                    let encoded = serde_json::to_string(item)
                        .map_err(|error| format!("{path}[{index}]: {error}"))?;
                    if !seen.insert(encoded) {
                        return Err(format!("{path}: duplicate array item at index {index}"));
                    }
                }
            }
            if let Some(item_schema) = schema.get("items") {
                for (i, v) in items.iter().enumerate() {
                    validate_at(item_schema, v, &format!("{path}[{i}]"))?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

fn type_matches(ty: &str, value: &serde_json::Value) -> bool {
    match ty {
        "object" => value.is_object(),
        "array" => value.is_array(),
        "string" => value.is_string(),
        "number" => value.is_number(),
        "integer" => value.is_i64() || value.is_u64(),
        "boolean" => value.is_boolean(),
        "null" => value.is_null(),
        _ => false,
    }
}

fn json_type(value: &serde_json::Value) -> &'static str {
    match value {
        serde_json::Value::Object(_) => "object",
        serde_json::Value::Array(_) => "array",
        serde_json::Value::String(_) => "string",
        serde_json::Value::Number(_) => "number",
        serde_json::Value::Bool(_) => "boolean",
        serde_json::Value::Null => "null",
    }
}

/// Convenience: extract JSON from `text` and validate it against `schema`.
pub fn check(schema: &serde_json::Value, text: &str) -> Result<(), String> {
    let value = extract_json(text).ok_or_else(|| "output is not valid JSON".to_string())?;
    validate(schema, &value)
}

/// Parse a provider's structured result as one exact JSON value, validate the
/// original Pipeline schema, and return host-owned canonical JSON. Unlike the
/// legacy extractor this deliberately rejects fences and surrounding prose.
/// Null-valued optional fields (a strict transport's spelling of "absent")
/// are removed before validation and never reach the durable artifact.
pub fn canonicalize(schema: &serde_json::Value, text: &str) -> Result<String, String> {
    let mut value = serde_json::from_str::<serde_json::Value>(text.trim())
        .map_err(|error| format!("output is not one complete JSON value: {error}"))?;
    strip_optional_nulls(schema, &mut value);
    crate::findings::strip_blank_evidence_strings(schema, &mut value);
    crate::findings::paper::discard_invalid_index(schema, &mut value);
    validate(schema, &value)?;
    serde_json::to_string_pretty(&value)
        .map_err(|error| format!("failed to canonicalize structured output: {error}"))
}

#[cfg(test)]
mod tests;
