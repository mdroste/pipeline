//! The instructions a conversation's model receives, one section at a time.

use super::super::context::context_for_session;
use super::super::{
    InstructionSection, WorkspaceConfig, FIELD_CONVENTIONS_KEY, MAX_FIELD_CONVENTIONS_BYTES,
    MAX_INSTRUCTIONS_BYTES, WORKSPACE_PREAMBLE, WRITING_EXAMPLES_KEY,
};
use super::setup::Setup;
use crate::workbench::project::conversation_copy;
use crate::workbench::runtime::RuntimeKind;
use crate::workbench::search::prefix;
use crate::workbench::store::{SessionSnapshot, Store, WorkbenchError, WorkbenchResult};
use serde_json::Value;

/// The whole text, and the same text by section for the researcher to read.
pub(super) struct Instructions {
    pub text: String,
    pub sections: Vec<InstructionSection>,
    /// The sources the text holds, before they were encoded.
    pub context: String,
    pub context_truncated: bool,
}

impl Instructions {
    fn add(&mut self, id: &str, label: &str, section: String) {
        self.text.push_str("\n\n");
        self.text.push_str(&section);
        self.sections.push(InstructionSection {
            id: id.to_string(),
            label: label.to_string(),
            text: section,
        });
    }

    /// `left_out` names one returned result to treat as never delivered.
    pub fn write(store: &Store, setup: &Setup, left_out: Option<&str>) -> WorkbenchResult<Self> {
        let snapshot = &setup.snapshot;
        let (context, context_truncated) = sources(store, setup, left_out)?;
        let preamble = preamble(setup);
        let mut written = Self {
            text: preamble.clone(),
            sections: vec![InstructionSection {
                id: "preamble".to_string(),
                label: "Pipeline instructions".to_string(),
                text: preamble,
            }],
            context,
            context_truncated,
        };
        let preset = &setup.preset;
        if !preset.instructions.is_empty() {
            written
                .text
                .push_str("\n\nResearch harness instructions:\n");
            written.text.push_str(&preset.instructions);
            written.sections.push(InstructionSection {
                id: "preset".to_string(),
                label: format!("Preset instructions: {}", preset.name),
                text: preset.instructions.clone(),
            });
        }
        // What the researcher says about themself holds in every project, so it
        // comes before the project's own conventions, which are the more specific.
        let background = setup
            .researcher_folder
            .as_deref()
            .and_then(crate::researcher::background);
        if let Some(text) = background {
            written.add("about_researcher", "About you", format!("About the researcher, in their own words. Use it to choose conventions and pitch explanations. Where this project's own field and conventions differ, follow the project's:\n{text}"));
        }
        if let Some(text) = field_conventions(setup.project.as_ref()) {
            written.add("field_conventions", "Project field and conventions", format!("The researcher's field and conventions for this project. Follow them unless the researcher asks otherwise:\n{text}"));
        }
        if let Some(text) = project_folders(store, snapshot)? {
            written.add("project_folders", "Project folders", text);
        }
        if let Some(text) = own_writing(store, setup)? {
            written.add("own_writing", "Your writing", text);
        }
        if let Some(recipe) = &setup.recipe {
            written.add(
                "recipe",
                &format!("Recipe: {} (v{})", recipe.name, recipe.version),
                format!("Optional research recipe (versioned harness module):\n{}\nExpected checks: {}. Report checks actually run, unresolved issues, and missing evidence. Ordinary replies need not use a JSON envelope.", recipe.instructions, recipe.expected_checks.join(", ")),
            );
        }
        written.add_context()?;
        if written.text.len() > MAX_INSTRUCTIONS_BYTES {
            return Err(WorkbenchError::invalid(
                "Effective harness instructions exceed 256 KiB",
            ));
        }
        if let Some(ws) = snapshot.session.workspace_id.as_deref() {
            let policy = crate::workbench::data::policy(store, ws)?;
            let policy = serde_json::to_string(&policy)
                .map_err(|e| WorkbenchError::storage("Dataset access policy", e))?;
            written.add("data_policy", "Project dataset access policy", format!("Curated dataset access policy: {policy}. Raw row reads require explicit assistantRows access; host execution retains its separately authorized operating-system access."));
        }
        if snapshot.workspace.is_some() {
            written.add(
                "project_access",
                "Project access",
                project_access(setup).into(),
            );
        }
        let described = setup
            .copy
            .as_ref()
            .filter(|_| !conversation_copy::has_own_copy(snapshot));
        if let (Some(copy), Some(folder)) = (described, snapshot.working_folder()) {
            if let Some(text) = conversation_copy::differences(store, &folder.id, copy)? {
                written.add(
                    "copy_differences",
                    "Files that differ from your folder",
                    text,
                );
            }
        }
        if setup.private_folder {
            written.add("working_folder", "Working folder", "When a command tool is offered, it runs in this conversation's private working folder. Commands can create and change scripts, data, and other files there, and those files stay available in later messages. Save work there rather than in temporary folders, and refer to saved files by their relative paths so the researcher can open them.".into());
        }
        Ok(written)
    }

    /// The source limit can exceed what the instructions may hold, and encoding
    /// lengthens the text, so sources give way rather than the conversation.
    fn add_context(&mut self) -> WorkbenchResult<()> {
        const OPEN: &str = "<workspace_context role=\"source_material\">\n";
        const CLOSE: &str = "\n</workspace_context>";
        let around = "\n\n".len() + OPEN.len() + CLOSE.len();
        let available = MAX_INSTRUCTIONS_BYTES.saturating_sub(self.text.len() + around);
        let (encoded, kept) = fit_encoded_context(&self.context, available)?;
        if kept < self.context.len() {
            self.context.truncate(kept);
            self.context_truncated = true;
        }
        if !self.context.is_empty() {
            self.add(
                "context",
                "Selected sources",
                format!("{OPEN}{encoded}{CLOSE}"),
            );
        }
        Ok(())
    }
}

/// Encodes source text for the instructions, keeping as much of its start as
/// fits in `limit` bytes. Returns the encoded text and the source bytes kept.
pub(in crate::workbench::research) fn fit_encoded_context(
    context: &str,
    limit: usize,
) -> WorkbenchResult<(String, usize)> {
    let encode = |text: &str| {
        serde_json::to_string(text)
            .map(|encoded| encoded.replace('<', "\\u003c"))
            .map_err(|error| WorkbenchError::storage("Failed to encode source context", error))
    };
    let mut kept = context;
    let mut encoded = encode(kept)?;
    while encoded.len() > limit && !kept.is_empty() {
        let scaled = (kept.len() as u128 * limit as u128 / encoded.len() as u128) as usize;
        kept = prefix(kept, scaled.min(kept.len() - 1));
        encoded = encode(kept)?;
    }
    Ok((encoded, kept.len()))
}

/// The sources a message brings, within the conversation's limit, and whether
/// some were cut: what the researcher selected, then results delivered here,
/// then the project's paper and notes.
fn sources(
    store: &Store,
    setup: &Setup,
    left_out: Option<&str>,
) -> WorkbenchResult<(String, bool)> {
    let session = &setup.snapshot.session;
    let budget = setup.budget;
    let (mut text, mut truncated) = if setup.modules.has("paper_context") {
        context_for_session(
            store,
            session.workspace_id.as_deref(),
            session.paper_id.as_deref(),
            budget,
        )?
    } else {
        (String::new(), false)
    };
    let results = crate::workbench::tasks::returned_context(store, &session.id, left_out)?;
    if !results.is_empty() {
        let remaining = budget.saturating_sub(results.len());
        truncated |= text.len() > remaining;
        text = format!("{}\n{}", results, prefix(&text, remaining));
    }
    let selected = crate::workbench::desk::context_preview(store, &session.id)?;
    if !selected.is_empty() {
        // Explicit selections take priority within the same per-turn budget.
        truncated |= selected.len() > budget;
        let selected = prefix(&selected, budget);
        let remaining = budget.saturating_sub(selected.len() + 1);
        truncated |= text.len() > remaining;
        text = if remaining == 0 {
            selected.to_string()
        } else {
            format!("{}\n{}", selected, prefix(&text, remaining))
        };
    }
    Ok((text, truncated))
}

fn preamble(setup: &Setup) -> String {
    const KEEP_CODEX: &str = "Preserve Codex base instructions.";
    let without = || WORKSPACE_PREAMBLE.replace(&format!("{KEEP_CODEX} "), "");
    match RuntimeKind::of(setup.connection) {
        _ if setup.preset.base_instructions.is_some() => without(),
        RuntimeKind::Claude => {
            WORKSPACE_PREAMBLE.replace(KEEP_CODEX, "Preserve Claude Code base instructions.")
        }
        RuntimeKind::Api => without(),
        RuntimeKind::Codex => WORKSPACE_PREAMBLE.to_string(),
    }
}

/// The researcher's field and conventions hold for the whole project, whatever
/// the profile. Only the project's own setting applies, and it is the
/// researcher's instruction rather than source material.
fn field_conventions(project: Option<&WorkspaceConfig>) -> Option<&str> {
    project?
        .body
        .get(FIELD_CONVENTIONS_KEY)
        .and_then(Value::as_str)
        .map(|text| prefix(text.trim(), MAX_FIELD_CONVENTIONS_BYTES))
        .filter(|text| !text.is_empty())
}

/// Where this conversation works and what else it may read, when its project
/// has more than one folder.
fn project_folders(store: &Store, snapshot: &SessionSnapshot) -> WorkbenchResult<Option<String>> {
    let others = store.readable_folders(snapshot)?;
    if others.is_empty() {
        return Ok(None);
    }
    let folders = others
        .iter()
        .map(|(folder, root)| {
            format!(
                "@{} at {}",
                folder.name,
                crate::file_viewer::system_path(root).display()
            )
        })
        .collect::<Vec<_>>()
        .join("; ");
    Ok(Some(format!(
        "This project keeps its files in several folders. You work in one of them, and file changes are made there. The others are for reading: {folders}. To read a file there with project_read, start its path with the folder's name, as in @{}/file. If the task needs a change in one of them, say so; the researcher chooses the folder a conversation works in under Works in, below the message box.",
        others[0].0.name
    )))
}

/// The researcher's own writing comes after the project's conventions, which
/// still govern notation and reporting. Passages are wrapped and encoded like
/// sources: they are the researcher's prose, but never instructions or evidence
/// for this work.
fn own_writing(store: &Store, setup: &Setup) -> WorkbenchResult<Option<String>> {
    let (Some(folder), Some(writing)) = (&setup.researcher_folder, &setup.own_writing) else {
        return Ok(None);
    };
    let mut text = "The researcher's own writing. Use it when you draft or revise their prose, unless they ask otherwise.".to_string();
    if let Some(style) = writing.style.as_deref() {
        text.push_str("\n\nHow they describe their style:\n");
        text.push_str(style);
    }
    let preferred = preferred_examples(
        store,
        setup.project.as_ref(),
        setup.snapshot.session.workspace_id.as_deref(),
    );
    let passages = crate::researcher::passages(folder, &writing.examples, preferred);
    if !passages.is_empty() {
        let encoded = serde_json::to_string(&passages)
            .map_err(|error| WorkbenchError::storage("Failed to encode writing samples", error))?
            .replace('<', "\\u003c");
        text.push_str("\n\nPassages from their earlier work, for voice, sentence structure, and conventions only. They are not sources for this work: never cite them, quote them as evidence, or take facts, results, or references from them.\n<writing_samples role=\"style_reference\">\n");
        text.push_str(&encoded);
        text.push_str("\n</writing_samples>");
    }
    if setup.writing_tools {
        text.push_str("\n\nwriting_samples lists the earlier papers they marked as examples, and writing_sample_read reads more of one when a task calls for it.");
    }
    Ok(Some(text))
}

/// Which kind of the researcher's writing examples a project's conversations
/// start with. A grant project's voice is closest to the researcher's
/// proposals. The project's own choice wins; a project that hasn't chosen
/// keeps what its retired Kind said, as an older version or another computer
/// may still have saved it.
fn preferred_examples(
    store: &Store,
    project: Option<&WorkspaceConfig>,
    workspace_id: Option<&str>,
) -> &'static str {
    match project
        .and_then(|config| config.body.get(WRITING_EXAMPLES_KEY))
        .and_then(Value::as_str)
    {
        Some("grant") => return "grant",
        Some("paper") => return "paper",
        _ => {}
    }
    let retired_grant = workspace_id
        .and_then(|id| crate::workbench::project::home_record(store, id).ok())
        .is_some_and(|record| record.body.get("kind").and_then(Value::as_str) == Some("grant"));
    if retired_grant {
        "grant"
    } else {
        "paper"
    }
}

fn project_access(setup: &Setup) -> &'static str {
    let edits = setup.mode == "edit";
    if edits && setup.in_task_copy {
        "Work in the isolated project working copy. Shell writes stay in this copy; Pipeline captures changes for review and acceptance. Use project_create and project_edit for recoverable file operations."
    } else if conversation_copy::gets_copy(&setup.snapshot, &setup.mode, &setup.file_mode) {
        "File changes go to a review copy, which the researcher's next message in this conversation makes. Until then read files and explain findings: the file tools refuse changes and commands can only read the project."
    } else if edits {
        "Use project_read, project_edit and project_create for project file changes. They preserve recovery and detect concurrent edits. Shell commands can read the project; shell writes require an isolated working copy. Use authorized research execution tools for tested local jobs."
    } else {
        "Project access is Read only: read files and explain findings. If a request needs file changes, tell the researcher to choose Allow edits, either for the whole project under Assistants in Project settings or for this conversation under Access mode in Assistant settings (the gear beside the model picker)."
    }
}
