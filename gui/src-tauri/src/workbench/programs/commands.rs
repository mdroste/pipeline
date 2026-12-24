//! Narrow host facade; only this module crosses the blocking-store boundary.
use super::*;
use crate::workbench::{research, runtime as host};
#[derive(Debug, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Action {
    Choices,
    ExperimentPrepare {
        request: experiments::Prepare,
    },
    ExperimentStatus {
        id: String,
    },
    ExperimentControl {
        id: String,
        control: String,
        fingerprint: String,
    },
    ExperimentExport {
        id: String,
    },
    Table {
        spec: assets::AssetSpec,
        supersedes: Option<String>,
        operation_id: String,
    },
    FigurePlan {
        request: assets::FigureRequest,
    },
    FigureAdopt {
        recipe_id: String,
        execution_id: String,
        operation_id: String,
    },
    Artifact {
        id: String,
    },
    ExportArtifact {
        id: String,
        path: String,
    },
    Stage {
        record_id: String,
        artifact_id: String,
        checkpoint_id: String,
        path: String,
        expected_hash: Option<String>,
    },
    SaveSymbol {
        symbol: theory::Symbol,
        supersedes: Option<String>,
        operation_id: String,
    },
    Symbols,
    SymbolCandidates {
        source: ResearchObjectRef,
    },
    AssumptionBranch {
        request: theory::Branch,
    },
    TheoryCheck {
        request: theory::Check,
    },
    SaveCampaign {
        title: String,
        campaign: campaigns::Campaign,
        supersedes: Option<String>,
        operation_id: String,
    },
    CampaignStatus {
        id: String,
    },
    CampaignReview {
        id: String,
        anchors: Vec<String>,
        dependencies: Vec<String>,
    },
    ExportDeliverable {
        id: String,
        path: String,
    },
    Kits,
    InstallKit {
        kit_id: String,
        instructions: String,
        operation_id: String,
    },
    Assemble {
        outline: delivery::Outline,
        supersedes: Option<String>,
        operation_id: String,
    },
    Role {
        role: String,
        object: ResearchObjectRef,
        supersedes: Option<String>,
        operation_id: String,
    },
    Coauthor {
        title: String,
        brief: delivery::CoauthorBrief,
        supersedes: Option<String>,
        operation_id: String,
    },
    CapsulePreview {
        request: capsule::Export,
    },
    CapsuleExport {
        request: capsule::Export,
        fingerprint: String,
    },
    CapsuleInspect {
        path: String,
    },
    CapsuleImport {
        path: String,
        fingerprint: String,
        operation_id: String,
    },
    CapsuleBind {
        request: capsule::Bind,
    },
    CapsuleVerify {
        binding_id: String,
        execution_id: String,
    },
    SaveMonitor {
        title: String,
        monitor: monitors::Monitor,
        operation_id: String,
    },
    Monitors,
    MonitorControl {
        id: String,
        revision: i64,
        control: String,
    },
}
fn scope(expected: &str, actual: &str) -> WorkbenchResult<()> {
    if expected == actual {
        Ok(())
    } else {
        Err(WorkbenchError::invalid("Request project scope differs"))
    }
}
pub fn apply(store: &Store, ws: &str, action: Action) -> WorkbenchResult<Value> {
    store.workspace(ws)?;
    match action {
        Action::Choices => choices(store, ws),
        Action::ExperimentPrepare { request } => {
            scope(ws, &request.workspace_id)?;
            Ok(json!(experiments::prepare(store, request)?))
        }
        Action::ExperimentStatus { id } => experiments::status(store, ws, &id),
        Action::ExperimentControl {
            id,
            control,
            fingerprint,
        } => experiments::control(store, ws, &id, &control, &fingerprint),
        Action::ExperimentExport { id } => {
            let status = experiments::status(store, ws, &id)?;
            let artifact = blob(
                store,
                ws,
                &serde_json::to_vec_pretty(&status).map_err(err)?,
                "json",
            )?;
            Ok(json!(artifact))
        }
        Action::Table {
            spec,
            supersedes,
            operation_id,
        } => Ok(json!(assets::table(
            store,
            ws,
            spec,
            supersedes.as_deref(),
            &operation_id
        )?)),
        Action::FigurePlan { request } => {
            scope(ws, &request.workspace_id)?;
            Ok(json!(assets::figure_plan(store, request)?))
        }
        Action::FigureAdopt {
            recipe_id,
            execution_id,
            operation_id,
        } => Ok(json!(assets::adopt_figure(
            store,
            ws,
            &recipe_id,
            &execution_id,
            &operation_id
        )?)),
        Action::Artifact { id } => read_artifact(store, ws, &id),
        Action::ExportArtifact { id, path } => {
            export_artifact(store, ws, &id, &path)?;
            Ok(json!({"path":path}))
        }
        Action::Stage {
            record_id,
            artifact_id,
            checkpoint_id,
            path,
            expected_hash,
        } => assets::stage(
            store,
            ws,
            &record_id,
            &artifact_id,
            &checkpoint_id,
            &path,
            expected_hash.as_deref(),
        ),
        Action::SaveSymbol {
            symbol,
            supersedes,
            operation_id,
        } => Ok(json!(theory::save(
            store,
            ws,
            symbol,
            supersedes.as_deref(),
            &operation_id
        )?)),
        Action::Symbols => theory::collisions(store, ws),
        Action::SymbolCandidates { source } => theory::candidates(store, ws, source),
        Action::AssumptionBranch { request } => {
            scope(ws, &request.workspace_id)?;
            Ok(json!(theory::branch(store, request)?))
        }
        Action::TheoryCheck { request } => {
            scope(ws, &request.workspace_id)?;
            Ok(json!(theory::check(store, request)?))
        }
        Action::SaveCampaign {
            title,
            campaign,
            supersedes,
            operation_id,
        } => Ok(json!(campaigns::save(
            store,
            ws,
            &title,
            campaign,
            supersedes.as_deref(),
            &operation_id
        )?)),
        Action::CampaignStatus { id } => campaigns::completion(store, ws, &id),
        Action::CampaignReview {
            id,
            anchors,
            dependencies,
        } => campaigns::review(store, ws, &id, anchors, dependencies),
        Action::ExportDeliverable { id, path } => delivery::export_bundle(store, ws, &id, &path),
        Action::Kits => Ok(json!(delivery::kits())),
        Action::InstallKit {
            kit_id,
            instructions,
            operation_id,
        } => Ok(json!(delivery::install(
            store,
            ws,
            &kit_id,
            &instructions,
            &operation_id
        )?)),
        Action::Assemble {
            outline,
            supersedes,
            operation_id,
        } => Ok(json!(delivery::assemble(
            store,
            ws,
            outline,
            supersedes.as_deref(),
            &operation_id
        )?)),
        Action::Role {
            role,
            object,
            supersedes,
            operation_id,
        } => Ok(json!(delivery::role(
            store,
            ws,
            &role,
            object,
            supersedes.as_deref(),
            &operation_id
        )?)),
        Action::Coauthor {
            title,
            brief,
            supersedes,
            operation_id,
        } => Ok(json!(delivery::coauthor(
            store,
            ws,
            &title,
            brief,
            supersedes.as_deref(),
            &operation_id
        )?)),
        Action::CapsulePreview { request } => {
            scope(ws, &request.workspace_id)?;
            capsule::preview(store, &request)
        }
        Action::CapsuleExport {
            request,
            fingerprint,
        } => {
            scope(ws, &request.workspace_id)?;
            capsule::export(store, request, &fingerprint)
        }
        Action::CapsuleInspect { path } => capsule::inspect(&path),
        Action::CapsuleImport {
            path,
            fingerprint,
            operation_id,
        } => Ok(json!(capsule::import(
            store,
            ws,
            &path,
            &fingerprint,
            &operation_id
        )?)),
        Action::CapsuleBind { request } => {
            scope(ws, &request.workspace_id)?;
            capsule::bind(store, request)
        }
        Action::CapsuleVerify {
            binding_id,
            execution_id,
        } => capsule::verify(store, ws, &binding_id, &execution_id),
        Action::SaveMonitor {
            title,
            monitor,
            operation_id,
        } => Ok(json!(monitors::save(
            store,
            ws,
            &title,
            monitor,
            &operation_id
        )?)),
        Action::Monitors => monitors::list(store, ws),
        Action::MonitorControl {
            id,
            revision,
            control,
        } => monitors::control(store, ws, &id, revision, &control),
    }
}
#[tauri::command]
pub async fn workbench_program(
    app: tauri::AppHandle,
    workspace_id: String,
    action: Action,
) -> WorkbenchResult<Value> {
    start(app);
    let scheduling = matches!(
        &action,
        Action::ExperimentControl { .. }
            | Action::SaveMonitor { .. }
            | Action::MonitorControl { .. }
    );
    let result = host::run_store(move |store| apply(&store, &workspace_id, action)).await;
    research::jobs::launch_pending();
    if scheduling {
        wake_scheduler();
    }
    result
}
#[derive(Debug, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum QueueAction {
    List {
        #[serde(default)]
        history_offset: u32,
    },
    ReviewContext {
        id: String,
        revision: i64,
    },
    RefreshContext {
        id: String,
        revision: i64,
        fingerprint: String,
    },
    Enqueue {
        text: String,
        model: Option<String>,
        effort: Option<String>,
        operation_id: String,
        /// Send it by itself when the response running now completes.
        #[serde(default)]
        when_done: bool,
    },
    Control {
        id: String,
        revision: i64,
        control: String,
    },
    Run {
        id: String,
        fingerprint: String,
    },
    /// Adds a queued message to the response already running.
    Steer {
        id: String,
        fingerprint: String,
    },
    Reconcile {
        id: String,
    },
    Branch {
        title: String,
        items: Vec<desk::ContextItem>,
        operation_id: String,
    },
}
#[tauri::command]
pub async fn workbench_followups(
    app: tauri::AppHandle,
    session_id: String,
    action: QueueAction,
) -> WorkbenchResult<Value> {
    if let QueueAction::Run { id, fingerprint } = action {
        host::queued::dispatch(Some(app), &session_id, &id, &fingerprint).await?;
        // What a stopped response held follows the message chosen now.
        host::queued::resume(&session_id);
        return host::run_store(move |s| followups::list(&s, &session_id)).await;
    }
    if let QueueAction::Steer { id, fingerprint } = action {
        let (session, key) = (session_id.clone(), id.clone());
        let (text, message) =
            host::run_store(move |s| followups::prepare_steer(&s, &session, &key, &fingerprint))
                .await?;
        return match host::steer_turn(&app, &session_id, &text, &message).await {
            Ok(turn) => {
                host::queued::forget(&session_id, &id);
                host::run_store(move |s| followups::finish_steer(&s, &session_id, &id, &turn)).await
            }
            Err(error) => {
                let transport = host::queued::unsent(&session_id, &id, error).await?;
                host::run_store(move |s| {
                    followups::reconcile(&s, &session_id, &id, Some(transport))
                })
                .await
            }
        };
    }
    if let QueueAction::Enqueue {
        text,
        model,
        effort,
        operation_id,
        when_done,
    } = action
    {
        let (session, handle) = (session_id.clone(), app.clone());
        let rows = host::run_store(move |s| {
            let rows = followups::enqueue(&s, &session, &text, model, effort, &operation_id)?;
            if !when_done {
                return Ok(rows);
            }
            let id = followups::row_id(&session, &operation_id);
            host::queued::send_when_done(Some(handle), &session, &id);
            followups::list(&s, &session)
        })
        .await?;
        // The response it waits for may have ended while it was saved.
        host::queued::settle(&session_id);
        if !when_done {
            host::queued::announce(Some(&app), &session_id);
        }
        return Ok(rows);
    }
    let removed = match &action {
        QueueAction::Control { id, control, .. } if control == "cancel" => Some(id.clone()),
        _ => None,
    };
    let reading = matches!(
        action,
        QueueAction::List { .. } | QueueAction::ReviewContext { .. }
    );
    let session = session_id.clone();
    let result = host::run_store(move |s| match action {
        QueueAction::List { history_offset } => {
            followups::list_history(&s, &session_id, history_offset)
        }
        QueueAction::ReviewContext { id, revision } => {
            serde_json::to_value(followups::review_context(&s, &session_id, &id, revision)?)
                .map_err(err)
        }
        QueueAction::RefreshContext {
            id,
            revision,
            fingerprint,
        } => followups::refresh_context(&s, &session_id, &id, revision, &fingerprint),
        QueueAction::Control {
            id,
            revision,
            control,
        } => followups::control(&s, &session_id, &id, revision, &control),
        QueueAction::Reconcile { id } => followups::reconcile(&s, &session_id, &id, None),
        QueueAction::Branch {
            title,
            items,
            operation_id,
        } => followups::branch(&s, &session_id, &title, items, &operation_id),
        QueueAction::Run { .. } | QueueAction::Steer { .. } | QueueAction::Enqueue { .. } => {
            unreachable!()
        }
    })
    .await;
    if result.is_ok() && !reading {
        if let Some(id) = removed {
            host::queued::forget(&session, &id);
        }
        // The message box and the Activity panel list the same queue.
        host::queued::announce(Some(&app), &session);
    }
    result
}
/// What a researcher recognizes a saved record by, when its body says.
fn record_label(kind: &str, body: &Value) -> Option<String> {
    let text = |pointer: &str| {
        body.pointer(pointer)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let label = match kind {
        "anchor" => text("/selection/quote")
            .or_else(|| text("/body"))?
            .to_string(),
        // Series from different results can share a variable name.
        "series" => ["/series/variable", "/series/resultId", "/series/sampleId"]
            .iter()
            .filter_map(|pointer| text(pointer))
            .collect::<Vec<_>>()
            .join(" \u{b7} "),
        "task" => text("/objective")?.to_string(),
        "theory" => text("/title")?.to_string(),
        "direction" | "experiment" => text("/question")?.to_string(),
        "binding" => text("/printed")?.to_string(),
        "literature" => text("/note/statement")?.to_string(),
        _ => return None,
    };
    (!label.is_empty()).then(|| crate::workbench::search::prefix(&label, 160).to_string())
}
pub fn choices(store: &Store, ws: &str) -> WorkbenchResult<Value> {
    let c = store.connection()?;
    let mut q=c.prepare("SELECT kind,id,revision,title,provenance,CASE WHEN kind='record' THEN body END FROM research_search_sources WHERE workspace_id=?1 AND kind NOT IN ('message','artifact') GROUP BY kind,id,revision ORDER BY title,revision DESC LIMIT 1000").map_err(err)?;
    let objects=q.query_map([ws],|r|{
        let kind=r.get::<_,String>(0)?;
        let title=r.get::<_,String>(3)?;
        // The search view titles a project record with its kind.
        let record_kind=(kind=="record").then(||title.clone());
        let body=r.get::<_,Option<String>>(5)?.and_then(|b|serde_json::from_str::<Value>(&b).ok());
        let label=body.and_then(|b|record_label(&title,&b)).unwrap_or_else(||title.clone());
        Ok(json!({"reference":{"kind":kind,"id":r.get::<_,String>(1)?,"revision":r.get::<_,String>(2)?,"start":null,"end":null},"title":title,"label":label,"recordKind":record_kind,"provenance":r.get::<_,String>(4)?}))
    }).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
    Ok(
        json!({"objects":objects,"plans":desk::records(store,ws,"execution_plan")?,"profiles":research::list_execution_profiles(store,ws)?,"executions":research::list_executions(store,ws)?,"checkpoints":crate::workbench::project::records(store,ws,"checkpoint")?,"responses":crate::workbench::project::records(store,ws,"response")?,"theory":crate::workbench::project::records(store,ws,"theory")?}),
    )
}
fn schedule_readiness(
    store: &Store,
    time: i64,
    force: bool,
    observed: Option<i64>,
    deadline: Option<i64>,
) -> WorkbenchResult<(Option<i64>, Option<i64>, bool)> {
    let version = store.scheduling_version();
    if !force && version.is_some() && version == observed && deadline.is_none_or(|at| at > time) {
        return Ok((version, deadline, false));
    }
    let conn = store.pooled_connection()?;
    let next: Option<i64> = conn
        .query_row(
            "SELECT MIN(s.next_due_at) FROM scheduled_checks s JOIN desk_records d ON d.id=s.id
         JOIN workspaces w ON w.id=d.workspace_id WHERE s.enabled=1 AND w.archived_at IS NULL",
            [],
            |row| row.get(0),
        )
        .map_err(err)?;
    let grids: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM experiment_runs WHERE state='running'
         OR (state IN ('paused','cancelled') AND active_execution_id IS NOT NULL))",
            [],
            |row| row.get(0),
        )
        .map_err(err)?;
    let deadline = if grids {
        Some(next.unwrap_or(i64::MAX).min(time + 5))
    } else {
        next
    };
    Ok((
        version,
        deadline,
        grids || next.is_some_and(|at| at <= time),
    ))
}

static SCHEDULE_WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
pub(in crate::workbench) fn wake_scheduler() {
    SCHEDULE_WAKE.notify_one();
}

static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
pub fn start(app: tauri::AppHandle) {
    if STARTED.set(()).is_err() {
        return;
    }
    // The first pass runs before the window listens; its notices wait for it.
    super::notices::install(&app);
    tauri::async_runtime::spawn(async move {
        // Jobs an ended launch left behind must not read as running in Activity,
        // or hold up cleanup, until someone opens Local jobs. Those of another
        // open Pipeline are left alone.
        if let Err(e) = host::run_store(|s| research::jobs::reconcile_abandoned(&s)).await {
            eprintln!("Interrupted jobs could not be marked: {}", e.message);
        }
        // Abandoned theory approaches reach the assistant as notes now that
        // theory records have no view. Idempotent, so every launch may run it.
        let _ = host::run_store(|s| {
            crate::workbench::project::earlier_records::convert_all_abandoned_approaches(&s);
            Ok(())
        })
        .await;
        // Edits an earlier version closed after some of their files were
        // accepted. Idempotent: a reopened edit is no longer in that state.
        if let Err(e) =
            host::run_store(|s| crate::workbench::project::reopen_partly_accepted(&s)).await
        {
            eprintln!("Partly accepted edits could not be checked: {}", e.message);
        }
        // Old journal rows keep a receipt rather than a whole edit's record.
        if let Err(e) = host::run_store(|s| crate::workbench::project::compact_operations(&s)).await
        {
            eprintln!("The project journal could not be compacted: {}", e.message);
        }
        let mut observed = None;
        let mut deadline: Option<i64> = None;
        let mut force = true;
        let checks = CheckRunner::default();
        loop {
            let time = chrono::Utc::now().timestamp();
            // Sample before reading due work so a concurrent commit cannot
            // fall between the readiness scan and the recorded data version.
            let readiness = host::run_store(move |store| {
                schedule_readiness(&store, time, force, observed, deadline)
            })
            .await;
            let run = match readiness {
                Ok((version, next, run)) => {
                    observed = version;
                    deadline = next;
                    run
                }
                Err(error) => {
                    observed = None;
                    eprintln!("Research schedule could not be checked: {}", error.message);
                    true
                }
            };
            if run {
                if let Err(e) = host::run_store(|s| experiments::tick_due(&s)).await {
                    eprintln!("Experiment grids could not be read: {}", e.message);
                }
            }
            // Detached research jobs can arrive independently of a grid.
            research::jobs::launch_pending();
            if run {
                run_due_checks(&app, &checks).await;
            }
            let seconds = deadline.map_or(5, |at| {
                (at - chrono::Utc::now().timestamp()).clamp(1, 5) as u64
            });
            force = tokio::select! {
                _ = SCHEDULE_WAKE.notified() => true,
                _ = tokio::time::sleep(std::time::Duration::from_secs(seconds)) => false,
            };
        }
    });
}
/// Remote checks in flight, and the few allowed to run at once. They run off
/// the scheduler loop, so a slow Crossref never holds up grids or wake-ups.
#[derive(Clone)]
struct CheckRunner {
    running: std::sync::Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
    remote: std::sync::Arc<tokio::sync::Semaphore>,
}
impl Default for CheckRunner {
    fn default() -> Self {
        Self {
            running: Default::default(),
            remote: std::sync::Arc::new(tokio::sync::Semaphore::new(2)),
        }
    }
}
impl CheckRunner {
    fn running(&self) -> std::collections::HashSet<String> {
        self.running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    fn set_running(&self, id: &str, running: bool) {
        let mut set = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if running {
            set.insert(id.to_owned());
        } else {
            set.remove(id);
        }
    }
}
/// Claims the due checks, runs local ones here and remote ones in the
/// background. Each occurrence is claimed before it runs, so one whose result
/// can't be recorded waits out its claim instead of running on every pass.
async fn run_due_checks(app: &tauri::AppHandle, runner: &CheckRunner) {
    let running = runner.running();
    let taken =
        host::run_store(move |s| monitors::take_due(&s, chrono::Utc::now().timestamp(), &running))
            .await;
    let (claimed, unreadable) = match taken {
        Ok(taken) => taken,
        Err(error) => {
            eprintln!("Scheduled checks could not be read: {}", error.message);
            return;
        }
    };
    for (workspace, check) in unreadable {
        super::notices::announce(app, json!({"workspaceId":workspace,"checkId":check}));
    }
    for check in claimed {
        if check.monitor.kind == "metadata_query" {
            runner.set_running(&check.record.id, true);
            let (app, runner) = (app.clone(), runner.clone());
            tauri::async_runtime::spawn(async move {
                let id = check.record.id.clone();
                if let Ok(_permit) = runner.remote.clone().acquire_owned().await {
                    let result = remote_check(&check).await;
                    finish_check(&app, check, result).await;
                }
                runner.set_running(&id, false);
            });
        } else {
            let (ws, m) = (check.record.workspace_id.clone(), check.monitor.clone());
            let result = host::run_store(move |s| monitors::local(&s, &ws, &m)).await;
            finish_check(app, check, result).await;
        }
    }
}
async fn remote_check(check: &monitors::Claimed) -> WorkbenchResult<Value> {
    let (ws, consent) = (
        check.record.workspace_id.clone(),
        check.monitor.network_consent,
    );
    if !host::run_store(move |s| acquisition_allowed(&s, &ws, consent)).await? {
        return Err(WorkbenchError::invalid(
            "Project network access or this query's consent is disabled",
        ));
    }
    let items = crate::workbench::acquisition::crossref(&check.monitor.target).await?;
    let mut works = items
        .into_iter()
        .map(|i| json!({"doi":i.doi,"title":i.title,"year":i.year}))
        .collect::<Vec<_>>();
    works.sort_by_key(Value::to_string);
    Ok(json!({"works":works}))
}
async fn finish_check(
    app: &tauri::AppHandle,
    check: monitors::Claimed,
    result: WorkbenchResult<Value>,
) {
    let (ws, id, revision) = (
        check.record.workspace_id.clone(),
        check.record.id.clone(),
        check.revision,
    );
    let recorded = host::run_store(move |s| {
        monitors::record_outcome(
            &s,
            &ws,
            &id,
            revision,
            result,
            chrono::Utc::now().timestamp(),
        )
    })
    .await;
    match recorded {
        Ok(true) => super::notices::announce(
            app,
            json!({"workspaceId":check.record.workspace_id,"checkId":check.record.id}),
        ),
        Ok(false) => {}
        // The claim keeps it out of the due set for a while; it runs again
        // after that rather than on every pass.
        Err(error) => eprintln!(
            "Scheduled check {} could not be recorded: {}",
            check.record.id, error.message
        ),
    }
}
fn acquisition_allowed(store: &Store, ws: &str, consent: bool) -> WorkbenchResult<bool> {
    Ok(consent && crate::workbench::acquisition::network_enabled(store, ws)?)
}
#[tauri::command]
pub async fn workbench_research_activity() -> WorkbenchResult<Value> {
    let pending = host::codex::requests::codex_pending_requests();
    let mut activity=host::run_store(|s|{let c=s.pooled_connection()?;
        let mut q=c.prepare("SELECT s.id,s.workspace_id,s.title,b.provider_thread_id,t.provider_turn_id,t.state FROM turns t JOIN session_bindings b ON b.id=t.binding_id JOIN sessions s ON s.id=b.session_id WHERE b.retired_at IS NULL AND t.terminal_at IS NULL ORDER BY t.created_at DESC LIMIT 100").map_err(err)?;
        let turns=q.query_map([],|r|Ok(json!({"sessionId":r.get::<_,String>(0)?,"workspaceId":r.get::<_,Option<String>>(1)?,"title":r.get::<_,String>(2)?,"threadId":r.get::<_,String>(3)?,"turnId":r.get::<_,Option<String>>(4)?,"state":r.get::<_,String>(5)?}))).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
        let jobs=activity_jobs(&c)?;
        let count = monitors::open_attention(&c)?;
        Ok(json!({"turns":turns,"jobs":jobs,"researchAttention":count}))
    }).await?;
    activity["pendingRequests"] = json!(pending);
    Ok(activity)
}
/// Unfinished local jobs for All activity. A run imported from a package never
/// ran here, a deleted project's jobs are gone with it, and a dismissed unknown
/// outcome has been seen; none of them asks for attention.
pub(crate) fn activity_jobs(c: &rusqlite::Connection) -> WorkbenchResult<Vec<Value>> {
    let mut q=c.prepare("SELECT e.id,e.workspace_id,p.name,e.command_json,e.adapter,e.outcome,j.owner FROM research_executions e JOIN workspaces w ON w.id=e.workspace_id LEFT JOIN execution_profiles p ON p.id=e.profile_id LEFT JOIN execution_jobs j ON j.execution_id=e.id WHERE e.outcome IN ('queued','running','outcome_unknown') AND w.archived_at IS NULL AND json_extract(e.validation_json,'$.importedFrom') IS NULL AND json_extract(e.validation_json,'$.dismissedAt') IS NULL ORDER BY e.created_at DESC LIMIT 100").map_err(err)?;
    let rows = q
        .query_map([], |r| {
            let profile = r.get::<_, Option<String>>(2)?;
            let command = r.get::<_, String>(3)?;
            Ok(json!({"id":r.get::<_,String>(0)?,"workspaceId":r.get::<_,String>(1)?,"title":job_title(profile.as_deref(),&command),"adapter":r.get::<_,String>(4)?,"state":r.get::<_,String>(5)?,"owner":r.get::<_,Option<String>>(6)?}))
        })
        .map_err(err)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(err)
}
/// The profile's name, or else the program and its first arguments.
fn job_title(profile: Option<&str>, command_json: &str) -> String {
    if let Some(name) = profile.map(str::trim).filter(|name| !name.is_empty()) {
        return name.to_string();
    }
    let argv: Vec<String> = serde_json::from_str(command_json).unwrap_or_default();
    let mut words = argv.iter().take(4).enumerate().map(|(i, word)| {
        if i == 0 {
            std::path::Path::new(word)
                .file_name()
                .map_or(word.clone(), |name| name.to_string_lossy().into_owned())
        } else {
            word.clone()
        }
    });
    let mut title = words.next().unwrap_or_default();
    for word in words {
        title.push(' ');
        title.push_str(&word);
    }
    if argv.len() > 4 {
        title.push_str(" …");
    }
    match title.char_indices().nth(80) {
        Some((end, _)) => format!("{}…", &title[..end]),
        None if title.trim().is_empty() => "Local job".into(),
        None => title,
    }
}
