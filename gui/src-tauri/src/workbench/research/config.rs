//! Workspace configuration inheritance and editable harness presets.

use super::catalog::{builtin_presets, current_modules, current_preset_id};
use super::{
    append_change, harness_modules, json_object, new_id, now, open_connection, validate_id,
    validate_text, BasePromptUpdate, ClonePresetRequest, HarnessCatalog, HarnessPreset,
    InstructionSection, SaveWorkspaceConfigRequest, UpdatePresetRequest, WorkspaceConfig,
    FIELD_CONVENTIONS_KEY, HARNESS_SCHEMA_VERSION, MAX_FIELD_CONVENTIONS_BYTES,
    MAX_INSTRUCTIONS_BYTES, TOOL_CATALOG_VERSION, WORKSPACE_PREAMBLE, WRITING_EXAMPLES_KEY,
};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension as _, TransactionBehavior};
use serde_json::{json, Map, Value};

/// Whether conversations receive the researcher's background note from
/// About you (`crate::researcher`). On unless a project or a conversation
/// turns it off; it inherits like the access settings.
pub(super) const ABOUT_YOU_KEY: &str = "aboutYou";

/// Marks a conversation an automation runs, in its saved settings.
pub(crate) const ROLE_OVERRIDE: &str = "automationRole";

pub(crate) fn marks_role(overrides: &Value) -> bool {
    overrides.get(ROLE_OVERRIDE).and_then(Value::as_bool) == Some(true)
}

/// The access mode a conversation has until it, its project, or the app's
/// defaults choose another.
pub(super) const DEFAULT_MODE: &str = "inspect";

/// The access mode a conversation inherits: its project's, then the app's
/// default, in the order harness resolution merges them. One small read, so
/// opening a conversation can name its access without resolving a harness.
/// `None` when the saved value is not a mode, which resolution also refuses.
pub(crate) fn inherited_mode(
    connection: &rusqlite::Connection,
    workspace_id: Option<&str>,
) -> WorkbenchResult<Option<String>> {
    for scope in workspace_id.into_iter().chain(["global"]) {
        let saved: Option<String> = connection
            .query_row(
                "SELECT CASE WHEN json_valid(body_json) AND json_type(body_json,'$.mode')='text'
                    THEN json_extract(body_json,'$.mode') END
                 FROM workspace_configs WHERE scope_key=?1",
                [scope],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| WorkbenchError::storage("Failed to read assistant access", error))?
            .flatten();
        if let Some(mode) = saved {
            return Ok(matches!(mode.as_str(), "inspect" | "edit").then_some(mode));
        }
    }
    Ok(Some(DEFAULT_MODE.to_string()))
}

fn config_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<WorkspaceConfig> {
    let body: String = row.get(3)?;
    Ok(WorkspaceConfig {
        scope_key: row.get(0)?,
        workspace_id: row.get(1)?,
        schema_version: row.get(2)?,
        body: serde_json::from_str(&body).unwrap_or(Value::Null),
        revision: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

pub fn load_config(store: &Store, workspace_id: Option<&str>) -> WorkbenchResult<WorkspaceConfig> {
    let scope = workspace_id.unwrap_or("global");
    if let Some(id) = workspace_id {
        validate_id("workspace id", id)?;
    }
    let connection = open_connection(store)?;
    let found = connection.query_row("SELECT scope_key, workspace_id, schema_version, body_json, revision, updated_at FROM workspace_configs WHERE scope_key = ?1", [scope], config_from_row).optional().map_err(|error| WorkbenchError::storage("Failed to read Workspace configuration", error))?;
    Ok(found.unwrap_or_else(|| WorkspaceConfig {
        scope_key: scope.to_string(),
        workspace_id: workspace_id.map(str::to_string),
        schema_version: HARNESS_SCHEMA_VERSION,
        body: json!({}),
        revision: 0,
        updated_at: now(),
    }))
}

pub fn save_config(
    store: &Store,
    request: SaveWorkspaceConfigRequest,
) -> WorkbenchResult<WorkspaceConfig> {
    let scope = request
        .workspace_id
        .as_deref()
        .unwrap_or("global")
        .to_string();
    if let Some(id) = request.workspace_id.as_deref() {
        validate_id("workspace id", id)?;
    }
    let (body, encoded) = json_object("Workspace configuration", request.body, 256 * 1024)?;
    crate::workbench::capabilities::ConversationCapabilities::resolve(
        body.as_object().unwrap(),
        false,
    )?;
    if !matches!(
        body.get(ABOUT_YOU_KEY),
        None | Some(Value::Null | Value::Bool(_))
    ) {
        return Err(WorkbenchError::invalid("Using About you must be on or off"));
    }
    match body.get(FIELD_CONVENTIONS_KEY) {
        None | Some(Value::Null) => {}
        Some(_) if request.workspace_id.is_none() => {
            return Err(WorkbenchError::invalid(
                "Field and conventions are set in each project's settings",
            ))
        }
        Some(Value::String(text))
            if text.len() <= MAX_FIELD_CONVENTIONS_BYTES && !text.contains('\0') => {}
        Some(_) => {
            return Err(WorkbenchError::invalid(
                "Field and conventions must be text of at most 4 KiB",
            ))
        }
    }
    match body.get(WRITING_EXAMPLES_KEY) {
        None | Some(Value::Null) => {}
        Some(_) if request.workspace_id.is_none() => {
            return Err(WorkbenchError::invalid(
                "Which writing examples come first is set in each project's settings",
            ))
        }
        Some(Value::String(kind)) if kind == "paper" || kind == "grant" => {}
        Some(_) => {
            return Err(WorkbenchError::invalid(
                "Start with papers or with grant proposals",
            ))
        }
    }
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start configuration update", error))?;
    let current: Option<i64> = transaction
        .query_row(
            "SELECT revision FROM workspace_configs WHERE scope_key = ?1",
            [&scope],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read configuration revision", error))?;
    if request.expected_revision.unwrap_or(current.unwrap_or(0)) != current.unwrap_or(0) {
        return Err(WorkbenchError::invalid(
            "Workspace configuration changed; refresh before saving",
        ));
    }
    let revision = current.unwrap_or(0) + 1;
    let timestamp = now();
    transaction.execute("INSERT INTO workspace_configs (scope_key, workspace_id, schema_version, body_json, revision, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT(scope_key) DO UPDATE SET body_json = excluded.body_json, schema_version = excluded.schema_version, revision = excluded.revision, updated_at = excluded.updated_at", params![scope, request.workspace_id, HARNESS_SCHEMA_VERSION, encoded, revision, timestamp]).map_err(|error| WorkbenchError::storage("Failed to save Workspace configuration", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "workspace_config",
        &scope,
        (request.workspace_id.as_deref(), None),
        "updated",
        &json!({"revision":revision}),
    )?;
    transaction.commit().map_err(|error| {
        WorkbenchError::storage("Failed to commit Workspace configuration", error)
    })?;
    load_config(store, request.workspace_id.as_deref())
}

fn custom_presets(
    store: &Store,
    workspace_id: Option<&str>,
) -> WorkbenchResult<Vec<HarnessPreset>> {
    let connection = open_connection(store)?;
    let mut statement = connection.prepare("SELECT id, workspace_id, name, description, instructions, modules_json, source_preset_id, revision, base_instructions FROM presets WHERE archived_at IS NULL AND (workspace_id IS NULL OR workspace_id = ?1) ORDER BY name, id").map_err(|error| WorkbenchError::storage("Failed to prepare preset listing", error))?;
    let rows = statement
        .query_map([workspace_id], |row| {
            let modules: String = row.get(5)?;
            Ok(HarnessPreset {
                id: row.get(0)?,
                workspace_id: row.get(1)?,
                name: row.get(2)?,
                description: row.get(3)?,
                instructions: row.get(4)?,
                modules: current_modules(serde_json::from_str(&modules).unwrap_or_default()),
                built_in: false,
                source_preset_id: row.get::<_, Option<String>>(6)?.map(current_preset_id),
                revision: row.get(7)?,
                base_instructions: row.get(8)?,
            })
        })
        .map_err(|error| WorkbenchError::storage("Failed to list presets", error))?;
    rows.collect::<Result<Vec<_>, _>>()
        .map_err(|error| WorkbenchError::storage("Failed to decode presets", error))
}

pub fn harness_catalog(
    store: &Store,
    workspace_id: Option<&str>,
) -> WorkbenchResult<HarnessCatalog> {
    let mut presets = builtin_presets();
    let copy_modules = presets
        .iter()
        .map(|preset| (preset.id.clone(), modules_for_copy(preset)))
        .filter(|(id, modules)| {
            presets
                .iter()
                .any(|preset| &preset.id == id && &preset.modules != modules)
        })
        .collect();
    presets.extend(custom_presets(store, workspace_id)?);
    Ok(HarnessCatalog {
        schema_version: HARNESS_SCHEMA_VERSION,
        tool_catalog_version: TOOL_CATALOG_VERSION,
        modules: harness_modules(),
        presets,
        copy_modules,
        prompt_layers: vec![InstructionSection {
            id: "preamble".into(),
            label: "Pipeline Workspace instructions".into(),
            text: WORKSPACE_PREAMBLE.into(),
        }],
    })
}

pub(super) fn find_preset(
    store: &Store,
    workspace_id: Option<&str>,
    id: &str,
) -> WorkbenchResult<HarnessPreset> {
    let id = current_preset_id(id.to_string());
    harness_catalog(store, workspace_id)?
        .presets
        .into_iter()
        .find(|preset| {
            preset.id == id
                && (preset.built_in
                    || preset.workspace_id.as_deref() == workspace_id
                    || preset.workspace_id.is_none())
        })
        .ok_or_else(|| WorkbenchError::invalid("Harness preset is unavailable in this workspace"))
}

/// The built-in Writing profile uses Your writing without listing it, so a copy
/// lists it to keep working the same way.
fn modules_for_copy(source: &HarnessPreset) -> Vec<String> {
    let own_writing = super::catalog::OWN_WRITING;
    let mut modules = source.modules.clone();
    if source.built_in && source.id == "writing" && !modules.iter().any(|m| m == own_writing) {
        modules.push(own_writing.to_string());
    }
    modules
}

pub fn clone_preset(store: &Store, request: ClonePresetRequest) -> WorkbenchResult<HarnessPreset> {
    let source = find_preset(
        store,
        request
            .source_workspace_id
            .as_deref()
            .or(request.workspace_id.as_deref()),
        &request.source_preset_id,
    )?;
    let name = validate_text("Preset name", &request.name, 300)?;
    let id = new_id("preset")?;
    let timestamp = now();
    let modules = serde_json::to_string(&modules_for_copy(&source))
        .map_err(|error| WorkbenchError::storage("Failed to encode preset modules", error))?;
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start preset clone", error))?;
    transaction.execute("INSERT INTO presets (id, workspace_id, name, description, instructions, modules_json, source_preset_id, revision, created_at, updated_at, base_instructions) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?8, ?9)", params![id, request.workspace_id, name, source.description, source.instructions, modules, source.id, timestamp, source.base_instructions]).map_err(|error| WorkbenchError::storage("Failed to clone preset", error))?;
    append_change(
        &transaction,
        &request.operation_id,
        "preset",
        &id,
        (request.workspace_id.as_deref(), None),
        "created",
        &json!({"sourcePresetId":source.id}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit preset clone", error))?;
    find_preset(store, request.workspace_id.as_deref(), &id)
}

pub fn update_preset(
    store: &Store,
    request: UpdatePresetRequest,
) -> WorkbenchResult<HarnessPreset> {
    validate_id("preset id", &request.preset_id)?;
    let name = validate_text("Preset name", &request.name, 300)?;
    let description = request.description.trim();
    if description.len() > 2_000 || description.contains('\0') {
        return Err(WorkbenchError::invalid(
            "Profile description must be at most 2000 bytes and contain no NUL characters",
        ));
    }
    if request.instructions.len() > MAX_INSTRUCTIONS_BYTES || request.instructions.contains('\0') {
        return Err(WorkbenchError::invalid(
            "Profile instructions must be at most 256 KiB and contain no NUL characters",
        ));
    }
    if let Some(BasePromptUpdate::Replace { text }) = &request.base_prompt {
        if text.trim().is_empty() || text.len() > MAX_INSTRUCTIONS_BYTES || text.contains('\0') {
            return Err(WorkbenchError::invalid(
                "Replacement base prompt must contain 1 to 256 KiB and no NUL characters",
            ));
        }
    }
    let known = harness_modules()
        .into_iter()
        .map(|module| module.id)
        .collect::<std::collections::HashSet<_>>();
    if request.modules.len() > 32
        || request
            .modules
            .iter()
            .any(|id| !known.contains(id.as_str()))
    {
        return Err(WorkbenchError::invalid(
            "Preset contains an unknown or excessive module list",
        ));
    }
    let modules = serde_json::to_string(&request.modules)
        .map_err(|error| WorkbenchError::storage("Failed to encode preset modules", error))?;
    let mut connection = open_connection(store)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|error| WorkbenchError::storage("Failed to start preset update", error))?;
    let workspace_id: Option<String> = transaction.query_row("SELECT workspace_id FROM presets WHERE id = ?1 AND revision = ?2 AND archived_at IS NULL", params![request.preset_id, request.expected_revision], |row| row.get(0)).optional().map_err(|error| WorkbenchError::storage("Failed to inspect preset", error))?.ok_or_else(|| WorkbenchError::invalid("Editable preset was not found at the expected revision"))?;
    let timestamp = now();
    transaction.execute("UPDATE presets SET name = ?2, description = ?3, instructions = ?4, modules_json = ?5, revision = revision + 1, updated_at = ?6 WHERE id = ?1", params![request.preset_id, name, description, request.instructions, modules, timestamp]).map_err(|error| WorkbenchError::storage("Failed to update preset", error))?;
    if let Some(change) = request.base_prompt {
        let text = match change {
            BasePromptUpdate::CodexDefault => None,
            BasePromptUpdate::Replace { text } => Some(text),
        };
        transaction
            .execute(
                "UPDATE presets SET base_instructions = ?2 WHERE id = ?1",
                params![request.preset_id, text],
            )
            .map_err(|error| WorkbenchError::storage("Failed to update base prompt", error))?;
    }
    append_change(
        &transaction,
        &request.operation_id,
        "preset",
        &request.preset_id,
        (workspace_id.as_deref(), None),
        "updated",
        &json!({"revision":request.expected_revision + 1}),
    )?;
    transaction
        .commit()
        .map_err(|error| WorkbenchError::storage("Failed to commit preset update", error))?;
    find_preset(store, workspace_id.as_deref(), &request.preset_id)
}

pub(super) fn merge_config(
    target: &mut Map<String, Value>,
    source: &Value,
    source_name: &str,
    sources: &mut Map<String, Value>,
) {
    if let Some(object) = source.as_object() {
        for (key, value) in object {
            // Retired browser preferences remain readable in old settings and
            // archives, but never affect access, inheritance or fingerprints.
            // The project's field and conventions, and which writing examples
            // come first, are set only by the project, so harness resolution
            // reads them directly. Only the instructions they produce count
            // toward a fingerprint.
            // The second model and the draft's address do not change the
            // primary assistant's instructions or restart its native thread.
            if key != "browser"
                && key != crate::workbench::second::SETTING
                && key != "draftRecipient"
                && key != FIELD_CONVENTIONS_KEY
                && key != WRITING_EXAMPLES_KEY
                && !value.is_null()
            {
                target.insert(key.clone(), value.clone());
                sources.insert(key.clone(), Value::String(source_name.to_string()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retired_browser_settings_are_ignored_at_every_scope() {
        let mut target = Map::new();
        let mut sources = Map::new();
        for scope in ["global", "workspace", "conversation"] {
            merge_config(
                &mut target,
                &json!({"browser":true,"webSearch":true}),
                scope,
                &mut sources,
            );
            assert_eq!(
                target,
                json!({"webSearch":true}).as_object().unwrap().clone()
            );
            assert_eq!(
                sources,
                json!({"webSearch":scope}).as_object().unwrap().clone()
            );
        }
    }
}
