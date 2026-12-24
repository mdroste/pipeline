//! A readable report from a main step that answers in fields, not Markdown.
//!
//! Fields become headings and labeled lines. A list of records becomes a
//! table, or one block per record when a cell would hold a paragraph; nothing
//! is cut. JSON objects are parsed in alphabetical order, so the workflow's
//! schema supplies the order of fields, and its titles supply their labels.

use serde_json::{Map, Value};

const MAX_CELL_CHARS: usize = 160;
const MAX_COLUMNS: usize = 6;
/// Deeper values are shown as JSON.
const MAX_DEPTH: usize = 6;

struct Field<'a> {
    label: String,
    value: &'a Value,
    schema: Option<&'a Value>,
}

/// `scope_note` or `scopeNote` as "Scope note".
fn words(key: &str) -> String {
    let mut spaced = String::with_capacity(key.len() + 4);
    let mut after_lowercase = false;
    for character in key.chars() {
        if matches!(character, '_' | '-') {
            spaced.push(' ');
        } else {
            if character.is_uppercase() && after_lowercase {
                spaced.push(' ');
            }
            spaced.extend(character.to_lowercase());
        }
        after_lowercase = character.is_lowercase();
    }
    let named = spaced
        .split_whitespace()
        .map(|word| match word {
            "doi" | "id" | "pdf" | "url" => word.to_uppercase(),
            _ => word.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ");
    super::capitalize(&named)
}

fn property<'a>(schema: Option<&'a Value>, key: &str) -> Option<&'a Value> {
    schema?.get("properties")?.get(key)
}

/// Required fields come first, in the order the workflow lists them.
fn ordered_keys<'a>(present: &[&'a String], schema: Option<&Value>) -> Vec<&'a String> {
    let listed: Vec<&str> = schema
        .and_then(|schema| schema.get("required")?.as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut keys = present.to_vec();
    // Stable, so unlisted fields keep the order they were found in.
    keys.sort_by_key(|key| {
        listed
            .iter()
            .position(|name| name == key)
            .unwrap_or(listed.len())
    });
    keys
}

fn label(key: &str, schema: Option<&Value>) -> String {
    schema
        .and_then(|schema| schema.get("title")?.as_str())
        .map(|title| title.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| words(key))
}

fn fields<'a>(object: &'a Map<String, Value>, schema: Option<&'a Value>) -> Vec<Field<'a>> {
    ordered_keys(&object.keys().collect::<Vec<_>>(), schema)
        .into_iter()
        .map(|key| {
            let schema = property(schema, key);
            Field {
                label: label(key, schema),
                value: &object[key],
                schema,
            }
        })
        .collect()
}

/// A value that fits on one line, or `None`.
fn inline(value: &Value) -> Option<String> {
    match value {
        Value::Null => Some("—".to_string()),
        Value::Bool(value) => Some(if *value { "Yes" } else { "No" }.to_string()),
        Value::Number(value) => Some(value.to_string()),
        Value::String(text) => {
            let text = text.trim();
            if text.is_empty() {
                return Some("—".to_string());
            }
            (!text.contains('\n') && text.chars().count() <= MAX_CELL_CHARS)
                .then(|| text.to_string())
        }
        Value::Array(items) => items.is_empty().then(|| "None".to_string()),
        Value::Object(object) => object.is_empty().then(|| "None".to_string()),
    }
}

fn indented(text: &str, pad: &str) -> String {
    text.trim().replace('\n', &format!("\n{pad}  "))
}

fn bullets(fields: Vec<Field>, level: usize, depth: usize) -> String {
    let pad = "  ".repeat(level);
    fields
        .into_iter()
        .map(|field| {
            let head = format!("{pad}- **{}:**", field.label);
            match inline(field.value) {
                Some(text) => format!("{head} {text}"),
                None => match field.value {
                    Value::String(text) => format!("{head} {}", indented(text, &pad)),
                    nested => format!("{head}\n{}", list(nested, field.schema, level + 1, depth)),
                },
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A nested value as an indented list.
fn list(value: &Value, schema: Option<&Value>, level: usize, depth: usize) -> String {
    let pad = "  ".repeat(level);
    if depth >= MAX_DEPTH {
        return format!("{pad}- `{value}`");
    }
    match value {
        Value::Object(object) => bullets(fields(object, schema), level, depth + 1),
        Value::Array(items) => {
            let schema = schema.and_then(|schema| schema.get("items"));
            items
                .iter()
                .enumerate()
                .map(|(index, item)| match (inline(item), item) {
                    (Some(text), _) => format!("{pad}- {text}"),
                    (None, Value::String(text)) => format!("{pad}- {}", indented(text, &pad)),
                    (None, nested) => format!(
                        "{pad}- {}:\n{}",
                        index + 1,
                        list(nested, schema, level + 1, depth + 1)
                    ),
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        other => format!("{pad}- {}", inline(other).unwrap_or_default()),
    }
}

/// Records as a table when every cell fits on a line, else one block each,
/// headed by the record's first short text.
fn records(items: &[&Map<String, Value>], schema: Option<&Value>) -> String {
    let mut present: Vec<&String> = Vec::new();
    for key in items.iter().flat_map(|item| item.keys()) {
        if !present.contains(&key) {
            present.push(key);
        }
    }
    let columns = ordered_keys(&present, schema);
    let fits = (2..=MAX_COLUMNS).contains(&columns.len())
        && items
            .iter()
            .all(|item| item.values().all(|value| inline(value).is_some()));
    if fits {
        let row = |cells: Vec<String>| format!("| {} |", cells.join(" | "));
        let cell = |text: String| text.replace('|', "\\|");
        let mut lines = vec![
            row(columns
                .iter()
                .map(|key| cell(label(key, property(schema, key))))
                .collect()),
            row(vec!["---".to_string(); columns.len()]),
        ];
        lines.extend(items.iter().map(|item| {
            row(columns
                .iter()
                .map(|key| {
                    cell(
                        item.get(*key)
                            .and_then(inline)
                            .unwrap_or_else(|| "—".into()),
                    )
                })
                .collect())
        }));
        return lines.join("\n");
    }
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            let mut fields = fields(item, schema);
            let titled = fields.iter().position(|field| {
                field
                    .value
                    .as_str()
                    .is_some_and(|text| !text.trim().is_empty())
                    && inline(field.value).is_some()
            });
            let title = titled
                .and_then(|position| inline(fields.remove(position).value))
                .unwrap_or_else(|| (index + 1).to_string());
            format!("### {title}\n\n{}", bullets(fields, 0, 1))
                .trim()
                .to_string()
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn block(value: &Value, schema: Option<&Value>) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Array(items) => match items
            .iter()
            .map(Value::as_object)
            .collect::<Option<Vec<_>>>()
        {
            Some(items) if !items.is_empty() => {
                records(&items, schema.and_then(|schema| schema.get("items")))
            }
            _ => list(value, schema, 0, 1),
        },
        _ => list(value, schema, 0, 1),
    }
}

/// `value` as Markdown. `schema` is the step's own, with references resolved.
pub(crate) fn render_structured(value: &Value, schema: Option<&Value>) -> String {
    let Value::Object(object) = value else {
        return inline(value).unwrap_or_else(|| block(value, schema));
    };
    fields(object, schema)
        .into_iter()
        .map(|field| match inline(field.value) {
            Some(text) => format!("**{}:** {text}", field.label),
            None => format!("## {}\n\n{}", field.label, block(field.value, field.schema)),
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn short_records_become_a_table_in_the_workflows_order() {
        let schema = json!({"type": "object", "required": ["criteria", "overall"], "properties": {
            "overall": {"type": "string"},
            "criteria": {"type": "array", "items": {"type": "object",
                "required": ["criterion", "score", "why"],
                "properties": {"criterion": {"type": "string"},
                    "score": {"type": "integer", "title": "Points"},
                    "why": {"type": "string"}}}}}});
        let value = json!({"overall": "Sound.", "criteria": [
            {"criterion": "Design", "score": 3, "why": "No placebo | trend test", "met": true},
            {"criterion": "Data", "score": 5, "why": ""}]});
        assert_eq!(
            render_structured(&value, Some(&schema)),
            "## Criteria\n\n| Criterion | Points | Why | Met |\n| --- | --- | --- | --- |\n\
             | Design | 3 | No placebo \\| trend test | Yes |\n| Data | 5 | — | — |\n\n\
             **Overall:** Sound."
        );
    }

    #[test]
    fn long_text_is_kept_whole_in_a_block_per_record() {
        let why = "The estimate rests on one year. ".repeat(20);
        let value = json!({"criteria": [{"criterion": "Design", "whyNot": why,
            "evidence": [{"page": 4, "quote": "one year"}], "gaps": ["Placebo", "Trends"]}]});
        let markdown = render_structured(&value, None);
        assert!(
            markdown.starts_with("## Criteria\n\n### Design\n\n"),
            "{markdown}"
        );
        assert!(markdown.contains(why.trim()));
        assert!(markdown.contains("- **Why not:** The estimate"));
        assert!(
            markdown.contains("- **Gaps:**\n  - Placebo\n  - Trends"),
            "{markdown}"
        );
        assert!(
            markdown
                .contains("- **Evidence:**\n  - 1:\n    - **Page:** 4\n    - **Quote:** one year"),
            "{markdown}"
        );
    }

    #[test]
    fn empty_and_deeply_nested_values_stay_readable() {
        assert_eq!(
            render_structured(&json!({"left_out": [], "source_url": null}), None),
            "**Left out:** None\n\n**Source URL:** —"
        );
        let mut deep = json!("end");
        for _ in 0..12 {
            deep = json!({ "next": deep });
        }
        let markdown = render_structured(&json!({ "chain": deep }), None);
        assert!(markdown.contains("end"), "{markdown}");
        assert!(markdown.contains('`'), "{markdown}");
    }
}
