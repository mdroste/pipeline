//! Workspace-owned services used by the mission coordinator. No coordinator DB access.
mod claim_receipts;
use super::{desk, project::conversation_copy, research, store::*, tasks};
use crate::orchestration::{
    missions::model::{Capability, Policy},
    store::Scope,
};
pub(crate) use claim_receipts::execution_evidence;
use rusqlite::{params, OptionalExtension};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn error(e: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Research automation", e)
}

const ROLE_OVERRIDE: &str = "automationRole";

/// Marks fingerprints from `authority`. A run saved with `access-v2:` keeps that
/// comparison, and an unmarked one was saved before either, so `legacy_authority`
/// answers for it.
const AUTHORITY_FORMAT: &str = "access-v3:";
const AUTHORITY_V2_FORMAT: &str = "access-v2:";
const SOURCE_AUTHORITY_FORMAT: &str = "source-v1:";

/// What a role may do. `tasks::access` holds a schedule to its whole module list,
/// but a run lasts for days and most modules only add text or read-only tools,
/// with their own admission. Only modules that can act count here, and a module
/// missing from the catalog counts until someone says otherwise.
fn role_access(h: &research::EffectiveHarness) -> Value {
    let catalog = research::harness_modules();
    let acting = h
        .enabled_modules
        .iter()
        .filter(|id| {
            !catalog.iter().any(|m| {
                m.id == id.as_str() && matches!(m.capability, "instructions" | "read" | "inspect")
            })
        })
        .collect::<Vec<_>>();
    json!({"permission":h.permission_profile,"mode":h.mode,"fileMode":h.file_mode,
        "webSearch":h.web_search,"network":h.command_network,"capabilities":h.capabilities,
        "acting":acting})
}

/// The stable identity of what a conversation may reach: its access, preset,
/// runtime, and selected exact objects. Model, effort, and working-copy overrides
/// change in ordinary use, and an app update can reword tools and presets, so
/// none of them may end a run that lasts for days.
pub fn authority(store: &Store, session: &str) -> WorkbenchResult<String> {
    let h = research::resolve_automation_harness(store, session)?;
    let s = store.session_snapshot(session)?.session;
    let v = json!({"access":role_access(&h),"preset":h.preset.id,
        "runtime":s.overrides.get("runtime"),"selected":selected_identity(store,session)?});
    Ok(format!(
        "{AUTHORITY_FORMAT}{}",
        crate::sha256::hex(v.to_string().as_bytes())
    ))
}

/// The comparison a run saved with `access-v2:` was started under.
fn authority_v2(store: &Store, session: &str) -> WorkbenchResult<String> {
    let h = research::resolve_automation_harness(store, session)?;
    let s = store.session_snapshot(session)?.session;
    let v = json!({"access":tasks::access(&h),"preset":h.preset.id,
        "runtime":s.overrides.get("runtime"),"selected":selected_identity(store,session)?});
    Ok(format!(
        "{AUTHORITY_V2_FORMAT}{}",
        crate::sha256::hex(v.to_string().as_bytes())
    ))
}

/// What a discovery run read from its source conversation. The run's own roles
/// hold their access and are checked with `authority`, so the source's access can
/// change, as it does when an Edit turn gives it a working copy.
pub fn source_authority(store: &Store, session: &str) -> WorkbenchResult<String> {
    Ok(format!(
        "{SOURCE_AUTHORITY_FORMAT}{}",
        crate::sha256::hex(selected_identity(store, session)?.to_string().as_bytes())
    ))
}

fn selected_identity(store: &Store, session: &str) -> WorkbenchResult<Value> {
    let s = store.session_snapshot(session)?.session;
    Ok(
        json!({"paperId":s.paper_id,"context":desk::context(store,session)?,
        "dataPolicy":s.workspace_id.as_deref().map(|ws|super::data::policy(store,ws)).transpose()?}),
    )
}

pub(crate) fn legacy_authority(store: &Store, session: &str) -> WorkbenchResult<String> {
    let h = research::resolve_harness(store, session)?;
    let s = store.session_snapshot(session)?.session;
    let v = json!({"preset":h.preset,"mode":h.mode,"network":h.command_network,
        "permission":h.permission_profile,"modules":h.enabled_modules,"tools":h.dynamic_tools,
        "overrides":s.overrides,"paperId":s.paper_id,"context":desk::context(store,session)?,
        "budget":h.context_budget_bytes,"globalConfig":research::load_config(store,None)?.body,
        "workspaceConfig":research::load_config(store,s.workspace_id.as_deref())?.body,
        "dataPolicy":s.workspace_id.as_deref().map(|ws|super::data::policy(store,ws)).transpose()?});
    Ok(crate::sha256::hex(v.to_string().as_bytes()))
}

fn authority_unchanged(store: &Store, session: &str, saved: &str) -> WorkbenchResult<bool> {
    let current = if saved.starts_with(AUTHORITY_FORMAT) {
        authority(store, session)?
    } else if saved.starts_with(AUTHORITY_V2_FORMAT) {
        authority_v2(store, session)?
    } else if saved.starts_with(SOURCE_AUTHORITY_FORMAT) {
        source_authority(store, session)?
    } else {
        legacy_authority(store, session)?
    };
    Ok(current == saved)
}

/// Whether a conversation is one of a research automation's roles. Nobody is
/// watching these, so a request for approval or input can only be declined.
pub fn is_role(store: &Store, session: &str) -> WorkbenchResult<bool> {
    let overrides = store.session_snapshot(session)?.session.overrides;
    Ok(marks_role(&overrides))
}

/// Archives a deleted investigation's role conversations, which its project
/// lists, unless the researcher went on to use one. Archiving is reversible.
pub fn archive_roles(store: &Store, sessions: &[String]) -> WorkbenchResult<()> {
    for session in sessions {
        if store.has_session(session)? && is_role(store, session)? {
            tasks::archive_occurrence(store, session)?;
        }
    }
    Ok(())
}

pub(crate) fn marks_role(overrides: &Value) -> bool {
    overrides.get(ROLE_OVERRIDE).and_then(Value::as_bool) == Some(true)
}

/// Whether the conversation still works in the folder the scope was made for. A
/// review copy made or accepted meanwhile is ordinary work, not a new folder.
fn same_folder(store: &Store, scope: &Scope, actual: &tasks::TaskBinding) -> WorkbenchResult<bool> {
    let (Some(root), Some(identity)) = (&scope.runtime_root, &scope.root_identity) else {
        return Ok(false);
    };
    tasks::same_folder(store, root, identity, actual)
}

/// Takes up what `authority` allows to move while a run lasts, so that the
/// check each turn makes compares it with the conversation as it is now.
fn adopt(scope: &Scope, actual: tasks::TaskBinding) -> Scope {
    Scope {
        harness_fingerprint: Some(actual.harness_fingerprint),
        permission_profile: actual.permission_profile,
        preset_id: actual.preset_id,
        access: actual.access,
        reach: actual.reach,
        // The authority check covers the runtime, so this only repairs scopes
        // saved before they recorded their connection.
        connection_id: actual.connection_id,
        ..scope.clone()
    }
}

/// Discovery reads its source conversation but never submits to it, so newer
/// messages or an unsent draft there must not block a run.
pub fn refresh_source_scope(
    store: &Store,
    scope: &Scope,
    fingerprint: &str,
) -> WorkbenchResult<Scope> {
    let session = scope
        .session_id
        .as_deref()
        .ok_or_else(|| WorkbenchError::invalid("Source conversation is missing"))?;
    if !authority_unchanged(store, session, fingerprint)? {
        return Err(WorkbenchError::conflict("The project conversation's permissions or selected sources changed. Start a new research automation to use them."));
    }
    let actual = tasks::binding(store, session)?;
    if actual.workspace_id != scope.workspace_id || !same_folder(store, scope, &actual)? {
        return Err(WorkbenchError::conflict("The project conversation's folder changed outside this automation. Review it, then choose Retry."));
    }
    Ok(adopt(scope, actual))
}

/// Re-adopt the conversation's current cursor and harness for an explicit
/// retry. Permissions, selected context, the project and the folder may not
/// have changed; `require_no_draft` additionally refuses an unsent draft
/// (a mission submits to the conversation, discovery only reads it).
pub fn readopt_scope(
    store: &Store,
    scope: &Scope,
    fingerprint: &str,
    require_no_draft: bool,
) -> WorkbenchResult<Scope> {
    let session = scope
        .session_id
        .as_deref()
        .ok_or_else(|| WorkbenchError::invalid("This automation's conversation is missing"))?;
    if !authority_unchanged(store, session, fingerprint)? {
        return Err(WorkbenchError::conflict(
            "This conversation's permissions or selected sources changed. Start a new research automation to use them.",
        ));
    }
    let actual = tasks::binding(store, session)?;
    if !same_folder(store, scope, &actual)? || actual.workspace_id != scope.workspace_id {
        return Err(WorkbenchError::conflict(
            "This conversation's folder changed. Start a new research automation for that folder.",
        ));
    }
    if require_no_draft {
        tasks::validate_binding(store, &actual)?;
    }
    let cursor = actual.cursor.clone();
    Ok(Scope {
        session_cursor: Some(cursor),
        ..adopt(scope, actual)
    })
}

pub fn refresh_scope(store: &Store, scope: &Scope, fingerprint: &str) -> WorkbenchResult<Scope> {
    let session = scope
        .session_id
        .as_deref()
        .ok_or_else(|| WorkbenchError::invalid("This automation's conversation is missing"))?;
    if !authority_unchanged(store, session, fingerprint)? {
        return Err(WorkbenchError::conflict("This conversation's permissions or selected sources changed. Start a new research automation to use them."));
    }
    let actual = tasks::binding(store, session)?;
    if Some(&actual.cursor) != scope.session_cursor.as_ref()
        || actual.workspace_id != scope.workspace_id
        || !same_folder(store, scope, &actual)?
    {
        return Err(WorkbenchError::conflict("This automation's conversation or folder changed outside its recorded work. Inspect the conversation, then choose Retry."));
    }
    tasks::validate_binding(store, &actual)?;
    Ok(adopt(scope, actual))
}

fn existing(store: &Store, operation: &str, kind: &str) -> WorkbenchResult<Option<String>> {
    store
        .connection()?
        .query_row(
            "SELECT entity_id FROM change_log WHERE operation_id=?1 AND entity_type=?2",
            params![operation, kind],
            |r| r.get(0),
        )
        .optional()
        .map_err(error)
}

pub fn roles(
    store: &Store,
    source: &tasks::TaskBinding,
    operation: &str,
    name: &str,
    policy: &Policy,
) -> WorkbenchResult<(Vec<Scope>, BTreeMap<String, String>, String)> {
    let original = store.session_snapshot(&source.session_id)?;
    let h = research::resolve_harness(store, &source.session_id)?;
    if original.session.workspace_id.is_none() {
        return Err(WorkbenchError::invalid(
            "Select a conversation filed in a research project",
        ));
    }
    let own_copy = conversation_copy::has_own_copy(&original);
    let may_edit = own_copy && h.mode == "edit"
        || conversation_copy::gets_copy(&original, &h.mode, &h.file_mode);
    if (own_copy || policy.allow_edits)
        && (!policy.check_profile_ids.is_empty() || !policy.experiment_ids.is_empty())
    {
        return Err(WorkbenchError::invalid("Checks and experiments run on the project folder, so they would not see edits in the investigation's review copy. Leave out the edits, or the checks and experiments."));
    }
    if policy.allow_edits && !may_edit {
        return Err(WorkbenchError::invalid("To allow edits, choose a conversation with Allow edits on and File changes set to Review copy."));
    }
    if policy.command_network && !h.command_network {
        return Err(WorkbenchError::invalid(
            "Enable command networking in the selected conversation before delegating it",
        ));
    }
    let op = format!("mission-preset-{operation}");
    let preset_id = if let Some(id) = existing(store, &op, "preset")? {
        id
    } else {
        research::clone_preset(
            store,
            research::ClonePresetRequest {
                source_workspace_id: None,
                workspace_id: source.workspace_id.clone(),
                source_preset_id: h.preset.id.clone(),
                name: format!(
                    "Research automation: {}",
                    name.chars().take(100).collect::<String>()
                ),
                operation_id: op.clone(),
            },
        )?
        .id
    };
    let update_op = format!("mission-preset-config-{operation}");
    if existing(store, &update_op, "preset")?.is_none() {
        let preset = research::harness_catalog(store, source.workspace_id.as_deref())?
            .presets
            .into_iter()
            .find(|p| p.id == preset_id)
            .ok_or_else(|| WorkbenchError::invalid("Research automation preset is unavailable"))?;
        let mut modules: Vec<_> = preset
            .modules
            .into_iter()
            .filter(|m| m != "research_execution" && m != "task_tools")
            .collect();
        if !modules.iter().any(|m| m == "paper_tools") {
            modules.push("paper_tools".into());
        }
        research::update_preset(store,research::UpdatePresetRequest{base_prompt:None,preset_id:preset_id.clone(),expected_revision:preset.revision,
            name:preset.name,description:"Research tools for one research automation.".into(),
            instructions:format!("{}\n\nThis conversation belongs to a bounded research mission. Report evidence and limitations. Research conclusions and reusable methods remain model assessments. Do not expand the mission remit, authorize host commands, or accept edits. Host checks are dispatched by the coordinator.",h.preset.instructions),
            modules,operation_id:update_op})?;
    }
    let mut scopes: Vec<Scope> = Vec::new();
    let mut fingerprints = BTreeMap::new();
    for role in ["investigator", "planner", "challenger"] {
        let role_op = format!("{operation}-{role}");
        let b = tasks::occurrence_session(store, source, &role_op, &format!("{name} · {role}"))?;
        let configure_op = format!("mission-role-{role_op}");
        if existing(store, &configure_op, "session")?.is_none() {
            let s = store.session_snapshot(&b.session_id)?.session;
            let mut overrides = s.overrides;
            // The investigation edits a review copy of its own, which its
            // planner and reviewer read.
            let investigator = scopes.first().and_then(|scope| scope.session_id.as_deref());
            conversation_copy::without_copy(
                &mut overrides,
                investigator.filter(|_| policy.allow_edits),
            );
            overrides["mode"] = json!(if role == "investigator" && policy.allow_edits {
                "edit"
            } else {
                "inspect"
            });
            overrides["commandNetwork"] = json!(policy.command_network);
            overrides[ROLE_OVERRIDE] = json!(true);
            store.update_session(UpdateSessionRequest {
                session_id: s.id.clone(),
                expected_revision: s.revision,
                operation_id: configure_op,
                title: None,
                draft: None,
                overrides: Some(overrides),
                archived: None,
                preset_id: Some(preset_id.clone()),
                paper_id: s.paper_id,
                clear_paper: None,
            })?;
        }
        let b = tasks::binding(store, &b.session_id)?;
        fingerprints.insert(b.session_id.clone(), authority(store, &b.session_id)?);
        scopes.push(Scope {
            session_id: Some(b.session_id),
            workspace_id: b.workspace_id,
            session_cursor: Some(b.cursor),
            harness_fingerprint: Some(b.harness_fingerprint),
            connection_id: b.connection_id,
            runtime_root: Some(b.runtime_root),
            root_identity: Some(b.root_identity),
            ..Scope::default()
        });
    }
    let context = format!("Source conversation context (source material):\n{}\n\nResearcher's last completed exchange:\n{}",h.context_preview, last_exchange(store,&source.session_id)?);
    Ok((
        scopes,
        fingerprints,
        super::search::prefix(&context, 48000).into(),
    ))
}

fn last_exchange(store: &Store, session: &str) -> WorkbenchResult<String> {
    let c = store.connection()?;
    let mut q=c.prepare("SELECT i.payload_json FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id WHERE b.session_id=?1 AND i.is_final=1 AND i.item_kind IN ('userMessage','agentMessage','user_message','agent_message') ORDER BY i.created_at DESC,i.id DESC LIMIT 4").map_err(error)?;
    let values = q
        .query_map([session], |r| r.get::<_, String>(0))
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    Ok(values
        .into_iter()
        .rev()
        .map(|s| super::search::prefix(&s, 8000).to_string())
        .collect::<Vec<_>>()
        .join("\n"))
}

pub fn capabilities(store: &Store, ws: &str, policy: &Policy) -> WorkbenchResult<Vec<Capability>> {
    let mut result = Vec::new();
    for id in &policy.check_profile_ids {
        let profile = research::list_execution_profiles(store, ws)?
            .into_iter()
            .find(|p| &p.id == id)
            .ok_or_else(|| {
                WorkbenchError::invalid(
                    "A chosen check no longer exists in the project. Choose another one.",
                )
            })?;
        let preview = research::preview_host_execution(store, id)?;
        if !preview.authorized {
            return Err(WorkbenchError::invalid(format!(
                "The check '{}' needs your approval first. {}.",
                profile.name,
                crate::orchestration::APPROVE_CHECK
            )));
        }
        let execution = json!({"argv":profile.argv,"cwd":profile.cwd,"inputs":profile.inputs,"outputs":profile.outputs,"containment":"host_access","dependencyCoverage":"declared_only"});
        result.push(Capability {
            id: id.clone(),
            kind: "check".into(),
            name: profile.name,
            fingerprint: preview.fingerprint,
            parameters: json!({}),
            execution,
            timeout_seconds: profile.timeout_seconds,
            unavailable: false,
        });
    }
    let mut ids = std::collections::BTreeSet::new();
    for id in &policy.experiment_ids {
        let record = desk::record(store, ws, id)?;
        if record.kind == "execution_plan" {
            ids.insert(id.clone());
        } else if record.kind == "experiment_plan" {
            let plan: super::programs::experiments::ExperimentPlan =
                serde_json::from_value(record.body).map_err(error)?;
            for spec in plan.specifications {
                if let Some(id) = spec.plan_id {
                    ids.insert(id);
                }
            }
        } else {
            return Err(WorkbenchError::invalid(
                "Choose a captured plan or prepared experiment grid",
            ));
        }
    }
    if ids.len() > 64 {
        return Err(WorkbenchError::invalid(
            "A research automation can authorize at most 64 captured experiment variants",
        ));
    }
    for id in ids {
        let status = research::execution_plan::status(store, ws, &id)?;
        let p: research::execution_plan::ExecutionPlan =
            serde_json::from_value(status.record.body).map_err(error)?;
        let execution = json!({"argv":p.profile.argv,"inputs":p.captured_files.iter().map(|f|json!({"path":f.path,"hash":f.hash})).collect::<Vec<_>>(),"outputs":p.profile.outputs,"containment":p.containment,"dependencyCoverage":p.dependency_coverage,"toolchainVersion":p.toolchain_version,"cwd":"Fresh directory from these captured inputs"});
        result.push(Capability {
            id,
            kind: "experiment".into(),
            name: status.record.title,
            fingerprint: status.record.content_hash,
            parameters: p.parameters,
            execution,
            timeout_seconds: p.profile.timeout_seconds,
            unavailable: false,
        });
    }
    for id in &policy.monitor_ids {
        let r = desk::record(store, ws, id)?;
        if r.kind != "monitor" {
            return Err(WorkbenchError::invalid("Choose a project monitor"));
        }
    }
    Ok(result)
}

pub fn authorize_experiments(
    store: &Store,
    ws: &str,
    capabilities: &[Capability],
) -> WorkbenchResult<()> {
    for c in capabilities.iter().filter(|c| c.kind == "experiment") {
        research::execution_plan::authorize(store, ws, &c.id, &c.fingerprint)?;
    }
    Ok(())
}

pub fn sources(
    store: &Store,
    ws: &str,
    refs: &[desk::ResearchObjectRef],
) -> WorkbenchResult<Vec<Value>> {
    refs.iter().map(|r| {
        let object=super::search::read_object(store,ws,r,8000)?;
        Ok(json!({"kind":"researchSource","reference":r,"object":object,"scope":"Exact retained source; support is assessed separately"}))
    }).collect()
}

/// Where a new automation starts reading `changes`: anything recorded before it
/// was prepared is not news to it.
pub fn watch_baseline(store: &Store, ws: &str) -> WorkbenchResult<i64> {
    store
        .connection()?
        .query_row(
            "SELECT COALESCE(MAX(rowid),0) FROM research_attention WHERE workspace_id=?1",
            [ws],
            |r| r.get(0),
        )
        .map_err(error)
}

pub fn changes(
    store: &Store,
    ws: &str,
    monitors: &[String],
    after: i64,
) -> WorkbenchResult<(i64, Vec<Value>)> {
    store.workspace(ws)?;
    let c = store.connection()?;
    let mut q=c.prepare("SELECT rowid,check_id,body_json FROM research_attention WHERE workspace_id=?1 AND rowid>?2 ORDER BY rowid LIMIT 64").map_err(error)?;
    let rows = q
        .query_map(params![ws, after], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(error)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(error)?;
    let mut cursor = after;
    let mut selected = Vec::new();
    for (sequence, id, body) in rows {
        cursor = sequence;
        if monitors.contains(&id) {
            selected.push(json!({"sequence":sequence,"monitorId":id,"change":serde_json::from_str::<Value>(&body).map_err(error)?}));
        }
    }
    Ok((cursor, selected))
}

/// Latest observed state supplements attention history, whose UI intentionally
/// deduplicates previously seen fingerprints. Reversions must still wake missions.
pub fn watch_snapshots(
    store: &Store,
    ws: &str,
    monitors: &[String],
) -> WorkbenchResult<BTreeMap<String, Value>> {
    let c = store.connection()?;
    let mut snapshots = BTreeMap::new();
    for id in monitors {
        let body:Option<String>=c.query_row("SELECT s.last_outcome_json FROM scheduled_checks s JOIN desk_records d ON d.id=s.id WHERE d.workspace_id=?1 AND s.id=?2",params![ws,id],|r|r.get(0)).optional().map_err(error)?.flatten();
        if let Some(body) = body {
            snapshots.insert(id.clone(), serde_json::from_str(&body).map_err(error)?);
        }
    }
    Ok(snapshots)
}
pub fn append_snapshot_changes(
    old: &BTreeMap<String, Value>,
    new: &BTreeMap<String, Value>,
    changes: &mut Vec<Value>,
) {
    for (id, value) in new {
        if old.get(id).is_some_and(|previous| previous != value)
            && !changes.iter().any(|c| c["monitorId"] == *id)
        {
            changes.push(json!({"monitorId":id,"change":value,"coverage":"Latest observed monitor state; intervening changes may coalesce."}));
        }
    }
}

pub fn choices(store: &Store, session: &str) -> WorkbenchResult<Value> {
    let snapshot = store.session_snapshot(session)?;
    let ws = snapshot
        .session
        .workspace_id
        .clone()
        .ok_or_else(|| WorkbenchError::invalid("Choose a project conversation"))?;
    let h = research::resolve_harness(store, session)?;
    let own_copy = conversation_copy::has_own_copy(&snapshot);
    let can_edit = own_copy && h.mode == "edit"
        || conversation_copy::gets_copy(&snapshot, &h.mode, &h.file_mode);
    let mut experiments = desk::records(store, &ws, "experiment_plan")?;
    experiments.extend(desk::records(store, &ws, "execution_plan")?);
    Ok(
        json!({"workspaceId":ws,"root":conversation_copy::home_root(store, session)?,
        "canEdit":can_edit,
        "commandNetwork":h.command_network,"canHostCompute":!own_copy,"checks":research::list_execution_profiles(store,&ws)?,
        "experiments":experiments.into_iter().map(|r|json!({"id":r.id,"title":r.title,"kind":r.kind})).collect::<Vec<_>>(),
        "monitors":desk::records(store,&ws,"monitor")?.into_iter().map(|r|json!({"id":r.id,"title":r.title})).collect::<Vec<_>>()}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tempfile::TempDir, Store, String, String) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("project");
        std::fs::create_dir(&root).unwrap();
        let s = Store::open_at(&temp.path().join("store")).unwrap();
        let ws = s
            .create_workspace(CreateWorkspaceRequest {
                name: "Mission fixture".into(),
                root: Some(root.to_string_lossy().into()),
                operation_id: "workspace".into(),
            })
            .unwrap()
            .record
            .id;
        let session = s
            .create_session(CreateSessionRequest {
                workspace_id: Some(ws.clone()),
                title: "Research source".into(),
                operation_id: "session".into(),
            })
            .unwrap()
            .record
            .id;
        (temp, s, ws, session)
    }
    #[test]
    fn claim_inspection_can_only_read_a_terminal_check_in_its_own_project() {
        let (_tmp, store, ws, _) = fixture();
        let c = store.connection().unwrap();
        c.execute("INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES('claim-check',?1,'python','[]','/tmp','{}','test','running','{}','{}','complete','2026-09-07')",[&ws]).unwrap();
        let ids = || vec!["claim-check".to_string()];
        assert!(execution_evidence(&store, &ws, ids()).is_err());
        c.execute("UPDATE research_executions SET outcome='completed', stdout_text='slope=0' WHERE id='claim-check'",[]).unwrap();
        assert!(execution_evidence(&store, "another-project", ids()).is_err());
        let r = execution_evidence(&store, &ws, ids()).unwrap();
        assert_eq!(r[0]["result"]["passed"], true);
        assert_eq!(r[0]["result"]["receipt"]["stdout"], "slope=0");
    }
    #[test]
    fn role_preparation_is_idempotent_scoped_and_preserves_the_source_draft() {
        let (_temp, s, _ws, session) = fixture();
        let current = s.session_snapshot(&session).unwrap().session;
        s.update_session(UpdateSessionRequest {
            session_id: session.clone(),
            expected_revision: current.revision,
            operation_id: "draft".into(),
            title: None,
            draft: Some("An unsent research idea".into()),
            overrides: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, fingerprints, _) = roles(
            &s,
            &source,
            "fixture",
            "Research mission",
            &Policy::default(),
        )
        .unwrap();
        assert!(scopes
            .iter()
            .all(|scope| is_role(&s, scope.session_id.as_deref().unwrap()).unwrap()));
        let (again, _, _) = roles(
            &s,
            &source,
            "fixture",
            "Research mission",
            &Policy::default(),
        )
        .unwrap();
        assert_eq!(
            scopes.iter().map(|s| &s.session_id).collect::<Vec<_>>(),
            again.iter().map(|s| &s.session_id).collect::<Vec<_>>()
        );
        for scope in &scopes {
            let id = scope.session_id.as_ref().unwrap();
            let h = research::resolve_harness(&s, id).unwrap();
            assert_eq!(h.mode, "inspect");
            assert!(h
                .dynamic_tools
                .iter()
                .any(|t| t["name"] == "workbench_research_object_v1"));
            assert!(!h
                .dynamic_tools
                .iter()
                .any(|t| t["name"] == "workbench_research_run"
                    || t["name"] == "workbench_task_propose"));
            assert!(refresh_scope(&s, scope, &fingerprints[id]).is_ok());
        }
        assert_eq!(
            s.session_snapshot(&session).unwrap().session.draft,
            "An unsent research idea"
        );
        assert_ne!(scopes[0].session_id, scopes[1].session_id);
        assert_ne!(scopes[1].session_id, scopes[2].session_id);
    }
    fn select_runtime(s: &Store, session: &str, runtime: &str) {
        let current = s.session_snapshot(session).unwrap().session;
        s.update_session(UpdateSessionRequest {
            session_id: session.into(),
            expected_revision: current.revision,
            operation_id: format!("select-{runtime}"),
            title: None,
            draft: None,
            overrides: Some(json!({"runtime":runtime})),
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    }
    #[test]
    fn role_scopes_pass_the_check_every_submitted_turn_runs() {
        for runtime in [
            "codex",
            "claude",
            "openai-api",
            "anthropic-api",
            "google-api",
            "local",
        ] {
            let (_temp, s, _ws, session) = fixture();
            select_runtime(&s, &session, runtime);
            let source = tasks::binding(&s, &session).unwrap();
            let (scopes, _, _) = roles(&s, &source, "gate", "Mission", &Policy::default()).unwrap();
            for scope in &scopes {
                assert_eq!(scope.connection_id, source.connection_id);
                let binding = crate::orchestration::adapters::task_binding(scope).unwrap();
                tasks::validate_binding(&s, &binding).unwrap();
            }
        }
    }
    #[test]
    fn saved_scopes_without_a_connection_recover_through_refresh() {
        let (_temp, s, _ws, session) = fixture();
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, fingerprints, _) =
            roles(&s, &source, "saved", "Mission", &Policy::default()).unwrap();
        let mut saved = scopes[0].clone();
        saved.connection_id = None;
        let stale = crate::orchestration::adapters::task_binding(&saved).unwrap();
        assert!(tasks::validate_binding(&s, &stale)
            .unwrap_err()
            .message
            .contains("connection"));
        let authority = &fingerprints[saved.session_id.as_ref().unwrap()];
        for recovered in [
            refresh_scope(&s, &saved, authority).unwrap(),
            readopt_scope(&s, &saved, authority, true).unwrap(),
        ] {
            assert_eq!(recovered.connection_id, source.connection_id);
            let binding = crate::orchestration::adapters::task_binding(&recovered).unwrap();
            tasks::validate_binding(&s, &binding).unwrap();
        }
    }
    #[test]
    fn mission_cannot_upgrade_edit_or_network_permissions() {
        let (_temp, s, _ws, session) = fixture();
        let source = tasks::binding(&s, &session).unwrap();
        let policy = Policy {
            allow_edits: true,
            ..Policy::default()
        };
        assert!(roles(&s, &source, "edit", "Mission", &policy).is_err());
        let policy = Policy {
            command_network: true,
            ..Policy::default()
        };
        assert!(roles(&s, &source, "network", "Mission", &policy).is_err());
    }
    #[test]
    fn permission_changes_are_distinct_from_evolving_research_context() {
        let (_temp, s, _ws, session) = fixture();
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, fp, _) = roles(&s, &source, "roles", "Mission", &Policy::default()).unwrap();
        let scope = &scopes[0];
        let id = scope.session_id.as_ref().unwrap();
        tasks::deliver(
            &s,
            id,
            "retained-finding",
            json!({"finding":"An explicit new counterexample"}),
        )
        .unwrap();
        assert!(refresh_scope(&s, scope, &fp[id]).is_ok());
        let current = s.session_snapshot(id).unwrap().session;
        let mut overrides = current.overrides;
        overrides["commandNetwork"] = json!(true);
        s.update_session(UpdateSessionRequest {
            session_id: id.clone(),
            expected_revision: current.revision,
            operation_id: "changed-network".into(),
            title: None,
            draft: None,
            overrides: Some(overrides),
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
        assert!(refresh_scope(&s, scope, &fp[id]).is_err());
    }
    /// Lists these modules in a role's preset, as a researcher editing it would.
    fn list_modules(s: &Store, session: &str, modules: &[&str]) {
        let h = research::resolve_harness(s, session).unwrap();
        let mut listed = h.preset.modules.clone();
        listed.extend(modules.iter().map(|m| m.to_string()));
        let workspace = s.session_snapshot(session).unwrap().session.workspace_id;
        let preset = research::harness_catalog(s, workspace.as_deref())
            .unwrap()
            .presets
            .into_iter()
            .find(|p| p.id == h.preset.id)
            .unwrap();
        research::update_preset(
            s,
            research::UpdatePresetRequest {
                base_prompt: None,
                preset_id: preset.id,
                expected_revision: preset.revision,
                name: preset.name,
                description: preset.description,
                instructions: preset.instructions,
                modules: listed,
                operation_id: format!("list-modules-{}", modules.join("-")),
            },
        )
        .unwrap();
    }
    fn set_mode(s: &Store, session: &str, mode: &str) {
        let current = s.session_snapshot(session).unwrap().session;
        let mut overrides = current.overrides;
        overrides["mode"] = json!(mode);
        s.update_session(UpdateSessionRequest {
            session_id: session.into(),
            expected_revision: current.revision,
            operation_id: format!("mode-{mode}"),
            title: None,
            draft: None,
            overrides: Some(overrides),
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    }
    /// A profile in this project passes its test, as the end of a test run records.
    fn profile_passes(s: &Store, ws: &str, root: &std::path::Path) {
        let profile = research::save_execution_profile(
            s,
            research::SaveExecutionProfileRequest {
                profile_id: None,
                workspace_id: ws.into(),
                name: "Tested".into(),
                adapter: "command".into(),
                argv: vec!["/usr/bin/true".into()],
                cwd: root.to_string_lossy().into(),
                environment: json!({}),
                inputs: Vec::new(),
                timeout_seconds: 30,
                outputs: Vec::new(),
                expected_revision: None,
                operation_id: "tested-profile".into(),
            },
        )
        .unwrap();
        s.connection()
            .unwrap()
            .execute(
                "UPDATE execution_profiles SET test_status='passed' WHERE id=?1",
                [&profile.id],
            )
            .unwrap();
    }
    #[test]
    fn a_profile_passing_mid_run_neither_stops_a_role_nor_gives_it_the_run_tool() {
        let (temp, s, ws, session) = fixture();
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, fp, _) = roles(&s, &source, "tested", "Mission", &Policy::default()).unwrap();
        // The widest case: a role that is in Edit with the module listed.
        let role = scopes[0].session_id.clone().unwrap();
        list_modules(&s, &role, &["research_execution"]);
        set_mode(&s, &role, "edit");
        let saved = authority(&s, &role).unwrap();
        for scope in &scopes[1..] {
            let id = scope.session_id.as_ref().unwrap();
            assert_eq!(authority(&s, id).unwrap(), fp[id]);
        }

        profile_passes(&s, &ws, &temp.path().join("project"));

        assert_eq!(authority(&s, &role).unwrap(), saved);
        let h = research::resolve_harness(&s, &role).unwrap();
        assert!(!h.enabled_modules.iter().any(|m| m == "research_execution"));
        assert!(!h
            .dynamic_tools
            .iter()
            .any(|t| t["name"] == "workbench_research_run"));
        for scope in &scopes[1..] {
            let id = scope.session_id.as_ref().unwrap();
            refresh_scope(&s, scope, &fp[id]).unwrap();
            readopt_scope(&s, scope, &fp[id], true).unwrap();
        }
        // Outside a role the same preset and mode do gain the tool.
        let plain = s
            .create_session(CreateSessionRequest {
                workspace_id: Some(ws),
                title: "Interactive".into(),
                operation_id: "interactive".into(),
            })
            .unwrap()
            .record;
        let preset = research::resolve_harness(&s, &role).unwrap().preset.id;
        s.update_session(UpdateSessionRequest {
            session_id: plain.id.clone(),
            expected_revision: plain.revision,
            operation_id: "interactive-setup".into(),
            title: None,
            draft: None,
            overrides: Some(json!({"mode":"edit"})),
            archived: None,
            preset_id: Some(preset),
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
        assert!(research::resolve_harness(&s, &plain.id)
            .unwrap()
            .enabled_modules
            .iter()
            .any(|m| m == "research_execution"));
    }
    #[test]
    fn a_new_read_only_module_leaves_a_run_alone_but_real_access_changes_stop_it() {
        let (_temp, s, _ws, session) = fixture();
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, fp, _) = roles(&s, &source, "reach", "Mission", &Policy::default()).unwrap();
        let scope = &scopes[0];
        let id = scope.session_id.as_ref().unwrap();
        list_modules(&s, id, &["evidence_inspector"]);
        refresh_scope(&s, scope, &fp[id]).unwrap();

        // Proposing automations is what the mission's preset took away.
        list_modules(&s, id, &["task_tools"]);
        assert!(refresh_scope(&s, scope, &fp[id]).is_err());
        assert!(readopt_scope(&s, scope, &fp[id], true).is_err());

        let other = &scopes[1];
        let other_id = other.session_id.as_ref().unwrap();
        set_mode(&s, other_id, "edit");
        assert!(refresh_scope(&s, other, &fp[other_id]).is_err());
        assert!(readopt_scope(&s, other, &fp[other_id], true).is_err());
    }
    #[test]
    fn a_run_saved_with_the_earlier_format_keeps_its_comparison() {
        let (_temp, s, _ws, session) = fixture();
        let source = tasks::binding(&s, &session).unwrap();
        let (scopes, _, _) = roles(&s, &source, "saved-v2", "Mission", &Policy::default()).unwrap();
        let scope = &scopes[0];
        let id = scope.session_id.as_ref().unwrap();
        let saved = authority_v2(&s, id).unwrap();
        assert!(saved.starts_with("access-v2:"));
        refresh_scope(&s, scope, &saved).unwrap();
        // That format counts every module, so this still stops such a run.
        list_modules(&s, id, &["evidence_inspector"]);
        assert!(refresh_scope(&s, scope, &saved).is_err());
    }
    #[test]
    fn exact_sources_cannot_cross_projects_or_invent_revisions() {
        let (_temp, s, ws, _session) = fixture();
        let reference = desk::ResearchObjectRef {
            kind: "result".into(),
            id: "invented-result".into(),
            revision: "invented-revision".into(),
            start: None,
            end: None,
        };
        assert!(sources(&s, &ws, &[reference]).is_err());
    }
    #[test]
    fn change_signals_are_scoped_and_consumed_from_a_durable_cursor() {
        let (_temp, s, ws, _session) = fixture();
        let monitor = super::super::programs::monitors::save(
            &s,
            &ws,
            "Result changes",
            super::super::programs::monitors::Monitor {
                kind: "results".into(),
                target: String::new(),
                interval_seconds: 60,
                notify: false,
                network_consent: false,
            },
            "monitor",
        )
        .unwrap();
        for (at, value) in [(10, 1), (20, 2)] {
            super::super::programs::monitors::record_outcome(
                &s,
                &ws,
                &monitor.id,
                at / 10,
                Ok(json!({"value":value})),
                at,
            )
            .unwrap();
        }
        let (cursor, events) = changes(&s, &ws, std::slice::from_ref(&monitor.id), 0).unwrap();
        assert_eq!(events.len(), 1);
        assert!(changes(&s, &ws, std::slice::from_ref(&monitor.id), cursor)
            .unwrap()
            .1
            .is_empty());
        assert!(changes(&s, &ws, &[], 0).unwrap().1.is_empty());
        let ids = std::slice::from_ref(&monitor.id);
        let mut snapshots = watch_snapshots(&s, &ws, ids).unwrap();
        let mut cursor = cursor;
        for (at, value) in [(30, 1), (40, 2), (50, 1)] {
            super::super::programs::monitors::record_outcome(
                &s,
                &ws,
                &monitor.id,
                at / 10,
                Ok(json!({"value":value})),
                at,
            )
            .unwrap();
            let (next, mut events) = changes(&s, &ws, ids, cursor).unwrap();
            let observed = watch_snapshots(&s, &ws, ids).unwrap();
            append_snapshot_changes(&snapshots, &observed, &mut events);
            assert_eq!(
                events.len(),
                1,
                "A return to a previously seen state must wake a mission"
            );
            let mut duplicates = Vec::new();
            append_snapshot_changes(&observed, &observed, &mut duplicates);
            assert!(duplicates.is_empty());
            snapshots = observed;
            cursor = next;
        }
    }
    #[cfg(unix)] // Unix tools or journalled project writes
    #[test]
    fn authorized_parameter_variants_run_from_the_capture_after_live_script_changes() {
        let (temp, s, ws, _session) = fixture();
        let root = temp.path().join("project");
        let script="import json, os\np=json.load(open(os.environ['PIPELINE_PARAMETERS_FILE']))\njson.dump({'value':p['x']**2},open('results.json','w'))\n";
        std::fs::write(root.join("analysis.py"), script).unwrap();
        let profile = research::save_execution_profile(
            &s,
            research::SaveExecutionProfileRequest {
                profile_id: None,
                workspace_id: ws.clone(),
                name: "Captured quadratic".into(),
                adapter: "command".into(),
                argv: vec!["/usr/bin/python3".into(), "analysis.py".into()],
                cwd: root.to_string_lossy().into(),
                environment: json!({}),
                inputs: vec!["analysis.py".into()],
                timeout_seconds: 30,
                outputs: vec!["results.json".into()],
                expected_revision: None,
                operation_id: "profile".into(),
            },
        )
        .unwrap();
        let base = research::execution_plan::capture(
            &s,
            research::execution_plan::CapturePlanRequest {
                research_inputs: Vec::new(),
                profile_id: profile.id.clone(),
                parameters: json!({"x":1}),
                random_seed: None,
                toolchain_version: "Fixture Python; executable identity captured".into(),
                operation_id: "capture".into(),
            },
        )
        .unwrap();
        let grid = super::super::programs::experiments::prepare(
            &s,
            super::super::programs::experiments::Prepare {
                workspace_id: ws.clone(),
                title: "Two variants".into(),
                question: "Compare two values".into(),
                base_plan_id: base.id,
                factors: vec![super::super::programs::experiments::Factor {
                    name: "x".into(),
                    values: vec![json!(2), json!(3)],
                }],
                exclusions: Vec::new(),
                interpretation: "Test exact parameter substitution".into(),
                max_runs: 2,
                max_seconds: 60,
                operation_id: "grid".into(),
            },
        )
        .unwrap();
        let policy = Policy {
            experiment_ids: vec![grid.id],
            ..Policy::default()
        };
        let caps = capabilities(&s, &ws, &policy).unwrap();
        assert_eq!(caps.len(), 2);
        authorize_experiments(&s, &ws, &caps).unwrap();
        std::fs::write(
            root.join("analysis.py"),
            "raise RuntimeError('This live script must not run')\n",
        )
        .unwrap();
        for cap in caps {
            let receipt = research::run_execution(
                &s,
                research::RunExecutionRequest {
                    profile_id: profile.id.clone(),
                    plan_id: Some(cap.id.clone()),
                    session_id: None,
                    test_only: true,
                    operation_id: format!("mission-fixture-{}", cap.id),
                },
            )
            .unwrap();
            assert_eq!(receipt.outcome, "completed");
            let output: Value = serde_json::from_slice(
                &std::fs::read(std::path::Path::new(&receipt.cwd).join("results.json")).unwrap(),
            )
            .unwrap();
            let x = cap.parameters["x"].as_i64().unwrap();
            assert_eq!(output["value"], x * x);
        }
    }
}
