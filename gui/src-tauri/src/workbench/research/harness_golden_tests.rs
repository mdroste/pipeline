//! The whole resolved setup, its stored copy and its fingerprint, over a grid
//! of projects, profiles, settings and connections. `fixtures/harness_golden.txt`
//! holds one digest for each project and profile, which covers every setting
//! and connection tried on it.
//!
//! A saved fingerprint decides whether a conversation keeps its thread and an
//! automation its approval, so a digest changes only with a deliberate change
//! to what a conversation is given. To see what moved, set
//! `PIPELINE_HARNESS_GOLDEN` to an empty folder and run this on both versions.
//! Each then writes its cases there in full, with every connection under every
//! setting, instead of comparing digests.
//!
//! One platform is enough. Only the command tool and the spelling of paths
//! differ on another.

use super::harness::{instructions_before_renames, restore_renamed};
use super::*;
use crate::researcher::{add_sample, folder_beside, save_note, update_sample, Note, SampleUpdate};
use crate::workbench::desk::{save_context, ContextItem, ResearchObjectRef};
use crate::workbench::project::{agent_locks, conversation_copy};
use crate::workbench::runtime_kind::chosen_connection;
use crate::workbench::store::{
    AddFolderRequest, CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest,
};
use rusqlite::OptionalExtension;
use serde_json::json;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

const CONNECTIONS: [&str; 7] = [
    "codex",
    "claude",
    "claude-code-api",
    "openai-api",
    "anthropic-api",
    "google-api",
    "local",
];

const PROFILES: [&str; 8] = [
    "plain",
    "research",
    "writing",
    "data_code",
    "econ_research",
    "everything",
    "own-base",
    "with-paper",
];

/// For a project whose state is the point, not its profile.
const TWO: [&str; 2] = ["plain", "everything"];

fn settings() -> Vec<(&'static str, Value)> {
    vec![
        ("defaults", json!({})),
        (
            "direct",
            json!({"mode":"edit","fileMode":"direct","commandNetwork":true,"webSearch":true,"commandDomains":"census.gov"}),
        ),
        ("review", json!({"mode":"edit","fileMode":"review"})),
        (
            "inspect",
            json!({"mode":"inspect","webSearch":true,"commandNetwork":true}),
        ),
        (
            "recipe",
            json!({"mode":"edit","fileMode":"direct","recipeId":"empirical_result_audit","contextBudgetBytes":4096}),
        ),
        (
            "private",
            json!({"aboutYou":false,"contextBudgetBytes":524288}),
        ),
        (
            "automation-role",
            json!({"mode":"edit","fileMode":"direct","automationRole":true}),
        ),
        ("second", json!({"mode":"inspect","secondTurn":true})),
    ]
}

struct World {
    directory: tempfile::TempDir,
    store: Store,
    name: &'static str,
}

impl World {
    fn new(name: &'static str) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open_at(&directory.path().join("workbench")).unwrap();
        Self {
            directory,
            store,
            name,
        }
    }

    fn folder(&self, name: &str) -> PathBuf {
        let root = self.directory.path().join(name);
        fs::create_dir(&root).unwrap();
        fs::write(
            root.join("paper.md"),
            "# Prices\n\nOutput rises 2 percent.\n",
        )
        .unwrap();
        fs::write(root.join("main.do"), "use data\nreg y x\n").unwrap();
        root
    }

    fn project(&self, name: &str) -> String {
        let root = self.folder(name);
        let request = CreateWorkspaceRequest {
            name: name.into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: format!("golden-{name}"),
        };
        self.store.create_workspace(request).unwrap().record.id
    }

    fn configure(&self, workspace: Option<&str>, body: Value) {
        let request = SaveWorkspaceConfigRequest {
            workspace_id: workspace.map(str::to_owned),
            expected_revision: Some(0),
            body,
            operation_id: format!("golden-config-{}", workspace.unwrap_or("global")),
        };
        save_config(&self.store, request).unwrap();
    }

    fn execute(&self, sql: &str, values: &[&dyn rusqlite::ToSql]) {
        self.store
            .connection()
            .unwrap()
            .execute(sql, values)
            .unwrap();
    }

    fn note(&self, workspace: &str, id: &str, body: &str, pinned: bool, day: u8) {
        self.execute(
            "INSERT INTO research_notes(id,workspace_id,kind,body,state,origin,pinned,revision,created_at,updated_at) VALUES(?1,?2,'decision',?3,'accepted','user',?4,1,'2026-01-01T00:00:00Z',?5)",
            &[&id, &workspace, &body, &pinned, &format!("2026-01-0{day}T00:00:00Z")],
        );
    }

    fn paper(&self, workspace: &str, project: &str) -> String {
        let path = self.directory.path().join(project).join("paper.md");
        let request = ImportPaperRequest {
            workspace_id: workspace.into(),
            paper_id: None,
            title: "Prices".into(),
            role: "manuscript".into(),
            document_type: None,
            path: path.to_string_lossy().into_owned(),
            operation_id: format!("golden-paper-{project}"),
        };
        import_paper(&self.store, request).unwrap().paper.id
    }

    /// The researcher's background, style and examples.
    fn about_you(&self) {
        let folder = folder_beside(self.store.root_path()).unwrap();
        save_note(&folder, Note::About, "Labor economist. <Applied> micro.").unwrap();
        save_note(&folder, Note::Style, "Short sentences. Plain verbs.").unwrap();
        for (name, kind) in [("paper-voice.md", "paper"), ("grant-voice.md", "grant")] {
            let path = self.directory.path().join(name);
            fs::write(
                &path,
                format!("The voice of a {kind}. It says one thing.\n"),
            )
            .unwrap();
            let id = add_sample(&folder, &path).unwrap().id;
            let update = SampleUpdate {
                id,
                title: name.into(),
                year: Some(2024),
                kind: kind.into(),
                use_as_example: true,
            };
            update_sample(&folder, update).unwrap();
        }
    }

    /// The ID behind one of `PROFILES`. The last three are the researcher's own.
    fn profile(&self, name: &str) -> String {
        let (source, base, modules) = match name {
            "with-paper" => return "plain".into(),
            "everything" => {
                let every = harness_modules().iter().map(|m| m.id.to_owned()).collect();
                ("research", None, every)
            }
            "own-base" => (
                "plain",
                Some("You are a careful referee.".to_owned()),
                vec!["paper_context".to_owned(), "own_writing".to_owned()],
            ),
            built_in => return built_in.into(),
        };
        let existing: Option<String> = self
            .store
            .connection()
            .unwrap()
            .query_row("SELECT id FROM presets WHERE name=?1", [name], |r| r.get(0))
            .optional()
            .unwrap();
        if let Some(id) = existing {
            return id;
        }
        let request = ClonePresetRequest {
            workspace_id: None,
            source_workspace_id: None,
            source_preset_id: source.into(),
            name: name.into(),
            operation_id: format!("golden-profile-{name}"),
        };
        let copy = clone_preset(&self.store, request).unwrap();
        let request = UpdatePresetRequest {
            preset_id: copy.id,
            expected_revision: copy.revision,
            base_prompt: base.map(|text| BasePromptUpdate::Replace { text }),
            name: name.into(),
            description: "The researcher's own profile".into(),
            instructions: format!("{}\nCheck <every> table.", copy.instructions),
            modules,
            operation_id: format!("golden-profile-update-{name}"),
        };
        update_preset(&self.store, request).unwrap().id
    }

    fn save_settings(&self, session: &str, change: UpdateSession) {
        let revision = self
            .store
            .session_snapshot(session)
            .unwrap()
            .session
            .revision;
        let request = UpdateSessionRequest {
            overrides: change.overrides,
            preset_id: change.profile,
            paper_id: change.paper,
            ..UpdateSessionRequest::at(
                session,
                revision,
                format!("golden-settings-{session}-{revision}"),
            )
        };
        self.store.update_session(request).unwrap();
    }

    /// Adds a line for each profile in this project, and says what each case
    /// gave when asked to.
    fn record(&self, project: &str, workspace: Option<&str>, lines: &mut String) {
        self.record_as(project, workspace, &PROFILES, lines, |_| {});
    }

    fn record_as(
        &self,
        project: &str,
        workspace: Option<&str>,
        profiles: &[&str],
        lines: &mut String,
        arrange: impl Fn(&str),
    ) {
        let paper = workspace.map(|workspace| self.paper_if_any(workspace, project));
        for (at, profile) in profiles.iter().enumerate() {
            let paper = paper.clone().flatten().filter(|_| *profile == "with-paper");
            if *profile == "with-paper" && paper.is_none() {
                continue;
            }
            let label = format!("{}/{project}/{profile}", self.name);
            let session = self
                .store
                .create_session(CreateSessionRequest {
                    workspace_id: workspace.map(str::to_owned),
                    title: label.clone(),
                    operation_id: format!("golden-session-{}", label.replace('/', "-")),
                })
                .unwrap()
                .record
                .id;
            self.save_settings(
                &session,
                UpdateSession {
                    profile: Some(self.profile(profile)),
                    paper,
                    ..Default::default()
                },
            );
            arrange(&session);
            let mut digest = crate::sha256::Hasher::new();
            for (name, case) in self.cases(&session, at) {
                self.write_out(&format!("{label}/{name}"), &case);
                digest.update(name.as_bytes());
                digest.update(case.as_bytes());
            }
            writeln!(lines, "{label} {:.32}", digest.hex()).unwrap();
        }
    }

    fn paper_if_any(&self, workspace: &str, project: &str) -> Option<String> {
        self.directory
            .path()
            .join(project)
            .join("paper.md")
            .exists()
            .then(|| self.paper(workspace, project))
    }

    /// Half the settings, each under the next connection in turn, and an API
    /// and Claude Code beside ChatGPT where nothing is set.
    fn cases(&self, session: &str, profile: usize) -> Vec<(String, String)> {
        let saved = self
            .store
            .session_snapshot(session)
            .unwrap()
            .session
            .overrides;
        let mut cases = Vec::new();
        let all = written_out().is_some();
        for (at, (name, setting)) in settings().into_iter().enumerate() {
            // Neighboring profiles take the other half.
            if !all && at > 0 && (at + profile) % 2 == 0 {
                continue;
            }
            let turn = [CONNECTIONS[(profile + at) % CONNECTIONS.len()]];
            let connections = match (all, at) {
                (true, _) => &CONNECTIONS[..],
                (false, 0) => &["codex", "claude", "openai-api"][..],
                (false, _) => &turn[..],
            };
            for connection in connections {
                let mut overrides = saved.as_object().cloned().unwrap_or_default();
                overrides.extend(setting.as_object().cloned().unwrap());
                overrides.insert("runtime".into(), json!(connection));
                let overrides = Value::Object(overrides);
                let resolved = resolve_harness_as(&self.store, session, &overrides);
                self.tools_see_the_same_access(session, &overrides, &resolved);
                cases.push((
                    format!("{name}-{connection}"),
                    self.text(resolved, &overrides),
                ));
            }
        }
        // What an automation is held to reads the saved settings.
        let resolved = resolve_automation_harness(&self.store, session);
        let whole = resolved.as_ref().ok().map(|h| h.fingerprint.clone());
        let mut settled = saved.clone();
        conversation_copy::without_copy(&mut settled, None);
        cases.push(("automation".into(), self.text(resolved, &settled)));
        let result =
            fingerprint_without_result(&self.store, session, &format!("golden-result-{session}"))
                .ok();
        cases.push((
            "without-result".into(),
            format!("changed by the result: {}", result != whole),
        ));
        cases
    }

    /// A tool call is checked without the instructions, and must be allowed
    /// and offered exactly what the whole setup says, or refused in its words.
    fn tools_see_the_same_access(
        &self,
        session: &str,
        overrides: &Value,
        resolved: &WorkbenchResult<EffectiveHarness>,
    ) {
        let seen = resolve_access(&self.store, session, Some(overrides))
            .map(|seen| (seen.access, seen.tools))
            .map_err(|error| error.message);
        let whole = resolved
            .as_ref()
            .map(|whole| (whole.access(), whole.dynamic_tools.clone()))
            .map_err(|error| error.message.clone());
        assert_eq!(seen, whole);
    }

    /// A case in full, with this run's IDs and folders given fixed names.
    fn text(&self, resolved: WorkbenchResult<EffectiveHarness>, overrides: &Value) -> String {
        let mut effective = match resolved {
            Ok(effective) => effective,
            Err(error) => return format!("{}: {}", error.code, error.message),
        };
        assert_eq!(
            effective.fingerprint,
            expected_fingerprint(&effective, overrides)
        );
        // The recorded digests keep the words from before labels were renamed.
        restore_renamed(&mut effective);
        for section in &mut effective.instruction_sections {
            section.text = instructions_before_renames(&section.text);
        }
        for reason in effective
            .module_availability
            .iter_mut()
            .flat_map(|module| &mut module.reasons)
        {
            *reason = reason
                .replace("Needs File changes allowed.", "Needs Allow edits.")
                .replace(
                    "Needs a saved command that",
                    "Needs an execution profile that",
                )
                .replace("works in an edit’s copy.", "works in a task copy.");
        }
        // It covers this run's own IDs and folders, and was just checked.
        effective.fingerprint = "<fingerprint>".into();
        let stored = snapshots::stored_config_body(&effective).unwrap();
        let text = format!("{}\n{stored}", serde_json::to_string(&effective).unwrap());
        let real = fs::canonicalize(self.directory.path()).unwrap();
        let text = text
            .replace(&*real.to_string_lossy(), "<folder>")
            .replace(&*self.directory.path().to_string_lossy(), "<folder>");
        static ID: OnceLock<regex::Regex> = OnceLock::new();
        let id = ID.get_or_init(|| regex::Regex::new(r"\b([a-z]+)_[0-9a-f]{32}\b").unwrap());
        id.replace_all(&text, "$1").into_owned()
    }

    fn write_out(&self, name: &str, case: &str) {
        if let Some(folder) = written_out() {
            let path = Path::new(&folder).join(name.replace('/', "__"));
            fs::write(path, case).unwrap();
        }
    }
}

fn written_out() -> Option<std::ffi::OsString> {
    std::env::var_os("PIPELINE_HARNESS_GOLDEN")
}

#[derive(Default)]
struct UpdateSession {
    overrides: Option<Value>,
    profile: Option<String>,
    paper: Option<String>,
}

/// The fingerprint a resolved setup must have, worked out from what it shows:
/// everything but the views added afterward, then the API connection, then the
/// review copy. Default keeps the name and description it was first saved with,
/// and renamed labels keep their old words.
fn expected_fingerprint(effective: &EffectiveHarness, overrides: &Value) -> String {
    let mut seen = effective.clone();
    seen.fingerprint.clear();
    seen.module_availability.clear();
    seen.instruction_sections.clear();
    seen.readable_folders.clear();
    let copy = seen.project_checkpoint_id.take();
    if seen.preset.built_in && seen.preset.id == "plain" {
        seen.preset.name = "Plain conversation".into();
        seen.preset.description = "No research instructions or automatic context.".into();
    }
    restore_renamed(&mut seen);
    let mut bytes = serde_json::to_vec(&seen).unwrap();
    if let Some(provider) = chosen_connection(overrides).unwrap().api() {
        bytes.extend_from_slice(provider.runtime().as_bytes());
    }
    bytes.extend_from_slice(copy.unwrap_or_default().as_bytes());
    crate::sha256::hex(&bytes)
}

/// Compares one world's lines with the recorded ones.
fn check(world: &World, lines: &str) {
    // The command tool is part of what these record.
    if written_out().is_some() || !crate::workbench::shell::available() {
        return;
    }
    let prefix = format!("{}/", world.name);
    let recorded: String = include_str!("fixtures/harness_golden.txt")
        .split_inclusive('\n')
        .filter(|line| line.starts_with(&prefix))
        .collect();
    assert!(
        lines == recorded,
        "a conversation's setup changed:\n{lines}"
    );
}

#[test]
fn every_kind_of_project_keeps_its_setup_and_fingerprint() {
    let mut lines = String::new();
    let world = World::new("plain");
    let store = &world.store;
    world.record("no-project", None, &mut lines);
    let legacy = CreateWorkspaceRequest {
        name: "Legacy".into(),
        root: None,
        operation_id: "golden-legacy".into(),
    };
    let legacy = store.create_legacy_workspace(legacy).unwrap().record.id;
    world.record_as("no-folder", Some(&legacy), &TWO, &mut lines, |_| {});
    let folder = world.project("folder");
    world.record("folder", Some(&folder), &mut lines);

    // Notes, a tested command, open data, conventions and a second folder.
    let full = world.project("full");
    world.note(&full, "golden-old", "Cluster by firm.", true, 1);
    world.note(&full, "golden-new", "Drop 2020 <always>.", true, 2);
    world.note(&full, "golden-long", &"界 wide ".repeat(900), false, 3);
    world.configure(
        Some(&full),
        json!({"mode":"edit","fileMode":"direct","fieldConventions":"Report 95% intervals.","contextBudgetBytes":8192}),
    );
    world.execute(
        "INSERT INTO execution_profiles(id,workspace_id,name,adapter,argv_json,cwd,environment_json,inputs_json,timeout_seconds,outputs_json,test_status,created_at,updated_at) VALUES('golden-command',?1,'Analysis','command','[]','.','{}','[]',30,'[]','passed','t','t')",
        &[&full],
    );
    let data = world.folder("replication-data");
    let request = AddFolderRequest {
        workspace_id: full.clone(),
        root: data.to_string_lossy().into_owned(),
        name: Some("Data".into()),
        operation_id: "golden-second-folder".into(),
    };
    store.add_project_folder(request).unwrap();
    world.record_as("full", Some(&full), &PROFILES, &mut lines, |session| {
        world.execute(
            "INSERT INTO task_exchanges(id,session_id,kind,value_json,created_at) VALUES(?1,?2,'result',?3,'2026-01-01T00:00:00Z')",
            &[
                &format!("golden-result-{session}"),
                &session,
                &json!({"summary":"The table is <wrong>."}).to_string(),
            ],
        );
        let note = ContextItem {
            role: "supporting".into(),
            object: ResearchObjectRef {
                kind: "note".into(),
                id: "golden-old".into(),
                revision: "1".into(),
                start: None,
                end: None,
            },
        };
        save_context(store, session, 0, vec![note]).unwrap();
    });

    // A conversation that has its review copy, which leaves out a link.
    let copied = world.project("copied");
    let folder = world.directory.path().join("copied");
    std::os::unix::fs::symlink("/nowhere", folder.join("data.csv")).unwrap();
    world.record_as("copied", Some(&copied), &TWO, &mut lines, |session| {
        world.save_settings(
            session,
            UpdateSession {
                overrides: Some(json!({"mode":"edit"})),
                ..Default::default()
            },
        );
        conversation_copy::prepare(store, session).unwrap();
    });
    let locked = world.project("locked");
    agent_locks::set(store, &locked, "main.do", true).unwrap();
    world.record_as("locked", Some(&locked), &TWO, &mut lines, |_| {});

    // The two kinds of role a self-discovery run gives its conversations.
    for (name, writable) in [("discovery-writer", true), ("discovery-reader", false)] {
        let role = world.project(name);
        world.record_as(name, Some(&role), &TWO, &mut lines, |session| {
            world.execute(
                "INSERT INTO discovery_roles(session_id,workspace_id,run_key,root_key,writable,enabled,deadline_at) VALUES(?1,?2,'run',?3,?4,1,4102444800)",
                &[&session, &role, &"a".repeat(64), &writable],
            );
        });
    }

    check(&world, &lines);
}

#[test]
fn about_you_and_new_conversation_settings_keep_their_setup_and_fingerprint() {
    let mut lines = String::new();
    let world = World::new("about-you");
    world.about_you();
    world.configure(
        None,
        json!({"mode":"inspect","webSearch":true,"commandNetwork":true}),
    );
    world.record("no-project", None, &mut lines);
    let folder = world.project("folder");
    world.record("folder", Some(&folder), &mut lines);
    let grant = world.project("grant");
    world.configure(
        Some(&grant),
        json!({"writingExamples":"grant","fieldConventions":"Write for a panel."}),
    );
    world.record("grant", Some(&grant), &mut lines);
    check(&world, &lines);
}

#[test]
fn settings_that_make_no_sense_are_refused_in_the_same_words() {
    let world = World::new("refused");
    let session = world
        .store
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "Refused".into(),
            operation_id: "golden-refused".into(),
        })
        .unwrap()
        .record
        .id;
    for (overrides, expected) in [
        (
            json!({"mode":"write"}),
            "Workspace mode must be inspect or edit",
        ),
        (
            json!({"fileMode":"none","contextBudgetBytes":1}),
            "File changes must use Review copy or Direct edits",
        ),
        (
            json!({"contextBudgetBytes":1,"runtime":"nobody"}),
            "Context budget must be between 4 KiB and 512 KiB",
        ),
        (json!({"runtime":7}), "Choose a connection."),
    ] {
        let resolved = resolve_harness_as(&world.store, &session, &overrides);
        world.tools_see_the_same_access(&session, &overrides, &resolved);
        assert_eq!(resolved.unwrap_err().message, expected);
    }
    let error = resolve_harness(&world.store, "missing").unwrap_err();
    assert_eq!(error.message, "Workbench session does not exist");
}
