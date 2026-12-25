//! Codex server request validation and resolution. Requests are kept by
//! connection and request id: each conversation has its own connection, and
//! two connections can number their requests alike.

use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::host_requests;
use crate::workbench::runtime::{
    chat_approval, with_session, PendingRequest, ResolveServerRequest,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

static PENDING_SERVER_REQUESTS: OnceLock<Mutex<HashMap<String, NormalizedEvent>>> = OnceLock::new();

fn pending_server_requests() -> std::sync::MutexGuard<'static, HashMap<String, NormalizedEvent>> {
    PENDING_SERVER_REQUESTS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|error| error.into_inner())
}

fn event_epoch(event: &NormalizedEvent) -> Option<u64> {
    match event {
        NormalizedEvent::ServerRequest { epoch, .. } => Some(*epoch),
        _ => None,
    }
}

/// Forgets one connection's requests. Every other connection keeps its own.
pub(crate) fn clear_pending(epoch: u64) {
    pending_server_requests().retain(|_, event| event_epoch(event) != Some(epoch));
}

/// Whether this connection has a request waiting for an answer.
pub(crate) fn has_pending(epoch: u64) -> bool {
    pending_server_requests()
        .values()
        .any(|event| event_epoch(event) == Some(epoch))
}

pub(crate) fn record_pending(request_id: &Value, event: &NormalizedEvent) {
    let Some(epoch) = event_epoch(event) else {
        return;
    };
    pending_server_requests().insert(pending_key(epoch, request_id), event.clone());
}

pub(crate) fn remove_pending(epoch: u64, request_id: &Value) {
    pending_server_requests().remove(&pending_key(epoch, request_id));
}

pub(crate) fn pending_request(epoch: u64, request_id: &Value) -> Option<NormalizedEvent> {
    pending_server_requests()
        .get(&pending_key(epoch, request_id))
        .cloned()
}

pub(crate) async fn codex_resolve_server_request(
    mut request: ResolveServerRequest,
) -> Result<(), crate::workbench::error::RequestError> {
    chat_approval::remember_pending(&mut request).await?;
    if host_requests::owns(&request.method) {
        return host_requests::resolve(
            request.epoch,
            &request.method,
            &request.request_id,
            request.result.as_ref(),
        );
    }
    // A request is answered on the connection that asked it. One that has
    // closed is never answered through another.
    let supervisor = crate::workbench::codex::supervisor_manager()
        .for_epoch(request.epoch)
        .await
        .ok_or_else(|| {
            crate::workbench::error::RequestError::invalid(
                "Server request belongs to an expired connection",
            )
        })?;
    let response = if let Some(result) = request.result.clone() {
        validate_server_response(&request.method, &result)?;
        Ok(result)
    } else {
        Err(crate::workbench::error::RequestError::invalid(
            request
                .decline_message
                .clone()
                .unwrap_or_else(|| "The user declined this request".to_string()),
        ))
    };
    supervisor
        .respond_after_claim(request.request_id.clone(), response, || {
            claim_pending_request(
                &mut pending_server_requests(),
                &request,
                supervisor.status().epoch,
            )
        })
        .await?;
    Ok(())
}

pub(crate) fn claim_pending_request(
    pending: &mut HashMap<String, crate::agent_runtime::events::NormalizedEvent>,
    request: &ResolveServerRequest,
    epoch: u64,
) -> Result<(), crate::workbench::error::RequestError> {
    if request.epoch != epoch {
        return Err(crate::workbench::error::RequestError::invalid(
            "Server request belongs to an expired connection",
        ));
    }
    let key = pending_key(request.epoch, &request.request_id);
    let event = pending.get(&key).ok_or_else(|| {
        crate::workbench::error::RequestError::invalid("Server request is no longer pending")
    })?;
    validate_pending_request(event, request.epoch, &request.method)?;
    // Claim before the awaited write: an uncertain write must never be replayed.
    pending.remove(&key);
    Ok(())
}

pub(crate) fn codex_pending_requests() -> Vec<PendingRequest> {
    let mut pending = pending_server_requests()
        .values()
        .cloned()
        .collect::<Vec<_>>();
    pending.extend(host_requests::pending());
    pending.sort_by_key(|event| match event {
        crate::agent_runtime::events::NormalizedEvent::ServerRequest {
            epoch, request_id, ..
        } => (*epoch, request_key(request_id)),
        _ => (0, String::new()),
    });
    pending.into_iter().map(with_session).collect()
}

/// Refuses a server request no screen can answer. It would otherwise show a card
/// whose buttons can't reach Codex, and the turn would wait until Stop.
pub(crate) async fn refuse_unsupported_request(
    supervisor: &crate::workbench::codex::AppServerSupervisor,
    event: &crate::agent_runtime::events::NormalizedEvent,
) -> bool {
    let crate::agent_runtime::events::NormalizedEvent::ServerRequest {
        request_id, method, ..
    } = event
    else {
        return false;
    };
    let any_answer = json!({"decision":"decline","answers":{},"permissions":{}});
    if validate_server_response(method, &any_answer).is_ok() {
        return false;
    }
    let refusal = crate::workbench::error::RequestError::invalid(format!(
        "Pipeline does not support {method}"
    ));
    let _ = supervisor
        .respond_to_server_request(request_id.clone(), Err(refusal))
        .await;
    true
}

fn request_key(request_id: &Value) -> String {
    serde_json::to_string(request_id).unwrap_or_else(|_| "invalid-request-id".to_string())
}

/// A request's place in the registry: its connection, then its id.
pub(crate) fn pending_key(epoch: u64, request_id: &Value) -> String {
    format!("{epoch}:{}", request_key(request_id))
}

pub(crate) fn validate_pending_request(
    event: &crate::agent_runtime::events::NormalizedEvent,
    active_epoch: u64,
    submitted_method: &str,
) -> Result<(), crate::workbench::error::RequestError> {
    match event {
        crate::agent_runtime::events::NormalizedEvent::ServerRequest { epoch, method, .. }
            if *epoch == active_epoch && method == submitted_method =>
        {
            Ok(())
        }
        crate::agent_runtime::events::NormalizedEvent::ServerRequest { epoch, .. }
            if *epoch != active_epoch =>
        {
            Err(crate::workbench::error::RequestError::invalid(
                "Server request belongs to an expired connection",
            ))
        }
        crate::agent_runtime::events::NormalizedEvent::ServerRequest { .. } => Err(
            crate::workbench::error::RequestError::invalid("Server request method did not match"),
        ),
        _ => Err(crate::workbench::error::RequestError::invalid(
            "Pending request registry contained a non-request event",
        )),
    }
}

pub(crate) fn validate_server_response(
    method: &str,
    result: &Value,
) -> Result<(), crate::workbench::error::RequestError> {
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            if !matches!(
                result.get("decision").and_then(Value::as_str),
                Some("accept" | "acceptForSession" | "decline" | "cancel")
            ) {
                return Err(crate::workbench::error::RequestError::invalid(
                    "Invalid approval decision",
                ));
            }
        }
        "item/tool/requestUserInput" => {
            if !result.get("answers").is_some_and(Value::is_object) {
                return Err(crate::workbench::error::RequestError::invalid(
                    "User-input response omitted answers",
                ));
            }
        }
        "item/permissions/requestApproval" => {
            if !result.get("permissions").is_some_and(Value::is_object) {
                return Err(crate::workbench::error::RequestError::invalid(
                    "Permission response omitted permissions",
                ));
            }
        }
        _ => {
            return Err(crate::workbench::error::RequestError::invalid(
                "Unsupported server request method",
            ))
        }
    }
    Ok(())
}

pub(crate) fn task_pending_request(thread: &str, turn: &str) -> Option<String> {
    pending_server_requests().values().find_map(|event| {
        if let crate::agent_runtime::events::NormalizedEvent::ServerRequest {
            method, params, ..
        } = event
        {
            if params.get("threadId").and_then(Value::as_str) == Some(thread)
                && params.get("turnId").and_then(Value::as_str) == Some(turn)
                && method != "item/tool/call"
            {
                return Some(
                    params
                        .get("reason")
                        .or_else(|| params.get("questions"))
                        .map(Value::to_string)
                        .unwrap_or_else(|| method.clone()),
                );
            }
        }
        None
    })
}

/// Automation conversations never surface a research question or grant more access.
/// Ordinary interactive Workspace conversations retain their existing approval UI.
pub(super) async fn resolve_autonomous_request(
    supervisor: &crate::workbench::codex::AppServerSupervisor,
    event: &crate::agent_runtime::events::NormalizedEvent,
) -> bool {
    let crate::agent_runtime::events::NormalizedEvent::ServerRequest {
        request_id, method, ..
    } = event
    else {
        return false;
    };
    if method == "item/tool/call" {
        return false;
    }
    let Some(thread) = crate::workbench::codex::event_thread_id(event).map(str::to_owned) else {
        return false;
    };
    let namespace = supervisor.runtime_namespace();
    let autonomous = crate::workbench::store::run_store(move |s| {
        let Some(session) = s.session_for_thread(&namespace, &thread)? else {
            return Ok(false);
        };
        Ok(
            crate::workbench::store::discovery_roles::is_role(&s, &session)?
                || crate::workbench::missions::is_role(&s, &session)?,
        )
    })
    .await
    .unwrap_or(false);
    if !autonomous {
        return false;
    }
    let response=match method.as_str() {
        "item/tool/requestUserInput"=>Ok(json!({"answers":{}})),
        "item/commandExecution/requestApproval"|"item/fileChange/requestApproval"=>Ok(json!({"decision":"decline"})),
        _=>Err(crate::workbench::error::RequestError::invalid("Autonomous research cannot request more authority or researcher input; use the existing scope or record the limitation")),
    };
    let _ = supervisor
        .respond_to_server_request(request_id.clone(), response)
        .await;
    true
}

#[cfg(test)]
mod tests;
