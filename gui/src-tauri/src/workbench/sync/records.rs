//! Deliberate portable-data allowlist. Permissions, jobs, bindings, and credentials
//! are never general-purpose rows in the sync protocol.
use super::blobs::{Exporter, BLOB_PREFIX, REFERENCE_COLUMNS, TREE_PREFIX, WAITING};
use super::protocol::{identifier, value_hash_of_encoded, Entity, Version, ACTIVITY_DATE};
use super::{err, Store, WorkbenchError, WorkbenchResult};
use crate::workbench::release::place_name;
use crate::workbench::research::{legacy_document_type, validate_document_type};
use crate::workbench::store::is_left_out_reference;
use rusqlite::{
    params, params_from_iter,
    types::{Value as SqlValue, ValueRef},
    Connection, OptionalExtension,
};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

pub struct Spec {
    pub kind: &'static str,
    pub columns: &'static [&'static str],
    /// Columns added in sync format 2. Revisions from Pipeline 1.7.0 lack them.
    optional: &'static [&'static str],
    revision: bool,
    updated: bool,
    pub filter: &'static str,
}
pub const SPECS: &[Spec] = &[
    // A project's further folders travel as rows without their location, which
    // each computer chooses for itself.
    Spec { kind:"workspaces", columns:&["id","name","archived_at","created_at"], optional:&["parent_id"], revision:true, updated:true, filter:"" },
    // Unsent drafts remain local: an open composer's autosave must never
    // overwrite a remotely received draft during navigation or teardown.
    Spec { kind:"sessions", columns:&["id","workspace_id","paper_id","title","archived_at","created_at"], optional:&[], revision:true, updated:true, filter:"" },
    Spec { kind:"papers", columns:&["id","workspace_id","title","role","current_revision_id","created_at"], optional:&["document_type","pinned","archived"], revision:true, updated:true, filter:"" },
    Spec { kind:"artifacts", columns:&["id","workspace_id","content_hash","media_kind","size_bytes","origin","storage_reference","created_at"], optional:&[], revision:false, updated:false, filter:"" },
    Spec { kind:"paper_revisions", columns:&["id","paper_id","input_kind","entrypoint","dependency_manifest_json","content_hash","text_reference","compiled_artifact_id","extraction_json","capture_complete","captured_at"], optional:&[], revision:false, updated:false, filter:"" },
    Spec { kind:"research_notes", columns:&["id","workspace_id","paper_id","kind","body","state","origin","pinned","created_at"], optional:&[], revision:true, updated:true, filter:"" },
    Spec { kind:"sources", columns:&["id","workspace_id","title","citation_key","identifiers_json","created_at"], optional:&[], revision:false, updated:true, filter:"" },
    Spec { kind:"source_versions", columns:&["id","source_id","version_label","locator","access_state","acquired_via","accessed_at","content_hash","text_reference","created_at"], optional:&[], revision:false, updated:false, filter:"" },
    Spec { kind:"project_records", columns:&["id","workspace_id","kind","body_json"], optional:&[], revision:true, updated:true, filter:" WHERE kind IN ('home','anchor','task','response','bibliography','literature','theory','direction')" },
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
fn columns(kind: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    match kind {
        "turns" => Some((TURN_COLUMNS, &["second_kind"])),
        "transcript_items" => Some((MESSAGE_COLUMNS, &[])),
        _ => SPECS
            .iter()
            .find(|s| s.kind == kind)
            .map(|s| (s.columns, s.optional)),
    }
}
/// Whether records of this kind keep the date of their last change.
fn dated(kind: &str) -> bool {
    SPECS.iter().any(|spec| spec.kind == kind && spec.updated)
}
/// When an incoming record last changed: its own date, or `sent`, when its
/// revision was written, for one from before format 3. Never later than now,
/// so a computer whose clock runs ahead can't hold its records at the top.
fn activity_date(own: Option<&str>, sent: &str) -> String {
    let now = chrono::Utc::now();
    [own.unwrap_or(""), sent]
        .into_iter()
        .find_map(|date| chrono::DateTime::parse_from_rfc3339(date).ok())
        .map_or(now, |date| date.to_utc().min(now))
        .to_rfc3339()
}
/// A record as a device that knows format 2 reads it: a paper from 1.7.0 gets
/// the type its role implies, and is neither pinned nor archived.
pub fn normalize(kind: &str, value: &Value) -> Value {
    let mut value = value.clone();
    if kind == "workspaces" {
        // Before projects had further folders, every row was a project.
        if let Some(map) = value.as_object_mut() {
            map.entry("parent_id").or_insert(Value::Null);
        }
    }
    if kind == "papers" {
        if let Some(map) = value.as_object_mut() {
            let role = map.get("role").and_then(Value::as_str).unwrap_or("");
            let default = legacy_document_type(role);
            map.entry("document_type").or_insert_with(|| json!(default));
            map.entry("pinned").or_insert_with(|| json!(0));
            map.entry("archived").or_insert_with(|| json!(0));
        }
    }
    value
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
    let (columns, optional) = columns(kind).ok_or_else(|| {
        WorkbenchError::invalid("A sync revision contains an unsupported record type.")
    })?;
    if value.is_null() {
        return Ok(());
    }
    let map = value
        .as_object()
        .ok_or_else(|| WorkbenchError::invalid("Invalid sync record."))?;
    if columns.iter().any(|c| !map.contains_key(*c))
        || map.keys().any(|key| {
            !columns.contains(&key.as_str())
                && !optional.contains(&key.as_str())
                && !(key == ACTIVITY_DATE && dated(kind))
        })
        || map
            .get(ACTIVITY_DATE)
            .is_some_and(|date| date.as_str().is_none_or(|date| date.len() > 64))
        || value["id"].as_str() != Some(id)
    {
        return Err(WorkbenchError::invalid(
            "The sync record has unknown fields or a mismatched identity.",
        ));
    }
    if kind == "turns" {
        if let Some(field) = map.get("second_kind") {
            serde_json::from_value::<crate::workbench::second::SecondKind>(field.clone())
                .map_err(|_| WorkbenchError::invalid("Unknown second model turn kind."))?;
        }
    }
    for column in columns
        .iter()
        .chain(optional)
        .filter(|c| map.contains_key(**c))
    {
        let field = &value[column];
        if column.ends_with("_json") {
            continue;
        }
        if matches!(
            *column,
            "size_bytes" | "pinned" | "archived" | "capture_complete"
        ) {
            if field.as_u64().is_none()
                || (matches!(*column, "pinned" | "archived") && field.as_u64() > Some(1))
            {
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
        if matches!(*column, "text_reference" | "storage_reference") && !field.is_null() {
            let reference = field.as_str().unwrap_or("");
            // A file a research backup left out stays visibly left out everywhere.
            if !reference.starts_with(BLOB_PREFIX)
                && !(*column == "storage_reference" && reference.starts_with(TREE_PREFIX))
                && !is_left_out_reference(reference)
            {
                return Err(WorkbenchError::invalid(
                    "A synced document points outside portable blob storage.",
                ));
            }
        }
        if *column == "document_type" {
            validate_document_type(field.as_str().unwrap_or(""))?;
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
            place_name(p).is_some() || p.split(['/', '\\']).any(|part| part == "..")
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
        .ok_or_else(|| WorkbenchError::invalid("Invalid window layout."))?;
    if map.len() > 1000
        || serde_json::to_vec(value).map_err(err)?.len() > 512 * 1024
        || map.iter().any(|(key, value)| {
            !layout_key(key)
                || key.len() > 300
                || value.as_str().is_none_or(|s| s.len() > 64 * 1024)
        })
    {
        return Err(WorkbenchError::invalid(
            "Window layout contains unsupported settings or exceeds its limit.",
        ));
    }
    Ok(())
}

/// One pass's local records, compared with what was last synced by fingerprint.
pub struct Capture {
    /// Fingerprint of every record this pass read.
    pub hashes: BTreeMap<Entity, String>,
    /// Values of records whose fingerprint differs from the last synced one.
    pub changed: BTreeMap<Entity, Value>,
    /// Records left out of this pass and why. They are neither published nor
    /// overwritten, and never count as deleted.
    pub skipped: BTreeMap<Entity, String>,
    /// Skipped records that never leave this computer, whatever an earlier
    /// version sent. Their revisions in Dropbox are settled, not applied.
    pub local: Vec<Entity>,
    /// Changed records left for the next pass by the per-pass memory limit.
    pub deferred: usize,
    /// Records left for a later pass until their stored files are copied.
    pub waiting: usize,
}
/// Changed values held in memory in one pass. More wait for the next pass,
/// so a large library's first sync takes several passes instead of failing.
const MAX_CHANGED_BYTES: usize = 256 * 1024 * 1024;

fn read_value(row: &rusqlite::Row<'_>, names: &[&str]) -> WorkbenchResult<Value> {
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
        if *name == "second_kind" {
            // The query returns the original local submission identifier.
            // Only its presentation role is portable. Omit the field entirely
            // for ordinary turns so their existing fingerprints do not change.
            if let Some(kind) = field
                .as_str()
                .and_then(|id| id.strip_prefix("second-"))
                .and_then(|tail| tail.split_once('-'))
                .map(|(kind, _)| kind)
                .filter(|kind| matches!(*kind, "opinion" | "independent" | "reply"))
            {
                value.insert((*name).into(), json!(kind));
            }
            continue;
        }
        value.insert((*name).into(), field);
    }
    Ok(Value::Object(value))
}

/// A research discovery's internal conversations, which stay on this computer,
/// and whether an earlier version sent each to the others as an ordinary one.
fn internal_conversations(connection: &Connection) -> WorkbenchResult<HashMap<String, bool>> {
    let mut statement = connection
        .prepare("SELECT r.session_id,EXISTS(SELECT 1 FROM sync_applied a WHERE a.kind='sessions' AND a.entity_id=r.session_id AND json_type(a.value_json)='object' AND json_extract(a.value_json,'$.archived_at') IS NULL) FROM discovery_roles r")
        .map_err(err)?;
    let rows = statement
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err);
    rows
}
/// The task behind a conversation's private edit copy, or behind a file the
/// researcher saved. The copy and the save's undo stay on their computer, so
/// another one could do nothing with it.
fn private_task(kind: &str, value: &Value) -> bool {
    let body = &value["body_json"];
    kind == "project_records"
        && value["kind"] == "task"
        && (body["automatic"] == true || body["origin"].is_string())
}

/// Whether this is a further folder taken out of its project.
pub fn removed_folder(kind: &str, value: &Value) -> bool {
    kind == "workspaces" && value["parent_id"].is_string() && value["archived_at"].is_string()
}

/// The kinds of record that refer to stored files.
pub fn kinds_with_files() -> Vec<&'static str> {
    SPECS
        .iter()
        .filter(|spec| REFERENCE_COLUMNS.iter().any(|c| spec.columns.contains(c)))
        .map(|spec| spec.kind)
        .collect()
}
/// The latest of the delivered revisions that refer to stored files.
pub fn with_files(delivered: &[Version]) -> Vec<usize> {
    let kinds = kinds_with_files();
    let superseded = delivered
        .iter()
        .flat_map(|version| &version.parents)
        .collect::<HashSet<_>>();
    delivered
        .iter()
        .enumerate()
        .filter(|(_, version)| {
            kinds.contains(&version.kind.as_str()) && !superseded.contains(&version.id)
        })
        .map(|(index, _)| index)
        .collect()
}

/// Copies the files an incoming record refers to into private storage, before
/// the pass that applies it: the pass then finds each one checked and
/// remembered. A file that can't be copied yet is reported by the pass.
pub fn import_files(
    store: &Store,
    connection: &Connection,
    root: &Path,
    version: &Version,
) -> WorkbenchResult<()> {
    if version.value.is_null() || same_content(connection, &version.kind, &version.value)?.is_some()
    {
        return Ok(());
    }
    let mut value = version.value.clone();
    let _ = super::blobs::import(store, connection, root, &version.kind, &mut value);
    Ok(())
}

/// Copies the files records keep in their reference columns, before the
/// pass's transaction: each is remembered as it lands, so a pass that fails
/// later keeps them. Capture then finds them remembered, and reports any that
/// couldn't be copied, for its record.
pub fn export_files(exporter: &mut Exporter, connection: &Connection) -> WorkbenchResult<()> {
    // Resume at the first file deferred by the budget. A damaged earlier
    // file still costs its verification bytes on every pass. Rotation gives
    // later files a full budget even across restarts. The position is only
    // an ordering hint: a changed list never skips a record.
    let cursor: i64 = connection
        .query_row(
            "SELECT export_cursor FROM sync_config WHERE singleton=1",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(err)?
        .unwrap_or_default();
    let mut paths = Vec::new();
    for spec in SPECS {
        let (kind, filter) = (spec.kind, spec.filter);
        for column in REFERENCE_COLUMNS {
            if !spec.columns.contains(&column) {
                continue;
            }
            // Read before copying: an open statement would hold every write
            // back until it finished.
            let mut statement = connection
                .prepare(&format!("SELECT {column} FROM {kind}{filter} ORDER BY id"))
                .map_err(err)?;
            let rows = statement
                .query_map([], |r| Ok(r.get::<_, String>(0).ok()))
                .map_err(err)?;
            for row in rows {
                if let Some(path) = row.map_err(err)? {
                    paths.push(path);
                }
            }
        }
    }
    let start = usize::try_from(cursor).unwrap_or_default().min(paths.len());
    let mut deferred = None;
    for index in (start..paths.len()).chain(0..start) {
        if exporter.prefetch_deferred(connection, &paths[index]) && deferred.is_none() {
            deferred = Some(index);
        }
    }
    let next = i64::try_from(deferred.unwrap_or_default()).map_err(err)?;
    if next != cursor {
        connection
            .execute(
                "UPDATE sync_config SET export_cursor=?1 WHERE singleton=1",
                [next],
            )
            .map_err(err)?;
    }
    Ok(())
}

pub fn capture(
    exporter: &mut Exporter,
    connection: &Connection,
    synced: &BTreeMap<Entity, String>,
) -> WorkbenchResult<Capture> {
    let mut capture = Capture {
        hashes: BTreeMap::new(),
        changed: BTreeMap::new(),
        skipped: BTreeMap::new(),
        local: Vec::new(),
        deferred: 0,
        waiting: 0,
    };
    let internal = internal_conversations(connection)?;
    let mut held = 0usize;
    let mut queries = SPECS
        .iter()
        .map(|spec| {
            let names = spec
                .columns
                .iter()
                .chain(spec.optional)
                .copied()
                .chain(spec.updated.then_some(ACTIVITY_DATE))
                .collect::<Vec<_>>();
            (
                spec.kind,
                format!(
                    "SELECT {} FROM {}{} ORDER BY id",
                    names.join(","),
                    spec.kind,
                    spec.filter
                ),
                names,
            )
        })
        .collect::<Vec<_>>();
    let (turns, messages) = super::transcripts::queries(connection)?;
    let mut turn_fields = TURN_COLUMNS.to_vec();
    turn_fields.push("second_kind");
    queries.push(("turns", turns, turn_fields));
    queries.push(("transcript_items", messages, MESSAGE_COLUMNS.to_vec()));
    for (kind, query, names) in queries {
        let mut statement = connection.prepare(&query).map_err(err)?;
        let mut rows = statement.query([]).map_err(err)?;
        while let Some(row) = rows.next().map_err(err)? {
            let id = row.get::<_, String>(0).map_err(err)?;
            let key = (kind.to_string(), id.clone());
            let mut read = read_value(row, &names);
            if let Ok(value) = &mut read {
                let conversation = match kind {
                    "sessions" => Some(id.as_str()),
                    _ => value["session_id"].as_str(),
                };
                let shown = conversation.and_then(|id| internal.get(id)).copied();
                if kind == "sessions" && shown == Some(true) {
                    // Archived once everywhere else, then left alone.
                    value["archived_at"] = value["created_at"].clone();
                } else if shown.is_some() || private_task(kind, value) {
                    capture.skipped.insert(key.clone(), String::new());
                    capture.local.push(key);
                    continue;
                }
            }
            let prepared = read.and_then(|mut value| {
                let date = value.as_object_mut().and_then(|v| v.remove(ACTIVITY_DATE));
                // A source entrypoint is a relative locator, never another computer's path.
                if kind == "paper_revisions" {
                    if let Some(name) = value["entrypoint"].as_str().and_then(place_name) {
                        value["entrypoint"] = json!(name);
                    }
                }
                exporter.export(connection, &mut value)?;
                validate(kind, &id, &value)?;
                // Serialized once, for the size limit, the hash and the budget.
                let encoded = serde_json::to_vec(&value).map_err(err)?;
                if encoded.len() + 4096 > super::protocol::MAX_RECORD_BYTES {
                    return Err(WorkbenchError::invalid(
                        "it is larger than the 8 MiB sync record limit",
                    ));
                }
                if let Some(date) = date.filter(Value::is_string) {
                    value[ACTIVITY_DATE] = date;
                }
                Ok((value, encoded))
            });
            let (value, encoded) = match prepared {
                Ok(prepared) => prepared,
                // Neither published nor overwritten until its files are copied.
                Err(error) if error.code == WAITING => {
                    capture.waiting += 1;
                    capture.skipped.insert(key, String::new());
                    continue;
                }
                Err(error) => {
                    capture.skipped.insert(key, error.message);
                    continue;
                }
            };
            let hash = value_hash_of_encoded(&encoded);
            if synced.get(&key) != Some(&hash) {
                let bytes = encoded.len();
                if held > 0 && held + bytes > MAX_CHANGED_BYTES {
                    capture.deferred += 1;
                    capture.skipped.insert(key, String::new());
                    continue;
                }
                held += bytes;
                capture.changed.insert(key.clone(), value);
            }
            capture.hashes.insert(key, hash);
        }
    }
    Ok(capture)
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
    let id = format!("sync_{}", crate::sha256::hex(session.as_bytes()));
    let now = chrono::Utc::now().to_rfc3339();
    connection.execute("INSERT OR IGNORE INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at,retired_at,retirement_reason) SELECT ?1,?2,'sync-history',?1,COALESCE(MAX(incarnation),0)+1,?3,?3,'synced_history_only' FROM session_bindings WHERE session_id=?2",params![id,session,now]).map_err(err)?;
    Ok(id)
}
/// The local row holding the same content as `value` under another id. Two
/// computers that capture the same bytes give them different random ids, and
/// these kinds allow one row per content.
fn same_content(
    connection: &Connection,
    kind: &str,
    value: &Value,
) -> WorkbenchResult<Option<String>> {
    let id = value["id"].as_str();
    match kind {
        "artifacts" => connection.query_row(
            "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind=?3 AND id<>?4",
            params![value["workspace_id"].as_str(), value["content_hash"].as_str(), value["media_kind"].as_str(), id],
            |r| r.get(0),
        ),
        "paper_revisions" => connection.query_row(
            "SELECT id FROM paper_revisions WHERE paper_id=?1 AND content_hash=?2 AND id<>?3",
            params![value["paper_id"].as_str(), value["content_hash"].as_str(), id],
            |r| r.get(0),
        ),
        _ => return Ok(None),
    }
    .optional()
    .map_err(err)
}
/// The local id for a synced record: its own, or the row that already held
/// its content when it arrived. None when it has not arrived.
fn local_id(connection: &Connection, kind: &str, id: &str) -> WorkbenchResult<Option<String>> {
    let present: bool = connection
        .query_row(
            &format!("SELECT EXISTS(SELECT 1 FROM {kind} WHERE id=?1)"),
            [id],
            |r| r.get(0),
        )
        .map_err(err)?;
    if present {
        return Ok(Some(id.into()));
    }
    let heads: Option<String> = connection
        .query_row(
            "SELECT heads_json FROM sync_applied WHERE kind=?1 AND entity_id=?2",
            params![kind, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    let Some(heads) = heads else { return Ok(None) };
    let heads: Vec<String> = serde_json::from_str(&heads).map_err(err)?;
    match super::history::load(connection, &heads)?
        .into_values()
        .next()
    {
        Some(version) => same_content(connection, kind, &version.value),
        None => Ok(None),
    }
}
/// Applies one incoming record, sent at `sent`. Returns the value this computer
/// now holds for it when that differs from the one received: `Null` for content it already
/// had under another id, or the record with its references pointed there.
pub fn apply(
    store: &Store,
    connection: &Connection,
    root: &Path,
    kind: &str,
    value: &Value,
    sent: &str,
) -> WorkbenchResult<Option<Value>> {
    if kind == "layout" {
        return Ok(None);
    }
    if value.is_null() {
        return Err(WorkbenchError::conflict("Deletion from another computer needs review. Keep the local record or archive the project/conversation locally."));
    }
    // One an earlier version sent stays on the computer whose edit it follows.
    if private_task(kind, value) {
        return Ok(Some(Value::Null));
    }
    // The same content made on both computers stays one row. Its other id is
    // recorded as synced and absent, so it is neither applied nor deleted.
    if same_content(connection, kind, value)?.is_some() {
        return Ok(Some(Value::Null));
    }
    let removed_folder = removed_folder(kind, value);
    if removed_folder {
        let id = value["id"].as_str().unwrap_or("");
        if crate::workbench::project::folders::holds_unfinished_work(connection, id)? {
            return Err(WorkbenchError::conflict("This folder was removed from its project on another computer. Accept or discard the assistant's edits in it, and it will be removed here too."));
        }
    }
    let mut held = None;
    let reference = match kind {
        "paper_revisions" => Some(("compiled_artifact_id", "artifacts")),
        "papers" => Some(("current_revision_id", "paper_revisions")),
        _ => None,
    };
    if let Some((column, target)) = reference {
        if let Some(id) = value[column].as_str() {
            if let Some(local) = local_id(connection, target, id)?.filter(|local| local != id) {
                let mut local_value = value.clone();
                local_value[column] = json!(local);
                held = Some(local_value);
            }
        }
    }
    let mut value = held.clone().unwrap_or_else(|| value.clone());
    super::blobs::import(store, connection, root, kind, &mut value)?;
    let now = chrono::Utc::now().to_rfc3339();
    // A conversation was last active when its newest turn or message was.
    let own_date = [ACTIVITY_DATE, "terminal_at", "created_at"]
        .into_iter()
        .take(if dated(kind) { 1 } else { 3 })
        .find_map(|field| value[field].as_str());
    let active = activity_date(own_date, sent);
    if let Some(spec) = SPECS.iter().find(|s| s.kind == kind) {
        // An optional column a 1.7.0 revision lacks keeps its local value.
        let present = spec
            .columns
            .iter()
            .chain(spec.optional.iter().filter(|c| value.get(**c).is_some()))
            .copied()
            .collect::<Vec<_>>();
        let mut names = present.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let mut values = present
            .iter()
            .map(|c| sql_value(c, &value[c]))
            .collect::<WorkbenchResult<Vec<_>>>()?;
        let mut updates = present
            .iter()
            .skip(1)
            .map(|c| format!("{c}=excluded.{c}"))
            .collect::<Vec<_>>();
        if kind == "papers" && value.get("document_type").is_none() {
            names.push("document_type".into());
            values.push(SqlValue::Text(
                legacy_document_type(value["role"].as_str().unwrap_or("")).into(),
            ));
        }
        if spec.revision {
            names.push("revision".into());
            values.push(SqlValue::Integer(1));
            updates.push(format!("revision={kind}.revision+1"));
        }
        if spec.updated {
            names.push(ACTIVITY_DATE.into());
            values.push(SqlValue::Text(active.clone()));
            updates.push(format!(
                "{ACTIVITY_DATE}=MAX({kind}.{ACTIVITY_DATE},excluded.{ACTIVITY_DATE})"
            ));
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
        if removed_folder {
            crate::workbench::store::detach_folder(connection, value["id"].as_str().unwrap_or(""))?;
        }
        // Use the local revision id after content deduplication. If its
        // contents have yet to arrive, the incoming-apply savepoint rolls
        // the selection and its evidence changes back together.
        if kind == "papers" {
            if let (Some(workspace), Some(paper), Some(selected)) = (
                value["workspace_id"].as_str(),
                value["id"].as_str(),
                value["current_revision_id"].as_str(),
            ) {
                crate::workbench::research::invalidate_superseded_evidence(
                    connection,
                    workspace,
                    paper,
                    selected,
                    &now,
                    "Another paper revision was selected",
                )?;
            }
        }
    } else {
        let session = value["session_id"].as_str().unwrap_or("");
        let exists = |sql: &str, id: Option<&str>| -> WorkbenchResult<bool> {
            connection
                .query_row(sql, [id], |r| r.get::<_, bool>(0))
                .map_err(err)
        };
        if !exists(
            "SELECT EXISTS(SELECT 1 FROM sessions WHERE id=?1)",
            Some(session),
        )? {
            return Err(WorkbenchError::conflict(
                "Waiting for its conversation from Dropbox, or the conversation was deleted on this computer.",
            ));
        }
        if kind == "transcript_items"
            && !value["turn_id"].is_null()
            && !exists(
                "SELECT EXISTS(SELECT 1 FROM turns WHERE id=?1)",
                value["turn_id"].as_str(),
            )?
        {
            return Err(WorkbenchError::conflict(
                "Waiting for its conversation turn from Dropbox.",
            ));
        }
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
            let id = value["id"].as_str().unwrap_or_default();
            let submission = match value["second_kind"].as_str() {
                Some(kind) => format!("second-{kind}-sync-{id}"),
                None if id.starts_with("second-") => format!("sync-{id}"),
                None => id.to_owned(),
            };
            // An earlier receiver saved just the turn ID. Upgrade that copy
            // without changing a live provider's own submission identity.
            connection.execute(
                "INSERT INTO turns(id,binding_id,client_submission_id,state,error_json,created_at,updated_at,terminal_at)
                 VALUES(?1,?2,?8,?3,?4,?5,?6,?7) ON CONFLICT(id) DO UPDATE SET
                 client_submission_id=CASE WHEN turns.binding_id=excluded.binding_id AND turns.client_submission_id=turns.id
                    THEN excluded.client_submission_id ELSE turns.client_submission_id END,
                 state=excluded.state,error_json=excluded.error_json,updated_at=excluded.updated_at,terminal_at=excluded.terminal_at",
                params![id,binding,value["state"].as_str(),sql_value("error_json",&value["error_json"])?,value["created_at"].as_str(),now,value["terminal_at"].as_str(),submission],
            ).map_err(err)?;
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
                "UPDATE sessions SET revision=revision+1,updated_at=MAX(updated_at,?2) WHERE id=?1",
                params![session, active],
            )
            .map_err(err)?;
    }
    connection.execute("INSERT INTO change_log(operation_id,entity_type,entity_id,action,workspace_id,session_id,details_json,created_at) VALUES(?1,?2,?3,'synced',?4,?5,'{}',?6)",params![format!("sync-{}",crate::workbench::store::operation_suffix()?),kind,value["id"].as_str(),value["workspace_id"].as_str(),session,now]).map_err(err)?;
    Ok(held)
}

/// The word for a record of this kind that has no name of its own.
fn noun(kind: &str, value: &Value) -> &'static str {
    match kind {
        "workspaces" => "Project",
        "sessions" => "Conversation",
        "papers" => "Document",
        "artifacts" => "Saved file",
        "paper_revisions" => "Document version",
        "research_notes" => "Note",
        "sources" => "Source",
        "source_versions" => "Source version",
        "turns" => "Response",
        "transcript_items" => "Message",
        "layout" => "Window layout",
        _ => match value["kind"].as_str() {
            Some("home") => "Project settings",
            Some("task") => "Action item",
            Some("anchor") => "Passage",
            Some("response") => "Review response",
            Some("bibliography") => "Bibliography",
            _ => "Project record",
        },
    }
}
/// `title`, and for a project's settings the project they belong to.
pub fn described(
    connection: &Connection,
    kind: &str,
    value: &Value,
    id: &str,
) -> WorkbenchResult<String> {
    if kind == "project_records" && value["kind"] == "home" {
        let project: Option<String> = connection
            .query_row(
                "SELECT name FROM workspaces WHERE id=?1",
                [value["workspace_id"].as_str()],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        if let Some(project) = project {
            return Ok(format!("{} · {project}", noun(kind, value)));
        }
    }
    // A version has no title of its own, and its ID means nothing to a reader.
    if kind == "paper_revisions" {
        let document: Option<String> = connection
            .query_row(
                "SELECT p.title FROM paper_revisions r JOIN papers p ON p.id=r.paper_id WHERE r.id=?1",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(err)?;
        if let Some(document) = document.filter(|title| !title.trim().is_empty()) {
            let document = document.chars().take(120).collect::<String>();
            return Ok(format!("{} · {document}", noun(kind, value)));
        }
    }
    Ok(title(kind, value, id))
}
/// What the researcher knows a record by.
pub fn title(kind: &str, value: &Value, id: &str) -> String {
    let body = &value["body_json"];
    [
        &value["title"],
        &value["name"],
        &value["body"],
        &body["title"],
        &body["objective"],
        &body["selection"]["quote"],
    ]
    .into_iter()
    .find_map(|field| field.as_str().filter(|text| !text.trim().is_empty()))
    .map(|text| text.chars().take(120).collect())
    .unwrap_or_else(|| format!("{} · {id}", noun(kind, value)))
}
