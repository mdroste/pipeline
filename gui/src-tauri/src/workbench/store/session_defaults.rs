//! What a conversation starts from when its own settings do not say: the access
//! it inherits, and the profile a retired one now means. The store reads these
//! with the conversation, and Research with the rest of its settings.
use super::{WorkbenchError, WorkbenchResult};
use rusqlite::OptionalExtension as _;

/// Built-in profiles that were folded into the current lineup, and the profile
/// each one's conversations and copies now use. The audits they described are
/// recipes, and field conventions belong to the project.
const RETIRED_PRESETS: &[(&str, &str)] = &[
    ("research_assistant", "research"),
    ("econ_research", "research"),
    ("empirical_audit", "research"),
    ("theory_audit", "research"),
    ("literature_review", "research"),
    ("paper_revision", "writing"),
    ("code_review", "data_code"),
];

/// The profile a saved ID now means. Custom profile IDs are generated, so they
/// never collide with a retired built-in ID.
pub(crate) fn current_preset_id(id: String) -> String {
    RETIRED_PRESETS
        .iter()
        .find(|(retired, _)| *retired == id)
        .map_or(id, |(_, current)| (*current).to_string())
}

/// The access mode a conversation has until it, its project, or the app's
/// defaults choose another.
pub(crate) const DEFAULT_MODE: &str = "inspect";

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
