//! What the Activity page lists from Workspace: unfinished responses, unfinished
//! local jobs, and requests waiting for an answer.
use crate::workbench::{
    desk::err,
    runtime as host,
    store::{run_store, WorkbenchResult},
};
use serde_json::{json, Value};

#[tauri::command]
pub async fn workbench_research_activity() -> WorkbenchResult<Value> {
    let pending = host::codex::requests::codex_pending_requests();
    let mut activity=run_store(|s|{let c=s.pooled_connection()?;
        let mut q=c.prepare("SELECT s.id,s.workspace_id,s.title,b.provider_thread_id,t.provider_turn_id,t.state FROM turns t JOIN session_bindings b ON b.id=t.binding_id JOIN sessions s ON s.id=b.session_id WHERE b.retired_at IS NULL AND t.terminal_at IS NULL ORDER BY t.created_at DESC LIMIT 100").map_err(err)?;
        let turns=q.query_map([],|r|Ok(json!({"sessionId":r.get::<_,String>(0)?,"workspaceId":r.get::<_,Option<String>>(1)?,"title":r.get::<_,String>(2)?,"threadId":r.get::<_,String>(3)?,"turnId":r.get::<_,Option<String>>(4)?,"state":r.get::<_,String>(5)?}))).map_err(err)?.collect::<Result<Vec<_>,_>>().map_err(err)?;
        let jobs=activity_jobs(&c)?;
        Ok(json!({"turns":turns,"jobs":jobs}))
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

#[cfg(test)]
mod tests;
