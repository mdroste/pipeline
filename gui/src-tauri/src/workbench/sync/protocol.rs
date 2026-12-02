//! Immutable revisions with explicit causal parents; timestamps are display only.
use super::{err, WorkbenchError, WorkbenchResult};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

pub const FORMAT: u32 = 1;
pub const MAX_RECORD_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_VERSIONS: usize = 100_000;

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

pub fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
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
fn canonical(value: Value) -> Value {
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
            format: FORMAT,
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
    fn content_hash(&self) -> WorkbenchResult<String> {
        let mut value = serde_json::to_value(self).map_err(err)?;
        value.as_object_mut().unwrap().remove("id");
        Ok(digest(&serde_json::to_vec(&canonical(value)).map_err(err)?))
    }
    pub fn validate(&self) -> WorkbenchResult<()> {
        if self.format != FORMAT {
            return Err(WorkbenchError::invalid("This sync folder uses a newer or unsupported format. Update Pipeline on both computers."));
        }
        if !identifier(&self.entity_id)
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
pub fn heads(versions: &[Version]) -> WorkbenchResult<BTreeMap<Entity, Vec<Version>>> {
    let by_id: BTreeMap<_, _> = versions.iter().map(|v| (v.id.as_str(), v)).collect();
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
    let mut result: BTreeMap<Entity, Vec<Version>> = BTreeMap::new();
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

pub fn complete(version: &Version, versions: &BTreeMap<String, Version>) -> bool {
    let mut pending = vec![version.id.as_str()];
    let mut visited = BTreeSet::new();
    while let Some(id) = pending.pop() {
        if !visited.insert(id) {
            continue;
        }
        let Some(value) = versions.get(id) else {
            return false;
        };
        pending.extend(value.parents.iter().map(String::as_str));
    }
    true
}
