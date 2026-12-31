//! Ordered harness resolution and compatibility fingerprints.
//!
//! `setup` reads a conversation's settings, `instructions` writes the text its
//! model receives, and `access` decides what its tools may do. A turn needs all
//! three. A tool call needs only the first and the last, so it is checked
//! without writing the text again.

mod access;
mod instructions;
mod setup;

pub(crate) use access::{offered, Access, ToolAccess};
#[cfg(test)]
pub(super) use instructions::fit_encoded_context;

use super::{EffectiveHarness, HARNESS_SCHEMA_VERSION};
use crate::connections::ConnectionId;
use crate::workbench::release::check_recipe_inputs;
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use instructions::Instructions;
use serde_json::Value;
use setup::Setup;

pub fn resolve_harness(store: &Store, session_id: &str) -> WorkbenchResult<EffectiveHarness> {
    resolve(store, session_id, None, None, false)
}

/// The harness an automation is held to. A conversation that keeps its edits in
/// a review copy gets one for each turn, so this describes it with its copy
/// whether or not it has one now, and never names which. Accepting the edits,
/// or a turn that makes the next copy, then changes nothing here.
pub(crate) fn resolve_automation_harness(
    store: &Store,
    session_id: &str,
) -> WorkbenchResult<EffectiveHarness> {
    resolve(store, session_id, None, None, true)
}

/// The harness for one turn that sees `overrides` in place of the
/// conversation's saved settings, as the second model's turn does.
pub(crate) fn resolve_harness_as(
    store: &Store,
    session_id: &str,
    overrides: &Value,
) -> WorkbenchResult<EffectiveHarness> {
    resolve(store, session_id, None, Some(overrides), false)
}

/// `resolve_automation_harness`'s fingerprint without one returned result, which
/// separates that delivery's change from any other.
pub fn fingerprint_without_result(
    store: &Store,
    session_id: &str,
    result_id: &str,
) -> WorkbenchResult<String> {
    Ok(resolve(store, session_id, Some(result_id), None, true)?.fingerprint)
}

/// What a conversation's tools may do under its settings now, or under
/// `overrides` in place of the conversation's own. It is what the harness
/// resolved the same way would say, and is refused for the same settings.
pub(crate) fn resolve_access(
    store: &Store,
    session_id: &str,
    overrides: Option<&Value>,
) -> WorkbenchResult<ToolAccess> {
    ToolAccess::of(store, &Setup::read(store, session_id, overrides, false)?)
}

fn resolve(
    store: &Store,
    session_id: &str,
    left_out: Option<&str>,
    overrides: Option<&Value>,
    automation: bool,
) -> WorkbenchResult<EffectiveHarness> {
    let setup = Setup::read(store, session_id, overrides, automation)?;
    let instructions = Instructions::write(store, &setup, left_out)?;
    let ToolAccess {
        access,
        tools,
        files_locked,
    } = ToolAccess::of(store, &setup)?;
    let diagnostics = diagnostics(store, &setup, files_locked)?;
    let mut effective = EffectiveHarness {
        schema_version: HARNESS_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        workspace_id: access.workspace_id,
        preset: setup.preset,
        mode: access.mode,
        file_mode: access.file_mode,
        web_search: access.web_search,
        command_network: access.command_network,
        capabilities: access.capabilities,
        permission_profile: access.permission_profile,
        context_budget_bytes: setup.budget,
        enabled_modules: setup.modules.enabled,
        unavailable_modules: setup.modules.unavailable,
        diagnostics,
        developer_instructions: instructions.text,
        context_preview: instructions.context,
        context_truncated: instructions.context_truncated,
        dynamic_tools: tools,
        fingerprint: String::new(),
        value_sources: Value::Object(setup.sources),
        module_availability: Vec::new(),
        instruction_sections: Vec::new(),
        project_checkpoint_id: None,
        readable_folders: Vec::new(),
    };
    effective.fingerprint = fingerprint(&effective, setup.connection, setup.copy.as_deref())?;
    // Derived views are attached only after hashing so that a harness whose
    // semantic inputs are unchanged keeps the fingerprint recorded on its
    // existing native binding.
    effective.module_availability = setup.modules.availability;
    effective.instruction_sections = instructions.sections;
    effective.readable_folders = store
        .readable_folders(&setup.snapshot)?
        .iter()
        .map(|(_, root)| {
            crate::external_path::system_path(root)
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    effective.project_checkpoint_id = setup.copy;
    Ok(effective)
}

/// What the researcher should know about a setup that works, but not in full.
fn diagnostics(store: &Store, setup: &Setup, files_locked: bool) -> WorkbenchResult<Vec<String>> {
    let mut diagnostics = Vec::new();
    if let Some(recipe) = &setup.recipe {
        let missing = check_recipe_inputs(store, &setup.snapshot.session.id, &recipe.id)?
            .into_iter()
            .filter(|check| !check.available)
            .map(|check| check.detail)
            .collect::<Vec<_>>();
        if !missing.is_empty() {
            diagnostics.push(format!(
                "Guided task '{}' is missing required inputs: {}. You can still chat without it.",
                recipe.name,
                missing.join("; ")
            ));
        }
    }
    let runs_research = |module: &String| module == "research_execution";
    if setup.preset.modules.iter().any(runs_research) && !setup.tested_execution {
        diagnostics.push(
            "Research execution is disabled until an execution profile passes its test action."
                .to_string(),
        );
    }
    if files_locked {
        diagnostics.push("File locks are active. Use project file tools to change unlocked paths. Shell commands have read-only project access.".into());
    }
    Ok(diagnostics)
}

/// Instructions whose labels were renamed, as they read now and as they read
/// before. The fingerprint hashes the old words: a new label must not start a
/// saved conversation over or take back an automation's approval.
const RENAMED_INSTRUCTIONS: (&str, &str) = (
    "set File changes allowed to Yes, either for the whole project under Assistants in Project settings or for this conversation in Assistant settings (the gear beside the model picker).",
    "choose Allow edits, either for the whole project under Assistants in Project settings or for this conversation under Access mode in Assistant settings (the gear beside the model picker).",
);
/// The same, for `diagnostics` and the missing inputs it lists.
const RENAMED_DIAGNOSTICS: [(&str, &str); 3] = [
    ("Guided task '", "Recipe '"),
    (
        "You can still chat without it.",
        "The recipe remains optional and plain conversation is available.",
    ),
    (
        "Run a saved command’s test successfully",
        "Test at least one execution profile successfully",
    ),
];

pub(super) fn instructions_before_renames(text: &str) -> String {
    let (now, before) = RENAMED_INSTRUCTIONS;
    text.replace(now, before)
}

/// Puts the renamed labels of `view` back as they were.
pub(super) fn restore_renamed(view: &mut EffectiveHarness) {
    view.developer_instructions = instructions_before_renames(&view.developer_instructions);
    for line in &mut view.diagnostics {
        for (now, before) in RENAMED_DIAGNOSTICS {
            *line = line.replace(now, before);
        }
    }
}

/// Whether a native thread still fits: a hash of everything it was given.
/// `effective` has none of its derived views yet.
fn fingerprint(
    effective: &EffectiveHarness,
    connection: ConnectionId,
    copy: Option<&str>,
) -> WorkbenchResult<String> {
    // The renamed default is a display change. Preserve existing native bindings
    // by retaining its legacy display metadata in the fingerprint only.
    let mut view = effective.clone();
    if view.preset.id == "plain" && view.preset.built_in {
        view.preset.name = "Plain conversation".into();
        view.preset.description = "No research instructions or automatic context.".into();
    }
    restore_renamed(&mut view);
    let mut body = serde_json::to_vec(&view).map_err(|error| {
        WorkbenchError::storage("Failed to fingerprint effective harness", error)
    })?;
    // API provider changes retire their binding and invalidate pinned automations;
    // retain the subscription fingerprint format for existing conversations.
    if let Some(provider) = connection.api() {
        body.extend_from_slice(provider.runtime().as_bytes());
    }
    // A fresh copy must start a successor native thread with transferred history,
    // even when the file permissions and other instructions have not changed.
    if let Some(copy) = copy {
        body.extend_from_slice(copy.as_bytes());
    }
    Ok(crate::sha256::hex(&body))
}
