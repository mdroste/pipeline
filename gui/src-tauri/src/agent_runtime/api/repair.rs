//! Understands a tool call with a small slip in it: a name with the wrong case
//! or an extra prefix, or arguments that are nearly JSON.
//!
//! Smaller models make these often, and each refusal costs a round. Only
//! reading is helped this way. A call that would change something must be exact,
//! so what runs is never this module's guess. Whatever comes out is still
//! checked against the tool's schema.

use serde_json::Value;

/// Whether a tool changes something, runs something, or fetches a file. A call
/// to one of these is never repaired.
pub(crate) fn changes(tool: &str) -> bool {
    let tool = tool.to_ascii_lowercase();
    [
        "write", "edit", "save", "delete", "shell", "run", "browser", "download", "propose",
    ]
    .iter()
    .any(|word| tool.contains(word))
}

/// The tool a model most likely meant, or nothing when it isn't clear.
pub(crate) fn name<'a>(
    said: &str,
    tools: impl Iterator<Item = &'a str> + Clone,
) -> Option<&'a str> {
    if tools.clone().any(|tool| tool == said) {
        return None; // Nothing to repair.
    }
    let plain = |name: &str| -> String {
        let last = name.rsplit(['.', ':', '/']).next().unwrap_or(name);
        let letters = last.chars().filter(char::is_ascii_alphanumeric);
        letters.map(|letter| letter.to_ascii_lowercase()).collect()
    };
    let wanted = plain(said);
    if wanted.len() < 3 {
        return None;
    }
    let mut same = tools.clone().filter(|tool| plain(tool) == wanted);
    if let Some(tool) = same.next() {
        return same.next().is_none().then_some(tool);
    }
    // `workbench_paper_read` is often shortened to `paper_read`.
    let mut ends = tools.filter(|tool| wanted.len() >= 6 && plain(tool).ends_with(&wanted));
    let tool = ends.next()?;
    ends.next().is_none().then_some(tool)
}

/// Arguments written as almost-JSON: in a code fence, with single quotes,
/// Python's words, a comma too many, or the last brackets missing.
pub(crate) fn arguments(said: &str) -> Option<Value> {
    let text = said.trim();
    let text = text
        .strip_prefix("```json")
        .or_else(|| text.strip_prefix("```"))
        .unwrap_or(text);
    let text = text.strip_suffix("```").unwrap_or(text).trim();
    let read = |text: &str| {
        let value: Value = serde_json::from_str(text).ok()?;
        match value {
            // Encoded twice.
            Value::String(inner) => serde_json::from_str::<Value>(&inner).ok(),
            value => Some(value),
        }
        .filter(Value::is_object)
    };
    if let Some(value) = read(text) {
        return Some(value);
    }
    if text.len() > 64 * 1024 || !text.starts_with('{') {
        return None;
    }
    read(&mended(text))
}

/// How a call's arguments go back to the server beside its result. Some servers
/// refuse a whole request that repeats arguments they can't read.
pub(crate) fn repeated(tool: &str, said: &str) -> String {
    if serde_json::from_str::<Value>(said).is_ok_and(|value| value.is_object()) {
        return said.to_owned();
    }
    if said.trim().is_empty() {
        return "{}".into();
    }
    let read = arguments(said).filter(|_| !changes(tool));
    read.unwrap_or_else(|| {
        let most = said.char_indices().nth(2_000).map_or(said.len(), |at| at.0);
        serde_json::json!({ "unreadable": &said[..most] })
    })
    .to_string()
}

/// Rewrites the text outside and around its strings. What is inside a string is
/// kept as it is.
fn mended(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 8);
    let mut open = Vec::new();
    let mut chars = text.chars().peekable();
    let mut word = String::new();
    let finish = |word: &mut String, out: &mut String| {
        out.push_str(match word.as_str() {
            "True" => "true",
            "False" => "false",
            "None" => "null",
            other => other,
        });
        word.clear();
    };
    while let Some(c) = chars.next() {
        if c.is_ascii_alphabetic() {
            word.push(c);
            continue;
        }
        finish(&mut word, &mut out);
        match c {
            '"' | '\'' => {
                out.push('"');
                let mut closed = false;
                while let Some(inner) = chars.next() {
                    match inner {
                        '\\' => {
                            let next = chars.next().unwrap_or('\\');
                            // \' isn't an escape in JSON.
                            if next != '\'' {
                                out.push('\\');
                            }
                            out.push(next);
                        }
                        end if end == c => {
                            closed = true;
                            break;
                        }
                        '"' => out.push_str("\\\""),
                        '\n' => out.push_str("\\n"),
                        '\t' => out.push_str("\\t"),
                        other => out.push(other),
                    }
                }
                if !closed {
                    // Cut off inside a value: completing it would be a guess.
                    return String::new();
                }
                out.push('"');
            }
            '{' | '[' => {
                open.push(if c == '{' { '}' } else { ']' });
                out.push(c);
            }
            '}' | ']' => {
                while out.ends_with([' ', ',', '\n', '\r', '\t']) {
                    out.pop();
                }
                if open.pop() != Some(c) {
                    return String::new();
                }
                out.push(c);
            }
            other => out.push(other),
        }
    }
    finish(&mut word, &mut out);
    while out.ends_with([' ', ',', '\n', '\r', '\t']) {
        out.pop();
    }
    out.extend(open.into_iter().rev());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_name_is_repaired_only_when_one_tool_fits() {
        let tools = [
            "Read",
            "workbench_paper_read",
            "workbench_source_read",
            "web_fetch",
        ];
        let meant = |said| name(said, tools.iter().copied());
        assert_eq!(meant("read"), Some("Read"));
        assert_eq!(meant("functions.Read"), Some("Read"));
        assert_eq!(meant("webFetch"), Some("web_fetch"));
        assert_eq!(meant("paper_read"), Some("workbench_paper_read"));
        for unclear in ["Read", "open_file", "e_read", "re", "write"] {
            assert_eq!(meant(unclear), None, "{unclear}");
        }
    }

    #[test]
    fn nearly_json_is_read_and_a_cut_off_value_is_not_completed() {
        let path = json!({"file_path": "/a/b.md", "offset": 3});
        for said in [
            r#"{"file_path": "/a/b.md", "offset": 3}"#,
            "```json\n{\"file_path\": \"/a/b.md\", \"offset\": 3,}\n```",
            "{'file_path': '/a/b.md', 'offset': 3}",
            r#"{"file_path": "/a/b.md", "offset": 3"#,
            r#""{\"file_path\": \"/a/b.md\", \"offset\": 3}""#,
        ] {
            assert_eq!(arguments(said).as_ref(), Some(&path), "{said}");
        }
        assert_eq!(
            arguments("{'all': True, 'note': 'It\\'s \"fine\"', 'none': None}"),
            Some(json!({"all": true, "note": "It's \"fine\"", "none": null}))
        );
        // The next request repeats only what a server can read.
        assert_eq!(repeated("Read", "{ \"a\": 1 }"), "{ \"a\": 1 }");
        assert_eq!(repeated("Read", "{'a': 1}"), "{\"a\":1}");
        assert_eq!(repeated("Read", ""), "{}");
        assert_eq!(
            repeated("shell", "{'a': 1}"),
            "{\"unreadable\":\"{'a': 1}\"}"
        );
        for lost in [r#"{"file_path": "/a/b"#, "read the file", "[1, 2]", "{]}"] {
            assert_eq!(arguments(lost), None, "{lost}");
        }
    }
}
