//! Conflict inspection and revision-preserving human decisions.
//!
//! Each listed question carries a title from its import's decisions, whether
//! **Take imported** can apply (`taken`), and how the incoming copy relates to
//! the version last received from the same sender (`relation`). All three are
//! derived from what the question already stores; nothing new is persisted.
use super::authority::{as_sent, note_status, record_body};
use super::fingerprint;
use super::import_plan::local_value;
use super::types::{ExchangeConflict, ObjectDecision, RECORD_KINDS};
use super::{err, now, text};
use crate::workbench::research::validate_text;
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _, TransactionBehavior};
use serde_json::Value;
use std::collections::HashMap;

const CONFLICT_COLUMNS: &str = "c.id,c.import_id,c.object_kind,c.object_id,c.local_json,c.imported_json,c.state,c.recorded_at,c.base_json,COALESCE(i.source_namespace,'')";
const CONFLICT_FROM: &str = "exchange_conflicts c LEFT JOIN exchange_imports i ON i.id=c.import_id";
fn conflict_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<ExchangeConflict> {
    let object_kind: String = r.get(2)?;
    let imported = serde_json::from_str(&r.get::<_, String>(5)?).unwrap_or(Value::Null);
    let base = r
        .get::<_, Option<String>>(8)?
        .and_then(|s| serde_json::from_str(&s).ok());
    let namespace: String = r.get(9)?;
    Ok(ExchangeConflict {
        id: r.get(0)?,
        import_id: r.get(1)?,
        object_id: r.get(3)?,
        local: serde_json::from_str(&r.get::<_, String>(4)?).unwrap_or(Value::Null),
        state: r.get(6)?,
        recorded_at: r.get(7)?,
        relation: relation(base.as_ref(), &imported).to_string(),
        can_take: taken(&object_kind, &imported, &namespace).is_ok(),
        title: String::new(),
        object_kind,
        imported,
        base,
    })
}

/// How an imported copy relates to the version last received from its sender.
/// Sender revisions order packages from one sender; a copy whose revision is
/// not above the shared version's is older, or the same one sent again.
pub(super) fn relation(base: Option<&Value>, imported: &Value) -> &'static str {
    let Some(base) = base else {
        return "no_shared_version";
    };
    match (base["revision"].as_u64(), imported["revision"].as_u64()) {
        (Some(shared), Some(incoming)) if shared >= incoming => "sender_older",
        _ => "both_changed",
    }
}

/// A readable name for an object the package did not title.
fn fallback_title(value: &Value) -> String {
    [
        &value["title"],
        &value["body"]["title"],
        &value["body"]["objective"],
        &value["body"]["name"],
        &value["body"]["label"],
        &value["statement"],
        &value["body"],
    ]
    .into_iter()
    .filter_map(Value::as_str)
    .map(|text| text.lines().next().unwrap_or("").trim())
    .find(|line| !line.is_empty())
    .map(|line| line.chars().take(120).collect())
    .unwrap_or_default()
}

/// Fills each question's title from the decisions its import recorded, reading
/// each import's decisions once.
fn with_titles(
    conn: &rusqlite::Connection,
    conflicts: &mut [ExchangeConflict],
) -> WorkbenchResult<()> {
    let mut titles: HashMap<String, HashMap<(String, String), String>> = HashMap::new();
    for conflict in conflicts.iter_mut() {
        if !titles.contains_key(&conflict.import_id) {
            let decisions: Option<String> = conn
                .query_row(
                    "SELECT decisions_json FROM exchange_imports WHERE id=?1",
                    [&conflict.import_id],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)?;
            let map = decisions
                .and_then(|json| serde_json::from_str::<Vec<ObjectDecision>>(&json).ok())
                .unwrap_or_default()
                .into_iter()
                .map(|d| ((d.kind, d.new_id.unwrap_or(d.id)), d.title))
                .collect();
            titles.insert(conflict.import_id.clone(), map);
        }
        let key = (conflict.object_kind.clone(), conflict.object_id.clone());
        conflict.title = titles[&conflict.import_id]
            .get(&key)
            .map(|title| title.trim().to_string())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| fallback_title(&conflict.imported));
    }
    Ok(())
}

/// Open conflicts come first, so settled ones never push one off the list.
pub fn list_conflicts(store: &Store, ws: &str) -> WorkbenchResult<Vec<ExchangeConflict>> {
    store.workspace(ws)?;
    let conn = store.connection()?;
    let mut stmt = conn.prepare(&format!("SELECT {CONFLICT_COLUMNS} FROM {CONFLICT_FROM} WHERE c.workspace_id=?1 ORDER BY c.state='open' DESC,c.recorded_at DESC LIMIT 500")).map_err(err)?;
    let mut rows = stmt
        .query_map([ws], conflict_from_row)
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    with_titles(&conn, &mut rows)?;
    Ok(rows)
}
fn load_conflict(
    conn: &rusqlite::Connection,
    ws: &str,
    conflict_id: &str,
) -> WorkbenchResult<ExchangeConflict> {
    let mut conflict = conn
        .query_row(
            &format!(
                "SELECT {CONFLICT_COLUMNS} FROM {CONFLICT_FROM} WHERE c.id=?1 AND c.workspace_id=?2"
            ),
            params![conflict_id, ws],
            conflict_from_row,
        )
        .optional()
        .map_err(err)?
        .ok_or_else(|| WorkbenchError::invalid("Conflict was not found"))?;
    with_titles(conn, std::slice::from_mut(&mut conflict))?;
    Ok(conflict)
}
/// What taking an imported copy writes over a note or a project record. The
/// sender's decisions stay held back, as on a first import.
pub(super) enum Taken {
    Note {
        body: String,
        state: String,
        origin: String,
        pinned: bool,
    },
    Record(Value),
}

/// The imported copy of `kind` as this store would keep it. Papers, executions,
/// sources and ledger entries are immutable and can only be kept.
pub(super) fn taken(kind: &str, imported: &Value, namespace: &str) -> WorkbenchResult<Taken> {
    match kind {
        "note" => {
            let body = validate_text("Imported note", &text(imported, "body"), 64 * 1024)?;
            let (state, origin) = note_status(imported);
            let pinned = imported["pinned"].as_bool().unwrap_or(false);
            Ok(Taken::Note {
                body,
                state,
                origin,
                pinned,
            })
        }
        kind if RECORD_KINDS.contains(&kind) => {
            if !imported["body"].is_object() {
                return Err(WorkbenchError::invalid(
                    "The imported copy of this record has no content; keep the local version",
                ));
            }
            Ok(Taken::Record(record_body(
                kind,
                &imported["body"],
                namespace,
            )))
        }
        _ => Err(WorkbenchError::invalid(
            "Papers, sources, runs, claims and evidence can't be replaced; keep yours, or import the package into a new project",
        )),
    }
}

/// Writes `taken` over local `id` under a fresh revision; the previous one
/// stays in history. Writes only at the expected revision.
pub(super) fn write_taken(
    tx: &rusqlite::Connection,
    ws: &str,
    id: &str,
    taken: &Taken,
    revision: i64,
) -> WorkbenchResult<bool> {
    let written = match taken {
        Taken::Note {
            body,
            state,
            origin,
            pinned,
        } => tx.execute("UPDATE research_notes SET body=?2, state=?3, origin=?4, pinned=?5, revision=revision+1, updated_at=?6 WHERE id=?1 AND workspace_id=?7 AND revision=?8", params![id, body, state, origin, pinned, now(), ws, revision]),
        Taken::Record(body) => tx.execute("UPDATE project_records SET revision=revision+1, body_json=?2, updated_at=?3 WHERE id=?1 AND workspace_id=?4 AND revision=?5", params![id, body.to_string(), now(), ws, revision]),
    }
    .map_err(err)?;
    Ok(written == 1)
}

/// Resolve a conflict. `keep_local` records the decision; `take_imported`
/// replaces the local project record or note body with the imported one under
/// a fresh revision (the previous body stays in history). Papers, executions,
/// sources and ledger entries are immutable and can only be kept.
pub fn resolve_conflict(
    store: &Store,
    ws: &str,
    conflict_id: &str,
    take_imported: bool,
) -> WorkbenchResult<ExchangeConflict> {
    store.workspace(ws)?;
    let mut conn = store.connection()?;
    let tx = conn
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(err)?;
    let conflict = load_conflict(&tx, ws, conflict_id)?;
    if conflict.state != "open" {
        return Err(WorkbenchError::invalid("This conflict is already resolved"));
    }
    if take_imported {
        let namespace: String = tx
            .query_row(
                "SELECT source_namespace FROM exchange_imports WHERE id=?1",
                [&conflict.import_id],
                |r| r.get(0),
            )
            .map_err(err)?;
        let taken = taken(&conflict.object_kind, &conflict.imported, &namespace)?;
        // The immediate transaction excludes other writers while the exchange
        // reader reconstructs the local object and the guarded update runs.
        let kind = conflict.object_kind.as_str();
        let mut current = local_value(store, ws, kind, &conflict.object_id)?;
        let mut recorded = conflict.local.clone();
        let stale = || {
            WorkbenchError::conflict(
            "The local copy changed after this conflict was recorded. Import the package again to compare it with the current version.",
        )
        };
        let revision = current["revision"].as_i64().ok_or_else(stale)?;
        as_sent(kind, &mut current);
        as_sent(kind, &mut recorded);
        if Some(revision) != recorded["revision"].as_i64()
            || fingerprint(&current) != fingerprint(&recorded)
        {
            return Err(stale());
        }
        if !write_taken(&tx, ws, &conflict.object_id, &taken, revision)? {
            return Err(WorkbenchError::conflict(
                "The local copy changed during resolution. Import the package again.",
            ));
        }
        tx.execute("INSERT INTO exchange_bases(workspace_id,source_namespace,kind,source_id,local_id,value_json) SELECT ?1,i.source_namespace,?2,json_extract(d.value,'$.id'),?3,?4 FROM exchange_imports i,json_each(i.decisions_json) d WHERE i.id=?5 AND json_extract(d.value,'$.kind')=?2 AND COALESCE(json_extract(d.value,'$.newId'),json_extract(d.value,'$.id'))=?3 ON CONFLICT(workspace_id,source_namespace,kind,source_id) DO UPDATE SET value_json=excluded.value_json,local_id=excluded.local_id",params![ws,conflict.object_kind,conflict.object_id,conflict.imported.to_string(),conflict.import_id]).map_err(err)?;
    }
    let changed = tx.execute(
        "UPDATE exchange_conflicts SET state=?2, resolved_at=?3 WHERE id=?1 AND state='open' AND import_id=?4 AND workspace_id=?5",
        params![
            conflict_id,
            if take_imported {
                "took_imported"
            } else {
                "kept_local"
            },
            now(), conflict.import_id, ws
        ],
    )
    .map_err(err)?;
    if changed != 1 {
        return Err(WorkbenchError::conflict(
            "This question changed or was already resolved. Refresh the import conflicts.",
        ));
    }
    let resolved = load_conflict(&tx, ws, conflict_id)?;
    tx.commit().map_err(err)?;
    Ok(resolved)
}
