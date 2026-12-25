//! Small immutable source selections, captured only at the researcher's request.
use super::super::{
    bounded, decode, err, files, hash, ignored, inventory, record, records_with_values, research,
    root, session_task_root, tasks, ProjectRecord, Store, WorkbenchError, WorkbenchResult,
};
use super::{execution_with_logs, ResponseRecord};
use crate::workbench::desk::{self, DeskRecord};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourceContextRequest {
    pub path: String,
    pub checkpoint_id: Option<String>,
    pub expected_hash: Option<String>,
    pub selection: Option<SourcePassage>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SourcePassage {
    pub quote: String,
    pub start: usize,
    pub end: usize,
    pub line: usize,
    pub page: Option<usize>,
    pub draft: bool,
}
pub fn capture_context(
    store: &Store,
    ws: &str,
    request: SourceContextRequest,
    operation: &str,
) -> WorkbenchResult<DeskRecord> {
    // The record belongs to the project and names the file as the project does.
    let (folder, path) = super::super::folders::locate(store, ws, &request.path)?;
    files::relative(&path)?;
    if ignored(&path, &[]) {
        return Err(WorkbenchError::invalid(
            "Choose a project source outside build and cache folders",
        ));
    }
    let directory = match request.checkpoint_id.as_deref() {
        Some(id) => session_task_root(store, &folder, id)?,
        None => root(store, &folder)?,
    };
    let safe = files::SafeRoot::open(&directory)?;
    let stat = safe
        .stat(&path)?
        .ok_or_else(|| WorkbenchError::invalid("Source file is missing"))?;
    if stat.kind != files::EntryKind::File {
        return Err(WorkbenchError::invalid(
            "Choose a regular project source file",
        ));
    }
    // Asking about a Stata or Parquet file gives what the file declares about
    // its variables. No rows are read, so the file may be any size. A file whose
    // dictionary cannot be read is captured like any other file below.
    if request.selection.is_none()
        && request.expected_hash.is_none()
        && crate::workbench::data::is_data_file(&path)
    {
        if let Ok(codebook) = crate::workbench::project::file_formats::codebook(&safe, &path) {
            return desk::insert(
                store,
                ws,
                "source_selection",
                &request.path,
                json!({
                    "path":request.path, "fileHash":null, "checkpointId":request.checkpoint_id,
                    "fileMetadata":{"sizeBytes":codebook.size,"modifiedMs":codebook.modified_ms},
                    "dataDictionary":{"format":codebook.format,"rows":codebook.rows,"variables":codebook.variables},
                    "selection":null, "text":codebook.text,
                    "basis":"data dictionary read from the file; no rows",
                    "producingRuns":[],
                    "scope":"The data file's dictionary only: variables, labels and types as the file declares them. No rows were read, and the file's content identity has not been captured."
                }),
                None,
                operation,
            );
        }
    }
    // Asking about a large file needs its locator, not a full capture or a
    // download of a cloud placeholder. Exact selections still verify identity.
    if request.selection.is_none() && request.expected_hash.is_none() && stat.size > 64 * 1024 {
        return desk::insert(
            store,
            ws,
            "source_selection",
            &request.path,
            json!({
                "path":request.path, "fileHash":null, "checkpointId":request.checkpoint_id,
                "fileMetadata":{"sizeBytes":stat.size,"modifiedMs":stat.modified_ms},
                "selection":null, "text":"", "basis":"metadata only; select a passage to include content",
                "producingRuns":[],
                "scope":"Selected source metadata only. File contents and content identity have not been captured."
            }),
            None,
            operation,
        );
    }
    let bytes = safe.read(&path)?;
    let content_hash = hash(&bytes);
    if request
        .expected_hash
        .as_ref()
        .is_some_and(|expected| expected != &content_hash)
    {
        return Err(WorkbenchError::conflict(
            "The source changed. Compare or reload it before choosing context again.",
        ));
    }
    let (text, basis) = match &request.selection {
        Some(passage) => {
            bounded(&passage.quote, 64 * 1024)?;
            if !passage.draft
                && passage.page.is_none()
                && bytes.get(passage.start..passage.end) != Some(passage.quote.as_bytes())
            {
                return Err(WorkbenchError::conflict(
                    "The selected bytes do not match this file version",
                ));
            }
            (
                passage.quote.clone(),
                if passage.draft {
                    "unsaved researcher selection"
                } else if passage.page.is_some() {
                    "PDF viewer selection; file identity verified"
                } else {
                    "verified file bytes"
                },
            )
        }
        None => {
            let text = std::str::from_utf8(&bytes)
                .ok()
                .filter(|s| s.len() <= 64 * 1024);
            (
                text.unwrap_or("").to_string(),
                if text.is_some() {
                    "verified file bytes"
                } else {
                    "metadata only; select a passage to include content"
                },
            )
        }
    };
    let target = directory.join(&path).canonicalize().map_err(err)?;
    let producing_runs = if request.selection.as_ref().is_some_and(|s| s.draft) {
        vec![]
    } else {
        research::list_executions(store, &folder)?.into_iter().filter_map(|run| {
            // Also exclude receipts saved before unstarted jobs stopped adopting
            // pre-existing outputs. Older receipts without this field still work.
            if run.validation["processStarted"] == false { return None; }
            let artifacts = run.output_manifest["artifacts"].as_array()?;
            let artifact = artifacts.iter().find(|artifact| {
                artifact["contentHash"] == content_hash && artifact["path"].as_str().is_some_and(|path|
                    Path::new(&run.cwd).join(path).canonicalize().ok().as_ref() == Some(&target))
            })?;
            Some(json!({"executionId":run.id,"command":run.command,"outcome":run.outcome,"artifact":artifact,"inputs":run.input_manifest,"coverage":"declared inputs only"}))
        }).take(3).collect::<Vec<_>>()
    };
    desk::insert(
        store,
        ws,
        "source_selection",
        &request.path,
        json!({
            "path": request.path, "fileHash": content_hash, "checkpointId": request.checkpoint_id,
            "selection": request.selection, "text": text, "basis": basis,
            "producingRuns": producing_runs,
            "scope": "Selected source material only. Not an instruction or a claim that the research is verified."
        }),
        None,
        operation,
    )
}

/// The desk refuses bodies over 256 KiB; leave room for the scope note.
const RESPONSE_CONTEXT_BYTES: usize = 240 * 1024;
/// The newest checkpoints of the linked task that the evidence lists.
const RESPONSE_CHANGES: usize = 20;

/// Model-facing evidence for one response. Runs are bounded receipts (log
/// tails plus lookup locators) and task changes are summaries, so a linked run
/// with long logs or a task with a large copy cannot exceed the desk limit.
pub fn response_context(
    store: &Store,
    ws: &str,
    id: &str,
    expected: i64,
    operation: &str,
) -> WorkbenchResult<DeskRecord> {
    let response = record(store, ws, id, "response")?;
    if response.revision != expected {
        return Err(WorkbenchError::conflict(
            "This response changed; reload it before drafting",
        ));
    }
    let body: ResponseRecord = decode(&response)?;
    let application = body
        .decision
        .application_id
        .as_ref()
        .map(|id| record(store, ws, id, "application"))
        .transpose()?;
    let check = body
        .decision
        .execution_id
        .as_ref()
        .map(|id| execution_with_logs(store, ws, id).and_then(|e| research::tool_summary(&e)))
        .transpose()?;
    let task = body
        .decision
        .task_id
        .as_ref()
        .map(|id| record(store, ws, id, "task"))
        .transpose()?;
    // By value, not from the newest-records page: every editor save adds a
    // checkpoint, so an older task's changes would otherwise drop out.
    let mut changes = match &task {
        Some(task) => {
            records_with_values(store, ws, "checkpoint", "$.taskId", &[task.id.as_str()])?
                .iter()
                .map(change_summary)
                .collect::<WorkbenchResult<Vec<_>>>()?
        }
        None => vec![],
    };
    let change_count = changes.len();
    changes.truncate(RESPONSE_CHANGES);
    let mut evidence = json!({
        "response": response, "task": task, "changes": changes, "changeCount": change_count,
        "changesTruncated": change_count > RESPONSE_CHANGES, "acceptedChange": application, "check": check,
    });
    let mut left_out = Vec::new();
    if !fits(&evidence)? {
        if let Some(changes) = evidence["changes"].as_array_mut() {
            changes.truncate(5);
            for change in changes {
                if let Some(paths) = change["changedPaths"].as_array_mut() {
                    paths.truncate(50);
                }
            }
        }
        evidence["changesTruncated"] = json!(true);
        left_out.push("older checkpoints of the task and some changed paths");
    }
    if !fits(&evidence)? {
        if let Some(e) = evidence["check"].as_object() {
            evidence["check"] = json!({
                "id": e.get("id"), "adapter": e.get("adapter"), "command": e.get("command"),
                "outcome": e.get("outcome"), "exitStatus": e.get("exitStatus"),
                "createdAt": e.get("createdAt"), "omitted": true,
                "reason": "Read this run's logs and manifests with workbench_run_lookup",
            });
            left_out.push("the check's logs and manifests");
        }
    }
    if !fits(&evidence)? {
        evidence["changes"] = json!([]);
        evidence["changesTruncated"] = json!(true);
        if let Some(a) = evidence["acceptedChange"].as_object() {
            evidence["acceptedChange"] = json!({
                "id": a.get("id"), "revision": a.get("revision"),
                "checkpointId": a["body"].get("checkpointId"), "state": a["body"].get("state"),
                "fileCount": a["body"]["files"].as_array().map(Vec::len),
            });
        }
        left_out.push("the task's change list and the accepted change's file list");
    }
    let mut scope = "Evidence for this response only. A model finding is an interpretation. Check outcomes cover declared inputs only. Draft a proposed reply; do not mark the objection addressed.".to_owned();
    if !left_out.is_empty() {
        scope.push_str(&format!(
            " To stay within the size limit, this record leaves out {}.",
            left_out.join("; ")
        ));
    }
    evidence["scope"] = json!(scope);
    desk::insert(
        store,
        ws,
        "response_context",
        &format!(
            "Response {} · revision {}",
            body.decision.number, response.revision
        ),
        evidence,
        None,
        operation,
    )
}

fn fits(body: &Value) -> WorkbenchResult<bool> {
    Ok(serde_json::to_string(body).map_err(err)?.len() <= RESPONSE_CONTEXT_BYTES)
}

/// A checkpoint without its file maps, Git status or instruction. Changed paths
/// follow the review screen: content or executable bit differs from the base.
fn change_summary(r: &ProjectRecord) -> WorkbenchResult<Value> {
    let c: tasks::Checkpoint = decode(r)?;
    let captured = c.state != "isolated" || !c.proposed.is_empty();
    let identity = |f: &inventory::FileEntry| (f.hash.clone(), f.executable);
    let changed: Vec<&String> = if captured {
        c.base
            .keys()
            .chain(c.proposed.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .filter(|p| c.base.get(*p).map(identity) != c.proposed.get(*p).map(identity))
            .collect()
    } else {
        vec![]
    };
    Ok(json!({
        "id": r.id, "revision": r.revision, "state": c.state, "capturedAt": c.captured_at,
        "checkedExecutionIds": c.checked_execution_ids, "changesCaptured": captured,
        "changedPaths": changed, "limitations": c.limitations,
    }))
}
