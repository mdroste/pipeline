//! What a conversation's settings come to, before any text is written from them.

use super::super::catalog::OWN_WRITING;
use super::super::config::{find_preset, load_config, marks_role, merge_config, ABOUT_YOU_KEY};
use super::super::{
    harness_modules, open_connection, validate_id, HarnessModule, HarnessPreset,
    ModuleAvailability, WorkspaceConfig, DEFAULT_CONTEXT_BYTES, MAX_CONTEXT_BYTES,
};
use crate::connections::ConnectionId;
use crate::researcher::Writing;
use crate::workbench::project::conversation_copy;
use crate::workbench::release::{find_recipe, ResearchRecipe};
use crate::workbench::runtime_kind::chosen_connection;
use crate::workbench::store::session_defaults::DEFAULT_MODE;
use crate::workbench::store::{SessionSnapshot, Store, WorkbenchError, WorkbenchResult};
use serde_json::{json, Map, Value};
use std::path::PathBuf;

pub(super) struct Setup {
    pub snapshot: SessionSnapshot,
    /// The project's own settings.
    pub project: Option<WorkspaceConfig>,
    pub values: Map<String, Value>,
    /// Where each value came from.
    pub sources: Map<String, Value>,
    pub preset: HarnessPreset,
    pub mode: String,
    pub file_mode: String,
    pub budget: usize,
    pub connection: ConnectionId,
    /// The working copy its tools act in.
    pub copy: Option<String>,
    pub in_task_copy: bool,
    pub private_folder: bool,
    pub tested_execution: bool,
    pub modules: Modules,
    /// About you, unless the project or conversation leaves it out.
    pub researcher_folder: Option<PathBuf>,
    pub own_writing: Option<Writing>,
    pub writing_tools: bool,
    pub recipe: Option<ResearchRecipe>,
}

impl Setup {
    /// `overrides` stands in for the conversation's saved settings. For an
    /// `automation`, the review copy is left unnamed.
    pub fn read(
        store: &Store,
        session_id: &str,
        overrides: Option<&Value>,
        automation: bool,
    ) -> WorkbenchResult<Self> {
        validate_id("session id", session_id)?;
        let mut snapshot = store.session_snapshot(session_id)?;
        if let Some(overrides) = overrides {
            snapshot.session.overrides = overrides.clone();
        }
        if automation {
            conversation_copy::without_copy(&mut snapshot.session.overrides, None);
        }
        let global = load_config(store, None)?;
        let project = match snapshot.workspace.as_ref() {
            Some(value) => Some(load_config(store, Some(&value.id))?),
            None => None,
        };
        let (values, sources) = layered(&global, project.as_ref(), &snapshot.session.overrides);
        let preset_id = snapshot.session.preset_id.as_deref().unwrap_or("plain");
        let preset = find_preset(store, snapshot.session.workspace_id.as_deref(), preset_id)?;
        let mode = text(&values, "mode", DEFAULT_MODE);
        if !matches!(&*mode, "inspect" | "edit") {
            return Err(WorkbenchError::invalid(
                "Workspace mode must be inspect or edit",
            ));
        }
        let file_mode = text(&values, "fileMode", "review");
        if !matches!(&*file_mode, "review" | "direct") {
            return Err(WorkbenchError::invalid(
                "File changes must use Review copy or Direct edits",
            ));
        }
        let budget = values
            .get("contextBudgetBytes")
            .and_then(Value::as_u64)
            .unwrap_or(DEFAULT_CONTEXT_BYTES as u64) as usize;
        if !(4_096..=MAX_CONTEXT_BYTES).contains(&budget) {
            return Err(WorkbenchError::invalid(
                "Context budget must be between 4 KiB and 512 KiB",
            ));
        }
        let tested_execution = match snapshot.session.workspace_id.as_deref() {
            Some(workspace_id) => has_tested_execution_profile(store, workspace_id)?,
            None => false,
        };
        let copy = conversation_copy::live_copy(store, &snapshot)?;
        let in_task_copy = crate::workbench::store::discovery_roles::is_role(store, session_id)?
            || copy.is_some()
            || (automation && conversation_copy::gets_copy(&snapshot, &mode, &file_mode));
        // Everything else runs in a project. This folder holds nothing of the
        // researcher's, so its writes do not depend on the project access mode.
        let private_folder = !in_task_copy
            && snapshot
                .workspace
                .as_ref()
                .is_none_or(|workspace| workspace.root.is_none());
        // About you is the researcher's own, in every project, so a project or a
        // conversation can leave all of it out. Its files are read each time:
        // another computer may have changed them.
        let about_you = values
            .get(ABOUT_YOU_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let researcher_folder = about_you
            .then(|| crate::researcher::folder_beside(store.root_path()))
            .flatten();
        let place = Place {
            has_workspace: snapshot.workspace.is_some(),
            edits: mode == "edit",
            tested_execution,
            in_task_copy,
            // A research automation's checks run through its coordinator, only
            // as approved, so its roles never gain the run tool, whatever
            // passes a test.
            automation_role: marks_role(&snapshot.session.overrides),
            about_you,
        };
        let mut modules =
            Modules::choose(&preset.modules, snapshot.session.paper_id.is_some(), &place)?;
        // The built-in Writing profile uses the researcher's own writing whenever
        // there is some, so a researcher who has added none sees no change. Other
        // profiles choose it under Tools & context.
        let builtin_writing = preset.built_in && preset.id == "writing";
        let own_writing = researcher_folder
            .as_deref()
            .filter(|_| builtin_writing || preset.modules.iter().any(|m| m == OWN_WRITING))
            .map(crate::researcher::writing)
            .filter(|writing| !writing.is_empty());
        if builtin_writing && own_writing.is_some() && !modules.has(OWN_WRITING) {
            modules.enabled.push(OWN_WRITING.to_string());
        }
        let own_writing = own_writing.filter(|_| modules.has(OWN_WRITING));
        let connection = chosen_connection(&snapshot.session.overrides)?;
        // A local server may reject function calling, so it gets the passages
        // without the tools to read further.
        let writing_tools = own_writing
            .as_ref()
            .is_some_and(|writing| !writing.examples.is_empty())
            && connection != ConnectionId::Local;
        let recipe = snapshot
            .session
            .overrides
            .get("recipeId")
            .and_then(Value::as_str)
            .map(|id| find_recipe(store, snapshot.session.workspace_id.as_deref(), id))
            .transpose()?;
        Ok(Self {
            snapshot,
            project,
            values,
            sources,
            preset,
            mode,
            file_mode,
            budget,
            connection,
            copy,
            in_task_copy,
            private_folder,
            tested_execution,
            modules,
            researcher_folder,
            own_writing,
            writing_tools,
            recipe,
        })
    }

    pub fn is_on(&self, key: &str) -> bool {
        self.values
            .get(key)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
}

/// The app's defaults, then the researcher's settings for every conversation,
/// for the project, and for this conversation.
fn layered(
    global: &WorkspaceConfig,
    project: Option<&WorkspaceConfig>,
    overrides: &Value,
) -> (Map<String, Value>, Map<String, Value>) {
    let mut values = Map::new();
    let mut sources = Map::new();
    for (key, value) in [
        ("mode", json!(DEFAULT_MODE)),
        ("fileMode", json!("review")),
        ("webSearch", json!(false)),
        ("commandNetwork", json!(false)),
        ("commandDomains", json!("")),
        ("contextBudgetBytes", json!(DEFAULT_CONTEXT_BYTES)),
    ] {
        values.insert(key.to_string(), value);
        sources.insert(key.to_string(), json!("builtIn"));
    }
    merge_config(&mut values, &global.body, "global", &mut sources);
    if let Some(config) = project {
        merge_config(&mut values, &config.body, "workspace", &mut sources);
    }
    merge_config(&mut values, overrides, "conversation", &mut sources);
    (values, sources)
}

fn text(values: &Map<String, Value>, key: &str, default: &str) -> String {
    values
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or(default)
        .to_string()
}

fn has_tested_execution_profile(store: &Store, workspace_id: &str) -> WorkbenchResult<bool> {
    open_connection(store)?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM execution_profiles WHERE workspace_id = ?1 AND test_status = 'passed')",
            [workspace_id],
            |row| row.get(0),
        )
        .map_err(|error| WorkbenchError::storage("Failed to inspect execution capabilities", error))
}

/// Which of the catalog's modules a conversation has.
pub(super) struct Modules {
    pub availability: Vec<ModuleAvailability>,
    pub enabled: Vec<String>,
    /// The profile lists these, but they can't run here.
    pub unavailable: Vec<String>,
}

/// What decides whether a module can run in a conversation.
struct Place {
    has_workspace: bool,
    edits: bool,
    tested_execution: bool,
    in_task_copy: bool,
    automation_role: bool,
    about_you: bool,
}

impl Modules {
    fn choose(listed: &[String], attached_paper: bool, place: &Place) -> WorkbenchResult<Self> {
        let catalog = harness_modules();
        let availability = catalog
            .iter()
            .map(|spec| {
                let reasons = unavailability_reasons(spec, place);
                ModuleAvailability {
                    id: spec.id.to_string(),
                    available: reasons.is_empty(),
                    reasons,
                }
            })
            .collect::<Vec<_>>();
        let mut enabled = Vec::new();
        let mut unavailable = Vec::new();
        for module in listed {
            let Some(found) = availability.iter().find(|spec| spec.id == *module) else {
                return Err(WorkbenchError::invalid(
                    "Preset references an unavailable module",
                ));
            };
            if found.available {
                enabled.push(module.clone());
            } else {
                unavailable.push(module.clone());
            }
        }
        // Reading the project's papers follows the conversation, not the profile:
        // automatic modules are on wherever they can run, and an attached paper
        // brings its context. Neither is reported missing when it cannot run.
        for (spec, found) in catalog.iter().zip(&availability) {
            let implied = spec.automatic || (spec.id == "paper_context" && attached_paper);
            if implied && found.available && !enabled.iter().any(|module| module == spec.id) {
                enabled.push(spec.id.to_string());
            }
        }
        Ok(Self {
            availability,
            enabled,
            unavailable,
        })
    }

    pub fn has(&self, id: &str) -> bool {
        self.enabled.iter().any(|module| module == id)
    }
}

/// Why a catalog module cannot run in the current session, in user-facing
/// terms. An empty list means the module is available.
fn unavailability_reasons(spec: &HarnessModule, place: &Place) -> Vec<String> {
    let mut reasons = Vec::new();
    if spec.id == OWN_WRITING && !place.about_you {
        reasons.push("About you is turned off for this project or conversation.".to_string());
    }
    if spec.requires_workspace && !place.has_workspace {
        reasons
            .push("Available only inside a Workspace; this conversation is unfiled.".to_string());
    }
    if spec.capability == "execute" {
        if !place.edits {
            reasons.push("Needs File changes allowed.".to_string());
        }
        if !place.tested_execution {
            reasons.push("Needs a saved command that has passed its test.".to_string());
        }
        if place.in_task_copy {
            reasons
                .push("Unavailable while this conversation works in an edit’s copy.".to_string());
        }
        if place.automation_role {
            reasons.push(
                "Unavailable in a research automation, which runs only the checks you approved."
                    .to_string(),
            );
        }
    }
    reasons
}
