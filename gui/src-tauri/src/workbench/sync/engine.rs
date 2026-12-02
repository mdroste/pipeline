use super::{
    config, err,
    protocol::{self, Entity, Version},
    records, status, transport, versions, Status, Store, WorkbenchError, WorkbenchResult,
};
use rusqlite::{params, Connection, TransactionBehavior};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ResolveRequest {
    pub kind: String,
    pub entity_id: String,
    pub expected_heads: Vec<String>,
    /// None chooses the current local data; a hash chooses that reviewed version.
    pub version_id: Option<String>,
}
fn insert(connection: &Connection, v: &Version, published: bool) -> WorkbenchResult<()> {
    connection.execute("INSERT OR IGNORE INTO sync_versions(id,kind,entity_id,body_json,published) VALUES(?1,?2,?3,?4,?5)",params![v.id,v.kind,v.entity_id,serde_json::to_string(v).map_err(err)?,published]).map_err(err)?;
    Ok(())
}
fn baseline(
    connection: &Connection,
    kind: &str,
    id: &str,
    value: &Value,
    heads: &[String],
) -> WorkbenchResult<()> {
    connection.execute("INSERT INTO sync_applied(kind,entity_id,value_json,heads_json) VALUES(?1,?2,?3,?4) ON CONFLICT(kind,entity_id) DO UPDATE SET value_json=excluded.value_json,heads_json=excluded.heads_json",params![kind,id,value.to_string(),serde_json::to_string(heads).map_err(err)?]).map_err(err)?;
    Ok(())
}
fn baselines(connection: &Connection) -> WorkbenchResult<BTreeMap<Entity, (Value, Vec<String>)>> {
    let mut statement = connection
        .prepare("SELECT kind,entity_id,value_json,heads_json FROM sync_applied")
        .map_err(err)?;
    let rows = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })
        .map_err(err)?;
    let mut map = BTreeMap::new();
    for row in rows {
        let (kind, id, value, heads) = row.map_err(err)?;
        map.insert(
            (kind, id),
            (
                serde_json::from_str(&value).map_err(err)?,
                serde_json::from_str(&heads).map_err(err)?,
            ),
        );
    }
    Ok(map)
}
pub fn cycle(
    store: &Store,
    layout: Value,
    resolution: Option<ResolveRequest>,
) -> WorkbenchResult<Status> {
    records::validate_layout(&layout)?;
    let mut connection = store.connection()?;
    let config = config(&connection)?
        .ok_or_else(|| WorkbenchError::invalid("Set up Dropbox sync first."))?;
    if !config.enabled {
        return Err(WorkbenchError::invalid(
            "Dropbox sync is paused. Resume it before syncing.",
        ));
    }
    let root = Path::new(&config.folder);
    // Validate every new delivery before committing any incoming data.
    let known = versions(&connection)?
        .iter()
        .map(|v| v.id.clone())
        .collect::<BTreeSet<_>>();
    let incoming = transport::read_versions(root, &known)?;
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(err)?;
    for v in &incoming {
        insert(&tx, v, true)?;
    }
    let mut local = records::capture(store, &tx, root)?;
    local.insert(("layout".into(), config.device_id.clone()), layout);
    let previous = baselines(&tx)?;
    let keys = local
        .keys()
        .chain(previous.keys())
        .cloned()
        .collect::<BTreeSet<_>>();
    // Capture local changes before considering incoming heads. A concurrent edit
    // becomes a sibling revision, never a last-writer-wins overwrite.
    for (kind, id) in keys {
        if kind == "layout" && id != config.device_id {
            continue;
        }
        let key = (kind.clone(), id.clone());
        let value = local.get(&key).cloned().unwrap_or(Value::Null);
        let before = previous.get(&key);
        if before.is_some_and(|(old, _)| old == &value) || (before.is_none() && value.is_null()) {
            continue;
        }
        let v = Version::new(
            &kind,
            &id,
            before.map(|(_, p)| p.clone()).unwrap_or_default(),
            value.clone(),
            &config.device_id,
            &config.device_name,
        )?;
        insert(&tx, &v, false)?;
        baseline(&tx, &kind, &id, &value, &[v.id])?;
    }
    let mut all = versions(&tx)?;
    let mut heads = protocol::heads(&all)?;
    if let Some(choice) = resolution {
        let key = (choice.kind.clone(), choice.entity_id.clone());
        let current = heads.get(&key).ok_or_else(|| {
            WorkbenchError::conflict("This conflict is no longer available. Refresh sync status.")
        })?;
        let mut expected = choice.expected_heads;
        expected.sort();
        let actual = current.iter().map(|v| v.id.clone()).collect::<Vec<_>>();
        if expected != actual {
            return Err(WorkbenchError::conflict("This record changed since you reviewed it. Sync and review its latest versions before resolving."));
        }
        let value = if let Some(id) = choice.version_id {
            current
                .iter()
                .find(|v| v.id == id)
                .ok_or_else(|| WorkbenchError::conflict("Choose one of the reviewed versions."))?
                .value
                .clone()
        } else {
            local.get(&key).cloned().unwrap_or(Value::Null)
        };
        if value.is_null() {
            return Err(WorkbenchError::invalid("Sync never permanently deletes local research. Keep an existing version, or archive the project/conversation and sync that change."));
        }
        let v = Version::new(
            &choice.kind,
            &choice.entity_id,
            actual,
            value,
            &config.device_id,
            &config.device_name,
        )?;
        insert(&tx, &v, false)?;
        all.push(v);
        heads = protocol::heads(&all)?;
    }
    let indexed = all
        .iter()
        .map(|v| (v.id.clone(), v.clone()))
        .collect::<BTreeMap<_, _>>();
    let mut ordered = heads.into_iter().collect::<Vec<_>>();
    ordered.sort_by_key(|((kind, id), _)| (records::rank(kind), id.clone()));
    let mut received = 0;
    let mut pending = Vec::new();
    tx.execute_batch("PRAGMA defer_foreign_keys=ON")
        .map_err(err)?;
    let mut changed_papers = Vec::new();
    for ((kind, id), mut heads) in ordered {
        if heads.iter().any(|v| !protocol::complete(v, &indexed)) {
            pending.push(format!("Waiting for Dropbox history: {kind} · {id}"));
            continue;
        }
        if heads.len() > 1 && heads.iter().all(|v| v.value == heads[0].value) {
            let merged = Version::new(
                &kind,
                &id,
                heads.iter().map(|v| v.id.clone()).collect(),
                heads[0].value.clone(),
                &config.device_id,
                &config.device_name,
            )?;
            insert(&tx, &merged, false)?;
            heads = vec![merged];
        }
        if heads.len() != 1 {
            continue;
        }
        let head = &heads[0];
        let value = &head.value;
        let local_value = local
            .get(&(kind.clone(), id.clone()))
            .unwrap_or(&Value::Null);
        if kind == "layout" {
            if id == config.device_id {
                baseline(&tx, &kind, &id, value, std::slice::from_ref(&head.id))?;
            }
            continue;
        }
        if value == local_value {
            baseline(&tx, &kind, &id, value, std::slice::from_ref(&head.id))?;
            continue;
        }
        if value.is_null() {
            continue;
        } // A remote deletion is a visible review item.
        tx.execute_batch("SAVEPOINT incoming_sync_record")
            .map_err(err)?;
        match records::apply(store, &tx, root, &kind, value) {
            Ok(()) => {
                baseline(&tx, &kind, &id, value, std::slice::from_ref(&head.id))?;
                tx.execute_batch("RELEASE incoming_sync_record")
                    .map_err(err)?;
                if kind == "papers" {
                    changed_papers.push(id.clone());
                }
                received += 1;
            }
            Err(error) => {
                tx.execute_batch("ROLLBACK TO incoming_sync_record; RELEASE incoming_sync_record")
                    .map_err(err)?;
                if pending.len() < 100 {
                    pending.push(format!(
                        "{}: {}",
                        records::title(&kind, value, &id),
                        error.message
                    ));
                }
            }
        }
    }
    for paper in changed_papers {
        let missing:bool=tx.query_row("SELECT EXISTS(SELECT 1 FROM papers p WHERE p.id=?1 AND p.current_revision_id IS NOT NULL AND NOT EXISTS(SELECT 1 FROM paper_revisions r WHERE r.id=p.current_revision_id AND r.paper_id=p.id))",[paper],|r|r.get(0)).map_err(err)?;
        if missing {
            return Err(WorkbenchError::conflict("Waiting for a document's complete revision and contents from Dropbox. No incoming database changes were committed."));
        }
    }
    tx.commit().map_err(|error|WorkbenchError::conflict(format!("Sync dependencies are incomplete or inconsistent; no incoming database changes were committed. {error}")))?;
    // Durable outbox: a crash before/after publication retries the exact same
    // immutable bytes, including when Dropbox disappears during the operation.
    let cached = {
        let mut statement = connection
            .prepare("SELECT id,body_json,published FROM sync_versions ORDER BY id")
            .map_err(err)?;
        let rows = statement
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, bool>(2)?,
                ))
            })
            .map_err(err)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(err)?
    };
    let mut published = 0;
    for (id, body, already_published) in cached {
        let path = root.join("revisions").join(format!("{id}.json"));
        // Restore missing ancestors from the verified local history. A temporary
        // Dropbox deletion must not strand another computer indefinitely.
        if already_published && path.exists() {
            continue;
        }
        transport::available(root)?;
        transport::publish(&path, body.as_bytes())?;
        connection
            .execute("UPDATE sync_versions SET published=1 WHERE id=?1", [id])
            .map_err(err)?;
        published += 1;
    }
    connection
        .execute(
            "UPDATE sync_config SET last_sync_at=?1 WHERE singleton=1",
            [chrono::Utc::now().to_rfc3339()],
        )
        .map_err(err)?;
    let mut status = status(store)?;
    status.received = received;
    status.published = published;
    for item in pending {
        if status.pending.len() < 100 && !status.pending.contains(&item) {
            status.pending.push(item);
        }
    }
    Ok(status)
}
