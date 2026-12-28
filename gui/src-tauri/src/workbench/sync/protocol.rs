//! Immutable revisions with explicit causal parents; timestamps are display only.
use super::{err, WorkbenchError, WorkbenchResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::LazyLock;

/// Format 2 adds paper types, source folders, and left-out file placeholders.
/// Format 3 adds `ACTIVITY_DATE`. Only second model turns need format 4.
pub const FORMAT: u32 = 4;
fn format_for(kind: &str, value: &Value) -> u32 {
    if kind == "turns" && value.get("second_kind").is_some() {
        FORMAT
    } else {
        3
    }
}
const OLDEST_FORMAT: u32 = 1;
/// When a record last changed where it was edited. It travels with a record so
/// the other computers sort it by that date, but it isn't content: a later date
/// alone is neither a change to send nor a conflict.
pub const ACTIVITY_DATE: &str = "updated_at";
pub const MAX_RECORD_BYTES: usize = 8 * 1024 * 1024;
/// Author of merge revisions. Every device builds the same merge of the same
/// heads, so merges converge instead of merging each other's merges.
pub const MERGE_DEVICE: &str = "merge";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Version {
    pub id: String,
    pub format: u32,
    pub kind: String,
    pub entity_id: String,
    pub parents: Vec<String>,
    pub device_id: String,
    pub device_name: String,
    pub created_at: String,
    pub value: Value,
}

pub fn hash_id(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase())
}
pub fn identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
}
pub(super) fn canonical(value: Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(k, v)| (k, canonical(v)))
                .collect::<BTreeMap<_, _>>()
                .into_iter()
                .collect(),
        ),
        Value::Array(array) => Value::Array(array.into_iter().map(canonical).collect()),
        other => other,
    }
}
impl Version {
    pub fn new(
        kind: &str,
        entity_id: &str,
        parents: Vec<String>,
        value: Value,
        device_id: &str,
        device_name: &str,
    ) -> WorkbenchResult<Self> {
        let mut version = Self {
            id: String::new(),
            format: format_for(kind, &value),
            kind: kind.into(),
            entity_id: entity_id.into(),
            parents,
            device_id: device_id.into(),
            device_name: device_name.into(),
            created_at: chrono::Utc::now().to_rfc3339(),
            value: canonical(value),
        };
        version.parents.sort();
        version.parents.dedup();
        version.id = version.content_hash()?;
        version.validate()?;
        Ok(version)
    }
    /// The merge of `heads` into `value`: same id on every device that merges
    /// the same heads, as `merge::combine` gives each the same value.
    pub fn merge(heads: &[Version], value: Value) -> WorkbenchResult<Self> {
        let first = heads
            .first()
            .ok_or_else(|| WorkbenchError::invalid("Nothing to merge."))?;
        let mut version = Self {
            id: String::new(),
            format: format_for(&first.kind, &value),
            kind: first.kind.clone(),
            entity_id: first.entity_id.clone(),
            parents: heads.iter().map(|v| v.id.clone()).collect(),
            device_id: MERGE_DEVICE.into(),
            device_name: "Pipeline".into(),
            created_at: heads
                .iter()
                .map(|v| v.created_at.clone())
                .max()
                .unwrap_or_default(),
            value: canonical(value),
        };
        version.parents.sort();
        version.parents.dedup();
        version.id = version.content_hash()?;
        version.validate()?;
        Ok(version)
    }
    fn content_hash(&self) -> WorkbenchResult<String> {
        let mut value = serde_json::to_value(self).map_err(err)?;
        value.as_object_mut().unwrap().remove("id");
        Ok(crate::sha256::hex(
            &serde_json::to_vec(&canonical(value)).map_err(err)?,
        ))
    }
    pub fn validate(&self) -> WorkbenchResult<()> {
        if !(OLDEST_FORMAT..=FORMAT).contains(&self.format) {
            return Err(WorkbenchError::invalid("This sync folder uses a newer or unsupported format. Update Pipeline on both computers."));
        }
        if (self.format < 4 && self.kind == "turns" && self.value.get("second_kind").is_some())
            || !identifier(&self.entity_id)
            || !identifier(&self.device_id)
            || self.kind.len() > 40
            || self.device_name.len() > 120
            || self.created_at.len() > 64
            || self.parents.len() > 64
            || self.parents.iter().any(|p| !hash_id(p))
            || self.parents.iter().collect::<BTreeSet<_>>().len() != self.parents.len()
            || !hash_id(&self.id)
            || self.content_hash()? != self.id
            || serde_json::to_vec(self).map_err(err)?.len() > MAX_RECORD_BYTES
        {
            return Err(WorkbenchError::invalid("A sync revision failed its identity, format, size, or integrity check. Local data was not replaced."));
        }
        super::records::validate(&self.kind, &self.entity_id, &self.value)
    }
}

pub type Entity = (String, String);

/// Fingerprint of a record's content, the same on every device.
pub fn value_hash(value: &Value) -> String {
    let mut value = canonical(value.clone());
    if let Some(fields) = value.as_object_mut() {
        fields.remove(ACTIVITY_DATE);
    }
    crate::sha256::hex(serde_json::to_vec(&value).unwrap_or_default())
}
/// `value_hash` of a value from its compact `serde_json::to_vec` bytes, taken
/// without its activity date. The same: objects are `BTreeMap`s (no
/// `preserve_order`), so `canonical` changes nothing;
/// `canonical_is_the_identity` guards that.
pub fn value_hash_of_encoded(encoded: &[u8]) -> String {
    crate::sha256::hex(encoded)
}
/// The fingerprint of a deletion.
pub static NULL_HASH: LazyLock<String> = LazyLock::new(|| value_hash(&Value::Null));

/// What finding current records needs from a revision, without its value.
#[derive(Debug, Clone)]
pub struct Meta {
    pub id: String,
    pub kind: String,
    pub entity_id: String,
    pub parents: Vec<String>,
    pub value_hash: String,
}
impl From<&Version> for Meta {
    fn from(v: &Version) -> Self {
        Self {
            id: v.id.clone(),
            kind: v.kind.clone(),
            entity_id: v.entity_id.clone(),
            parents: v.parents.clone(),
            value_hash: value_hash(&v.value),
        }
    }
}
impl Meta {
    pub fn deleted(&self) -> bool {
        self.value_hash == *NULL_HASH
    }
}

/// The current revisions of each record: those no other revision supersedes.
pub fn heads(versions: &[Meta]) -> WorkbenchResult<BTreeMap<Entity, Vec<Meta>>> {
    let by_id: HashMap<_, _> = versions.iter().map(|v| (v.id.as_str(), v)).collect();
    let mut superseded = BTreeSet::new();
    for version in versions {
        for parent_id in &version.parents {
            if let Some(parent) = by_id.get(parent_id.as_str()) {
                if parent.kind != version.kind || parent.entity_id != version.entity_id {
                    return Err(WorkbenchError::invalid(
                        "A sync revision refers to a different record's history.",
                    ));
                }
                superseded.insert(parent_id.as_str());
            }
        }
    }
    let mut result: BTreeMap<Entity, Vec<Meta>> = BTreeMap::new();
    for v in versions {
        if !superseded.contains(v.id.as_str()) {
            result
                .entry((v.kind.clone(), v.entity_id.clone()))
                .or_default()
                .push(v.clone());
        }
    }
    for value in result.values_mut() {
        value.sort_by(|a, b| a.id.cmp(&b.id));
    }
    Ok(result)
}

/// The latest revisions that every one of `heads` was edited from, or `None`
/// when this computer has forgotten too much of their history to know.
pub fn common_ancestors(heads: &[String], versions: &HashMap<&str, &Meta>) -> Option<Vec<String>> {
    let above = |ids: &[String]| {
        let mut found = BTreeSet::new();
        let mut pending = ids.to_vec();
        while let Some(id) = pending.pop() {
            for parent in versions
                .get(id.as_str())
                .into_iter()
                .flat_map(|v| &v.parents)
            {
                if found.insert(parent.clone()) {
                    pending.push(parent.clone());
                }
            }
        }
        found
    };
    let shared = heads
        .iter()
        .map(|head| above(std::slice::from_ref(head)))
        .reduce(|a, b| a.intersection(&b).cloned().collect())
        .unwrap_or_default();
    let known = |ids: &BTreeSet<String>| ids.iter().all(|id| versions.contains_key(id.as_str()));
    if shared.is_empty() && !known(&above(heads)) {
        return None;
    }
    let older = above(&shared.iter().cloned().collect::<Vec<_>>());
    let latest = shared.difference(&older).cloned().collect();
    known(&latest).then(|| latest.into_iter().collect())
}

/// Whether every ancestor of `id` has arrived. An ancestor this computer has
/// forgotten counts: it and all of its own ancestors had arrived first.
pub fn complete(
    id: &str,
    versions: &HashMap<&str, &Meta>,
    mut forgotten: impl FnMut(&str) -> bool,
) -> bool {
    let mut pending = vec![id];
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(value) = versions.get(id) else {
            if forgotten(id) {
                continue;
            }
            return false;
        };
        pending.extend(value.parents.iter().map(String::as_str));
    }
    true
}

#[cfg(test)]
mod encoding_tests {
    use super::*;

    /// `value_hash_of_encoded` relies on this. It fails if a dependency turns
    /// on serde_json's `preserve_order`, which keeps insertion order.
    #[test]
    fn canonical_is_the_identity() {
        let value: Value = serde_json::from_str(
            r#"{"z":1,"a":{"y":[{"b":2,"a":1}],"x":null},"m":"é","k":1.5e300}"#,
        )
        .unwrap();
        let encoded = serde_json::to_vec(&value).unwrap();
        assert_eq!(
            serde_json::to_vec(&canonical(value.clone())).unwrap(),
            encoded
        );
        assert_eq!(value_hash(&value), value_hash_of_encoded(&encoded));
        assert_eq!(value.to_string().len(), encoded.len());
        assert!(String::from_utf8(encoded).unwrap().starts_with(r#"{"a":"#));
    }
}
