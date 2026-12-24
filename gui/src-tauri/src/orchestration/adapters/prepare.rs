//! Immutable adapter preparation and owning-runtime availability.
use crate::orchestration::{
    definition::{Action, Binding, Chain, Step},
    store::{err, Result, Scope},
};
use crate::workbench::{
    project::conversation_copy, research::resolve_automation_harness, runtime::run_store,
    store::WorkbenchError, tasks,
};
use serde_json::Value;

pub async fn prepare(chain: &Chain, session: Option<String>, inputs: &Value) -> Result<Scope> {
    prepare_with(chain, session, inputs, &Scope::default()).await
}

/// Prepares new steps for a schedule. The workflows, checks and plans in
/// `known` stay as they were approved, so one that has since been deleted or
/// changed doesn't stand in the way.
pub async fn prepare_with(
    chain: &Chain,
    session: Option<String>,
    inputs: &Value,
    known: &Scope,
) -> Result<Scope> {
    crate::orchestration::definition::validate(chain)?;
    let mut scope = Scope::default();
    if let Some(session) = session {
        let revises = revises_file(chain);
        let (binding, display) = run_store(move |s| {
            let binding = tasks::binding(&s, &session)?;
            let snapshot = s.session_snapshot(&session)?;
            if revises && resolve_automation_harness(&s, &session)?.mode != "edit" {
                return Err(WorkbenchError::invalid("This automation revises a file in the conversation's folder. Turn on Allow edits in that conversation, or choose another conversation."));
            }
            Ok((binding, snapshot))
        })
        .await
        .map_err(|e| e.message)?;
        if check_misses_edits(chain, Some(&binding.session_id)).await? {
            return Err(CHECK_MISSES_EDITS.into());
        }
        scope.conversation_title = Some(display.session.title);
        scope.project_name = display.workspace.map(|workspace| workspace.name);
        scope.root_identity = Some(binding.root_identity);
        scope.session_id = Some(binding.session_id);
        scope.workspace_id = binding.workspace_id;
        scope.session_cursor = Some(binding.cursor);
        scope.harness_fingerprint = Some(binding.harness_fingerprint);
        scope.connection_id = binding.connection_id;
        scope.runtime_root = Some(binding.runtime_root);
        scope.permission_profile = binding.permission_profile;
        scope.preset_id = binding.preset_id;
        scope.access = binding.access;
        scope.reach = binding.reach;
    }
    let mut all = Vec::new();
    flatten(&chain.steps, &mut all);
    for step in all {
        match &step.action {
            Action::LiteratureLookup { .. } => {
                let ws = scope
                    .workspace_id
                    .clone()
                    .ok_or("Literature lookup requires a project")?;
                if !run_store(move |s| crate::workbench::acquisition::network_enabled(&s, &ws))
                    .await
                    .map_err(|e| e.message)?
                {
                    return Err(
                        "Enable the project's literature acquisition before preparing this lookup"
                            .into(),
                    );
                }
            }
            Action::Workspace { .. } | Action::Deliver { .. } if scope.session_id.is_none() => {
                return Err("Choose a Workspace conversation for this chain".into())
            }
            Action::Review { profile_id, .. } => {
                let key = profile_id.clone();
                let pin = match known.profiles.get(profile_id) {
                    Some(pin) => pin.clone(),
                    None => tokio::task::spawn_blocking(move || {
                        crate::commands::orchestration::pin(&key)
                    })
                    .await
                    .map_err(err)??,
                };
                if let Action::Review { variables, .. } = &step.action {
                    let document =
                        crate::pipeline_config::parse_workflow_document_strict(&pin.workflow_json)?;
                    if document
                        .config
                        .variables
                        .iter()
                        .any(|v| v.secret && variables.contains_key(&v.key))
                    {
                        return Err("Secret Review variables cannot be stored in task definitions. Configure them in Review settings.".into());
                    }
                }
                let document =
                    crate::pipeline_config::parse_workflow_document_strict(&pin.workflow_json)?;
                let mut config = document.config.clone();
                crate::pipeline_config::apply_agent_defaults(&mut config, &pin.settings);
                let roster = crate::commands::model_roster::model_roster(
                    &pin.settings,
                    &config,
                    &document.config,
                    None,
                    false,
                );
                scope.review_models.insert(
                    profile_id.clone(),
                    serde_json::to_value(roster).map_err(err)?,
                );
                scope.profiles.insert(profile_id.clone(), pin);
            }
            Action::Check { profile_id } if known.checks.contains_key(profile_id) => {
                let pin = known.checks[profile_id].clone();
                scope.checks.insert(profile_id.clone(), pin);
            }
            Action::CapturedCheck { plan_id } if known.captured_checks.contains_key(plan_id) => {
                let pin = known.captured_checks[plan_id].clone();
                scope.captured_checks.insert(plan_id.clone(), pin);
            }
            Action::Check { profile_id } => {
                let workspace = scope
                    .workspace_id
                    .clone()
                    .ok_or("Checks require a Workspace project")?;
                let profile = profile_id.clone();
                let (name, preview) = run_store(move |s| {
                    let found =
                        crate::workbench::research::list_execution_profiles(&s, &workspace)?
                            .into_iter()
                            .find(|p| p.id == profile)
                            .ok_or_else(|| {
                                crate::workbench::store::WorkbenchError::invalid(
                                    "Choose a check from this conversation's project",
                                )
                            })?;
                    let preview = crate::workbench::research::preview_host_execution(&s, &profile)?;
                    Ok((found.name, preview))
                })
                .await
                .map_err(|e| e.message)?;
                if !preview.authorized {
                    return Err(format!(
                        "The check “{name}” needs your approval first. {}.",
                        crate::orchestration::APPROVE_CHECK
                    ));
                }
                scope.checks.insert(profile_id.clone(), preview.fingerprint);
            }
            Action::CapturedCheck { plan_id } => {
                let workspace = scope
                    .workspace_id
                    .clone()
                    .ok_or("Captured checks require a Workspace project")?;
                let plan = plan_id.clone();
                let status = run_store(move |s| {
                    crate::workbench::research::execution_plan::status(&s, &workspace, &plan)
                })
                .await
                .map_err(|e| e.message)?;
                if !status.authorized {
                    return Err(
                        "This automation uses a saved analysis plan that isn't approved. Replace that step with a check that runs one of the project's commands."
                            .into(),
                    );
                }
                scope
                    .captured_checks
                    .insert(plan_id.clone(), status.record.content_hash);
            }
            _ => {}
        }
    }
    if !inputs.is_object() {
        return Err("Task inputs must be an object".into());
    }
    Ok(scope)
}

pub const CHECK_MISSES_EDITS: &str = "This automation has an assistant step and a check. This conversation keeps edits in a review copy, but a check runs on your project folder, so it would not see them. Remove one of the two steps, or choose Direct edits under File changes in Assistant settings.";

/// Whether an assistant step and a check could both run while the conversation
/// keeps its edits in a review copy. A check always runs on the project folder,
/// so it can't see them. Asked when an automation is prepared and again before
/// its first step, for one saved earlier or whose conversation has changed.
pub async fn check_misses_edits(chain: &Chain, session: Option<&str>) -> Result<bool> {
    let mut steps = Vec::new();
    flatten(&chain.steps, &mut steps);
    let assistant = |s: &&Step| matches!(s.action, Action::Workspace { .. });
    let check = |s: &&Step| {
        matches!(
            s.action,
            Action::Check { .. } | Action::CapturedCheck { .. }
        )
    };
    let Some(session) = session
        .filter(|_| steps.iter().any(assistant) && steps.iter().any(check))
        .map(str::to_owned)
    else {
        return Ok(false);
    };
    run_store(move |s| {
        let snapshot = s.session_snapshot(&session)?;
        let harness = resolve_automation_harness(&s, &session)?;
        Ok(conversation_copy::has_own_copy(&snapshot)
            || conversation_copy::gets_copy(&snapshot, &harness.mode, &harness.file_mode))
    })
    .await
    .map_err(|e| e.message)
}

/// Whether the assistant has to change a file for this automation to finish: a
/// step saves a file only if it changed, and nothing but the conversation could
/// have changed it. A check can write files itself.
pub fn revises_file(chain: &Chain) -> bool {
    let mut steps = Vec::new();
    flatten(&chain.steps, &mut steps);
    let checks = steps.iter().any(|s| {
        matches!(
            s.action,
            Action::Check { .. } | Action::CapturedCheck { .. }
        )
    });
    !checks && steps.iter().any(|s| saves_changed_file(&s.action))
}

/// A **Save a version** step that reads a file in the conversation's folder
/// and refuses one that didn't change.
pub fn saves_changed_file(action: &Action) -> bool {
    matches!(action, Action::Snapshot { input: Binding::Literal { value }, require_change: true, .. } if value.get("path").is_some())
}

/// Each run of a schedule gets a review copy of its own, except in a conversation
/// that works on one edit the researcher started. There every run would build on
/// edits nobody has accepted, so a revision can't repeat.
pub async fn refuse_repeated_edits(chain: &Chain, scope: &Scope) -> Result<()> {
    let Some(session) = scope.session_id.clone().filter(|_| revises_file(chain)) else {
        return Ok(());
    };
    let copy = run_store(move |s| {
        Ok(conversation_copy::has_own_copy(
            &s.session_snapshot(&session)?,
        ))
    })
    .await
    .map_err(|e| e.message)?;
    if copy {
        return Err("This conversation works on one edit, so a revision in it can't repeat: each run would build on edits you haven't accepted. Choose Now or Later, or another conversation.".into());
    }
    Ok(())
}

/// Pins each check to what it would run now, but only where the researcher has
/// approved exactly that. A check they have not approved keeps its old pin, so
/// the step stays refused, and its id is returned.
pub async fn repin_checks(scope: &mut Scope) -> Result<Vec<String>> {
    let Some(workspace) = scope.workspace_id.clone() else {
        return Ok(Vec::new());
    };
    let checks: Vec<_> = scope.checks.keys().cloned().collect();
    let plans: Vec<_> = scope.captured_checks.keys().cloned().collect();
    if checks.is_empty() && plans.is_empty() {
        return Ok(Vec::new());
    }
    let (approved_checks, approved_plans) = run_store(move |s| {
        let profiles = crate::workbench::research::list_execution_profiles(&s, &workspace)?;
        let mut approved_checks = Vec::new();
        for id in checks
            .into_iter()
            .filter(|id| profiles.iter().any(|p| &p.id == id))
        {
            // A declared input that is missing makes the preview an error.
            match crate::workbench::research::preview_host_execution(&s, &id) {
                Ok(preview) if preview.authorized => {
                    approved_checks.push((id, preview.fingerprint))
                }
                _ => {}
            }
        }
        let mut approved_plans = Vec::new();
        for id in plans {
            match crate::workbench::research::execution_plan::status(&s, &workspace, &id) {
                Ok(status) if status.authorized => {
                    approved_plans.push((id, status.record.content_hash))
                }
                _ => {}
            }
        }
        Ok((approved_checks, approved_plans))
    })
    .await
    .map_err(|e| e.message)?;
    let mut refused: Vec<_> = scope.checks.keys().cloned().collect();
    refused.extend(scope.captured_checks.keys().cloned());
    refused.retain(|id| {
        !approved_checks
            .iter()
            .chain(&approved_plans)
            .any(|(approved, _)| approved == id)
    });
    scope.checks.extend(approved_checks);
    scope.captured_checks.extend(approved_plans);
    Ok(refused)
}

/// The scope with the folder the conversation's files are in now, for reading the
/// file `input` names: its review copy while it has one, otherwise the project
/// folder the automation remembers. The path becomes relative to that folder.
/// `starting` first brings a copy up to date, as the run's first message will,
/// so a version saved before it holds the same text.
pub async fn working_folder(
    scope: &Scope,
    mut input: Value,
    starting: bool,
) -> Result<(Scope, Value)> {
    let mut working = scope.clone();
    let (Some(session), Some(root), Some(identity), Some(path)) = (
        scope.session_id.clone(),
        scope.runtime_root.clone(),
        scope.root_identity.clone(),
        input["path"].as_str().map(str::to_owned),
    ) else {
        return Ok((working, input));
    };
    let (root, identity, path) = run_store(move |s| {
        tasks::working_folder(&s, &session, (&root, &identity), &path, starting)
    })
    .await
    .map_err(|e| e.message)?;
    working.runtime_root = Some(root);
    working.root_identity = Some(identity);
    input["path"] = Value::String(path);
    Ok((working, input))
}

pub(crate) fn flatten<'a>(steps: &'a [Step], out: &mut Vec<&'a Step>) {
    for step in steps {
        out.push(step);
        match &step.action {
            Action::If {
                then_steps,
                else_steps,
                ..
            } => {
                flatten(then_steps, out);
                flatten(else_steps, out);
            }
            Action::Repeat { steps, .. }
            | Action::While { steps, .. }
            | Action::ForEach { steps, .. } => flatten(steps, out),
            Action::Parallel { branches } => {
                for branch in branches {
                    flatten(branch, out);
                }
            }
            Action::Chain { chain } => flatten(&chain.steps, out),
            _ => {}
        }
    }
}

pub fn task_binding(scope: &Scope) -> Result<tasks::TaskBinding> {
    Ok(tasks::TaskBinding {
        connection_id: scope.connection_id,
        session_id: scope.session_id.clone().ok_or("No conversation selected")?,
        workspace_id: scope.workspace_id.clone(),
        cursor: scope.session_cursor.clone().unwrap_or_default(),
        harness_fingerprint: scope
            .harness_fingerprint
            .clone()
            .ok_or("No research settings snapshot")?,
        root_identity: scope
            .root_identity
            .clone()
            .ok_or("Task root identity is missing; refresh context")?,
        runtime_root: scope
            .runtime_root
            .clone()
            .ok_or("No Workspace runtime root")?,
        permission_profile: scope.permission_profile.clone(),
        preset_id: scope.preset_id.clone(),
        access: scope.access.clone(),
        reach: scope.reach.clone(),
        follows: false,
    })
}

pub fn available(action: &Action, scope: &Scope) -> bool {
    match action {
        Action::Workspace { .. }
        | Action::Check { .. }
        | Action::CapturedCheck { .. }
        | Action::Deliver { .. } => {
            // Only the step's own conversation can be busy for it.
            scope
                .session_id
                .as_deref()
                .is_none_or(crate::workbench::runtime::task_turn_available)
                && !scope
                    .workspace_id
                    .as_deref()
                    .is_some_and(crate::workbench::research::jobs::workspace_busy)
        }
        Action::Review { .. } => crate::commands::orchestration::available(),
        _ => true,
    }
}
