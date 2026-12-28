//! Local revision history and sync points. A cycle reads revision parents and
//! value fingerprints, and loads a revision's value only when it needs it.
use super::protocol::{self, value_hash, Entity, Meta, Version, NULL_HASH};
use super::{
    err, records, Config, Conflict, DeviceLayout, Status, VersionSummary, WorkbenchResult,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

pub const LAYOUT: &str = "layout";
pub const MAX_PENDING: usize = 100;
/// Past this many stored revisions, a pass forgets the ones this computer no
/// longer needs. Smaller histories are kept whole.
pub const COMPACT_AT: usize = 100_000;

/// The last synced state of one record: its value's fingerprint and the
/// revisions it was synced at.
#[derive(Debug, Clone)]
pub struct Baseline {
    pub hash: String,
    pub heads: Vec<String>,
}

pub fn insert(connection: &Connection, v: &Version, published: bool) -> WorkbenchResult<()> {
    connection
        .execute(
            "INSERT OR IGNORE INTO sync_versions(id,kind,entity_id,body_json,published,parents_json,value_hash,device_id) VALUES(?1,?2,?3,?4,?5,?6,?7,?8)",
            params![
                v.id,
                v.kind,
                v.entity_id,
                serde_json::to_string(v).map_err(err)?,
                published,
                serde_json::to_string(&v.parents).map_err(err)?,
                value_hash(&v.value),
                v.device_id
            ],
        )
        .map_err(err)?;
    Ok(())
}

/// Every stored revision without its value. `persist` saves fingerprints
/// computed for revisions stored before they were recorded.
pub fn index(connection: &Connection, persist: bool) -> WorkbenchResult<Vec<Meta>> {
    let mut statement = connection
        .prepare("SELECT id,kind,entity_id,parents_json,value_hash FROM sync_versions")
        .map_err(err)?;
    let rows = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(err)?;
    let mut result = Vec::new();
    let mut missing = Vec::new();
    for row in rows {
        let (id, kind, entity_id, parents, hash) = row.map_err(err)?;
        match (parents, hash) {
            (Some(parents), Some(value_hash)) => result.push(Meta {
                id,
                kind,
                entity_id,
                parents: serde_json::from_str(&parents).map_err(err)?,
                value_hash,
            }),
            _ => missing.push(id),
        }
    }
    for id in missing {
        let Some(version) = load(connection, std::slice::from_ref(&id))?.remove(&id) else {
            continue;
        };
        let meta = Meta::from(&version);
        if persist {
            connection
                .execute(
                    "UPDATE sync_versions SET parents_json=?2,value_hash=?3 WHERE id=?1",
                    params![
                        meta.id,
                        serde_json::to_string(&meta.parents).map_err(err)?,
                        meta.value_hash
                    ],
                )
                .map_err(err)?;
        }
        result.push(meta);
    }
    Ok(result)
}

/// The stored revisions named by `ids`.
pub fn load(connection: &Connection, ids: &[String]) -> WorkbenchResult<BTreeMap<String, Version>> {
    let mut statement = connection
        .prepare("SELECT body_json FROM sync_versions WHERE id=?1")
        .map_err(err)?;
    let mut result = BTreeMap::new();
    for id in ids {
        if result.contains_key(id) {
            continue;
        }
        let body: Option<String> = statement
            .query_row([id], |r| r.get(0))
            .optional()
            .map_err(err)?;
        if let Some(body) = body {
            result.insert(
                id.clone(),
                serde_json::from_str::<Version>(&body).map_err(err)?,
            );
        }
    }
    Ok(result)
}

pub fn set_baseline(
    connection: &Connection,
    kind: &str,
    id: &str,
    value: &Value,
    heads: &[String],
) -> WorkbenchResult<()> {
    let value = records::normalize(kind, value);
    connection.execute("INSERT INTO sync_applied(kind,entity_id,value_json,heads_json,value_hash) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(kind,entity_id) DO UPDATE SET value_json=excluded.value_json,heads_json=excluded.heads_json,value_hash=excluded.value_hash",params![kind,id,value.to_string(),serde_json::to_string(heads).map_err(err)?,value_hash(&value)]).map_err(err)?;
    Ok(())
}

/// Settles a record that stays on this computer: whatever its revisions in
/// Dropbox say is neither applied here, waited for, nor answered.
pub fn settle(
    connection: &Connection,
    (kind, id): &Entity,
    heads: &[Meta],
    before: Option<&Baseline>,
) -> WorkbenchResult<()> {
    let ids = heads.iter().map(|head| head.id.clone()).collect::<Vec<_>>();
    if before.is_some_and(|b| b.heads == ids && b.hash == *NULL_HASH) {
        return Ok(());
    }
    set_baseline(connection, kind, id, &Value::Null, &ids)
}

pub fn baselines(
    connection: &Connection,
    persist: bool,
) -> WorkbenchResult<BTreeMap<Entity, Baseline>> {
    let mut statement = connection
        .prepare("SELECT kind,entity_id,heads_json,value_hash FROM sync_applied")
        .map_err(err)?;
    let rows = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(err)?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (kind, id, heads, hash) = row.map_err(err)?;
        let key = (kind, id);
        let hash = match hash {
            Some(hash) => hash,
            None => {
                let hash = value_hash(&baseline_value(connection, &key)?);
                if persist {
                    connection
                        .execute(
                            "UPDATE sync_applied SET value_hash=?3 WHERE kind=?1 AND entity_id=?2",
                            params![key.0, key.1, hash],
                        )
                        .map_err(err)?;
                }
                hash
            }
        };
        let mut heads: Vec<String> = serde_json::from_str(&heads).map_err(err)?;
        heads.sort();
        map.insert(key, Baseline { hash, heads });
    }
    Ok(map)
}

pub fn baseline_value(connection: &Connection, (kind, id): &Entity) -> WorkbenchResult<Value> {
    connection
        .query_row(
            "SELECT value_json FROM sync_applied WHERE kind=?1 AND entity_id=?2",
            params![kind, id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(err)?
        .map(|text| serde_json::from_str(&text).map_err(err))
        .transpose()
        .map(Option::unwrap_or_default)
}

/// Forgets a superseded revision and keeps it from being read again.
/// `remote` also deletes this device's own file from Dropbox after publishing.
pub fn prune(connection: &Connection, id: &str, remote: bool) -> WorkbenchResult<()> {
    connection.execute("INSERT INTO sync_pruned(id,remove_remote) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET remove_remote=MAX(remove_remote,excluded.remove_remote)",params![id,remote]).map_err(err)?;
    connection
        .execute("DELETE FROM sync_versions WHERE id=?1", [id])
        .map_err(err)?;
    Ok(())
}

/// Current revisions of `kinds` this computer holds but hasn't applied, such as
/// documents whose files hadn't arrived.
pub fn unapplied(connection: &Connection, kinds: &[&str]) -> WorkbenchResult<Vec<String>> {
    let mut result = Vec::new();
    for kind in kinds {
        let mut statement = connection
            .prepare("SELECT v.id FROM sync_versions v LEFT JOIN sync_applied a ON a.kind=v.kind AND a.entity_id=v.entity_id WHERE v.kind=?1 AND (a.heads_json IS NULL OR instr(a.heads_json,v.id)=0) AND NOT EXISTS(SELECT 1 FROM sync_versions later WHERE later.kind=v.kind AND later.entity_id=v.entity_id AND instr(later.parents_json,v.id)>0)")
            .map_err(err)?;
        let ids = statement
            .query_map([kind], |r| r.get::<_, String>(0))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        result.extend(ids);
    }
    Ok(result)
}

/// All handled revision ids, plus the subset whose canonical files should
/// still be present. The receiving scan crosses them off as it goes.
pub fn inventory(connection: &Connection) -> WorkbenchResult<(BTreeSet<String>, HashSet<String>)> {
    let mut statement = connection
        .prepare("SELECT id,published FROM sync_versions UNION ALL SELECT id,0 FROM sync_pruned")
        .map_err(err)?;
    let mut rows = statement.query([]).map_err(err)?;
    let mut known = BTreeSet::new();
    let mut expected = HashSet::new();
    while let Some(row) = rows.next().map_err(err)? {
        let id: String = row.get(0).map_err(err)?;
        if row.get::<_, bool>(1).map_err(err)? {
            expected.insert(id.clone());
        }
        known.insert(id);
    }
    Ok((known, expected))
}

/// Read only one device layout at a time even after many missed passes.
fn latest_layout(connection: &Connection, ids: &[String]) -> WorkbenchResult<Option<Version>> {
    let mut latest: Option<Version> = None;
    for id in ids {
        if let Some(version) = load(connection, std::slice::from_ref(id))?.remove(id) {
            if latest.as_ref().is_none_or(|prior| {
                (&version.created_at, &version.id) > (&prior.created_at, &prior.id)
            }) {
                latest = Some(version);
            }
        }
    }
    Ok(latest)
}

/// A workspace layout is a per-device preference: only the newest one each
/// device published matters. Older layouts are forgotten here, and this
/// device's own are deleted from Dropbox.
pub fn prune_layouts(connection: &Connection, device: &str) -> WorkbenchResult<()> {
    let mut statement = connection
        .prepare("SELECT entity_id,id FROM sync_versions WHERE kind=?1")
        .map_err(err)?;
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in statement
        .query_map([LAYOUT], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(err)?
    {
        let (entity, id) = row.map_err(err)?;
        groups.entry(entity).or_default().push(id);
    }
    for (entity, ids) in groups.into_iter().filter(|(_, g)| g.len() > 1) {
        let keep = latest_layout(connection, &ids)?.map(|v| v.id);
        for id in ids.iter().filter(|id| Some(*id) != keep.as_ref()) {
            prune(connection, id, entity == device)?;
        }
    }
    Ok(())
}

/// Forgets the old revisions of records settled on this computer: one current
/// revision, published, complete, and where this computer last synced them.
/// Each keeps that revision and its parents. Every other revision of the
/// record is their ancestor, so none can become current again, and `complete`
/// counts a forgotten one as arrived. Dropbox keeps them all for the other
/// computers, and `forgotten` keeps this one from reading them again.
pub fn compact(
    connection: &Connection,
    metas: &[Meta],
    heads: &BTreeMap<Entity, Vec<Meta>>,
    baselines: &BTreeMap<Entity, Baseline>,
    forgotten: &BTreeSet<String>,
) -> WorkbenchResult<usize> {
    let mut statement = connection
        .prepare("SELECT id FROM sync_versions WHERE published=0")
        .map_err(err)?;
    let unpublished = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<HashSet<_>, _>>()
        .map_err(err)?;
    let by_id = metas
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect::<HashMap<_, _>>();
    let mut history: HashMap<(&str, &str), Vec<&Meta>> = HashMap::new();
    for meta in metas {
        history
            .entry((meta.kind.as_str(), meta.entity_id.as_str()))
            .or_default()
            .push(meta);
    }
    let mut forget = connection
        .prepare("INSERT OR IGNORE INTO sync_pruned(id,remove_remote,device_id) SELECT id,0,device_id FROM sync_versions WHERE id=?1")
        .map_err(err)?;
    let mut remove = connection
        .prepare("DELETE FROM sync_versions WHERE id=?1")
        .map_err(err)?;
    let mut count = 0;
    for (key, current) in heads {
        let [head] = current.as_slice() else {
            continue;
        };
        let Some(revisions) = history.get(&(key.0.as_str(), key.1.as_str())) else {
            continue;
        };
        let kept = |id: &str| id == head.id || head.parents.iter().any(|parent| parent == id);
        if key.0 == LAYOUT
            || revisions.iter().all(|meta| kept(&meta.id))
            || baselines
                .get(key)
                .is_none_or(|b| b.heads.as_slice() != std::slice::from_ref(&head.id))
            || revisions.iter().any(|meta| unpublished.contains(&meta.id))
            || !protocol::complete(&head.id, &by_id, |id| forgotten.contains(id))
        {
            continue;
        }
        for meta in revisions.iter().filter(|meta| !kept(&meta.id)) {
            forget.execute([&meta.id]).map_err(err)?;
            remove.execute([&meta.id]).map_err(err)?;
            count += 1;
        }
    }
    Ok(count)
}

pub fn pending_push(pending: &mut Vec<String>, message: String) {
    if pending.len() < MAX_PENDING && !message.is_empty() && !pending.contains(&message) {
        pending.push(message);
    }
}

/// Conflicts, waiting records, and other devices' layouts, from the index.
pub fn summarize(
    connection: &Connection,
    config: Option<Config>,
    metas: &[Meta],
    baselines: &BTreeMap<Entity, Baseline>,
) -> WorkbenchResult<Status> {
    let by_id = metas
        .iter()
        .map(|m| (m.id.as_str(), m))
        .collect::<HashMap<_, _>>();
    let mut conflicts = Vec::new();
    let mut devices = Vec::new();
    let mut pending = Vec::new();
    let mut conflict_count = 0;
    let mut pruned = connection
        .prepare("SELECT EXISTS(SELECT 1 FROM sync_pruned WHERE id=?1)")
        .map_err(err)?;
    let mut forgotten = |id: &str| pruned.query_row([id], |r| r.get(0)).unwrap_or(false);
    let all_heads = protocol::heads(metas)?;
    let deleted_remotely = |key: &Entity, heads: &[Meta]| {
        heads.len() == 1
            && heads[0].deleted()
            && baselines.get(key).is_some_and(|b| b.hash != *NULL_HASH)
    };
    // A conversation deleted on another computer also deletes each of its
    // turns and messages. They are reviewed as one item, the conversation.
    let deleted_sessions = all_heads
        .iter()
        .filter(|(key, heads)| key.0 == "sessions" && deleted_remotely(key, heads))
        .map(|(key, _)| key.1.clone())
        .collect::<BTreeSet<_>>();
    for ((kind, id), heads) in all_heads {
        let ids = heads.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        if kind == LAYOUT {
            // Layouts carry no history worth waiting for: show each device's newest.
            if let Some(v) = latest_layout(connection, &ids)? {
                devices.push(DeviceLayout {
                    device_id: v.device_id,
                    device_name: v.device_name,
                    created_at: v.created_at,
                    version_id: v.id,
                });
            }
            continue;
        }
        let baseline = baselines.get(&(kind.clone(), id.clone()));
        if baseline.is_some_and(|b| b.heads == ids) {
            continue;
        }
        if heads
            .iter()
            .any(|v| !protocol::complete(&v.id, &by_id, &mut forgotten))
        {
            pending_push(
                &mut pending,
                format!(
                    "Waiting for Dropbox history: {}",
                    records::title(&kind, &Value::Null, &id)
                ),
            );
            continue;
        }
        let local_deleted = baseline.is_none_or(|b| b.hash == *NULL_HASH);
        let deletion = heads.len() == 1 && heads[0].deleted() && !local_deleted;
        if deletion
            && !deleted_sessions.is_empty()
            && super::transcripts::KINDS.contains(&kind.as_str())
            && super::transcripts::session_of(connection, &kind, &id)?
                .is_some_and(|session| deleted_sessions.contains(&session))
        {
            continue;
        }
        if heads.len() > 1 || deletion {
            conflict_count += 1;
            if conflicts.len() < MAX_PENDING {
                let local = baseline_value(connection, &(kind.clone(), id.clone()))?;
                let mut versions = Vec::new();
                let mut title = None;
                // Only the short previews survive a version, even when the
                // conflict is larger than the automatic merge budget.
                for head in &ids {
                    if let Some(version) =
                        load(connection, std::slice::from_ref(head))?.remove(head)
                    {
                        if title.is_none() {
                            title = Some(records::described(
                                connection,
                                &kind,
                                if local.is_null() {
                                    &version.value
                                } else {
                                    &local
                                },
                                &id,
                            )?);
                        }
                        versions.push(VersionSummary::from(&version));
                    }
                }
                conflicts.push(Conflict {
                    title: title.unwrap_or_else(|| records::title(&kind, &local, &id)),
                    kind,
                    entity_id: id,
                    heads: ids,
                    versions,
                });
            }
        } else if !heads[0].deleted() && pending.len() < MAX_PENDING {
            let value = load(connection, &ids)?
                .into_values()
                .next()
                .map(|v| v.value)
                .unwrap_or_default();
            let title = records::described(connection, &kind, &value, &id)?;
            pending_push(
                &mut pending,
                format!("Waiting for document contents or linked records: {title}"),
            );
        }
    }
    let unpublished = connection
        .query_row(
            "SELECT COUNT(*) FROM sync_versions WHERE published=0",
            [],
            |r| r.get::<_, i64>(0),
        )
        .map_err(err)? as usize;
    let computers = match &config {
        Some(config) => super::devices::others(connection, &config.device_id)?,
        None => Vec::new(),
    };
    Ok(Status {
        config,
        computers,
        conflicts,
        conflict_count,
        devices,
        pending,
        progress: Vec::new(),
        unpublished,
        received: 0,
        published: 0,
    })
}

#[cfg(test)]
#[path = "compaction_tests.rs"]
mod tests;
