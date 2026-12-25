//! Turns a checked schema into the form each provider accepts.

use super::{validate_schema, MAX_SCHEMA_DEPTH, SCHEMA_REFERENCE_KEY};

/// Common inline-schema ceiling chosen to remain safe on every supported CLI,
/// including Windows' much smaller process command-line limit.
pub const MAX_PROVIDER_SCHEMA_BYTES: usize = 20 * 1024;

pub(super) const MAX_PROVIDER_ENUM_VALUES: usize = 1_000;

const LARGE_ENUM_THRESHOLD: usize = 250;

const MAX_LARGE_ENUM_STRING_CHARS: usize = 15_000;

/// Provider structured-output implementations accept overlapping but not
/// identical JSON Schema dialects. Compile Pipeline's validated portable
/// subset into the common structural core and keep stricter checks such as
/// `uniqueItems` host-owned. The original schema remains authoritative after
/// the provider returns.
pub fn provider_schema(schema: &serde_json::Value) -> Result<serde_json::Value, String> {
    validate_schema(schema)?;
    let projected = project_provider_schema(schema, "$", 0)?;
    let mut enum_values = 0usize;
    validate_provider_enums(&projected, "$", &mut enum_values)?;
    let size = serde_json::to_vec(&projected)
        .map_err(|error| format!("Failed to serialize provider schema: {error}"))?
        .len();
    if size > MAX_PROVIDER_SCHEMA_BYTES {
        return Err(format!(
            "Provider schema is {size} bytes; the portable limit is {MAX_PROVIDER_SCHEMA_BYTES} bytes"
        ));
    }
    Ok(projected)
}

fn validate_provider_enums(
    schema: &serde_json::Value,
    path: &str,
    total: &mut usize,
) -> Result<(), String> {
    let object = schema
        .as_object()
        .ok_or_else(|| format!("{path}: schema must be a JSON object"))?;
    if let Some(values) = object.get("enum").and_then(serde_json::Value::as_array) {
        *total = total.saturating_add(values.len());
        if *total > MAX_PROVIDER_ENUM_VALUES {
            return Err(format!(
                "Provider schema contains more than {MAX_PROVIDER_ENUM_VALUES} enum values"
            ));
        }
        if values.len() > LARGE_ENUM_THRESHOLD {
            let string_chars = values
                .iter()
                .filter_map(serde_json::Value::as_str)
                .map(|value| value.chars().count())
                .sum::<usize>();
            if string_chars > MAX_LARGE_ENUM_STRING_CHARS {
                return Err(format!(
                    "{path}.enum contains {string_chars} string characters; enums with more than {LARGE_ENUM_THRESHOLD} values are limited to {MAX_LARGE_ENUM_STRING_CHARS}"
                ));
            }
        }
    }
    if let Some(properties) = object
        .get("properties")
        .and_then(serde_json::Value::as_object)
    {
        for (key, child) in properties {
            validate_provider_enums(child, &format!("{path}.properties.{key}"), total)?;
        }
    }
    if let Some(items) = object.get("items") {
        validate_provider_enums(items, &format!("{path}.items"), total)?;
    }
    Ok(())
}

fn project_provider_schema(
    schema: &serde_json::Value,
    path: &str,
    depth: usize,
) -> Result<serde_json::Value, String> {
    if depth > MAX_SCHEMA_DEPTH {
        return Err(format!(
            "{path}: schema nesting exceeds the {MAX_SCHEMA_DEPTH}-level safety limit"
        ));
    }
    let source = schema
        .as_object()
        .ok_or_else(|| format!("{path}: schema must be a JSON object"))?;
    if source.contains_key("x-pipeline-catalog") || source.contains_key("x-pipeline-catalog-policy")
    {
        return Err(format!(
            "{path}: catalog references must be resolved before compiling a provider schema"
        ));
    }
    if source.contains_key(SCHEMA_REFERENCE_KEY) {
        return Err(format!(
            "{path}: schema references must be resolved before compiling a provider schema"
        ));
    }
    let mut projected = serde_json::Map::new();

    for key in ["type", "enum", "minItems", "maxItems"] {
        if let Some(value) = source.get(key) {
            projected.insert(key.to_string(), value.clone());
        }
    }
    for key in ["title", "description"] {
        if let Some(serde_json::Value::String(value)) = source.get(key) {
            projected.insert(key.to_string(), serde_json::Value::String(value.clone()));
        }
    }
    if let Some(required) = source.get("required") {
        projected.insert("required".to_string(), required.clone());
    }
    if let Some(properties) = source.get("properties").and_then(|value| value.as_object()) {
        let mut children = serde_json::Map::new();
        for (key, child) in properties {
            children.insert(
                key.clone(),
                project_provider_schema(child, &format!("{path}.properties.{key}"), depth + 1)?,
            );
        }
        projected.insert(
            "properties".to_string(),
            serde_json::Value::Object(children),
        );
    }
    if let Some(items) = source.get("items") {
        projected.insert(
            "items".to_string(),
            project_provider_schema(items, &format!("{path}.items"), depth + 1)?,
        );
    }

    Ok(serde_json::Value::Object(projected))
}

/// Serialize a provider-compatible schema for CLIs that accept it inline.
pub fn provider_schema_json(schema: &serde_json::Value) -> Result<String, String> {
    serde_json::to_string(&provider_schema(schema)?)
        .map_err(|error| format!("Failed to serialize output schema: {error}"))
}

/// Compile the projected schema into OpenAI's strict dialect: every object
/// carries `additionalProperties: false` with all declared properties
/// required, and originally-optional properties widen to accept null (the
/// host strips null-valued optional fields before validating the original
/// schema — see `strip_optional_nulls`). Codex submits its --output-schema
/// file to the strict Responses API, which rejects anything looser.
///
/// Returns None for valid portable schemas the strict dialect cannot express
/// (an object with no declared properties, an array without an item schema,
/// or an untyped subschema): those calls proceed without a native constraint
/// and rely on the response-contract prompt plus host validation.
pub(super) fn strictify(value: &serde_json::Value) -> Option<serde_json::Value> {
    let object = value.as_object()?;
    let mut strict = object.clone();
    match object.get("type").and_then(serde_json::Value::as_str) {
        Some("object") => {
            let properties = object.get("properties")?.as_object()?;
            if properties.is_empty() {
                return None;
            }
            let required: std::collections::HashSet<&str> = object
                .get("required")
                .and_then(serde_json::Value::as_array)
                .map(|keys| keys.iter().filter_map(serde_json::Value::as_str).collect())
                .unwrap_or_default();
            let mut strict_properties = serde_json::Map::new();
            for (key, child) in properties {
                let mut child = strictify(child)?;
                if !required.contains(key.as_str()) {
                    widen_nullable(&mut child);
                }
                strict_properties.insert(key.clone(), child);
            }
            strict.insert(
                "required".to_string(),
                serde_json::Value::Array(
                    properties
                        .keys()
                        .map(|key| serde_json::Value::String(key.clone()))
                        .collect(),
                ),
            );
            strict.insert(
                "properties".to_string(),
                serde_json::Value::Object(strict_properties),
            );
            strict.insert(
                "additionalProperties".to_string(),
                serde_json::Value::Bool(false),
            );
        }
        Some("array") => {
            let items = strictify(object.get("items")?)?;
            strict.insert("items".to_string(), items);
        }
        Some(_) => {}
        None => return None,
    }
    Some(serde_json::Value::Object(strict))
}

fn widen_nullable(schema: &mut serde_json::Value) {
    let Some(object) = schema.as_object_mut() else {
        return;
    };
    if let Some(serde_json::Value::String(declared)) = object.get("type") {
        if declared != "null" {
            object.insert(
                "type".to_string(),
                serde_json::json!([declared.clone(), "null"]),
            );
        }
    }
    if let Some(serde_json::Value::Array(values)) = object.get_mut("enum") {
        if !values.iter().any(serde_json::Value::is_null) {
            values.push(serde_json::Value::Null);
        }
    }
}

/// Remove null-valued optional properties before validating a provider
/// response against the original portable schema. Strict transports cannot
/// omit a declared property, so absent optional fields come back as null.
pub fn strip_optional_nulls(schema: &serde_json::Value, value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            let Some(properties) = schema
                .get("properties")
                .and_then(serde_json::Value::as_object)
            else {
                return;
            };
            let required: std::collections::HashSet<&str> = schema
                .get("required")
                .and_then(serde_json::Value::as_array)
                .map(|keys| keys.iter().filter_map(serde_json::Value::as_str).collect())
                .unwrap_or_default();
            map.retain(|key, entry| {
                !(entry.is_null()
                    && properties.contains_key(key)
                    && !required.contains(key.as_str()))
            });
            for (key, entry) in map.iter_mut() {
                if let Some(child) = properties.get(key) {
                    strip_optional_nulls(child, entry);
                }
            }
        }
        serde_json::Value::Array(items) => {
            if let Some(item_schema) = schema.get("items") {
                for item in items {
                    strip_optional_nulls(item_schema, item);
                }
            }
        }
        _ => {}
    }
}

/// A private strict-dialect schema file for the Codex CLI, or None when the
/// portable schema cannot be expressed strictly and the call should proceed
/// without a native constraint.
pub fn codex_schema(schema: &serde_json::Value) -> Result<Option<serde_json::Value>, String> {
    Ok(strictify(&provider_schema(schema)?))
}

/// Anthropic compiles at most this many optional properties per schema.
pub(super) const MAX_ANTHROPIC_OPTIONAL_PROPERTIES: usize = 24;

/// Compile the projected schema into the Messages API's structured-output
/// dialect (`output_config.format`). Every object must set
/// `additionalProperties: false`, and array bounds other than `minItems` 0 or 1
/// are rejected, so those bounds move into the description the model reads.
/// The host still validates the original schema, so no contract is lost.
///
/// Returns None for valid portable schemas the dialect cannot express (an
/// object with no declared properties, or more optional properties than the
/// API compiles). Those calls proceed without a native constraint and rely on
/// the response-contract prompt plus host validation.
pub fn anthropic_schema(projected: &serde_json::Value) -> Option<serde_json::Value> {
    let mut optional = 0usize;
    let schema = anthropic_subschema(projected, &mut optional)?;
    (optional <= MAX_ANTHROPIC_OPTIONAL_PROPERTIES).then_some(schema)
}

pub(super) fn declares_type(
    object: &serde_json::Map<String, serde_json::Value>,
    name: &str,
) -> bool {
    match object.get("type") {
        Some(serde_json::Value::String(declared)) => declared == name,
        Some(serde_json::Value::Array(declared)) => declared.iter().any(|value| value == name),
        _ => false,
    }
}

fn anthropic_subschema(
    value: &serde_json::Value,
    optional: &mut usize,
) -> Option<serde_json::Value> {
    let object = value.as_object()?;
    let mut result = object.clone();
    if declares_type(object, "object") {
        let properties = object.get("properties")?.as_object()?;
        if properties.is_empty() {
            return None;
        }
        let required: std::collections::HashSet<&str> = object
            .get("required")
            .and_then(serde_json::Value::as_array)
            .map(|keys| keys.iter().filter_map(serde_json::Value::as_str).collect())
            .unwrap_or_default();
        *optional += properties
            .keys()
            .filter(|key| !required.contains(key.as_str()))
            .count();
        let mut children = serde_json::Map::new();
        for (key, child) in properties {
            children.insert(key.clone(), anthropic_subschema(child, optional)?);
        }
        result.insert(
            "properties".to_string(),
            serde_json::Value::Object(children),
        );
        result.insert(
            "additionalProperties".to_string(),
            serde_json::Value::Bool(false),
        );
    }
    if declares_type(object, "array") {
        let min = result.remove("minItems").and_then(|value| value.as_u64());
        let max = result.remove("maxItems").and_then(|value| value.as_u64());
        if let Some(min) = min {
            result.insert("minItems".to_string(), serde_json::json!(min.min(1)));
        }
        let note = match (min.filter(|min| *min > 1), max) {
            (Some(min), Some(max)) if min == max => format!("Exactly {min} items."),
            (Some(min), Some(max)) => format!("Between {min} and {max} items."),
            (Some(min), None) => format!("At least {min} items."),
            (None, Some(max)) => format!("At most {max} items."),
            (None, None) => String::new(),
        };
        if !note.is_empty() {
            let description = match result
                .get("description")
                .and_then(serde_json::Value::as_str)
            {
                Some(existing) if !existing.trim().is_empty() => {
                    format!("{} {note}", existing.trim_end())
                }
                _ => note,
            };
            result.insert(
                "description".to_string(),
                serde_json::Value::String(description),
            );
        }
        if let Some(items) = object.get("items") {
            result.insert("items".to_string(), anthropic_subschema(items, optional)?);
        }
    }
    Some(serde_json::Value::Object(result))
}

pub fn prepare_codex_schema_file(
    schema: &serde_json::Value,
) -> Result<Option<PreparedSchemaFile>, String> {
    let Some(strict) = codex_schema(schema)? else {
        return Ok(None);
    };
    let temp_dir = tempfile::Builder::new()
        .prefix("pipeline_schema_")
        .tempdir()
        .map_err(|error| format!("Failed to create output-schema directory: {error}"))?;
    let path = temp_dir.path().join("output-schema.json");
    let file = std::fs::File::create(&path)
        .map_err(|error| format!("Failed to create output-schema file: {error}"))?;
    serde_json::to_writer(file, &strict)
        .map_err(|error| format!("Failed to write output-schema file: {error}"))?;
    Ok(Some(PreparedSchemaFile {
        path: path.to_string_lossy().replace('\\', "/"),
        _temp_dir: temp_dir,
    }))
}

/// A private schema file retained for the lifetime of a CLI invocation.
pub struct PreparedSchemaFile {
    pub path: String,
    _temp_dir: tempfile::TempDir,
}
