//! The week's work across projects, as counts and short lists: accepted
//! notes, completed action items, conversations, code runs and words added
//! to the paper. Read only and bounded, for the Dashboard's Weekly review and
//! the Automations step that hands it to a written summary. No file, Git or
//! network reads; the word counts are the ones the project map kept.

use super::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::params;
use serde_json::{json, Value};

const MAX_PROJECTS: usize = 50;
const LISTED: usize = 3;
/// The digest stays well under what a prompt reference may carry.
const MAX_BYTES: usize = 32 * 1024;

fn err(error: rusqlite::Error) -> WorkbenchError {
    WorkbenchError::storage("Failed to read the weekly digest", error)
}

/// A few short texts and how many there were.
fn listed(
    connection: &rusqlite::Connection,
    sql: &str,
    ws: &str,
    since: &str,
) -> WorkbenchResult<(usize, Vec<String>)> {
    let mut statement = connection.prepare(sql).map_err(err)?;
    let rows = statement
        .query_map(params![ws, since], |row| row.get::<_, String>(0))
        .map_err(err)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(err)?;
    let shown = rows
        .iter()
        .take(LISTED)
        .map(|t| {
            t.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(200)
                .collect()
        })
        .collect();
    Ok((rows.len(), shown))
}

pub fn digest(store: &Store, days: u32) -> WorkbenchResult<Value> {
    if !(1..=31).contains(&days) {
        return Err(WorkbenchError::invalid("A digest covers 1 to 31 days"));
    }
    let since = (chrono::Utc::now() - chrono::Duration::days(days.into())).to_rfc3339();
    let connection = store.connection()?;
    let projects: Vec<(String, String)> = connection
        .prepare("SELECT id, name FROM workspaces WHERE archived_at IS NULL AND parent_id IS NULL ORDER BY updated_at DESC, id LIMIT ?1")
        .map_err(err)?
        .query_map([MAX_PROJECTS as i64], |row| Ok((row.get(0)?, row.get(1)?)))
        .map_err(err)?
        .collect::<Result<_, _>>()
        .map_err(err)?;
    let ids: Vec<String> = projects.iter().map(|(id, _)| id.clone()).collect();
    let (writing, _) = super::project::map::writing_progress(store, &ids)?;
    let start = (chrono::Local::now() - chrono::Duration::days(days.into()))
        .format("%Y-%m-%d")
        .to_string();
    let mut rows = Vec::new();
    for (ws, name) in &projects {
        let (notes, note_list) = listed(&connection,
            // A note is also updated when it is edited or pinned. The log tells an
            // acceptance from those; a note without one counts by its date.
            "SELECT body FROM research_notes n WHERE workspace_id=?1 AND state='accepted' AND julianday(updated_at)>=julianday(?2)
             AND (julianday(created_at)>=julianday(?2) OR coalesce((
                SELECT max(json_extract(details_json,'$.state') IS 'accepted' AND json_extract(details_json,'$.previous.state') IS NOT 'accepted')
                FROM change_log WHERE workspace_id=?1 AND entity_type='research_note' AND action='updated' AND entity_id=n.id AND julianday(created_at)>=julianday(?2)
             ), 1)) ORDER BY updated_at DESC",
            ws, &since)?;
        let (done, done_list) = listed(&connection,
            "SELECT json_extract(body_json,'$.objective') FROM project_records WHERE workspace_id=?1 AND kind='task' AND json_type(body_json,'$.origin') IS NULL AND json_extract(body_json,'$.status')='completed' AND julianday(updated_at)>=julianday(?2) ORDER BY updated_at DESC",
            ws, &since)?;
        let (talks, talk_list) = listed(&connection,
            "SELECT title FROM sessions WHERE workspace_id=?1 AND archived_at IS NULL AND julianday(updated_at)>=julianday(?2) ORDER BY updated_at DESC",
            ws, &since)?;
        let (runs, failed): (i64, i64) = connection
            .query_row(
                "SELECT count(*), sum(outcome IN ('failed','interrupted','timed_out')) FROM research_executions WHERE workspace_id IN (SELECT id FROM workspaces WHERE id=?1 OR parent_id=?1) AND julianday(created_at)>=julianday(?2)",
                params![ws, since],
                |row| Ok((row.get(0)?, row.get::<_, Option<i64>>(1)?.unwrap_or(0))),
            )
            .map_err(err)?;
        let words = writing
            .iter()
            .find(|w| &w.workspace_id == ws)
            .map(|w| {
                let before = w.days.range(..start.clone()).next_back().map(|(_, n)| *n);
                let latest = w.days.values().next_back().copied();
                match (before.or_else(|| w.days.values().next().copied()), latest) {
                    (Some(a), Some(b)) => b.saturating_sub(a),
                    _ => 0,
                }
            })
            .unwrap_or(0);
        if notes + done + talks == 0 && runs == 0 && words == 0 {
            continue;
        }
        rows.push(json!({
            "project": name.chars().take(120).collect::<String>(),
            "projectId": ws,
            "wordsAdded": words,
            "notesAccepted": notes, "notes": note_list,
            "actionItemsCompleted": done, "actionItems": done_list,
            "conversations": talks, "conversationTitles": talk_list,
            "codeRuns": runs, "failedRuns": failed,
        }));
    }
    let mut value = json!({"days": days, "since": since, "projects": rows});
    // Drop the quietest projects until the digest fits.
    while serde_json::to_vec(&value)
        .map_err(|e| WorkbenchError::invalid(e.to_string()))?
        .len()
        > MAX_BYTES
    {
        let Some(list) = value["projects"].as_array_mut() else {
            break;
        };
        if list.pop().is_none() {
            break;
        }
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workbench::store::CreateWorkspaceRequest;

    #[test]
    fn digest_counts_this_weeks_work_and_skips_quiet_projects() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(temp.path()).unwrap();
        let mut ids = Vec::new();
        for name in ["Busy", "Quiet"] {
            ids.push(
                store
                    .create_legacy_workspace(CreateWorkspaceRequest {
                        name: name.into(),
                        root: None,
                        operation_id: name.into(),
                    })
                    .unwrap()
                    .record
                    .id,
            );
        }
        let now = chrono::Utc::now().to_rfc3339();
        let c = store.connection().unwrap();
        c.execute("INSERT INTO research_notes(id,workspace_id,kind,body,state,origin,pinned,revision,created_at,updated_at) VALUES('n1',?1,'decision','Use county pairs','accepted','user',0,1,?2,?2)", params![ids[0], now]).unwrap();
        c.execute("INSERT INTO research_notes(id,workspace_id,kind,body,state,origin,pinned,revision,created_at,updated_at) VALUES('n2',?1,'decision','Old','accepted','user',0,1,'2020-01-01T00:00:00Z','2020-01-01T00:00:00Z')", [&ids[0]]).unwrap();
        c.execute("INSERT INTO research_executions(id,workspace_id,adapter,command_json,cwd,input_manifest_json,dependency_hash,outcome,output_manifest_json,validation_json,snapshot_consistency,created_at) VALUES('r1',?1,'stata','[]','root','[]','h','failed','[]','{}','complete',?2)", params![ids[0], now]).unwrap();
        let value = digest(&store, 7).unwrap();
        let projects = value["projects"].as_array().unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0]["project"], "Busy");
        assert_eq!(projects[0]["notesAccepted"], 1);
        assert_eq!(projects[0]["notes"], json!(["Use county pairs"]));
        assert_eq!(projects[0]["failedRuns"], 1);
        // Runs in a project's other folder count for the project.
        c.execute(
            "UPDATE workspaces SET parent_id=?1 WHERE id=?2",
            params![ids[0], ids[1]],
        )
        .unwrap();
        c.execute("UPDATE research_executions SET workspace_id=?1", [&ids[1]])
            .unwrap();
        let value = digest(&store, 7).unwrap();
        assert_eq!(value["projects"].as_array().unwrap().len(), 1);
        assert_eq!(value["projects"][0]["codeRuns"], 1);
        assert!(digest(&store, 0).is_err());
    }

    #[test]
    fn a_note_accepted_earlier_is_not_counted_again_when_it_is_edited_or_pinned() {
        use crate::workbench::research::{create_note, update_note};
        let temp = tempfile::tempdir().unwrap();
        let store = Store::open_at(temp.path()).unwrap();
        let ws = store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: "Paper".into(),
                root: None,
                operation_id: "paper".into(),
            })
            .unwrap()
            .record
            .id;
        let note = |body: &str, state: &str| {
            let request = json!({"workspaceId":ws,"paperId":null,"kind":"decision","body":body,"state":state,"origin":"user","pinned":false,"operationId":format!("make-{body}")});
            let id = create_note(&store, serde_json::from_value(request).unwrap(), false)
                .unwrap()
                .id;
            store
                .connection()
                .unwrap()
                .execute(
                    "UPDATE research_notes SET created_at='2020-01-01T00:00:00Z' WHERE id=?1",
                    [&id],
                )
                .unwrap();
            id
        };
        let change = |id: &str, revision: i64, change: Value| {
            let mut request = json!({"noteId":id,"expectedRevision":revision,"operationId":format!("{id}-{revision}")});
            request
                .as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            update_note(&store, serde_json::from_value(request).unwrap()).unwrap();
        };
        let pinned = note("Pinned", "accepted");
        change(&pinned, 1, json!({"pinned":true}));
        let edited = note("Edited", "accepted");
        change(
            &edited,
            1,
            json!({"body":"Edited again","state":"accepted"}),
        );
        let accepted = note("Accepted", "proposed");
        change(&accepted, 1, json!({"state":"accepted"}));
        change(&accepted, 2, json!({"pinned":true}));
        let value = digest(&store, 7).unwrap();
        assert_eq!(value["projects"][0]["notesAccepted"], 1);
        assert_eq!(value["projects"][0]["notes"], json!(["Accepted"]));
    }
}
