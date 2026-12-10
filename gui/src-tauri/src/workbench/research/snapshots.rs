//! Durable per-turn configuration and context snapshots.

use super::harness::{resolve_harness, resolve_harness_as};
use super::{
    hash_bytes, new_id, now, open_connection, EffectiveHarness, PreparedHarness,
    HARNESS_SCHEMA_VERSION,
};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _, TransactionBehavior};
use serde_json::json;

pub fn prepare_turn(store: &Store, session_id: &str) -> WorkbenchResult<PreparedHarness> {
    prepare_turn_as(store, session_id, None)
}

/// `overrides` replaces the conversation's saved settings for this turn only.
pub(crate) fn prepare_turn_as(
    store: &Store,
    session_id: &str,
    overrides: Option<&serde_json::Value>,
) -> WorkbenchResult<PreparedHarness> {
    let effective = match overrides {
        Some(overrides) => resolve_harness_as(store, session_id, overrides)?,
        None => resolve_harness(store, session_id)?,
    };
    let timestamp = now();
    let config_body = stored_config_body(&effective)?;
    let context_hash = (!effective.context_preview.is_empty())
        .then(|| hash_bytes(effective.context_preview.as_bytes()));
    let context_manifest = serde_json::to_string(&json!({"workspaceId":effective.workspace_id,"presetId":effective.preset.id,"fingerprint":effective.fingerprint,"truncated":effective.context_truncated,"bytes":effective.context_preview.len(),"contentHash":context_hash,"selection":crate::workbench::desk::context(store,session_id)?})).map_err(|error| WorkbenchError::storage("Failed to encode context manifest", error))?;
    let body_reference = match &context_hash {
        None => None,
        Some(hash) => {
            let path = store
                .root_path()
                .join("context")
                .join(format!("{hash}.txt"));
            crate::workbench::desk::write_blob_atomic(
                &path,
                effective.context_preview.as_bytes(),
                hash,
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to persist context snapshot", error)
            })?;
            Some(path.to_string_lossy().into_owned())
        }
    };
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start turn snapshot", error))?;
    // Snapshots are immutable, so consecutive turns that saw the same harness
    // and context share the conversation's latest rows instead of copying them.
    let latest_config: Option<(String, String)> = transaction
        .query_row(
            "SELECT id,body_json FROM config_snapshots WHERE session_id=?1 AND schema_version=?2 ORDER BY created_at DESC,rowid DESC LIMIT 1",
            params![session_id, HARNESS_SCHEMA_VERSION],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read configuration snapshot", error))?;
    let config_id = match latest_config {
        Some((id, body)) if body == config_body => id,
        _ => {
            let id = new_id("config")?;
            transaction.execute("INSERT INTO config_snapshots (id, session_id, schema_version, body_json, created_at) VALUES (?1, ?2, ?3, ?4, ?5)", params![id, session_id, HARNESS_SCHEMA_VERSION, config_body, timestamp]).map_err(|error| WorkbenchError::storage("Failed to persist configuration snapshot", error))?;
            id
        }
    };
    let latest_context: Option<(String, String, Option<String>)> = transaction
        .query_row(
            "SELECT id,manifest_json,body_reference FROM context_snapshots WHERE session_id=?1 AND schema_version=?2 ORDER BY created_at DESC,rowid DESC LIMIT 1",
            params![session_id, HARNESS_SCHEMA_VERSION],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read context snapshot", error))?;
    let context_id = match latest_context {
        Some((id, manifest, reference))
            if manifest == context_manifest && reference == body_reference =>
        {
            id
        }
        _ => {
            let id = new_id("context")?;
            transaction.execute("INSERT INTO context_snapshots (id, session_id, schema_version, manifest_json, body_reference, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![id, session_id, HARNESS_SCHEMA_VERSION, context_manifest, body_reference, timestamp]).map_err(|error| WorkbenchError::storage("Failed to persist context manifest", error))?;
            id
        }
    };
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit turn snapshots", error))?;
    Ok(PreparedHarness {
        effective,
        config_snapshot_id: config_id,
        context_snapshot_id: context_id,
    })
}

/// The stored configuration keeps the context once, inside the developer
/// instructions the provider received; the context body itself is kept by
/// hash under `context/`. The preview and the per-section copies repeat it,
/// and nothing reads them back from a snapshot.
pub(super) fn stored_config_body(effective: &EffectiveHarness) -> WorkbenchResult<String> {
    let mut stored = effective.clone();
    stored.context_preview.clear();
    stored.instruction_sections.clear();
    stored.module_availability.clear();
    serde_json::to_string(&stored)
        .map_err(|error| WorkbenchError::storage("Failed to encode effective harness", error))
}
