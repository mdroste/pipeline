use super::*;
use crate::workbench::research::{
    self,
    execution_plan::{self, ExecutionPlan},
};
// Serialize staging and controls per family so cancellation sees and stops
// every attempt published by an in-flight tick before it returns.
fn family_gate(store: &Store, id: &str) -> std::sync::Arc<std::sync::Mutex<()>> {
    use std::sync::{Arc, Mutex, OnceLock, Weak};
    type Gates = std::collections::HashMap<(std::path::PathBuf, String), Weak<Mutex<()>>>;
    static GATES: OnceLock<Mutex<Gates>> = OnceLock::new();
    let mut gates = GATES
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    gates.retain(|_, value| value.strong_count() > 0);
    let key = (store.root_path().to_path_buf(), id.to_string());
    if let Some(gate) = gates.get(&key).and_then(Weak::upgrade) {
        return gate;
    }
    let gate = Arc::new(Mutex::new(()));
    gates.insert(key, Arc::downgrade(&gate));
    gate
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Factor {
    pub name: String,
    pub values: Vec<Value>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Exclusion {
    pub matches: BTreeMap<String, Value>,
    pub reason: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Specification {
    pub ordinal: usize,
    pub factors: BTreeMap<String, Value>,
    pub plan_id: Option<String>,
    pub excluded_reason: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExperimentPlan {
    pub schema_version: u32,
    pub question: String,
    pub base_plan_id: String,
    pub factors: Vec<Factor>,
    pub exclusions: Vec<Exclusion>,
    pub specifications: Vec<Specification>,
    pub selected_outputs: Vec<String>,
    pub interpretation: String,
    pub total_runs: usize,
    pub timeout_budget_seconds: u64,
    pub captured_input_bytes: u64,
    pub sources: Vec<ResearchObjectRef>,
}
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Prepare {
    pub workspace_id: String,
    pub title: String,
    pub question: String,
    pub base_plan_id: String,
    pub factors: Vec<Factor>,
    pub exclusions: Vec<Exclusion>,
    pub interpretation: String,
    pub max_runs: usize,
    pub max_seconds: u64,
    pub operation_id: String,
}
fn expand(factors: &[Factor], limit: usize) -> WorkbenchResult<Vec<BTreeMap<String, Value>>> {
    if factors.is_empty() || factors.len() > 8 || limit == 0 || limit > 64 {
        return Err(WorkbenchError::invalid(
            "Use 1–8 factors and at most 64 specifications",
        ));
    }
    let mut result = vec![BTreeMap::new()];
    let mut names = std::collections::HashSet::new();
    for f in factors {
        bounded(&f.name, 100)?;
        let upper = f.name.to_uppercase();
        if ["KEY", "TOKEN", "PASSWORD", "SECRET", "CREDENTIAL"]
            .iter()
            .any(|s| upper.contains(s))
            || f.values.iter().any(|v| v.to_string().len() > 2000)
        {
            return Err(WorkbenchError::invalid(
                "Keep credentials and oversized values out of factor grids",
            ));
        }
        if !names.insert(&f.name)
            || f.values.is_empty()
            || f.values.len() > 32
            || f.values
                .iter()
                .any(|v| !v.is_number() && !v.is_boolean() && !v.is_string())
        {
            return Err(WorkbenchError::invalid(
                "Factors require unique names and 1–32 scalar values",
            ));
        }
        if result.len().saturating_mul(f.values.len()) > limit {
            return Err(WorkbenchError::invalid(
                "The complete expanded grid exceeds its run limit",
            ));
        }
        let mut next = Vec::new();
        for row in result {
            for value in &f.values {
                let mut row = row.clone();
                row.insert(f.name.clone(), value.clone());
                next.push(row);
            }
        }
        result = next;
    }
    Ok(result)
}
pub fn prepare(store: &Store, r: Prepare) -> WorkbenchResult<DeskRecord> {
    bounded(&r.title, 450)?;
    bounded(&r.operation_id, 150)?;
    bounded(&r.question, 4000)?;
    bounded(&r.interpretation, 16000)?;
    let (base, p): (DeskRecord, ExecutionPlan) =
        load(store, &r.workspace_id, &r.base_plan_id, "execution_plan")?;
    let expanded = expand(&r.factors, r.max_runs)?;
    if r.exclusions.len() > 64 {
        return Err(WorkbenchError::invalid("Too many exclusion rules"));
    }
    for x in &r.exclusions {
        bounded(&x.reason, 4000)?;
        if x.matches.is_empty()
            || x.matches
                .keys()
                .any(|k| !r.factors.iter().any(|f| &f.name == k))
        {
            return Err(WorkbenchError::invalid(
                "Exclusions must name existing factors",
            ));
        }
    }
    let eligible = expanded
        .iter()
        .filter(|row| {
            !r.exclusions
                .iter()
                .any(|x| x.matches.iter().all(|(k, v)| row.get(k) == Some(v)))
        })
        .count();
    let budget = (eligible as u64).saturating_mul(p.profile.timeout_seconds);
    if eligible == 0 || budget > r.max_seconds || r.max_seconds > 7 * 24 * 3600 {
        return Err(WorkbenchError::invalid(
            "The grid has no runs or exceeds its declared timeout budget",
        ));
    }
    for factors in &expanded {
        let mut parameters = p.parameters.clone();
        for (k, v) in factors {
            parameters[k] = v.clone();
        }
        if parameters.to_string().len() > 16000 {
            return Err(WorkbenchError::invalid("Expanded parameters exceed 16 KiB"));
        }
    }
    let mut specifications = Vec::new();
    let mut count = 0;
    for (ordinal, factors) in expanded.into_iter().enumerate() {
        let excluded = r
            .exclusions
            .iter()
            .find(|x| x.matches.iter().all(|(k, v)| factors.get(k) == Some(v)))
            .map(|x| x.reason.clone());
        let plan_id = if excluded.is_none() {
            count += 1;
            let mut derived = p.clone();
            for (k, v) in &factors {
                derived.parameters[k] = v.clone();
            }
            let record = desk::insert(
                store,
                &r.workspace_id,
                "execution_plan",
                &format!("{} · specification {}", r.title, ordinal + 1),
                serde_json::to_value(derived).map_err(err)?,
                None,
                &format!("{}-spec-{ordinal}", r.operation_id),
            )?;
            Some(record.id)
        } else {
            None
        };
        specifications.push(Specification {
            ordinal,
            factors,
            plan_id,
            excluded_reason: excluded,
        });
    }
    let bytes = p.input_manifest["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|f| f["sizeBytes"].as_u64())
        .sum();
    let plan = ExperimentPlan {
        schema_version: 1,
        question: r.question,
        base_plan_id: base.id,
        factors: r.factors,
        exclusions: r.exclusions,
        specifications,
        selected_outputs: p.profile.outputs,
        interpretation: r.interpretation,
        total_runs: count,
        timeout_budget_seconds: budget,
        captured_input_bytes: bytes,
        sources: p.research_inputs,
    };
    let result = desk::insert(
        store,
        &r.workspace_id,
        "experiment_plan",
        &r.title,
        serde_json::to_value(plan).map_err(err)?,
        None,
        &r.operation_id,
    )?;
    store
        .connection()?
        .execute(
            "INSERT OR IGNORE INTO experiment_runs(plan_id,state,updated_at) VALUES(?1,'ready',?2)",
            params![result.id, desk::now()],
        )
        .map_err(err)?;
    Ok(result)
}
/// The grid's run state without its attempts, for the producer and controls.
fn run_state(store: &Store, id: &str) -> WorkbenchResult<Value> {
    store.connection()?.query_row("SELECT state,revision,next_index,active_execution_id,reason,authorized_hash FROM experiment_runs WHERE plan_id=?1",[id],|r|Ok(json!({"state":r.get::<_,String>(0)?,"revision":r.get::<_,i64>(1)?,"nextIndex":r.get::<_,i64>(2)?,"activeExecutionId":r.get::<_,Option<String>>(3)?,"reason":r.get::<_,Option<String>>(4)?,"authorizedHash":r.get::<_,Option<String>>(5)?}))).map_err(err)
}
const LOG_TAIL_BYTES: usize = 4 * 1024;
const RECEIPT_FIELD_BYTES: usize = 32 * 1024;
/// What a grid keeps of an ended attempt: its outcome, exit status, output
/// manifest, failure reasons and the end of each log. The complete receipt,
/// with up to 8 MiB of logs, stays with the run and is read by its execution ID.
/// Attempts saved by earlier versions hold that complete receipt and are
/// shortened the same way when read; an exclusion reason or an empty queued
/// attempt is kept as it is.
fn attempt_receipt(receipt: Value) -> Value {
    if receipt.get("inputManifest").is_none() {
        return receipt;
    }
    let tail = |section: &str| {
        let text = receipt[section].as_str().unwrap_or("");
        let mut start = text.len().saturating_sub(LOG_TAIL_BYTES);
        while !text.is_char_boundary(start) {
            start += 1;
        }
        (json!(&text[start..]), text.len())
    };
    let bounded = |field: &Value| {
        if field.to_string().len() > RECEIPT_FIELD_BYTES {
            json!({"omitted":true,"reason":"Open this run in Local jobs to read it"})
        } else {
            field.clone()
        }
    };
    let (stdout_tail, stdout_bytes) = tail("stdout");
    let (stderr_tail, stderr_bytes) = tail("stderr");
    json!({
        "id": receipt["id"],
        "outcome": receipt["outcome"],
        "exitStatus": receipt["exitStatus"],
        "startedAt": receipt["startedAt"],
        "endedAt": receipt["endedAt"],
        "snapshotConsistency": receipt["snapshotConsistency"],
        "outputManifest": bounded(&receipt["outputManifest"]),
        "failureReasons": bounded(&receipt["validation"]["failureReasons"]),
        "stdoutTail": stdout_tail,
        "stdoutBytes": stdout_bytes,
        "stderrTail": stderr_tail,
        "stderrBytes": stderr_bytes,
    })
}
fn encoded_attempt(e: &research::ResearchExecution) -> WorkbenchResult<String> {
    Ok(attempt_receipt(serde_json::to_value(e).map_err(err)?).to_string())
}
pub fn status(store: &Store, ws: &str, id: &str) -> WorkbenchResult<Value> {
    let (record, plan): (_, ExperimentPlan) = load(store, ws, id, "experiment_plan")?;
    let state = run_state(store, id)?;
    let c = store.connection()?;
    let mut q=c.prepare("SELECT ordinal,execution_id,state,result_json FROM experiment_attempts WHERE plan_id=?1 ORDER BY ordinal").map_err(err)?;
    let attempts=q.query_map([id],|r|Ok(json!({"ordinal":r.get::<_,i64>(0)?,"executionId":r.get::<_,Option<String>>(1)?,"state":r.get::<_,String>(2)?,"receipt":attempt_receipt(serde_json::from_str::<Value>(&r.get::<_,String>(3)?).unwrap_or(Value::Null))}))).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
    Ok(
        json!({"basePlan":desk::record(store,ws,&plan.base_plan_id)?,"record":record,"plan":plan,"run":state,"attempts":attempts}),
    )
}
pub fn control(
    store: &Store,
    ws: &str,
    id: &str,
    action: &str,
    fingerprint: &str,
) -> WorkbenchResult<Value> {
    let gate = family_gate(store, id);
    let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
    let (record, plan): (_, ExperimentPlan) = load(store, ws, id, "experiment_plan")?;
    if record.content_hash != fingerprint {
        return Err(WorkbenchError::conflict(
            "The reviewed experiment plan changed",
        ));
    }
    match action {
        "start" => {
            if !matches!(
                run_state(store, id)?["state"].as_str(),
                Some("ready" | "paused")
            ) {
                return Err(WorkbenchError::conflict("Only a ready or explicitly paused family can start; reconcile uncertain attempts first"));
            }
            // Before the grid names this instance, so another open Pipeline
            // can tell it is alive.
            research::jobs::hold_instance(store)?;
            for spec in &plan.specifications {
                if let Some(id) = &spec.plan_id {
                    let p = desk::record(store, ws, id)?;
                    execution_plan::authorize(store, ws, id, &p.content_hash)?;
                }
            }
            if run_state(store, id)?["state"] == "attention" {
                return Err(WorkbenchError::conflict(
                    "Reconcile the ambiguous attempt before resuming",
                ));
            }
            store.connection()?.execute("UPDATE experiment_runs SET state='running',authorized_hash=?2,process_instance=?3,revision=revision+1,reason=NULL,updated_at=?4 WHERE plan_id=?1 AND state IN ('ready','paused')",params![id,fingerprint,research::jobs::process_instance(),desk::now()]).map_err(err)?;
        }
        "pause" => {
            store.connection()?.execute("UPDATE experiment_runs SET state='paused',revision=revision+1,updated_at=?2 WHERE plan_id=?1 AND state='running'",params![id,desk::now()]).map_err(err)?;
        }
        "cancel" => {
            let run = run_state(store, id)?;
            if let Some(execution) = run["activeExecutionId"].as_str() {
                // An attempt that already ended needs no stopping, and one with
                // an unknown outcome must not keep the family from ending.
                // Nor must an attempt whose record is gone.
                let attempt = research::get_execution_summary(store, execution).ok();
                if attempt.is_some_and(|a| ["queued", "running"].contains(&a.outcome.as_str())) {
                    research::cancel_execution(
                        store,
                        research::CancelExecutionRequest {
                            execution_id: execution.into(),
                        },
                    )?;
                }
            }
            store.connection()?.execute("UPDATE experiment_runs SET state='cancelled',revision=revision+1,updated_at=?2 WHERE plan_id=?1",params![id,desk::now()]).map_err(err)?;
        }
        "reconcile" => {
            reconcile(store, id)?;
        }
        "continue_unknown" => {
            continue_past_unknown(store, id)?;
        }
        _ => return Err(WorkbenchError::invalid("Unknown experiment action")),
    }
    status(store, ws, id)
}
fn reconcile(store: &Store, id: &str) -> WorkbenchResult<()> {
    let run = run_state(store, id)?;
    if let Some(execution) = run["activeExecutionId"].as_str() {
        let e = research::get_execution_summary(store, execution)?;
        if e.outcome == "outcome_unknown" {
            return Err(WorkbenchError::invalid(
                "Pipeline can't tell whether this run finished. Reconcile it in Local jobs if it offers that. Otherwise continue without this run, or cancel the grid.",
            ));
        }
        if ["queued", "running"].contains(&e.outcome.as_str()) {
            return Err(WorkbenchError::invalid(
                "Inspect and reconcile this execution; its launch outcome is not established",
            ));
        }
        // A cancelled or finished grid has ended. Its last receipt can be
        // resolved without giving it a way to start again.
        store
            .connection()?
            .execute(
                "UPDATE experiment_runs SET state='paused',reason=NULL WHERE plan_id=?1 AND state NOT IN ('cancelled','finished')",
                [id],
            )
            .map_err(err)?;
    } else if run["state"] == "attention" {
        store
            .connection()?
            .execute(
                "UPDATE experiment_runs SET state='paused',reason=NULL WHERE plan_id=?1",
                [id],
            )
            .map_err(err)?;
    }
    Ok(())
}
/// The researcher's explicit decision to keep an attempt whose outcome can't be
/// established as unknown and move on. The family pauses at the next
/// specification and resumes only when they start it again.
fn continue_past_unknown(store: &Store, id: &str) -> WorkbenchResult<()> {
    let run = run_state(store, id)?;
    let execution = run["activeExecutionId"]
        .as_str()
        .ok_or_else(|| WorkbenchError::invalid("This grid has no run to set aside"))?;
    let e = research::get_execution(store, execution)?;
    if e.outcome != "outcome_unknown" || research::jobs::execution_active(execution) {
        return Err(WorkbenchError::invalid(
            "Only a stopped run with an unknown outcome can be set aside",
        ));
    }
    let index = run["nextIndex"].as_i64().unwrap_or(0);
    let mut c = store.connection()?;
    let tx = c.transaction().map_err(err)?;
    tx.execute(
        "UPDATE experiment_attempts SET state=?3,result_json=?4 WHERE plan_id=?1 AND ordinal=?2",
        params![id, index, e.outcome, encoded_attempt(&e)?],
    )
    .map_err(err)?;
    tx.execute("UPDATE experiment_runs SET state='paused',next_index=?2,active_execution_id=NULL,reason=?3,revision=revision+1,updated_at=?4 WHERE plan_id=?1 AND state IN ('attention','paused')",params![id,index+1,format!("Specification {} was set aside with an unknown outcome.",index+1),desk::now()]).map_err(err)?;
    tx.commit().map_err(err)
}
/// One background pass over the grids that can advance. No grid's failure holds
/// back the others.
pub fn tick_due(store: &Store) -> WorkbenchResult<()> {
    let due: Vec<(String, String)> = {
        let c = store.pooled_connection()?;
        let mut q=c.prepare("SELECT d.workspace_id,d.id FROM experiment_runs r JOIN desk_records d ON d.id=r.plan_id WHERE r.state IN ('running','paused','cancelled') AND (r.state='running' OR r.active_execution_id IS NOT NULL) ORDER BY r.updated_at LIMIT 4").map_err(err)?;
        let due = q
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        due
    };
    tick_each(store, due, |ws, id| tick(store, ws, id));
    Ok(())
}
/// A saved plan or record that can't be used won't improve, so its grid stops and
/// says why. Anything else, such as a busy store, gets another try on the next pass.
pub(super) fn tick_each(
    store: &Store,
    due: Vec<(String, String)>,
    mut advance: impl FnMut(&str, &str) -> WorkbenchResult<()>,
) {
    for (ws, id) in due {
        let Err(error) = advance(&ws, &id) else {
            continue;
        };
        let unresolved = if persistent(&error) {
            stopped(store, &id, &error.message)
        } else {
            Err(error)
        };
        if let Err(error) = unresolved {
            eprintln!("Experiment grid {id} will try again: {}", error.message);
        }
    }
}
fn persistent(error: &WorkbenchError) -> bool {
    error.code == "invalid_input"
}
/// Shows why a grid stopped on the grid itself. A cancelled grid stays cancelled,
/// and it lets go of its attempt only once that has a receipt or never will.
fn stopped(store: &Store, id: &str, reason: &str) -> WorkbenchResult<()> {
    let (state, index, active): (String, i64, Option<String>) = store
        .connection()?
        .query_row(
            "SELECT state,next_index,active_execution_id FROM experiment_runs WHERE plan_id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(err)?;
    let mut let_go = true;
    if let Some(active) = active.as_deref().filter(|_| state == "cancelled") {
        match research::get_execution_summary(store, active) {
            Ok(e) if ["queued", "running"].contains(&e.outcome.as_str()) => let_go = false,
            Ok(_) => finish_attempt(store, id, index, active)?,
            Err(error) if !persistent(&error) => return Err(error),
            Err(_) => {}
        }
    }
    store.connection()?.execute("UPDATE experiment_runs SET active_execution_id=CASE WHEN state='cancelled' AND ?4 THEN NULL ELSE active_execution_id END,state=CASE state WHEN 'cancelled' THEN state ELSE 'attention' END,reason=?2,revision=revision+1,updated_at=?3 WHERE plan_id=?1 AND state IN ('running','paused','cancelled')",params![id,format!("This grid stopped: {reason}"),desk::now(),let_go]).map_err(err)?;
    Ok(())
}
/// Saves a short account of an ended attempt and moves the grid past it. Only
/// here is the attempt's complete receipt read.
fn finish_attempt(store: &Store, id: &str, index: i64, execution: &str) -> WorkbenchResult<()> {
    let e = &research::get_execution(store, execution)?;
    let mut c = store.connection()?;
    let tx = c.transaction().map_err(err)?;
    tx.execute(
        "UPDATE experiment_attempts SET state=?3,result_json=?4 WHERE plan_id=?1 AND ordinal=?2",
        params![id, index, e.outcome, encoded_attempt(e)?],
    )
    .map_err(err)?;
    tx.execute("UPDATE experiment_runs SET next_index=?2,active_execution_id=NULL,revision=revision+1 WHERE plan_id=?1",params![id,index+1]).map_err(err)?;
    tx.commit().map_err(err)
}
/// Bounded serial producer. It never holds the database gate over a process wait.
pub fn tick(store: &Store, ws: &str, id: &str) -> WorkbenchResult<()> {
    let gate = family_gate(store, id);
    let _guard = gate.lock().unwrap_or_else(|e| e.into_inner());
    // Only the run state: the attempts' receipts are not needed to advance.
    let run = run_state(store, id)?;
    let state = run["state"].as_str().unwrap_or("");
    if !["running", "paused", "cancelled"].contains(&state) {
        return Ok(());
    }
    let (_, plan): (_, ExperimentPlan) = load(store, ws, id, "experiment_plan")?;
    let instance: Option<String> = store
        .connection()?
        .query_row(
            "SELECT process_instance FROM experiment_runs WHERE plan_id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(err)?;
    if state == "running" && instance.as_deref() != Some(research::jobs::process_instance()) {
        // Another open Pipeline is running this grid.
        if instance
            .as_deref()
            .is_some_and(|owner| research::jobs::instance_alive(store, owner))
        {
            return Ok(());
        }
        store.connection()?.execute("UPDATE experiment_runs SET state='paused',reason='Pipeline restarted. Review the last receipt and explicitly resume remaining specifications.' WHERE plan_id=?1",[id]).map_err(err)?;
        return Ok(());
    }
    let mut index = run["nextIndex"].as_u64().unwrap_or(0) as usize;
    if let Some(id_run) = run["activeExecutionId"].as_str() {
        let e = research::get_execution_summary(store, id_run)?;
        if ["queued", "running"].contains(&e.outcome.as_str()) {
            if !research::jobs::execution_live(store, id_run)? && state != "cancelled" {
                attention(store,id,"A prior process may have launched this attempt. Reconcile its receipt before continuing")?;
            }
            return Ok(());
        }
        if e.outcome == "outcome_unknown" && state != "cancelled" {
            // A job still running here ends with a real receipt.
            if !research::jobs::execution_active(id_run) {
                attention(store, id, "The active attempt has an unknown outcome")?;
            }
            return Ok(());
        }
        finish_attempt(store, id, index as i64, id_run)?;
        index += 1;
    }
    if state != "running" {
        return Ok(());
    }
    while index < plan.specifications.len() && plan.specifications[index].plan_id.is_none() {
        store.connection()?.execute("INSERT OR IGNORE INTO experiment_attempts(plan_id,ordinal,operation_id,state,result_json) VALUES(?1,?2,?3,'excluded',?4)",params![id,index as i64,format!("{id}-excluded-{index}"),json!({"reason":plan.specifications[index].excluded_reason}).to_string()]).map_err(err)?;
        index += 1;
    }
    if index == plan.specifications.len() {
        store.connection()?.execute("UPDATE experiment_runs SET state='finished',next_index=?2,revision=revision+1 WHERE plan_id=?1",params![id,index as i64]).map_err(err)?;
        return Ok(());
    }
    if research::jobs::workspace_busy(ws) {
        return Ok(());
    }
    let child = plan.specifications[index].plan_id.as_ref().unwrap();
    let (_, p): (_, ExecutionPlan) = load(store, ws, child, "execution_plan")?;
    let operation = format!("grid-{}-{index}", &crate::sha256::hex(id.as_bytes())[..24]);
    let request = research::RunExecutionRequest {
        plan_id: Some(child.clone()),
        profile_id: p.profile.id,
        session_id: None,
        test_only: true,
        operation_id: operation.clone(),
    };
    match research::jobs::queue(store, request, "detached", None) {
        Ok(e) => {
            let mut c = store.connection()?;
            let tx = c.transaction().map_err(err)?;
            tx.execute("INSERT INTO experiment_attempts(plan_id,ordinal,operation_id,execution_id,state) VALUES(?1,?2,?3,?4,'queued') ON CONFLICT(plan_id,ordinal) DO UPDATE SET execution_id=?4",params![id,index as i64,operation,e.id]).map_err(err)?;
            tx.execute("UPDATE experiment_runs SET next_index=?2,active_execution_id=?3,revision=revision+1,updated_at=?4 WHERE plan_id=?1",params![id,index as i64,e.id,desk::now()]).map_err(err)?;
            tx.commit().map_err(err)?;
        }
        // A busy project or a full queue clears up, and the next pass tries again.
        Err(e) if e.transient => {}
        Err(e) => attention(store, id, &e.message)?,
    }
    Ok(())
}
fn attention(store: &Store, id: &str, reason: &str) -> WorkbenchResult<()> {
    store.connection()?.execute("UPDATE experiment_runs SET state='attention',reason=?2,revision=revision+1 WHERE plan_id=?1",params![id,reason]).map_err(err)?;
    Ok(())
}
