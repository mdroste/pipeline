//! The app commands of a research discovery.
use super::{
    account, adapters, budget, check_artifacts, export, notify, now, release_action_role, research,
    run_store, save, storage, store, validate, workspace, Candidate, Coordinator, Definition,
    Phase, Portfolio, Result, Run, Summary, REJECTED,
};
use crate::orchestration::managed::{end_owner, Owner};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Start {
    pub definition: Definition,
    pub session_id: Option<String>,
    pub project_root: Option<String>,
    pub operation_id: String,
}
#[tauri::command]
pub fn discovery_budget_preview(mut definition: Definition) -> Result<budget::Preview> {
    // A researcher can size the portfolio before writing the brief.
    if definition.prompt.trim().is_empty() {
        definition.prompt = "Preview".into();
    }
    validate::definition(&definition)?;
    Ok(budget::preview(&definition))
}

#[tauri::command]
pub async fn discovery_start(app: tauri::AppHandle, request: Start) -> Result<Value> {
    validate::definition(&request.definition)?;
    validate::text(&request.operation_id, 128)?;
    let c = super::super::manager(app).await?;
    let _gate = c.gate.lock().await;
    // Preserve replay fingerprints for saved operations from before folder selection.
    let fp = if request.project_root.is_some() {
        store::hash(&(
            &request.definition,
            &request.session_id,
            &request.project_root,
        ))?
    } else {
        store::hash(&(&request.definition, &request.session_id))?
    };
    let op = request.operation_id.clone();
    let fingerprint = fp.clone();
    if let Some(r) = c
        .db(move |s| storage::previous(&s, &op, &fingerprint))
        .await?
    {
        return c
            .db(move |s| storage::load(&s, &r.id).map(|p| export::view(&p)))
            .await;
    }
    let operation = request.operation_id.clone();
    let selected = request.session_id.clone();
    let project_root = request.project_root.clone();
    let acquire = request.definition.acquire_literature;
    let title = request
        .definition
        .prompt
        .chars()
        .take(80)
        .collect::<String>();
    let idea_agents = request.definition.idea_agents;
    let (binding, authority, context) = run_store(move |s| {
        let session = if let Some(id) = selected {
            id
        } else {
            workspace::source(&s, &operation, &title, acquire, project_root.as_deref())?
        };
        let b = crate::workbench::tasks::binding(&s, &session)?;
        crate::workbench::tasks::validate_binding(&s, &b)?;
        if idea_agents > 0 && !matches!(b.connection_id, Some(crate::connections::ConnectionId::Chatgpt | crate::connections::ConnectionId::ClaudeCode | crate::connections::ConnectionId::ClaudeCodeApi)) {
            return Err(crate::workbench::store::WorkbenchError::invalid("Idea subagents require a ChatGPT or Claude Code conversation. Choose one or set Idea subagents to 0."));
        }
        let h = crate::workbench::research::resolve_harness(&s, &session)?;
        Ok((
            b,
            research::source_authority(&s, &session)?,
            h.context_preview,
        ))
    })
    .await
    .map_err(|e| e.message)?;
    let ws = binding
        .workspace_id
        .clone()
        .ok_or("Choose a conversation in a project")?;
    if request.definition.acquire_literature {
        let ws = ws.clone();
        if !run_store(move |s| crate::workbench::acquisition::network_enabled(&s, &ws))
            .await
            .map_err(|e| e.message)?
        {
            return Err("Enable literature acquisition in this project's Library before choosing remote literature search".into());
        }
    }
    let mut scope = store::Scope {
        session_id: Some(binding.session_id.clone()),
        workspace_id: Some(ws.clone()),
        session_cursor: Some(binding.cursor),
        harness_fingerprint: Some(binding.harness_fingerprint),
        connection_id: binding.connection_id,
        root_identity: Some(binding.root_identity),
        runtime_root: Some(binding.runtime_root),
        ..store::Scope::default()
    };
    if let Some(id) = &request.definition.review_profile_id {
        let key = id.clone();
        let pin = tokio::task::spawn_blocking(move || crate::commands::orchestration::pin(&key))
            .await
            .map_err(store::err)??;
        scope.profiles.insert(id.clone(), pin);
    }
    let mut paths = Vec::new();
    for path in &request.definition.input_paths {
        paths.push(adapters::working_folder(&scope, json!({"path":path}), false).await?);
    }
    let input_artifacts = c
        .db(move |s| {
            let mut inputs = BTreeMap::new();
            for (i, (folder, file)) in paths.into_iter().enumerate() {
                let basename = file["path"]
                    .as_str()
                    .and_then(|path| std::path::Path::new(path).file_name())
                    .and_then(|p| p.to_str())
                    .ok_or("Input file name missing")?
                    .to_owned();
                let name = format!("input-{}-{basename}", i + 1);
                let artifact = adapters::snapshot(&s, &folder, file, &basename)?;
                if artifact["kind"] != "artifact" {
                    return Err("Choose individual research input files, not a folder".into());
                }
                inputs.insert(name, artifact);
            }
            check_artifacts(&inputs)?;
            Ok(inputs)
        })
        .await?;
    let time = now();
    let r = Run {
        id: store::id(),
        revision: 0,
        deadline_at: time + i64::from(request.definition.deadline_hours) * 3600,
        definition: request.definition,
        workspace_id: ws,
        source_session_id: binding.session_id,
        source_scope: scope,
        source_authority: authority,
        source_context: context.chars().take(24000).collect(),
        input_artifacts,
        catalog_revision: crate::auto_review::catalog_revision().into(),
        state: "running".into(),
        reason: "Identifying the field and appropriate research standards".into(),
        phase: Phase::Orient,
        orientation: None,
        specialists: Vec::new(),
        literature: Vec::new(),
        idea_seeds: Vec::new(),
        deep_candidates: Vec::new(),
        selection: None,
        selection_hash: None,
        selected: Vec::new(),
        ranking: Vec::new(),
        actions_reserved: 0,
        active_seconds: 0,
        active_child: None,
        retry_at: None,
        active_scope: None,
        replacements: 0,
        repairs: 0,
        created_at: time,
        updated_at: time,
        due_at: Some(time),
        stop_outcome: None,
        selection_since: None,
    };
    let copy = r.clone();
    c.db(move |s| storage::create(&s, &copy, &request.operation_id, &fp))
        .await?;
    notify(&c, &r, &r.state);
    Ok(export::view(&Portfolio {
        run: r,
        candidates: Vec::new(),
        papers: Vec::new(),
    }))
}
#[tauri::command]
pub async fn discovery_list(
    app: tauri::AppHandle,
    workspace_id: Option<String>,
    offset: Option<u32>,
) -> Result<Vec<Summary>> {
    super::super::manager(app)
        .await?
        .db(move |s| storage::list(&s, workspace_id.as_deref(), offset.unwrap_or(0)))
        .await
}
#[tauri::command]
pub async fn discovery_get(app: tauri::AppHandle, id: String) -> Result<Value> {
    super::super::manager(app)
        .await?
        .db(move |s| storage::load(&s, &id).map(|p| export::view(&p)))
        .await
}
#[tauri::command]
pub async fn discovery_candidates(
    app: tauri::AppHandle,
    id: String,
    offset: Option<usize>,
) -> Result<Vec<Candidate>> {
    super::super::manager(app)
        .await?
        .db(move |s| {
            Ok(storage::load(&s, &id)?
                .candidates
                .into_iter()
                .skip(offset.unwrap_or(0))
                .take(25)
                .collect())
        })
        .await
}
#[tauri::command]
pub async fn discovery_paper(
    app: tauri::AppHandle,
    id: String,
    candidate_id: u32,
) -> Result<Value> {
    let c = super::super::manager(app).await?;
    let p = c
        .db(move |s| {
            Ok(storage::load(&s, &id)?
                .papers
                .into_iter()
                .find(|p| p.candidate_id == candidate_id)
                .ok_or("Paper unavailable")?)
        })
        .await?;
    // Reading every manuscript version back is file work: keep it off the
    // coordinator's two database workers.
    let s = c.store.clone();
    tokio::task::spawn_blocking(move || {
        Ok(json!({"candidateId":p.candidate_id,"state":p.state,"reason":p.reason,"rounds":p.rounds,"infeasibility":p.infeasibility,"challenges":p.challenges,"evidence":p.evidence,"versions":super::artifacts::full_versions(&s,&p),"assessment":p.assessment}))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn discovery_select(
    app: tauri::AppHandle,
    id: String,
    selection_hash: String,
    candidate_ids: Vec<u32>,
    operation_id: String,
) -> Result<Value> {
    let c = super::super::manager(app).await?;
    let _gate = c.gate.lock().await;
    let mut p = c.db(move |s| storage::load(&s, &id)).await?;
    p = c
        .db(move |s| {
            storage::select(&s, &mut p, &selection_hash, candidate_ids, &operation_id)?;
            Ok(p)
        })
        .await?;
    notify(&c, &p.run, &p.run.state);
    Ok(export::view(&p))
}
#[tauri::command]
pub async fn discovery_control(
    app: tauri::AppHandle,
    id: String,
    revision: i64,
    action: String,
) -> Result<Value> {
    let c = super::super::manager(app).await?;
    let _gate = c.gate.lock().await;
    let mut p = c.db(move |s| storage::load(&s, &id)).await?;
    if p.run.revision != revision {
        return Err("This research discovery changed; reload before continuing".into());
    }
    let mut adopted = None;
    match action.as_str() {
        "pause" if matches!(p.run.state.as_str(), "running" | "awaitingSelection") => {
            p.run.state = "paused".into();
            p.run.reason = "Paused; active work will settle and be retained".into();
            if let Some(id) = p.run.active_child.clone() {
                c.db(move |s| crate::orchestration::managed::pause_child(&s, &id))
                    .await?;
            }
            p.run.retry_at = None;
            p.run.due_at = None;
        }
        "resume" if p.run.state == "paused" => {
            if p.run.deadline_passed() {
                return Err("This automation's elapsed deadline has passed".into());
            }
            p.run.state = if p.run.phase == Phase::Select {
                "awaitingSelection"
            } else {
                "running"
            }
            .into();
            p.run.reason = "Resuming within the original limits".into();
            p.run.due_at = Some(now());
            if let Some(id) = p.run.active_child.clone() {
                c.db(move |s| {
                    let mut r = s.get(&id)?;
                    if r.state == "paused" {
                        r.state = "queued".into();
                        r.due_at = Some(now());
                        s.save(&mut r, "resumed", "Owning automation resumed")?;
                    }
                    Ok(())
                })
                .await?;
            }
        }
        "tryNow" if p.run.state == "running" && p.run.retry_at.is_some() => {
            let id = p.run.active_child.clone().ok_or("No action to try again")?;
            p.run.reason = c
                .db(move |s| crate::orchestration::managed::hurry_child(&s, &id))
                .await?;
            p.run.retry_at = None;
            p.run.due_at = Some(now() + 60);
        }
        "retry" if p.run.state == "attention" => adopted = retry(&c, &mut p).await?,
        "stop" if !p.run.terminal() => {
            end_owner(
                &c,
                Owner {
                    state: &mut p.run.state,
                    stop_outcome: &mut p.run.stop_outcome,
                    due_at: &mut p.run.due_at,
                    active_child: &p.run.active_child,
                },
                "cancelled",
                2,
            )
            .await?;
            p.run.reason = "Stopped by the researcher; recorded work is retained".into();
        }
        _ => return Err("This control is unavailable in the current state".into()),
    }
    save(&c, &mut p, &action, adopted).await?;
    if p.run.terminal() {
        let id = p.run.id.clone();
        run_store(move |s| workspace::revoke(&s, &id))
            .await
            .map_err(|e| e.message)?;
    }
    Ok(export::view(&p))
}
/// An explicit retry closes out the failed child, charging its active time,
/// and returns its id so the save marks it adopted.
pub(super) async fn retry(c: &Coordinator, p: &mut Portfolio) -> Result<Option<String>> {
    if p.run.deadline_passed() {
        return Err("This automation's elapsed deadline has passed".into());
    }
    let child = match p.run.active_child.clone() {
        Some(id) => Some(c.db(move |s| s.get(&id)).await?),
        None => None,
    };
    if child.iter().any(|child| {
        child
            .progress
            .receipts
            .values()
            .any(|r| r.state == "running")
    }) {
        return Err("The previous step is still stopping. Try again in a moment.".into());
    }
    // Adopt the source conversation's current state; permissions,
    // selected context and the folder still cannot change silently.
    let source = p.run.source_scope.clone();
    let expected = p.run.source_authority.clone();
    p.run.source_scope = run_store(move |s| research::readopt_scope(&s, &source, &expected, false))
        .await
        .map_err(|e| e.message)?;
    if let Some(old) = child
        .as_ref()
        .filter(|r| r.progress.receipts.values().any(|a| a.state == "unknown"))
    {
        c.settle_turns(old).await;
        let mut recovered = old.clone();
        if c.recover_results(&mut recovered).await? {
            return Err(
                "The original action is still running. Check saved results before retrying.".into(),
            );
        }
        if recovered
            .progress
            .receipts
            .values()
            .all(|a| a.state == "completed")
        {
            // Keep the same child attached. The normal advance path will adopt
            // its journal; no new action or budget reservation is needed.
            p.run.state = "running".into();
            p.run.due_at = Some(now());
            p.run.reason = "Continuing with the recorded result".into();
            return Ok(None);
        }
    }
    // A completed step whose files could not be saved keeps its reply. The
    // next tick reads it again, so no model call is repeated.
    if child
        .as_ref()
        .is_some_and(|c| c.state == "finished" && c.progress.outputs.get("action").is_some())
    {
        p.run.state = "running".into();
        p.run.reason = "Saving the step's recorded reply again".into();
        p.run.due_at = Some(now());
        return Ok(None);
    }
    if let Some(child) = &child {
        account(p, child);
        release_action_role(p, child).await;
    }
    // A failed author turn moved the paper's conversation past its recorded
    // cursor. Re-adopt it here or every later Retry is refused.
    let author = matches!(p.run.phase, Phase::Research { .. } | Phase::Draft { .. });
    if let Some(paper) = p.run.phase.paper().filter(|_| author) {
        let paper = p.papers.get_mut(paper).ok_or("Paper unavailable")?;
        if let (Some(scope), Some(fp)) = (paper.scope.clone(), paper.authority.clone()) {
            paper.scope = Some(
                run_store(move |s| research::readopt_scope(&s, &scope, &fp, true))
                    .await
                    .map_err(|e| e.message)?,
            );
        }
    }
    p.run.state = if p.run.phase == Phase::Select {
        "awaitingSelection"
    } else {
        "running"
    }
    .into();
    // The next attempt is told what was wrong with the last reply, and has its
    // repair turns again.
    p.run.reason = match p.run.reason.strip_prefix(REJECTED) {
        Some(rejected) => {
            p.run.repairs = 1;
            format!("Repair the response contract: {rejected}")
        }
        None => "Retry authorized with the current conversation state".into(),
    };
    p.run.due_at = Some(now());
    Ok(child.map(|child| child.id))
}
#[tauri::command]
pub async fn discovery_accept_assessment(
    app: tauri::AppHandle,
    id: String,
    revision: i64,
    candidate_id: u32,
    subject_version: String,
) -> Result<Value> {
    let c = super::super::manager(app).await?;
    let _gate = c.gate.lock().await;
    let mut p = c.db(move |s| storage::load(&s, &id)).await?;
    if p.run.revision != revision {
        return Err("Assessment changed; reload before accepting".into());
    }
    let record = p
        .papers
        .iter_mut()
        .find(|p| p.candidate_id == candidate_id)
        .and_then(|p| p.versions.last_mut())
        .and_then(|v| v.claim_record.as_mut())
        .ok_or("No current paper assessment to accept")?;
    record.accept(&subject_version)?;
    save(&c, &mut p, "assessmentAccepted", None).await?;
    Ok(export::view(&p))
}
#[tauri::command]
pub async fn discovery_export(
    app: tauri::AppHandle,
    id: String,
    format: String,
) -> Result<Option<String>> {
    /// One ZIP is built in memory at a time.
    static EXPORTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let c = super::super::manager(app.clone()).await?;
    let p = c.db(move |s| storage::load(&s, &id)).await?;
    let (ext, bytes) = match format.as_str() {
        "markdown" => ("md", export::report(&p).into_bytes()),
        "zip" => {
            // Reading and compressing up to 256 MiB of artifacts must not hold
            // one of the coordinator's two database workers.
            let _export = EXPORTS.acquire().await.map_err(|e| e.to_string())?;
            let s = c.store.clone();
            let bytes = tokio::task::spawn_blocking(move || export::bundle(&s, &p))
                .await
                .map_err(|e| e.to_string())??;
            ("zip", bytes)
        }
        _ => return Err("Choose Markdown or a research ZIP package".into()),
    };
    crate::commands::save_via_dialog(
        &app,
        &format!("research-discovery.{ext}"),
        "Research discovery",
        ext,
        bytes,
    )
    .await
}
#[tauri::command]
pub async fn discovery_events(
    app: tauri::AppHandle,
    id: String,
    after: Option<i64>,
) -> Result<Vec<store::Event>> {
    super::super::manager(app)
        .await?
        .db(move |s| storage::events(&s, &id, after.unwrap_or(0)))
        .await
}
