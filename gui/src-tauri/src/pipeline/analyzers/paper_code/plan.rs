//! The list the comparisons run over. The check's own links stand; the
//! model's links fill only what the check could not tie, and are labelled.

use super::folder::{clean_path, Tree};
use super::items::{
    display_name, excerpt, item_id, lineage, CodeIndex, Item, ScriptLink, ShownFile,
    LINKED_BY_CHECK, LINKED_BY_MODEL,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;

/// Tables and figures one review compares when the design sets no limit.
pub(super) const DEFAULT_LIMIT: usize = 20;
/// Exhibits a model may add for a paper without readable source.
const MAX_MODEL_ITEMS: usize = 200;

/// One line of the coverage table, before the comparisons run.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
pub(super) struct Row {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub appendix: bool,
    /// Who found it in the paper: `check` or `model`.
    pub listed_by: String,
    /// The writing script as `path:line`. Empty when there is none.
    #[serde(default)]
    pub script: String,
    /// Who made the link: `check`, `model`, or empty.
    #[serde(default)]
    pub linked_by: String,
    /// How the check matched it: `path`, `file_name`, or `pattern`.
    #[serde(default)]
    pub matched: String,
    /// `compare`, `not_tied`, `typed`, or `over_limit`.
    pub outcome: String,
    #[serde(default)]
    pub reason: String,
}

fn text<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("").trim()
}

/// "2", "Table 2", and "2." name the same table.
fn number_key(number: &str) -> String {
    number
        .split_whitespace()
        .last()
        .unwrap_or("")
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn kind_of(link: &Value) -> &'static str {
    if text(link, "kind").eq_ignore_ascii_case("figure") {
        "figure"
    } else {
        "table"
    }
}

/// The model's link as a script link, when the file it names is in the
/// code folder. Otherwise why it cannot be used.
fn model_link(link: &Value, tree: &Tree) -> Result<ScriptLink, String> {
    let named = text(link, "script");
    if named.is_empty() {
        let reason = text(link, "reason");
        return Err(if reason.is_empty() {
            "The model found no script that writes it.".to_owned()
        } else {
            format!("The model found no script that writes it: {reason}")
        });
    }
    let path = clean_path(named)
        .filter(|path| tree.contains(path))
        .ok_or_else(|| format!("The model named {named}, which is not in the code folder."))?;
    let source = tree
        .read(&path)
        .ok_or_else(|| format!("The model named {path}, which Pipeline cannot read as text."))?;
    let lines: Vec<&str> = source.lines().collect();
    let line = link
        .get("line")
        .and_then(Value::as_u64)
        .map_or(1, |line| line as usize)
        .clamp(1, lines.len().max(1));
    Ok(ScriptLink {
        statement: lines
            .get(line - 1)
            .map(|line| line.trim().chars().take(300).collect())
            .unwrap_or_default(),
        path,
        line,
        output: text(link, "output_file").to_owned(),
        matched: LINKED_BY_MODEL.to_owned(),
        linked_by: LINKED_BY_MODEL.to_owned(),
        reason: text(link, "reason").to_owned(),
    })
}

pub(super) struct Planned {
    /// What the comparisons run over, at most `limit`, main text first.
    pub items: Vec<Item>,
    pub rows: Vec<Row>,
    pub notes: Vec<String>,
}

/// Merge the model's links into the check's list and choose what to compare.
pub(super) fn plan(
    mut items: Vec<Item>,
    index: &CodeIndex,
    orientation: Option<&Value>,
    tree: &Tree,
    limit: usize,
) -> Planned {
    let mut notes = Vec::new();
    let links = orientation
        .and_then(|value| value.get("links"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut taken: HashSet<String> = items.iter().map(|item| item.id.clone()).collect();
    let mut kept = 0usize;
    let mut added = 0usize;
    for link in &links {
        let kind = kind_of(link);
        let number = Some(text(link, "number")).filter(|number| !number.is_empty());
        let wanted = text(link, "item_id");
        let position = items
            .iter()
            .position(|item| !wanted.is_empty() && item.id == wanted)
            .or_else(|| {
                let key = number.map(number_key).filter(|key| !key.is_empty())?;
                items.iter().position(|item| {
                    item.kind == kind
                        && item.number.as_deref().map(number_key).as_deref() == Some(key.as_str())
                })
            });
        let proposed = model_link(link, tree);
        match position {
            Some(position) => {
                let item = &mut items[position];
                if item
                    .script
                    .as_ref()
                    .is_some_and(|script| script.linked_by == LINKED_BY_CHECK)
                {
                    // A link the check made always wins.
                    kept += 1;
                    continue;
                }
                match proposed {
                    Ok(script) => {
                        item.lineage = lineage(&index.scripts, &script.path);
                        item.excerpt = excerpt(tree, &script.path, script.line);
                        item.script = Some(script);
                    }
                    Err(why) if item.script.is_none() => {
                        item.reason = format!("{} {why}", item.reason).trim().to_owned();
                    }
                    Err(_) => {}
                }
            }
            None => {
                let caption = Some(text(link, "caption")).filter(|caption| !caption.is_empty());
                if (number.is_none() && caption.is_none()) || added >= MAX_MODEL_ITEMS {
                    continue;
                }
                added += 1;
                let id = item_id(kind, number, &format!("m{added}"), &taken);
                taken.insert(id.clone());
                let mut item = Item {
                    id,
                    kind: kind.to_owned(),
                    number: number.map(str::to_owned),
                    name: display_name(kind, number),
                    caption: caption.map(str::to_owned),
                    appendix: link
                        .get("appendix")
                        .and_then(Value::as_bool)
                        .unwrap_or(false),
                    listed_by: LINKED_BY_MODEL.to_owned(),
                    status: "not_tied".to_owned(),
                    ..Item::default()
                };
                match proposed {
                    Ok(script) => {
                        item.lineage = lineage(&index.scripts, &script.path);
                        item.excerpt = excerpt(tree, &script.path, script.line);
                        if !script.output.is_empty() {
                            item.files.push(ShownFile {
                                exists: clean_path(&script.output)
                                    .is_some_and(|path| tree.contains(&path)),
                                path: script.output.clone(),
                            });
                        }
                        item.script = Some(script);
                    }
                    Err(why) => item.reason = why,
                }
                items.push(item);
            }
        }
    }
    if kept > 0 {
        notes.push(format!(
            "The model proposed a script for {kept} table{} or figure{} that Pipeline had already tied to code. Pipeline's links were kept.",
            if kept == 1 { "" } else { "s" },
            if kept == 1 { "" } else { "s" },
        ));
    }

    // Main text first, each group in the paper's order.
    let mut order: Vec<usize> = (0..items.len()).collect();
    order.sort_by_key(|index| (items[*index].appendix, *index));
    let mut rows = Vec::with_capacity(items.len());
    let mut compared = Vec::new();
    let mut over = 0usize;
    for index in order {
        let item = &items[index];
        let (outcome, reason) = match (&item.script, item.status.as_str()) {
            (Some(_), _) if compared.len() < limit => ("compare", String::new()),
            (Some(_), _) => {
                over += 1;
                (
                    "over_limit",
                    if limit == 1 {
                        "This review compares at most 1 table or figure.".to_owned()
                    } else {
                        format!("This review compares at most {limit} tables and figures.")
                    },
                )
            }
            (None, "typed") => ("typed", item.reason.clone()),
            (None, _) => ("not_tied", item.reason.clone()),
        };
        rows.push(Row {
            id: item.id.clone(),
            name: item.name.clone(),
            caption: item.caption.clone(),
            appendix: item.appendix,
            listed_by: item.listed_by.clone(),
            script: item
                .script
                .as_ref()
                .map(|script| format!("{}:{}", script.path, script.line))
                .unwrap_or_default(),
            linked_by: item
                .script
                .as_ref()
                .map(|script| script.linked_by.clone())
                .unwrap_or_default(),
            matched: item
                .script
                .as_ref()
                .filter(|script| script.linked_by == LINKED_BY_CHECK)
                .map(|script| script.matched.clone())
                .unwrap_or_default(),
            outcome: outcome.to_owned(),
            reason,
        });
        if outcome == "compare" {
            compared.push(item.clone());
        }
    }
    if over > 0 {
        notes.push(format!(
            "{over} table{} or figure{} tied to code {} not compared: this review compares at most {limit}, main text first. Raise Max items on the comparison step to check more.",
            if over == 1 { "" } else { "s" },
            if over == 1 { "" } else { "s" },
            if over == 1 { "was" } else { "were" },
        ));
    }
    Planned {
        items: compared,
        rows,
        notes,
    }
}
