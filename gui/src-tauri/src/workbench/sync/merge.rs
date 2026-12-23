//! Combines edits made on two computers to different fields of one record.
//!
//! A field changed on one side takes that change; a field changed on both, to
//! different values, leaves the whole record as a conflict for the researcher.
//! Every device gives the same heads the same result, so merges converge.
//! Fields that only make sense together are one unit in `units`: accepting a
//! note never accepts words written on the other computer.
use super::protocol::{Version, ACTIVITY_DATE};
use super::records;
use crate::workbench::project::ProjectHomeSettings;
use serde_json::{json, Map, Value};
use std::collections::BTreeSet;

type Fields = Map<String, Value>;

/// The parts of a record that may change independently. A column left out, and
/// any record of another kind, must hold the same value on every side.
fn units(kind: &str) -> &'static [&'static [&'static str]] {
    match kind {
        "workspaces" => &[&["name"], &["archived_at"]],
        "sessions" => &[&["title"], &["archived_at"], &["workspace_id", "paper_id"]],
        "papers" => &[
            &["title"],
            &["role", "document_type"],
            &["current_revision_id"],
            &["pinned"],
            &["archived"],
        ],
        "research_notes" => &[
            &["paper_id", "kind", "body", "state", "origin"],
            &["pinned"],
        ],
        "sources" => &[&["title"], &["citation_key"], &["identifiers_json"]],
        _ => &[],
    }
}

/// One unit's value: the only one present, or the only one that differs from
/// what every side started from.
fn settle<T: PartialEq>(
    heads: &[Fields],
    bases: &[Fields],
    read: impl Fn(&Fields) -> T,
) -> Option<T> {
    let mut values: Vec<T> = Vec::new();
    for value in heads.iter().map(&read) {
        if !values.contains(&value) {
            values.push(value);
        }
    }
    if values.len() > 1 {
        let base = read(bases.first()?);
        if bases.iter().any(|other| read(other) != base) {
            return None;
        }
        values.retain(|value| *value != base);
    }
    let [_] = values.as_slice() else { return None };
    values.pop()
}

fn is_home(kind: &str, record: &Fields) -> bool {
    kind == "project_records" && record.get("kind").and_then(Value::as_str) == Some("home")
}

/// A project's settings are one record whose top-level settings are separate.
fn combine_home(heads: &[Fields], bases: &[Fields]) -> Option<Value> {
    let bodies = |records: &[Fields]| {
        records
            .iter()
            .map(|record| record.get("body_json")?.as_object().cloned())
            .collect::<Option<Vec<_>>>()
    };
    let (heads, bases) = (bodies(heads)?, bodies(bases)?);
    let names = heads
        .iter()
        .chain(&bases)
        .flat_map(|body| body.keys().cloned())
        .collect::<BTreeSet<_>>();
    let mut merged = Fields::new();
    for name in names {
        if let Some(value) = settle(&heads, &bases, |body| body.get(&name).cloned())? {
            merged.insert(name, value);
        }
    }
    Some(Value::Object(merged))
}

/// The one value `heads` agree on or can be combined into, or `None` when the
/// researcher has to choose. `bases` are the latest revisions they were all
/// edited from, or `None` when this computer no longer has them.
pub fn combine(kind: &str, heads: &[Version], bases: Option<&[Version]>) -> Option<Value> {
    let fields = |versions: &[Version]| {
        versions
            .iter()
            .map(|version| {
                records::normalize(kind, &version.value)
                    .as_object()
                    .cloned()
            })
            .collect::<Option<Vec<_>>>()
    };
    if heads.iter().all(|version| version.value.is_null()) {
        return Some(Value::Null);
    }
    // A deletion is never merged with an edit: it stays a visible review item.
    let heads = fields(heads)?;
    let known = bases.is_some();
    let mut bases = fields(bases.unwrap_or_default())?;
    let first = heads.first()?;
    if known && bases.is_empty() && is_home(kind, first) {
        // Both computers saved a project's first settings: each started from
        // the defaults.
        let mut base = first.clone();
        base.insert("body_json".into(), json!(ProjectHomeSettings::default()));
        bases.push(base);
    }
    let mut merged = Fields::new();
    let mut remaining = heads
        .iter()
        .flat_map(|record| record.keys().map(String::as_str))
        .filter(|name| *name != ACTIVITY_DATE)
        .collect::<BTreeSet<_>>();
    for unit in units(kind) {
        let values = settle(&heads, &bases, |record| {
            unit.iter()
                .map(|name| record.get(*name).cloned())
                .collect::<Vec<_>>()
        })?;
        for (name, value) in unit.iter().zip(values) {
            remaining.remove(name);
            merged.extend(value.map(|value| (name.to_string(), value)));
        }
    }
    if is_home(kind, first) && remaining.remove("body_json") {
        merged.insert("body_json".into(), combine_home(&heads, &bases)?);
    }
    for name in remaining {
        let value = first.get(name)?;
        if heads.iter().any(|record| record.get(name) != Some(value)) {
            return None;
        }
        merged.insert(name.into(), value.clone());
    }
    let latest = heads
        .iter()
        .filter_map(|record| record.get(ACTIVITY_DATE)?.as_str())
        .max_by_key(|date| (chrono::DateTime::parse_from_rfc3339(date).ok(), *date));
    if let Some(latest) = latest {
        merged.insert(ACTIVITY_DATE.into(), json!(latest));
    }
    Some(Value::Object(merged))
}
