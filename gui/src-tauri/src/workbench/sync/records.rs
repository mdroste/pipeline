//! Deliberate portable-data allowlist. Permissions, jobs, bindings, and credentials
//! are never general-purpose rows in the sync protocol.
use super::protocol::{identifier, Entity};
use super::{err, Store, WorkbenchError, WorkbenchResult};
use rusqlite::{
    params, params_from_iter,
    types::{Value as SqlValue, ValueRef},
    Connection,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::Path;

pub struct Spec {
    pub kind: &'static str,
    pub columns: &'static [&'static str],
    revision: bool,
    updated: bool,
    filter: &'static str,
}
pub const SPECS: &[Spec] = &[
    Spec { kind:"workspaces", columns:&["id","name","archived_at","created_at"], revision:true, updated:true, filter:"" },
    // Unsent drafts remain local: an open composer's autosave must never
    // overwrite a remotely received draft during navigation or teardown.
    Spec { kind:"sessions", columns:&["id","workspace_id","paper_id","title","archived_at","created_at"], revision:true, updated:true, filter:"" },
    Spec { kind:"papers", columns:&["id","workspace_id","title","role","current_revision_id","created_at"], revision:false, updated:true, filter:"" },
    Spec { kind:"artifacts", columns:&["id","workspace_id","content_hash","media_kind","size_bytes","origin","storage_reference","created_at"], revision:false, updated:false, filter:"" },
    Spec { kind:"paper_revisions", columns:&["id","paper_id","input_kind","entrypoint","dependency_manifest_json","content_hash","text_reference","compiled_artifact_id","extraction_json","capture_complete","captured_at"], revision:false, updated:false, filter:"" },
    Spec { kind:"research_notes", columns:&["id","workspace_id","paper_id","kind","body","state","origin","pinned","created_at"], revision:true, updated:true, filter:"" },
    Spec { kind:"sources", columns:&["id","workspace_id","title","citation_key","identifiers_json","created_at"], revision:false, updated:true, filter:"" },
    Spec { kind:"source_versions", columns:&["id","source_id","version_label","locator","access_state","acquired_via","accessed_at","content_hash","text_reference","created_at"], revision:false, updated:false, filter:"" },
    Spec { kind:"project_records", columns:&["id","workspace_id","kind","body_json"], revision:true, updated:true, filter:" WHERE kind IN ('home','anchor','task','response','bibliography','literature','theory','direction')" },
];
const TURN_COLUMNS: &[&str] = &[
    "id",
    "session_id",
    "state",
    "error_json",
    "created_at",
    "terminal_at",
];
const MESSAGE_COLUMNS: &[&str] = &[
    "id",
    "session_id",
    "turn_id",
    "item_kind",
    "payload_json",
    "created_at",
];
fn columns(kind: &str) -> Option<&'static [&'static str]> {
    match kind {
        "turns" => Some(TURN_COLUMNS),
        "transcript_items" => Some(MESSAGE_COLUMNS),
        _ => SPECS.iter().find(|s| s.kind == kind).map(|s| s.columns),
    }
}
pub fn rank(kind: &str) -> usize {
    SPECS
        .iter()
        .position(|s| s.kind == kind)
        .unwrap_or(if kind == "turns" { 20 } else { 21 })
}

pub fn validate(kind: &str, id: &str, value: &Value) -> WorkbenchResult<()> {
    if kind == "layout" {
        return validate_layout(value);
    }
    let columns = columns(kind).ok_or_else(|| {
        WorkbenchError::invalid("A sync revision contains an unsupported record type.")
    })?;
    if value.is_null() {
        return Ok(());
    }
    let map = value
        .as_object()
        .ok_or_else(|| WorkbenchError::invalid("Invalid sync record."))?;
    if map.len() != columns.len()
        || columns.iter().any(|c| !map.contains_key(*c))
        || value["id"].as_str() != Some(id)
    {
        return Err(WorkbenchError::invalid(
            "The sync record has unknown fields or a mismatched identity.",
        ));
    }
    for column in columns {
        let field = &value[column];
        if column.ends_with("_json") {
            continue;
        }
        if matches!(*column, "size_bytes" | "pinned" | "capture_complete") {
            if field.as_u64().is_none() {
                return Err(WorkbenchError::invalid(
                    "Invalid numeric field in sync record.",
                ));
            }
        } else if !field.is_null() && !field.is_string() {
            return Err(WorkbenchError::invalid(
                "Invalid text field in sync record.",
            ));
        }
        if (*column == "id" || column.ends_with("_id"))
            && !field.is_null()
            && !identifier(field.as_str().unwrap_or(""))
        {
            return Err(WorkbenchError::invalid(
                "Invalid linked identity in sync record.",
            ));
        }
        if matches!(*column, "text_reference" | "storage_reference")
            && !field.is_null()
            && !field
                .as_str()
                .unwrap_or("")
                .starts_with("workspace://sync-blobs/")
        {
            return Err(WorkbenchError::invalid(
                "A synced document points outside portable blob storage.",
            ));
        }
    }
    if kind == "workspaces"
        && value["name"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty() || s.len() > 300)
    {
        return Err(WorkbenchError::invalid("Invalid synced project name."));
    }
    if kind == "sessions"
        && value["title"]
            .as_str()
            .is_none_or(|s| s.trim().is_empty() || s.len() > 300)
    {
        return Err(WorkbenchError::invalid(
            "Invalid synced conversation title.",
        ));
    }
    if kind == "turns"
        && (value["terminal_at"].is_null()
            || !matches!(
                value["state"].as_str(),
                Some("completed" | "failed" | "interrupted" | "cancelled" | "error")
            ))
    {
        return Err(WorkbenchError::invalid(
            "Active or unsupported conversation turns cannot sync.",
        ));
    }
    if kind == "project_records"
        && !matches!(
            value["kind"].as_str(),
            Some(
                "home"
                    | "anchor"
                    | "task"
                    | "response"
                    | "bibliography"
                    | "literature"
                    | "theory"
                    | "direction"
            )
        )
    {
        return Err(WorkbenchError::invalid(
            "This project record is machine-specific and cannot sync.",
        ));
    }
    if kind == "project_records" && value["kind"] == "home" {
        serde_json::from_value::<crate::workbench::project::ProjectHomeSettings>(
            value["body_json"].clone(),
        )
        .map_err(err)?;
    }
    if kind == "paper_revisions"
        && value["entrypoint"].as_str().is_some_and(|p| {
            Path::new(p).is_absolute()
                || p.contains(":")
                || p.split(['/', '\\']).any(|part| part == "..")
        })
    {
        return Err(WorkbenchError::invalid(
            "A synced document entrypoint must be a relative path.",
        ));
    }
    Ok(())
}
pub fn layout_key(key: &str) -> bool {
    matches!(
        key,
        "pipeline.workspace.workspaceId"
            | "pipeline.workspace.sessionId"
            | "pipeline.ui.workspaceNavRailMode"
            | "pipeline.projects.pinned"
    ) || [
        "pipeline.desk.",
        "pipeline.files.layout.",
        "pipeline.files.explorerWidth.",
        "pipeline.workspace.view.",
        "pipeline.workspace.assistantWidth.",
        "pipeline.workspace.assistantHeight.",
        "pipeline.workspace.assistantDock.",
        "pipeline.workspace.openConversations.",
        "pipeline.workspace.pins.",
    ]
    .iter()
    .any(|prefix| key.starts_with(prefix))
}
pub fn validate_layout(value: &Value) -> WorkbenchResult<()> {
    let map = value
        .as_object()
        .ok_or_else(|| WorkbenchError::invalid("Invalid workspace layout."))?;
    if map.len() > 1000
        || serde_json::to_vec(value).map_err(err)?.len() > 512 * 1024
        || map.iter().any(|(key, value)| {
            !layout_key(key)
                || key.len() > 300
                || value.as_str().is_none_or(|s| s.len() > 64 * 1024)
        })
    {
        return Err(WorkbenchError::invalid(
            "Workspace layout contains unsupported settings or exceeds its limit.",
        ));
    }
    Ok(())
}

fn read_rows(
    connection: &Connection,
    query: &str,
    names: &[&str],
    budget: &mut usize,
) -> WorkbenchResult<Vec<Value>> {
    let mut statement = connection.prepare(query).map_err(err)?;
    let mut rows = statement.query([]).map_err(err)?;
    let mut result = Vec::new();
    while let Some(row) = rows.next().map_err(err)? {
        let mut value = serde_json::Map::new();
        for (i, name) in names.iter().enumerate() {
            let field = match row.get_ref(i).map_err(err)? {
                ValueRef::Null => Value::Null,
                ValueRef::Integer(n) => json!(n),
                ValueRef::Text(bytes) => {
                    let text = std::str::from_utf8(bytes).map_err(err)?;
                    if name.ends_with("_json") {
                        serde_json::from_str(text).map_err(err)?
                    } else {
                        json!(text)
                    }
                }
                _ => {
                    return Err(WorkbenchError::invalid(
                        "Unsupported data in a syncable record.",
                    ))
                }
            };
            value.insert((*name).into(), field);
        }
        let value = Value::Object(value);
        let bytes = serde_json::to_vec(&value).map_err(err)?.len();
        *budget += bytes;
        if bytes > super::protocol::MAX_RECORD_BYTES || *budget > 256 * 1024 * 1024 {
            return Err(WorkbenchError::invalid("Portable research exceeds the per-record or 256 MiB processing limit. Nothing was replaced."));
        }
        result.push(value);
        if result.len() > 50_000 {
            return Err(WorkbenchError::invalid(
                "Too many records for one synchronization pass.",
            ));
        }
    }
    Ok(result)
}
pub fn capture(
    store: &Store,
    connection: &Connection,
    root: &Path,
) -> WorkbenchResult<BTreeMap<Entity, Value>> {
    let mut result = BTreeMap::new();
    let mut budget = 0;
    for spec in SPECS {
        for mut value in read_rows(
            connection,
            &format!(
                "SELECT {} FROM {}{} ORDER BY id",
                spec.columns.join(","),
                spec.kind,
                spec.filter
            ),
            spec.columns,
            &mut budget,
        )? {
            // A source entrypoint is a relative locator, never another computer's path.
            if spec.kind == "paper_revisions" {
                if let Some(path) = value["entrypoint"]
                    .as_str()
                    .filter(|p| Path::new(p).is_absolute() || p.contains(":\\"))
                {
                    value["entrypoint"] =
                        json!(path.rsplit(['/', '\\']).next().unwrap_or("document"));
                }
            }
            super::transport::export_blobs(store, root, &mut value)?;
            let id = value["id"].as_str().unwrap_or("").to_string();
            validate(spec.kind, &id, &value)?;
            result.insert((spec.kind.into(), id), value);
        }
    }
    for (kind, query, names) in [
        ("turns", super::transcripts::turns(), TURN_COLUMNS),
        (
            "transcript_items",
            super::transcripts::messages(),
            MESSAGE_COLUMNS,
        ),
    ] {
        for mut value in read_rows(connection, &query, names, &mut budget)? {
            super::transport::export_blobs(store, root, &mut value)?;
            let id = value["id"].as_str().unwrap_or("").to_string();
            validate(kind, &id, &value)?;
            result.insert((kind.into(), id), value);
        }
    }
    Ok(result)
}

fn sql_value(column: &str, value: &Value) -> WorkbenchResult<SqlValue> {
    if value.is_null() {
        return Ok(SqlValue::Null);
    }
    if column.ends_with("_json") {
        return Ok(SqlValue::Text(value.to_string()));
    }
    if let Some(text) = value.as_str() {
        return Ok(SqlValue::Text(text.into()));
    }
    if let Some(number) = value.as_i64() {
        return Ok(SqlValue::Integer(number));
    }
    Err(WorkbenchError::invalid("Invalid sync field."))
}
fn binding(connection: &Connection, session: &str) -> WorkbenchResult<String> {
    let id = format!("sync_{}", super::protocol::digest(session.as_bytes()));
    let now = chrono::Utc::now().to_rfc3339();
    connection.execute("INSERT OR IGNORE INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at,retired_at,retirement_reason) SELECT ?1,?2,'sync-history',?1,COALESCE(MAX(incarnation),0)+1,?3,?3,'synced_history_only' FROM session_bindings WHERE session_id=?2",params![id,session,now]).map_err(err)?;
    Ok(id)
}
pub fn apply(
    store: &Store,
    connection: &Connection,
    root: &Path,
    kind: &str,
    value: &Value,
) -> WorkbenchResult<()> {
    if kind == "layout" {
        return Ok(());
    }
    if value.is_null() {
        return Err(WorkbenchError::conflict("Deletion from another computer needs review. Keep the local record or archive the project/conversation locally."));
    }
    let mut value = value.clone();
    super::transport::import_blobs(store, root, &mut value)?;
    let now = chrono::Utc::now().to_rfc3339();
    if let Some(spec) = SPECS.iter().find(|s| s.kind == kind) {
        let mut names = spec
            .columns
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let mut values = spec
            .columns
            .iter()
            .map(|c| sql_value(c, &value[c]))
            .collect::<WorkbenchResult<Vec<_>>>()?;
        let mut updates = spec
            .columns
            .iter()
            .skip(1)
            .map(|c| format!("{c}=excluded.{c}"))
            .collect::<Vec<_>>();
        if spec.revision {
            names.push("revision".into());
            values.push(SqlValue::Integer(1));
            updates.push(format!("revision={kind}.revision+1"));
        }
        if spec.updated {
            names.push("updated_at".into());
            values.push(SqlValue::Text(now.clone()));
            updates.push("updated_at=excluded.updated_at".into());
        }
        connection
            .execute(
                &format!(
                    "INSERT INTO {kind} ({}) VALUES ({}) ON CONFLICT(id) DO UPDATE SET {}",
                    names.join(","),
                    vec!["?"; values.len()].join(","),
                    updates.join(",")
                ),
                params_from_iter(values),
            )
            .map_err(err)?;
    } else {
        let session = value["session_id"].as_str().unwrap_or("");
        // A record's durable identity cannot be redirected to another chat.
        let wrong_owner:bool=connection.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {kind} r JOIN session_bindings b ON b.id=r.binding_id WHERE r.id=?1 AND b.session_id<>?2)"),params![value["id"].as_str(),session],|r|r.get(0)).map_err(err)?;
        if wrong_owner {
            return Err(WorkbenchError::invalid("A synced message or turn belongs to a different conversation. The existing record was kept."));
        }
        if kind == "transcript_items" {
            let wrong_turn:bool=connection.query_row("SELECT EXISTS(SELECT 1 FROM turns t JOIN session_bindings b ON b.id=t.binding_id WHERE t.id=?1 AND b.session_id<>?2)",params![value["turn_id"].as_str(),session],|r|r.get(0)).map_err(err)?;
            if wrong_turn {
                return Err(WorkbenchError::invalid(
                    "A synced message refers to another conversation's turn.",
                ));
            }
        }
        let binding = binding(connection, session)?;
        if kind == "turns" {
            connection.execute("INSERT INTO turns(id,binding_id,client_submission_id,state,error_json,created_at,updated_at,terminal_at) VALUES(?1,?2,?1,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET state=excluded.state,error_json=excluded.error_json,updated_at=excluded.updated_at,terminal_at=excluded.terminal_at",params![value["id"].as_str(),binding,value["state"].as_str(),sql_value("error_json",&value["error_json"])?,value["created_at"].as_str(),now,value["terminal_at"].as_str()]).map_err(err)?;
        } else {
            connection.execute("INSERT INTO transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,?2,?3,?1,?4,?5,1,?6,?7) ON CONFLICT(id) DO UPDATE SET turn_id=excluded.turn_id,item_kind=excluded.item_kind,payload_json=excluded.payload_json,is_final=1,updated_at=excluded.updated_at",params![value["id"].as_str(),binding,value["turn_id"].as_str(),value["item_kind"].as_str(),value["payload_json"].to_string(),value["created_at"].as_str(),now]).map_err(err)?;
        }
        super::transcripts::mirror(connection, kind, value["id"].as_str().unwrap_or(""))?;
    }
    let session = if kind == "sessions" {
        value["id"].as_str()
    } else {
        value["session_id"].as_str()
    };
    if let Some(session) = session {
        connection.execute("UPDATE session_bindings SET retired_at=?2,retirement_reason='synced_history_changed' WHERE session_id=?1 AND retired_at IS NULL",params![session,now]).map_err(err)?;
        connection
            .execute(
                "UPDATE sessions SET revision=revision+1,updated_at=?2 WHERE id=?1",
                params![session, now],
            )
            .map_err(err)?;
    }
    connection.execute("INSERT INTO change_log(operation_id,entity_type,entity_id,action,workspace_id,session_id,details_json,created_at) VALUES(?1,?2,?3,'synced',?4,?5,'{}',?6)",params![format!("sync-{}",crate::workbench::store::operation_suffix()?),kind,value["id"].as_str(),value["workspace_id"].as_str(),session,now]).map_err(err)?;
    Ok(())
}

pub fn title(kind: &str, value: &Value, id: &str) -> String {
    value["title"]
        .as_str()
        .or_else(|| value["name"].as_str())
        .or_else(|| value["body"].as_str())
        .or_else(|| value["body_json"]["title"].as_str())
        .map(|s| s.chars().take(120).collect())
        .unwrap_or_else(|| format!("{kind} · {id}"))
}
