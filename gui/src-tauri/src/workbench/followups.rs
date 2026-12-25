//! A conversation's queue of messages. Rows never send themselves: the
//! researcher chooses Send now, or `runtime::queued` sends one written in the
//! message box when its response completes. Nothing goes out on reconnect or
//! process startup.
//!
//! A queued message is a typed message that waited. It goes to the project and
//! connection it was written for, whatever else changed meanwhile. The context
//! saved with it is only what Review current context compares.
use super::{
    desk::{self, check_text as bounded, err},
    research, runtime as host,
    store::{Store, WorkbenchError, WorkbenchResult},
    tasks,
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[cfg(test)]
mod branch_tests;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub text: String,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub binding: tasks::TaskBinding,
    pub context: desk::ContextSelection,
    pub turn_budget: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ContextReview {
    pub id: String,
    pub revision: i64,
    pub request: Request,
    pub previous_context: desk::ContextSelection,
    pub previous_root: String,
    pub conversation_title: String,
    pub workspace_name: Option<String>,
    pub conversation_changed: bool,
    pub settings_changed: bool,
    /// The conversation moved to another provider, so the model and effort
    /// saved for the old one were cleared and the conversation's own apply.
    pub model_reset: bool,
    /// The model that was cleared, when `model_reset`.
    pub previous_model: Option<String>,
    pub settings: Value,
    pub fingerprint: String,
}

pub fn review_context(
    store: &Store,
    session: &str,
    id: &str,
    revision: i64,
) -> WorkbenchResult<ContextReview> {
    let c = store.connection()?;
    let body: String = c.query_row(
        "SELECT request_json FROM research_followups WHERE session_id=?1 AND id=?2 AND revision=?3 AND state='queued'",
        params![session, id, revision], |r| r.get(0),
    ).optional().map_err(err)?.ok_or_else(|| WorkbenchError::conflict("Only an unchanged, unsubmitted follow-up can have its context refreshed"))?;
    let mut request: Request = serde_json::from_str(&body).map_err(err)?;
    let previous_binding = request.binding;
    let previous_context = request.context;
    request.binding = tasks::binding(store, session)?;
    request.context = desk::context(store, session)?;
    tasks::validate_binding(store, &request.binding)?;
    // A model id belongs to the provider it was chosen for. The cleared
    // request is what the fingerprint covers, so the change is reviewed.
    let model_reset = previous_binding.connection_id != request.binding.connection_id
        && (request.model.is_some() || request.effort.is_some());
    let previous_model = if model_reset {
        request.effort = None;
        request.model.take()
    } else {
        None
    };
    let snapshot = store.session_snapshot(session)?;
    let effective = research::resolve_automation_harness(store, session)?;
    if effective.fingerprint != request.binding.harness_fingerprint {
        return Err(WorkbenchError::conflict(
            "The research settings changed during review; review the context again",
        ));
    }
    let settings = json!({"preset":effective.preset.name,"permissions":effective.permission_profile,
        "commandNetwork":effective.command_network,"modules":effective.enabled_modules,"instructions":effective.preset.instructions});
    let fingerprint = crate::sha256::hex(
        serde_json::to_string(&(id, revision, &request, &settings))
            .map_err(err)?
            .as_bytes(),
    );
    Ok(ContextReview {
        id: id.into(),
        revision,
        conversation_changed: previous_binding.cursor != request.binding.cursor,
        settings_changed: previous_binding.harness_fingerprint
            != request.binding.harness_fingerprint,
        model_reset,
        previous_model,
        previous_root: previous_binding.runtime_root,
        previous_context,
        conversation_title: snapshot.session.title,
        workspace_name: snapshot.workspace.map(|w| w.name),
        request,
        settings,
        fingerprint,
    })
}

pub fn refresh_context(
    store: &Store,
    session: &str,
    id: &str,
    revision: i64,
    fingerprint: &str,
) -> WorkbenchResult<Value> {
    let review = review_context(store, session, id, revision)?;
    if review.fingerprint != fingerprint {
        return Err(WorkbenchError::conflict("The conversation or selected context changed after the preview. Review it again before refreshing."));
    }
    let body = serde_json::to_string(&review.request).map_err(err)?;
    let changed = store.connection()?.execute(
        "UPDATE research_followups SET request_json=?4,preceding_turn=?5,scope_hash=?6,revision=revision+1,updated_at=?7
         WHERE session_id=?1 AND id=?2 AND revision=?3 AND state='queued'",
        params![session, id, revision, body, review.request.binding.cursor, crate::sha256::hex(body.as_bytes()), desk::now()],
    ).map_err(err)?;
    if changed != 1 {
        return Err(WorkbenchError::conflict(
            "Follow-up changed; review it again",
        ));
    }
    list(store, session)
}
/// The row a queue operation creates, so a retried one finds it again.
pub fn row_id(session: &str, operation: &str) -> String {
    format!(
        "followup_{}",
        crate::sha256::hex(format!("{session}:{operation}").as_bytes())
    )
}
pub fn enqueue(
    store: &Store,
    session: &str,
    text: &str,
    model: Option<String>,
    effort: Option<String>,
    operation: &str,
) -> WorkbenchResult<Value> {
    bounded(text, 64000)?;
    bounded(operation, 120)?;
    let binding = tasks::binding(store, session)?;
    let context = desk::context(store, session)?;
    let request = Request {
        text: text.into(),
        model,
        effort,
        binding: binding.clone(),
        context,
        turn_budget: 1,
    };
    let body = serde_json::to_string(&request).map_err(err)?;
    let id = row_id(session, operation);
    let scope = crate::sha256::hex(body.as_bytes());
    let c = store.connection()?;
    if let Some(old) = c
        .query_row(
            "SELECT request_json FROM research_followups WHERE id=?1",
            [&id],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(err)?
    {
        if old != body {
            return Err(WorkbenchError::conflict(
                "Queue operation was reused with changed content",
            ));
        }
        return list(store, session);
    }
    settle_terminal(store, session)?;
    // A sent message is no longer waiting in the queue, so only unsent and
    // uncertain rows count toward the limit.
    let count:i64=c.query_row("SELECT COUNT(*) FROM research_followups WHERE session_id=?1 AND state IN ('queued','dispatching','attention')",[session],|r|r.get(0)).map_err(err)?;
    if count >= 20 {
        return Err(WorkbenchError::invalid(
            "At most 20 pending follow-ups per conversation",
        ));
    }
    c.execute("INSERT INTO research_followups(id,session_id,position,request_json,state,preceding_turn,scope_hash,operation_id,created_at,updated_at) SELECT ?1,?2,COALESCE(MAX(position),0)+1,?3,'queued',?4,?5,?6,?7,?7 FROM research_followups WHERE session_id=?2",params![id,session,body,binding.cursor,scope,format!("followup-{}",crate::sha256::hex(id.as_bytes())),desk::now()]).map_err(err)?;
    list(store, session)
}
pub fn list(store: &Store, session: &str) -> WorkbenchResult<Value> {
    list_history(store, session, 0)
}
pub fn list_history(store: &Store, session: &str, history_offset: u32) -> WorkbenchResult<Value> {
    store.session_snapshot(session)?;
    settle_terminal(store, session)?;
    let c = store.connection()?;
    let mut q=c.prepare("SELECT id,position,revision,request_json,state,scope_hash,result_json,operation_id FROM research_followups
        WHERE session_id=?1 AND (state IN ('queued','dispatching','running','attention') OR id IN (
            SELECT id FROM research_followups WHERE session_id=?1 AND state IN ('completed','failed','cancelled')
            ORDER BY position DESC,id DESC LIMIT 100 OFFSET ?2))
        ORDER BY CASE WHEN state IN ('queued','dispatching','running','attention') THEN 0 ELSE 1 END,
            CASE WHEN state IN ('queued','dispatching','running','attention') THEN position END,
            position DESC,id DESC").map_err(err)?;
    let rows=q.query_map(params![session, history_offset],|r|{let id=r.get::<_,String>(0)?;let (automatic,held)=host::queued::state(session,&id);Ok(json!({"id":id,"automatic":automatic,"held":held,"submissionId":r.get::<_,String>(7)?,"position":r.get::<_,i64>(1)?,"revision":r.get::<_,i64>(2)?,"request":serde_json::from_str::<Value>(&r.get::<_,String>(3)?).unwrap_or(Value::Null),"state":r.get::<_,String>(4)?,"fingerprint":r.get::<_,String>(5)?,"result":r.get::<_,Option<String>>(6)?.and_then(|s|serde_json::from_str::<Value>(&s).ok())}))}).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
    Ok(json!(rows))
}
pub fn control(
    store: &Store,
    session: &str,
    id: &str,
    revision: i64,
    action: &str,
) -> WorkbenchResult<Value> {
    store.session_snapshot(session)?;
    let mut c = store.connection()?;
    let tx = c.transaction().map_err(err)?;
    let (state,pos):(String,i64)=tx.query_row("SELECT state,position FROM research_followups WHERE session_id=?1 AND id=?2 AND revision=?3",params![session,id,revision],|r|Ok((r.get(0)?,r.get(1)?))).map_err(err)?;
    // Ends a message whose fate can't be established. Its receipt stays; nothing
    // is sent again, and the owning conversation still shows what happened.
    if action == "dismiss" {
        if state != "attention" {
            return Err(WorkbenchError::conflict(
                "Only a follow-up waiting for your attention can be dismissed",
            ));
        }
        let previous: Option<String> = tx
            .query_row(
                "SELECT result_json FROM research_followups WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(err)?;
        let mut result = previous
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .filter(Value::is_object)
            .unwrap_or_else(|| json!({}));
        result["notice"] = json!("Dismissed by the researcher. It was not retried. Inspect the owning conversation before creating any replacement request.");
        tx.execute("UPDATE research_followups SET state='cancelled',result_json=?2,revision=revision+1,updated_at=?3 WHERE id=?1",params![id,result.to_string(),desk::now()]).map_err(err)?;
        tx.commit().map_err(err)?;
        return list(store, session);
    }
    if state != "queued" {
        return Err(WorkbenchError::conflict("Only unsubmitted follow-ups can be reordered or cancelled; use the owning turn's Stop control for running work"));
    }
    if action == "cancel" {
        tx.execute("UPDATE research_followups SET state='cancelled',revision=revision+1,updated_at=?2 WHERE id=?1",params![id,desk::now()]).map_err(err)?;
    } else if ["up", "down"].contains(&action) {
        let query = if action == "up" {
            "SELECT id,position FROM research_followups WHERE session_id=?1 AND state='queued' AND position<?2 ORDER BY position DESC LIMIT 1"
        } else {
            "SELECT id,position FROM research_followups WHERE session_id=?1 AND state='queued' AND position>?2 ORDER BY position LIMIT 1"
        };
        if let Some((other, p)) = tx
            .query_row(query, params![session, pos], |r| {
                Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?))
            })
            .optional()
            .map_err(err)?
        {
            tx.execute(
                "UPDATE research_followups SET position=?2,revision=revision+1 WHERE id=?1",
                params![id, p],
            )
            .map_err(err)?;
            tx.execute(
                "UPDATE research_followups SET position=?2,revision=revision+1 WHERE id=?1",
                params![other, pos],
            )
            .map_err(err)?;
        }
    } else {
        return Err(WorkbenchError::invalid("Unknown follow-up control"));
    }
    tx.commit().map_err(err)?;
    list(store, session)
}
/// The first message in the queue among `marked`, with its fingerprint.
pub fn next_marked(
    store: &Store,
    session: &str,
    marked: &std::collections::HashSet<String>,
) -> WorkbenchResult<Option<(String, String)>> {
    let c = store.connection()?;
    let mut waiting = c
        .prepare("SELECT id,scope_hash FROM research_followups WHERE session_id=?1 AND state='queued' ORDER BY position")
        .map_err(err)?;
    let rows = waiting
        .query_map([session], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(err)?
        .collect::<Result<Vec<(String, String)>, _>>()
        .map_err(err)?;
    Ok(rows.into_iter().find(|(id, _)| marked.contains(id)))
}
/// Takes a queued message to send as a turn of its own. Only its project and
/// connection must still be the ones it was written for. Later responses, a
/// stopped one, a new draft and changed settings are nothing it depends on.
pub fn prepare_dispatch(
    store: &Store,
    session: &str,
    id: &str,
    fingerprint: &str,
) -> WorkbenchResult<host::SendTurnRequest> {
    let c = store.connection()?;
    let body: String = c
        .query_row(
            "SELECT request_json FROM research_followups WHERE session_id=?1 AND id=?2 AND scope_hash=?3 AND state='queued'",
            params![session, id, fingerprint],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?
        .ok_or_else(no_longer_waiting)?;
    let r: Request = serde_json::from_str(&body).map_err(err)?;
    let now = store.session_snapshot(session)?;
    if now.session.archived_at.is_some()
        || now
            .workspace
            .as_ref()
            .is_some_and(|w| w.archived_at.is_some())
    {
        return Err(WorkbenchError::invalid(
            "This conversation or its project is archived. Restore it before sending this message.",
        ));
    }
    let runtime = now.session.overrides["runtime"].as_str().unwrap_or("codex");
    let connection =
        crate::connections::ConnectionId::from_runtime(runtime).map_err(WorkbenchError::invalid)?;
    if r.binding.connection_id.as_ref() != Some(&connection)
        || r.binding.workspace_id != now.session.workspace_id
    {
        return Err(WorkbenchError::conflict(host::QUEUED_FOR_ANOTHER));
    }
    if host::turns().get(session).is_some() {
        return Err(WorkbenchError::conflict(
            "Wait for the response running in this conversation",
        ));
    }
    // Send now and a completed response can both reach for the row. Only the
    // one that changes it may send.
    let operation: String = c
        .query_row(
            "UPDATE research_followups SET state='dispatching',revision=revision+1,updated_at=?2 WHERE id=?1 AND state='queued' RETURNING operation_id",
            params![id, desk::now()],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?
        .ok_or_else(no_longer_waiting)?;
    Ok(host::SendTurnRequest {
        session_id: session.into(),
        text: r.text,
        model: r.model,
        effort: r.effort,
        client_submission_id: operation,
        expected_primary: None,
        second: None,
        queued: Some(host::QueuedTurn {
            runtime: runtime.into(),
            workspace_id: r.binding.workspace_id,
        }),
    })
}
fn no_longer_waiting() -> WorkbenchError {
    WorkbenchError::conflict("This message is no longer waiting in the queue")
}
/// Takes a queued message to add to the response already running, with the
/// message ID the runtime records. That response keeps its own model, settings
/// and context, so those saved with the message do not apply.
pub fn prepare_steer(
    store: &Store,
    session: &str,
    id: &str,
    fingerprint: &str,
) -> WorkbenchResult<(String, String)> {
    let c = store.connection()?;
    let taken = c
        .query_row(
            "UPDATE research_followups SET state='dispatching',revision=revision+1,updated_at=?4
             WHERE session_id=?1 AND id=?2 AND scope_hash=?3 AND state='queued'
             RETURNING request_json,operation_id",
            params![session, id, fingerprint, desk::now()],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
        )
        .optional()
        .map_err(err)?;
    let (body, operation) = taken.ok_or_else(no_longer_waiting)?;
    let request: Request = serde_json::from_str(&body).map_err(err)?;
    Ok((request.text, operation))
}
/// Records that a message joined `turn`, which now holds it.
pub fn finish_steer(store: &Store, session: &str, id: &str, turn: &str) -> WorkbenchResult<Value> {
    store
        .connection()?
        .execute(
            "UPDATE research_followups SET state='completed',result_json=?3,revision=revision+1,updated_at=?4
             WHERE session_id=?1 AND id=?2 AND state='dispatching'",
            params![session, id, json!({"addedToTurn": turn}).to_string(), desk::now()],
        )
        .map_err(err)?;
    list(store, session)
}
pub fn reconcile(
    store: &Store,
    session: &str,
    id: &str,
    transport: Option<Value>,
) -> WorkbenchResult<Value> {
    let c = store.connection()?;
    let (operation, state, previous): (String, String, Option<String>) = c
        .query_row(
            "SELECT operation_id,state,result_json FROM research_followups WHERE session_id=?1 AND id=?2",
            params![session, id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(err)?;
    if ["dispatching", "running", "attention"].contains(&state.as_str()) {
        let outcome = tasks::outcome(store, session, &operation)?;
        let next = match outcome.as_ref().and_then(|v| v["state"].as_str()) {
            Some("completed") => "completed",
            Some("failed" | "interrupted" | "cancelled") => "failed",
            Some("running") => "running",
            _ => "attention",
        };
        // A status check carries no transport result; keep the one saved at
        // dispatch, which may be the only trace of what happened.
        let transport = transport.unwrap_or_else(|| result_object(previous)["transport"].take());
        c.execute("UPDATE research_followups SET state=?2,result_json=?3,revision=revision+1,updated_at=?4 WHERE id=?1",params![id,next,json!({"receipt":outcome,"transport":transport,"notice":"An uncertain submission is never automatically retried. Inspect the owning conversation before creating any replacement request."}).to_string(),desk::now()]).map_err(err)?;
    }
    list(store, session)
}
/// Puts a follow-up back in the queue after a submission that certainly never
/// left Pipeline, keeping the refusal so the reason survives. Returns false,
/// changing nothing, once a turn exists for its operation: retrying would reuse
/// the same submission id, so that row is left to `reconcile`.
pub fn requeue_unsent(
    store: &Store,
    session: &str,
    id: &str,
    error: &Value,
) -> WorkbenchResult<bool> {
    let c = store.connection()?;
    let (operation, previous): (String, Option<String>) = c
        .query_row(
            "SELECT operation_id,result_json FROM research_followups WHERE session_id=?1 AND id=?2",
            params![session, id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(err)?;
    if tasks::outcome(store, session, &operation)?.is_some() {
        return Ok(false);
    }
    let result = refused_result(previous, error);
    let changed = c
        .execute(
            "UPDATE research_followups SET state='queued',result_json=?3,updated_at=?4 WHERE session_id=?1 AND id=?2 AND state='dispatching'",
            params![session, id, result, desk::now()],
        )
        .map_err(err)?;
    Ok(changed == 1)
}
/// Keeps why a message still in the queue could not be taken to send.
pub fn note_refusal(store: &Store, session: &str, id: &str, error: &Value) -> WorkbenchResult<()> {
    let c = store.connection()?;
    let previous: Option<String> = c
        .query_row(
            "SELECT result_json FROM research_followups WHERE session_id=?1 AND id=?2 AND state='queued'",
            params![session, id],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?
        .flatten();
    c.execute(
        "UPDATE research_followups SET result_json=?3,updated_at=?4 WHERE session_id=?1 AND id=?2 AND state='queued'",
        params![session, id, refused_result(previous, error), desk::now()],
    )
    .map_err(err)?;
    Ok(())
}
fn refused_result(previous: Option<String>, error: &Value) -> String {
    let mut result = result_object(previous);
    result["lastAttempt"] = json!({"notSent": true, "error": error});
    result.to_string()
}
/// Moves sent follow-ups whose turn has ended to their final state. It only
/// reads the turn, so it sends nothing, and a row without a finished turn is
/// left exactly as it was: never marked uncertain, never given a new revision.
fn settle_terminal(store: &Store, session: &str) -> WorkbenchResult<()> {
    let c = store.connection()?;
    let rows = c
        .prepare("SELECT id,operation_id,result_json FROM research_followups WHERE session_id=?1 AND state IN ('dispatching','running')")
        .map_err(err)?
        .query_map([session], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    for (id, operation, previous) in rows {
        let Some(outcome) = tasks::outcome(store, session, &operation)? else {
            continue;
        };
        let next = match outcome["state"].as_str() {
            Some("completed") => "completed",
            Some("failed" | "interrupted" | "cancelled") => "failed",
            _ => continue,
        };
        let mut result = result_object(previous);
        result["receipt"] = outcome;
        c.execute(
            "UPDATE research_followups SET state=?2,result_json=?3,revision=revision+1,updated_at=?4 WHERE id=?1 AND state IN ('dispatching','running')",
            params![id, next, result.to_string(), desk::now()],
        )
        .map_err(err)?;
    }
    Ok(())
}
fn result_object(stored: Option<String>) -> Value {
    stored
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}
pub fn branch(
    store: &Store,
    session: &str,
    title: &str,
    items: Vec<desk::ContextItem>,
    operation: &str,
) -> WorkbenchResult<Value> {
    let old = store.session_snapshot(session)?;
    let ws = old
        .session
        .workspace_id
        .ok_or_else(|| WorkbenchError::invalid("Choose a project conversation"))?;
    if items.len() > 12 || items.iter().filter(|i| i.role == "main").count() > 1 {
        return Err(WorkbenchError::invalid(
            "A context branch permits at most 12 sources and one main object",
        ));
    }
    let mut selected = std::collections::HashSet::new();
    for item in &items {
        if ![
            "main",
            "source",
            "data_dictionary",
            "prior_draft",
            "referee_report",
            "result",
            "supporting",
        ]
        .contains(&item.role.as_str())
            || !selected.insert(serde_json::to_string(&item.object).map_err(err)?)
        {
            return Err(WorkbenchError::invalid(
                "Context branch contains an invalid role or duplicate object",
            ));
        }
    }
    if items.is_empty() {
        return Err(WorkbenchError::invalid(
            "Select at least one retained context object",
        ));
    }
    for i in &items {
        if i.object.kind == "message" {
            return Err(WorkbenchError::invalid("Context branches use selected research objects; they do not copy conversation history"));
        }
        super::search::read_object(store, &ws, &i.object, 1)?;
    }
    let created = store.create_session_with_overrides(
        super::store::CreateSessionRequest {
            workspace_id: Some(ws),
            title: format!("Context branch: {title}"),
            operation_id: operation.into(),
        },
        Some(&json!({"mode":"inspect", "fileMode":"review"})),
    )?;
    desk::save_context(store, &created.record.id, 0, items)?;
    Ok(
        json!({"session":created.record,"sourceSessionId":session,"notice":"New conversation from selected retained context. History, source-root write grants, and task bindings were not copied."}),
    )
}
