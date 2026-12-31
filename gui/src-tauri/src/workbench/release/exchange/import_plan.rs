//! Import identity mapping, content comparison, and decision previews.
use super::authority::as_sent;
use super::conflicts::taken;
use super::import_records::KINDS;
use super::package::{extract, Extracted};
use super::selection::{index, load_object, Index, Package};
use super::types::{BlobEntry, ExchangeTarget, ImportPreview, ObjectDecision};
use super::{err, fingerprint};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The project that holds `id` as a `kind`, if any row does.
fn owner(conn: &Connection, kind: &str, id: &str) -> WorkbenchResult<Option<String>> {
    let (sql, kind_param) = match kind {
        "note" => ("SELECT workspace_id FROM research_notes WHERE id=?1", false),
        "paper" => ("SELECT workspace_id FROM papers WHERE id=?1", false),
        "execution" => (
            "SELECT workspace_id FROM research_executions WHERE id=?1",
            false,
        ),
        "source" => ("SELECT workspace_id FROM sources WHERE id=?1", false),
        "claim" => ("SELECT workspace_id FROM claims WHERE id=?1", false),
        "evidence" => ("SELECT workspace_id FROM evidence_links WHERE id=?1", false),
        _ => (
            "SELECT workspace_id FROM project_records WHERE id=?1 AND kind=?2",
            true,
        ),
    };
    let found = if kind_param {
        conn.query_row(sql, params![id, kind], |r| r.get(0))
    } else {
        conn.query_row(sql, [id], |r| r.get(0))
    };
    found.optional().map_err(err)
}

/// Local objects read while planning one import. Ownership lookups share one
/// connection, and each project's index is built once, so planning reads a
/// project once rather than once per package object.
struct Locals<'a> {
    store: &'a Store,
    conn: Connection,
    indexes: HashMap<String, Index>,
}

impl Locals<'_> {
    /// The local value of `kind` `id` in `ws`. `full` loads it as a conflict
    /// records it; a comparison skips hashing its text files.
    fn value(&mut self, ws: &str, kind: &str, id: &str, full: bool) -> WorkbenchResult<Value> {
        if !self.indexes.contains_key(ws) {
            let ix = index(self.store, ws)?;
            self.indexes.insert(ws.to_string(), ix);
        }
        let mut scratch = Package {
            objects: BTreeMap::new(),
            titles: BTreeMap::new(),
            blobs: BTreeMap::new(),
            blob_artifacts: BTreeMap::new(),
            external: Vec::new(),
            limitations: BTreeSet::new(),
            unpackaged: Vec::new(),
        };
        // The row exists: it is never "new". A value that cannot be loaded (a
        // retired object, a kind beyond its list view) compares as a conflict
        // rather than letting the import INSERT onto its primary key.
        Ok(load_object(
            self.store,
            ws,
            &self.indexes[ws],
            kind,
            id,
            &mut scratch,
            full,
        )?
        .map(|(value, _)| value)
        .unwrap_or(Value::Null))
    }
}

/// The local value of one object, loaded as a conflict records it.
pub(super) fn local_value(store: &Store, ws: &str, kind: &str, id: &str) -> WorkbenchResult<Value> {
    Locals {
        store,
        conn: store.connection()?,
        indexes: HashMap::new(),
    }
    .value(ws, kind, id, true)
}

/// What an import would do with each package object.
pub(super) struct Plan {
    pub(super) decisions: Vec<ObjectDecision>,
    observations: Vec<(String, Option<i64>)>,
    /// Sender IDs to this project's IDs.
    pub(super) map: HashMap<String, String>,
    /// The local value of each conflict by kind and local ID, unnormalized, as
    /// it was when compared. The import records it as it is once
    /// `conflict_observed` shows the local copy unchanged.
    pub(super) conflict_locals: HashMap<(String, String), Value>,
    /// The local revision each update was planned against, by kind and local
    /// ID. The import writes over it only while it is still that revision.
    pub(super) update_revisions: HashMap<(String, String), i64>,
    /// Each conflict's local value as compared, by kind and local ID: its
    /// fingerprint as sent and its revision. The import stores the question
    /// only while the local copy is still this one.
    pub(super) conflict_observed: HashMap<(String, String), Observed>,
}

/// A local value as planning compared it: fingerprint as sent, and revision.
pub(super) type Observed = (String, Option<i64>);

/// Whether each conflict's local copy is still the one planning compared. The
/// import calls this while it holds the write lock, so a copy that matches
/// cannot change again before its question is stored.
pub(super) fn conflicts_unchanged(
    store: &Store,
    ws: &str,
    observed: &HashMap<(String, String), Observed>,
) -> WorkbenchResult<bool> {
    if observed.is_empty() {
        return Ok(true);
    }
    let mut locals = Locals {
        store,
        conn: store.connection()?,
        indexes: HashMap::new(),
    };
    for ((kind, id), (print, revision)) in observed {
        let mut local = locals.value(ws, kind, id, false)?;
        if local["revision"].as_i64() != *revision {
            return Ok(false);
        }
        as_sent(kind, &mut local);
        if fingerprint(&local) != *print {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The fingerprint of what this project last shared with `namespace` for one
/// object: the version it imported, found identical, or took.
fn earlier_base(
    conn: &Connection,
    ws: &str,
    namespace: &str,
    kind: &str,
    source_id: &str,
    local_id: &str,
    incoming: &Value,
) -> WorkbenchResult<Option<String>> {
    let base: Option<String> = conn
        .query_row(
            "SELECT value_json FROM exchange_bases WHERE workspace_id=?1 AND source_namespace=?2 AND kind=?3 AND source_id=?4 AND local_id=?5",
            params![ws, namespace, kind, source_id, local_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    Ok(base
        .and_then(|json| serde_json::from_str::<Value>(&json).ok())
        // Content equality alone cannot order packages. Only fast-forward
        // from a comparable, strictly earlier revision of the same sender.
        .filter(|base| {
            base["revision"]
                .as_u64()
                .zip(incoming["revision"].as_u64())
                .is_some_and(|(old, new)| old < new)
        })
        .map(|mut base| {
            as_sent(kind, &mut base);
            fingerprint(&base)
        }))
}
fn derived_id(namespace: &str, id: &str) -> String {
    let prefix = id.split('_').next().unwrap_or("obj");
    format!(
        "{prefix}_x{}",
        &crate::sha256::hex(format!("{namespace}\0{id}").as_bytes())[..24]
    )
}
/// Resolve artifact references that travel by content hash rather than ID so
/// identical content compares equal across stores.
fn resolve_hash_refs(
    conn: &rusqlite::Connection,
    ws: &str,
    value: &mut Value,
) -> WorkbenchResult<()> {
    remap_artifacts_by_hash(conn, ws, value)?;
    let registered = |sha: &str| {
        value
            .get("targetId")
            .and_then(Value::as_str)
            .is_some_and(|id| local_artifact(conn, ws, id, sha).is_some())
    };
    if let Some(sha) = value
        .get("targetSha256")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|sha| !registered(sha))
    {
        let local: Option<String> = conn
            .query_row(
                "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 ORDER BY created_at LIMIT 1",
                params![ws, sha],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        if let Some(local) = local {
            value["targetId"] = Value::String(local);
        }
    }
    Ok(())
}
/// A media kind from the package, if it looks like one; otherwise None.
pub(super) fn media_kind(value: &str) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= 32
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'))
    .then_some(value)
}

/// The local artifact `id` in this project, if it holds `hash`.
pub(super) fn local_artifact(
    tx: &rusqlite::Connection,
    workspace_id: &str,
    id: &str,
    hash: &str,
) -> Option<String> {
    tx.query_row(
        "SELECT id FROM artifacts WHERE id=?1 AND workspace_id=?2 AND content_hash=?3",
        params![id, workspace_id, hash],
        |row| row.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

/// Point each `artifactId` that is not a row of this project at the local
/// artifact with the hash beside it (`artifactHash` or `contentHash`). This
/// repairs references from packages that predate artifact IDs.
pub(super) fn remap_artifacts_by_hash(
    tx: &rusqlite::Connection,
    workspace_id: &str,
    value: &mut Value,
) -> WorkbenchResult<()> {
    match value {
        Value::Array(items) => {
            for item in items {
                remap_artifacts_by_hash(tx, workspace_id, item)?;
            }
        }
        Value::Object(object) => {
            let hash = ["artifactHash", "contentHash"]
                .iter()
                .find_map(|key| object.get(*key).and_then(Value::as_str))
                .map(str::to_string);
            if let (Some(Value::String(id)), Some(hash)) = (object.get("artifactId"), hash) {
                if local_artifact(tx, workspace_id, id, &hash).is_none() {
                    let local: Option<String> = tx
                        .query_row(
                            "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 ORDER BY created_at, id LIMIT 1",
                            params![workspace_id, hash],
                            |row| row.get(0),
                        )
                        .optional()
                        .map_err(err)?;
                    if let Some(local) = local {
                        object.insert("artifactId".into(), Value::String(local));
                    }
                }
            }
            for item in object.values_mut() {
                remap_artifacts_by_hash(tx, workspace_id, item)?;
            }
        }
        _ => {}
    }
    Ok(())
}

/// The local rows that already hold the package's artifacts in `ws`, by
/// sender ID. Planning reads them; the import registers any that are
/// missing (see `import_apply::register_artifacts`).
fn existing_artifacts(
    conn: &rusqlite::Connection,
    ws: &str,
    blobs: &[BlobEntry],
) -> WorkbenchResult<HashMap<String, String>> {
    let mut found = HashMap::new();
    for blob in blobs {
        let suffix = std::path::Path::new(&blob.archive_path)
            .extension()
            .and_then(|e| e.to_str())
            .and_then(media_kind)
            .unwrap_or("bin");
        for artifact in &blob.artifacts {
            let media = media_kind(&artifact.media_kind).unwrap_or(suffix);
            let local: Option<String> = conn
                .query_row(
                    "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind=?3",
                    params![ws, blob.sha256, media],
                    |row| row.get(0),
                )
                .optional()
                .map_err(err)?;
            if let Some(local) = local {
                found.insert(artifact.id.clone(), local);
            }
        }
    }
    Ok(found)
}
pub(super) fn plan(store: &Store, x: &Extracted, target_ws: Option<&str>) -> WorkbenchResult<Plan> {
    let namespace = &x.manifest.source_namespace;
    let mut locals = Locals {
        store,
        conn: store.connection()?,
        indexes: HashMap::new(),
    };
    let mut map: HashMap<String, String> = HashMap::new();
    let mut values: Vec<Value> = Vec::with_capacity(x.manifest.objects.len());
    // Pass 1: decide identities and build the complete ID map.
    let mut states: Vec<(String, Option<String>, bool)> = Vec::new();
    for o in &x.manifest.objects {
        let value = x.object(&o.kind, &o.id)?;
        if !KINDS.contains(&o.kind.as_str()) {
            states.push(("skipped".into(), None, false));
            values.push(value);
            continue;
        }
        let in_target = |owner: &Option<String>| owner.is_some() && owner.as_deref() == target_ws;
        let local = owner(&locals.conn, &o.kind, &o.id)?;
        let (outcome, new_id, level_ns): (String, Option<String>, Option<String>) = if local
            .is_none()
        {
            ("new".into(), None, None)
        } else if in_target(&local) {
            ("existing".into(), None, None)
        } else {
            let c1 = derived_id(namespace, &o.id);
            let l1 = owner(&locals.conn, &o.kind, &c1)?;
            if l1.is_none() {
                ("remapped".into(), Some(c1), Some(namespace.clone()))
            } else if in_target(&l1) {
                ("existing".into(), Some(c1), Some(namespace.clone()))
            } else {
                match target_ws {
                    None => ("remapped".into(), None, None),
                    Some(t) => {
                        let ns2 = format!("{namespace}|{t}");
                        let c2 = derived_id(&ns2, &o.id);
                        let l2 = owner(&locals.conn, &o.kind, &c2)?;
                        if l2.is_none() {
                            ("remapped".into(), Some(c2), Some(ns2))
                        } else if in_target(&l2) {
                            ("existing".into(), Some(c2), Some(ns2))
                        } else {
                            let title = o.title.trim();
                            return Err(WorkbenchError::invalid(format!(
                                "This package's copy of {} matches records in more than one project here. Import it into a new project instead.",
                                if title.is_empty() { "one item" } else { title }
                            )));
                        }
                    }
                }
            }
        };
        if let (Some(n), Some(ns)) = (&new_id, &level_ns) {
            map.insert(o.id.clone(), n.clone());
            for child in child_ids(&o.kind, &value) {
                map.insert(child.clone(), derived_id(ns, &child));
            }
        }
        states.push((outcome, new_id, in_target(&local) || level_ns.is_some()));
        values.push(value);
    }
    // Pass 2: compare content only after every reference is remapped,
    // including the package's artifacts to this project's rows.
    let artifacts = match target_ws {
        Some(ws) => existing_artifacts(&locals.conn, ws, &x.manifest.blobs)?,
        None => HashMap::new(),
    };
    let mut decisions = Vec::with_capacity(values.len());
    let mut conflict_locals = HashMap::new();
    let mut update_revisions = HashMap::new();
    let mut conflict_observed = HashMap::new();
    let mut observations = Vec::new();
    for ((o, mut value), (outcome, new_id, _)) in x.manifest.objects.iter().zip(values).zip(states)
    {
        // Only an object in the target project is "existing".
        let outcome = match (outcome.as_str(), target_ws) {
            ("existing", Some(ws)) => {
                rewrite_ids(&mut value, &map);
                rewrite_ids(&mut value, &artifacts);
                resolve_hash_refs(&locals.conn, ws, &mut value)?;
                let id = new_id.clone().unwrap_or_else(|| o.id.clone());
                let mut local = locals.value(ws, &o.kind, &id, false)?;
                let revision = local["revision"].as_i64();
                as_sent(&o.kind, &mut local);
                as_sent(&o.kind, &mut value);
                let local_print = fingerprint(&local);
                observations.push((local_print.clone(), revision));
                // Unchanged here since the version both sides last shared, so
                // only the sender changed it: theirs is taken without asking.
                // A copy this store can't take stays a question. Holding back
                // the sender's status never changes whether it can.
                let outcome = if local_print == fingerprint(&value) {
                    "identical"
                } else if revision.is_some()
                    && taken(&o.kind, &value, namespace).is_ok()
                    && earlier_base(&locals.conn, ws, namespace, &o.kind, &o.id, &id, &value)?
                        .as_deref()
                        == Some(local_print.as_str())
                {
                    "updated"
                } else {
                    "conflict"
                };
                match (outcome, revision) {
                    ("updated", Some(revision)) => {
                        update_revisions.insert((o.kind.clone(), id), revision);
                    }
                    ("conflict", _) => {
                        let local = locals.value(ws, &o.kind, &id, true)?;
                        conflict_observed
                            .insert((o.kind.clone(), id.clone()), (local_print, revision));
                        conflict_locals.insert((o.kind.clone(), id), local);
                    }
                    _ => {}
                }
                outcome.to_string()
            }
            _ => outcome,
        };
        decisions.push(ObjectDecision {
            kind: o.kind.clone(),
            id: o.id.clone(),
            outcome,
            new_id,
            title: o.title.clone(),
        });
    }
    Ok(Plan {
        observations,
        decisions,
        map,
        conflict_locals,
        update_revisions,
        conflict_observed,
    })
}
fn child_ids(kind: &str, value: &Value) -> Vec<String> {
    let key = match kind {
        "paper" => "revisions",
        "source" => "versions",
        "claim" => "versions",
        "evidence" => "verifications",
        _ => return Vec::new(),
    };
    value[key]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v["id"].as_str().map(str::to_string))
        .collect()
}
pub(super) fn rewrite_ids(value: &mut Value, map: &HashMap<String, String>) {
    match value {
        Value::String(s) => {
            if let Some(n) = map.get(s) {
                *s = n.clone();
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| rewrite_ids(v, map)),
        Value::Object(o) => o.values_mut().for_each(|v| rewrite_ids(v, map)),
        _ => {}
    }
}
impl Plan {
    pub(super) fn receipt(
        &self,
        x: &Extracted,
        target: &ExchangeTarget,
    ) -> WorkbenchResult<String> {
        // A new project gets its actual ID only at import. IDs derived from
        // that ID can differ, whereas the selected target and outcomes cannot.
        let existing = matches!(target, ExchangeTarget::ExistingWorkspace { .. });
        let decisions: Vec<_> = self
            .decisions
            .iter()
            .map(|d| {
                (
                    &d.kind,
                    &d.id,
                    &d.outcome,
                    d.new_id.as_ref().filter(|_| existing),
                )
            })
            .collect();
        let bytes = serde_json::to_vec(&(
            &x.package_hash,
            &x.manifest,
            x.contents(),
            target,
            decisions,
            &self.observations,
        ))
        .map_err(err)?;
        Ok(crate::sha256::hex(&bytes))
    }
}

pub fn preview_import(
    store: &Store,
    path: &str,
    target: &ExchangeTarget,
) -> WorkbenchResult<ImportPreview> {
    let x = extract(path)?;
    let target_ws = match target {
        ExchangeTarget::ExistingWorkspace { workspace_id } => {
            store.workspace(workspace_id)?;
            Some(workspace_id.clone())
        }
        ExchangeTarget::NewWorkspace { name, root } => {
            super::import_apply::refuse_used_folder(store, root.as_deref())?;
            store.prepare_workspace(crate::workbench::store::CreateWorkspaceRequest {
                name: name.clone(),
                root: root.clone(),
                operation_id: "preview-project-import".into(),
            })?;
            None
        }
    };
    let planned = plan(store, &x, target_ws.as_deref())?;
    let preview_token = planned.receipt(&x, target)?;
    let decisions = planned.decisions;
    let count = |o: &str| decisions.iter().filter(|d| d.outcome == o).count();
    Ok(ImportPreview {
        preview_token,
        target_workspace_id: target_ws,
        new: count("new"),
        identical: count("identical"),
        updated: count("updated"),
        remapped: count("remapped"),
        conflicts: decisions
            .iter()
            .filter(|d| d.outcome == "conflict")
            .cloned()
            .collect(),
        decisions,
        blob_count: x.manifest.blobs.len(),
        limitations: x.manifest.limitations,
    })
}
