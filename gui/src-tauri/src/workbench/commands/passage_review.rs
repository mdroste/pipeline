use super::*;
use crate::workbench::project;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// Captured-reader annotations and new PDF comments share a list for the
/// exact PDF bytes, including when opened from a working folder.
const COMMENTS: &str = "
    SELECT id, anchor_json, body, created_at, replacement FROM passage_comments
    WHERE workspace_id=?1 AND document_key=?2
    UNION ALL
    SELECT id, json_extract(body_json,'$.selection'), json_extract(body_json,'$.body'), updated_at, NULL
    FROM project_records WHERE workspace_id=?1 AND kind='anchor'
    AND json_extract(body_json,'$.selection.page') IS NOT NULL
    AND (?2='revision:' || json_extract(body_json,'$.selection.revisionId')
        OR json_extract(body_json,'$.selection.revisionId') IN (
            SELECT pr.id FROM paper_revisions pr JOIN papers p ON p.id=pr.paper_id
            WHERE p.workspace_id=?1 AND pr.input_kind='pdf'
            AND ?2='pdf-bytes:' || json_extract(pr.dependency_manifest_json,'$.files[0].contentHash')
        ))
    ORDER BY 4,1";

fn comments(conn: &Connection, ws: &str, key: &str) -> WorkbenchResult<Vec<Value>> {
    let storage = |e| WorkbenchError::storage("Could not load comments", e);
    let mut stmt = conn.prepare(COMMENTS).map_err(storage)?;
    let rows = stmt
        .query_map(params![ws, key], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(storage)?;
    rows.map(|row| {
        let (id, anchor, body, replacement) = row.map_err(storage)?;
        let anchor: Value = serde_json::from_str(&anchor)
            .map_err(|e| WorkbenchError::storage("Could not read the saved passage", e))?;
        Ok(json!({"id":id,"anchor":anchor,"body":body,"replacement":replacement}))
    })
    .collect()
}
#[tauri::command]
pub async fn workbench_passage_comments(
    workspace_id: String,
    document_key: String,
) -> WorkbenchResult<Vec<Value>> {
    run_store(move |store| comments(&store.connection()?, &workspace_id, &document_key)).await
}

fn valid_anchor(anchor: &Value, source: bool) -> bool {
    let Some(quote) = anchor["quote"].as_str() else {
        return false;
    };
    if quote.encode_utf16().count() > 16000 {
        return false;
    }
    if source {
        let (Some(start), Some(end)) = (anchor["start"].as_u64(), anchor["end"].as_u64()) else {
            return false;
        };
        return !quote.is_empty()
            && end.checked_sub(start) == Some(quote.encode_utf16().count() as u64)
            && anchor["line"].as_u64().is_some_and(|line| line > 0)
            && ["before", "after"].iter().all(|k| {
                anchor[*k]
                    .as_str()
                    .is_some_and(|s| s.encode_utf16().count() <= 48)
            });
    }
    if !anchor["page"].as_u64().is_some_and(|p| p > 0) {
        return false;
    }
    if !anchor["point"].is_null()
        && !["x", "y"]
            .iter()
            .all(|k| anchor["point"][*k].as_f64().is_some_and(|v| v >= 0.0))
    {
        return false;
    }
    if anchor["region"].is_null() {
        return true;
    }
    let Some(rect) = anchor["region"].as_array() else {
        return false;
    };
    rect.len() == 4
        && rect
            .iter()
            .all(|v| v.as_f64().is_some_and(|n| (0.0..=1.0).contains(&n)))
        && rect[2].as_f64() > Some(0.0)
        && rect[3].as_f64() > Some(0.0)
}

#[tauri::command]
pub async fn workbench_add_passage_comment(
    workspace_id: String,
    document_key: String,
    id: String,
    anchor: Value,
    body: String,
    replacement: Option<String>,
) -> WorkbenchResult<()> {
    if replacement.as_ref().is_some_and(|s| s.len() > 64000)
        || body.trim().is_empty()
        || body.len() > 32000
        || document_key.is_empty()
        || document_key.len() > 8192
        || id.len() > 128
        || id.is_empty()
        || anchor.to_string().len() > 100000
        || !valid_anchor(&anchor, document_key.starts_with("source:"))
    {
        return Err(WorkbenchError::invalid(
            "Choose a valid passage and a shorter comment.",
        ));
    }
    run_store(move |store| {
        store.connection()?.execute("INSERT INTO passage_comments(workspace_id,document_key,id,anchor_json,body,replacement) VALUES (?1,?2,?3,?4,?5,?6)",params![workspace_id,document_key,id,anchor.to_string(),body.trim(),replacement]).map_err(|e|WorkbenchError::storage("Could not save the comment",e))?;
        Ok(())
    }).await
}
#[tauri::command]
pub async fn workbench_passage_build(
    workspace_id: String,
    revision_id: Option<String>,
    pdf_hash: Option<String>,
    execution_id: Option<String>,
) -> WorkbenchResult<Option<Value>> {
    run_store(move |store| {
        project::passage_build(
            &store,
            &workspace_id,
            revision_id.as_deref(),
            pdf_hash.as_deref(),
            execution_id.as_deref(),
        )
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn validates_utf16_offsets_and_pdf_regions() {
        let mut source =
            json!({"quote":"𝛽\r\n","start":12,"end":16,"line":2,"before":"Assume ","after":"."});
        assert!(valid_anchor(&source, true));
        source["end"] = json!(15);
        assert!(!valid_anchor(&source, true));
        assert!(valid_anchor(
            &json!({"page":2,"region":[0.1,0.1,0.2,0.2],"quote":""}),
            false
        ));
        assert!(!valid_anchor(
            &json!({"page":2,"region":[0.1,1.2,0.0,0.2],"quote":""}),
            false
        ));
    }
    #[test]
    fn combines_legacy_and_new_comments_only_for_this_workspace_and_pdf() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE workspaces(id TEXT PRIMARY KEY);
            CREATE TABLE papers(id TEXT,workspace_id TEXT);
            CREATE TABLE paper_revisions(id TEXT,paper_id TEXT,input_kind TEXT,dependency_manifest_json TEXT);
            CREATE TABLE project_records(id TEXT,workspace_id TEXT,kind TEXT,body_json TEXT,updated_at TEXT);
            INSERT INTO workspaces VALUES ('w'),('other');
            INSERT INTO papers VALUES('p','w');
            INSERT INTO paper_revisions VALUES('r','p','pdf','{\"files\":[{\"contentHash\":\"bytes\"}]}');
            INSERT INTO project_records VALUES('a','w','anchor','{\"body\":\"Earlier\",\"selection\":{\"revisionId\":\"r\",\"page\":1,\"quote\":\"First\"}}','2026');").unwrap();
        db.execute_batch(include_str!("../migrations/038_passage_comments.sql"))
            .unwrap();
        for (id, ws, key) in [
            ("b", "w", "pdf-bytes:bytes"),
            ("c", "other", "pdf-bytes:bytes"),
            ("d", "w", "pdf-bytes:else"),
        ] {
            db.execute("INSERT INTO passage_comments(id,workspace_id,document_key,anchor_json,body) VALUES(?1,?2,?3,'{}','Comment')",params![id,ws,key]).unwrap();
        }
        let rows = comments(&db, "w", "pdf-bytes:bytes").unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r["body"] == "Earlier"));
        assert!(rows.iter().any(|r| r["id"] == "b"));
    }
}
