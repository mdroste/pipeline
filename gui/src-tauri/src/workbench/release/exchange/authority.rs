//! What a sender's statuses may become in the importing store.
//!
//! Acceptance, human confirmation, and passed checks are decisions made on the
//! sender's computer, so a package can never make them here. Imported records
//! arrive as proposals, and the sender's status stays visible in the record's
//! origin or assessor (`research::imported_status` reads it). Statuses that grant
//! nothing, such as rejected or retired, travel unchanged. `.pwrx` restore brings
//! back the researcher's own store and never uses this policy.
//!
//! Project records follow the same rule through `record_body`. The sender's status
//! stays in `importedStatus`, `importedFrom` names the package's namespace, and the
//! record's owner clears both when the researcher decides the same thing here.
use super::selection::drop_places;
use super::{str_of, text};
use crate::workbench::research::{imported_mark, split_imported_mark};
use serde_json::{json, Value};

/// A note's local state and origin.
pub(super) fn note_status(value: &Value) -> (String, String) {
    let state = str_of(value, "state").unwrap_or_else(|| "proposed".into());
    let origin = text(value, "origin");
    if state == "accepted" {
        ("proposed".into(), imported_mark(&state, &origin))
    } else {
        (state, origin)
    }
}

/// A claim's local state, and the sender's status when it was held back.
pub(super) fn claim_status(value: &Value) -> (String, Option<String>) {
    let state = str_of(value, "workflowState").unwrap_or_else(|| "proposed".into());
    if state == "accepted" {
        ("proposed".into(), Some(state))
    } else {
        (state, None)
    }
}

/// An evidence link's local assessment and assessor.
pub(super) fn evidence_status(value: &Value) -> (String, String) {
    let assessment = text(value, "assessment");
    let assessor = text(value, "assessor");
    if matches!(assessment.as_str(), "human_confirmed" | "check_passed") {
        ("not_checked".into(), imported_mark(&assessment, &assessor))
    } else {
        (assessment, assessor)
    }
}

/// Marks a receipt or check record as the sender's, whatever the package claims.
pub(super) fn stamp(value: &Value, namespace: &str) -> Value {
    let mut stamped = match value {
        Value::Object(_) => value.clone(),
        Value::Null => json!({}),
        other => json!({"senderValue": other}),
    };
    stamped["importedFrom"] = json!(namespace);
    stamped
}

/// State of an application or checkpoint that stayed with its sender: one they
/// decided, or an edit still open there, whose files are only on their computer.
/// Nothing can act on it here: it is neither accepted, undone, recovered, nor
/// interrupted.
const IMPORTED_STATE: &str = "imported";
/// Source identity a sender recorded as checked.
const SENDER_REPORTED: &str = "sender_reported";
const RESEARCHER_CHECKED: &str = "researcher_checked";

/// The status a project record's sender decided, as `importedStatus`.
fn hold(body: &mut Value, status: &str) {
    body["importedStatus"] = json!(status);
}

/// A project record's body as the importing store keeps it. Kinds that hold no
/// decision are stored as sent. Their readers refuse unknown fields, so only kinds
/// that declare the markers are stamped.
pub(super) fn record_body(kind: &str, value: &Value, namespace: &str) -> Value {
    if !matches!(
        kind,
        "binding" | "check" | "literature" | "theory" | "application" | "checkpoint"
    ) || !value.is_object()
    {
        return value.clone();
    }
    let mut body = stamp(value, namespace);
    if body.get("importedStatus").is_some_and(|v| !v.is_string()) {
        body.as_object_mut().map(|b| b.remove("importedStatus"));
    }
    match kind {
        "binding" if body["confirmed"] == true => {
            body["confirmed"] = json!(false);
            hold(&mut body, "confirmed");
        }
        "check" if body["check"]["outcome"] == "passed" => hold(&mut body, "passed"),
        "literature" if body["checklist"]["identity"] == RESEARCHER_CHECKED => {
            body["checklist"]["identity"] = json!(SENDER_REPORTED);
            body["note"]["identityChecked"] = json!(false);
            hold(&mut body, RESEARCHER_CHECKED);
        }
        "theory" if body["status"] == "supported" => {
            body["status"] = json!("open");
            hold(&mut body, "supported");
        }
        "application" => {
            let state = text(&body, "state");
            if matches!(state.as_str(), "applying" | "recovery_required" | "applied") {
                body["state"] = json!(IMPORTED_STATE);
                hold(&mut body, &state);
            }
        }
        "checkpoint" => {
            let state = text(&body, "state");
            if matches!(
                state.as_str(),
                "accepted" | "partially_accepted" | "isolated" | "review"
            ) {
                list_unchanged_files(&mut body);
                body["state"] = json!(IMPORTED_STATE);
                hold(&mut body, &state);
            }
        }
        _ => {}
    }
    body
}

/// An `isolated` edit that nobody has checked for changes lists no files yet.
/// Only the state tells that from an edit that deleted every file, so an edit
/// that loses the state lists its files as they were.
fn list_unchanged_files(checkpoint: &mut Value) {
    let unlisted = checkpoint["proposed"]
        .as_object()
        .is_some_and(|files| files.is_empty());
    if checkpoint["state"] == "isolated" && unlisted {
        checkpoint["proposed"] = checkpoint["base"].clone();
    }
}

/// Undoes `record_body` for comparison. The markers themselves never count.
fn record_as_sent(kind: &str, body: &mut Value) {
    if let Some(status) = str_of(body, "importedStatus") {
        release(kind, body, status);
    }
    if kind == "checkpoint" {
        list_unchanged_files(body);
    }
}

/// Puts back the status `hold` took.
fn release(kind: &str, body: &mut Value, status: String) {
    match kind {
        "binding" if body["confirmed"] == false => body["confirmed"] = json!(true),
        "literature" if body["checklist"]["identity"] == SENDER_REPORTED => {
            body["checklist"]["identity"] = json!(status);
            body["note"]["identityChecked"] = json!(true);
        }
        "theory" if body["status"] == "open" => body["status"] = json!(status),
        "application" | "checkpoint" if body["state"] == IMPORTED_STATE => {
            body["state"] = json!(status);
        }
        _ => {}
    }
}

/// Every layer comes off: earlier releases marked a record again each time it
/// was taken back, and such a value still compares as its package stated it.
fn restore(value: &mut Value, marked: &str, status: &str, held: &str) {
    while let Some((sender_status, original)) = value
        .get(marked)
        .and_then(Value::as_str)
        .and_then(split_imported_mark)
        .map(|(status, original)| (status.to_string(), original.to_string()))
    {
        value[marked] = json!(original);
        if value.get(status).and_then(Value::as_str) == Some(held) {
            value[status] = json!(sender_status);
        }
    }
}

/// `marked` without any imported mark.
fn unmarked(mut marked: &str) -> &str {
    while let Some((_, original)) = split_imported_mark(marked) {
        marked = original;
    }
    marked
}

/// The record as its package stated it, so holding a status back never reads
/// as a change, while a decision made here still does.
pub(super) fn as_sent(kind: &str, value: &mut Value) {
    match kind {
        "execution" if value.get("command").is_some() => *value = super::receipt::portable(value),
        // Packages from earlier versions hold the sender's full paths.
        "paper" => {
            let revisions = value.get_mut("revisions").and_then(Value::as_array_mut);
            for revision in revisions.into_iter().flatten() {
                if let Some(manifest) = revision.get_mut("dependencyManifest") {
                    drop_places(manifest);
                }
            }
        }
        "note" => restore(value, "origin", "state", "proposed"),
        "evidence" => restore(value, "assessor", "assessment", "not_checked"),
        "claim" => {
            restore(value, "origin", "workflowState", "proposed");
            let versions = value.get_mut("versions").and_then(Value::as_array_mut);
            for version in versions.into_iter().flatten() {
                let original = version
                    .get("origin")
                    .and_then(Value::as_str)
                    .map(|origin| unmarked(origin).to_string());
                if let Some(original) = original {
                    version["origin"] = json!(original);
                }
            }
        }
        _ => {
            if let Some(body) = value.get_mut("body") {
                record_as_sent(kind, body);
            }
        }
    }
}
