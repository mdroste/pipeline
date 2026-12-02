//! Large structural indexes retain their full detail in bounded JSON pages.
use super::MAX_MODEL_DOCUMENT_INDEX_BYTES;
use serde_json::{json, Map, Value};

const PAGE_BYTES: usize = 128 * 1024;
pub(super) fn files(json: String) -> Result<Vec<(String, String)>, String> {
    if json.len() <= MAX_MODEL_DOCUMENT_INDEX_BYTES {
        return Ok(vec![("document_index.json".into(), json)]);
    }
    let value: Value = serde_json::from_str(&json).map_err(|e| e.to_string())?;
    let mut parts = Vec::new();
    let mut index = paginate(value, &mut parts);
    index["format"] = json!("pipeline.document-index.paged.v1");
    index["paging"] = json!({
        "complete":true,
        "instructions":"Read referenced files relative to this index directory. Each is JSON. Replace $array_pages with the concatenated arrays, $object_pages with the merged objects, and $string_pages with the concatenated decoded strings, in listed order. $object_entries is an array of [key, value] pairs after resolving its pages. Pages may contain further references. IDs and source provenance are unchanged; no semantic detail was omitted."
    });
    let encoded = serde_json::to_string_pretty(&index).map_err(|e| e.to_string())?;
    if encoded.len() > MAX_MODEL_DOCUMENT_INDEX_BYTES {
        return Err("Paged document index exceeds the model-readable limit".into());
    }
    parts.insert(0, ("document_index.json".into(), encoded));
    Ok(parts)
}

fn page(value: Value, parts: &mut Vec<(String, String)>) -> String {
    let name = format!("document_index_parts/part-{:05}.json", parts.len());
    parts.push((name.clone(), value.to_string()));
    name
}

fn paginate(value: Value, parts: &mut Vec<(String, String)>) -> Value {
    if value.to_string().len() <= PAGE_BYTES {
        return value;
    }
    match value {
        Value::String(text) => {
            let mut names = Vec::new();
            let mut start = 0;
            while start < text.len() {
                // JSON escaping can cost six bytes per input byte.
                let mut end = (start + PAGE_BYTES / 6 - 1).min(text.len());
                while !text.is_char_boundary(end) {
                    end -= 1;
                }
                names.push(page(json!(&text[start..end]), parts));
                start = end;
            }
            json!({"$string_pages":names,"utf8_bytes":text.len()})
        }
        Value::Array(values) => {
            let count = values.len();
            let mut names = Vec::new();
            let mut group = Vec::new();
            let mut bytes = 2;
            for value in values {
                let value = paginate(value, parts);
                let size = value.to_string().len() + 1;
                if !group.is_empty() && bytes + size > PAGE_BYTES {
                    names.push(page(json!(std::mem::take(&mut group)), parts));
                    bytes = 2;
                }
                bytes += size;
                group.push(value);
            }
            if !group.is_empty() {
                names.push(page(json!(group), parts));
            }
            json!({"$array_pages":names,"count":count})
        }
        Value::Object(values) => {
            // Representation maps may have arbitrary keys. Page oversized keys
            // as strings too, rather than leaking an unreadable single entry.
            if values
                .keys()
                .any(|key| json!(key).to_string().len() > PAGE_BYTES / 4)
            {
                let entries = Value::Array(
                    values
                        .into_iter()
                        .map(|(key, value)| json!([key, value]))
                        .collect(),
                );
                return json!({"$object_entries":paginate(entries, parts)});
            }
            let mut names = Vec::new();
            let mut group = Map::new();
            let mut bytes = 2;
            for (key, value) in values {
                let value = paginate(value, parts);
                let size = json!(key).to_string().len() + value.to_string().len() + 2;
                if !group.is_empty() && bytes + size > PAGE_BYTES {
                    names.push(page(json!(std::mem::take(&mut group)), parts));
                    bytes = 2;
                }
                bytes += size;
                group.insert(key, value);
            }
            if names.is_empty() {
                Value::Object(group)
            } else {
                if !group.is_empty() {
                    names.push(page(json!(group), parts));
                }
                json!({"$object_pages":names})
            }
        }
        value => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn restore(value: Value, pages: &HashMap<String, Value>) -> Value {
        if let Some(entries) = value.get("$object_entries") {
            let entries = restore(entries.clone(), pages);
            return json!(entries
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| (entry[0].as_str().unwrap().to_owned(), entry[1].clone()))
                .collect::<Map<_, _>>());
        }
        for key in ["$array_pages", "$object_pages", "$string_pages"] {
            if let Some(names) = value[key].as_array() {
                let values = names
                    .iter()
                    .map(|name| restore(pages[name.as_str().unwrap()].clone(), pages))
                    .collect::<Vec<_>>();
                return match key {
                    "$array_pages" => json!(values
                        .into_iter()
                        .flat_map(|v| v.as_array().unwrap().clone())
                        .collect::<Vec<_>>()),
                    "$object_pages" => json!(values
                        .into_iter()
                        .flat_map(|v| v.as_object().unwrap().clone())
                        .collect::<Map<_, _>>()),
                    _ => json!(values
                        .iter()
                        .map(|v| v.as_str().unwrap())
                        .collect::<String>()),
                };
            }
        }
        match value {
            Value::Array(values) => json!(values
                .into_iter()
                .map(|v| restore(v, pages))
                .collect::<Vec<_>>()),
            Value::Object(values) => json!(values
                .into_iter()
                .map(|(k, v)| (k, restore(v, pages)))
                .collect::<Map<_, _>>()),
            value => value,
        }
    }

    #[test]
    fn paged_index_preserves_unicode_equations_tables_and_provenance() {
        let original = json!({"format":"pipeline.document-index.v1","nodes":(0..35).map(|i| json!({
            "id":format!("equation-{i}"),"kind":"equation","page":i,"text":"α\n\"".repeat(40_000),
            "representations":[{"format":"latex","content":"x=y"}],"provenance":{"origin_id":"primary"}
        })).collect::<Vec<_>>()});
        let files = files(original.to_string()).unwrap();
        assert!(files.len() > 1);
        assert!(files
            .iter()
            .all(|(_, text)| text.len() < MAX_MODEL_DOCUMENT_INDEX_BYTES));
        let pages: HashMap<_, _> = files
            .into_iter()
            .map(|(name, text)| (name, serde_json::from_str::<Value>(&text).unwrap()))
            .collect();
        let mut restored = restore(pages["document_index.json"].clone(), &pages);
        restored.as_object_mut().unwrap().remove("paging");
        restored["format"] = original["format"].clone();
        assert_eq!(restored, original);
    }
}
