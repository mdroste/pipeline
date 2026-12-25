//! Commands for comments on a passage of a paper, kept when the same paper is built
//! again.
use super::{run_store, WorkbenchError, WorkbenchResult};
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

/// Comments on the same document's earlier PDFs. Every build writes new bytes,
/// even of unchanged text, so without these a rebuild would empty the list. A
/// build that belongs to no document files each PDF as a document of its own;
/// its configuration says which ones are the same paper.
const EARLIER_COMMENTS: &str = "
    WITH pdfs AS (
        SELECT pr.id, pr.paper_id, pr.captured_at, 'pdf-bytes:' || json_extract(pr.dependency_manifest_json,'$.files[0].contentHash') AS bytes
        FROM paper_revisions pr JOIN papers p ON p.id=pr.paper_id
        WHERE p.workspace_id=?1 AND pr.input_kind='pdf'
    ),
    shown AS (SELECT * FROM pdfs WHERE ?2 IN ('revision:' || id, bytes)),
    builds AS (
        SELECT json_extract(b.body_json,'$.pdf.revision.id') AS revision, e.profile_id AS profile
        FROM project_records b JOIN research_executions e ON e.id=json_extract(b.body_json,'$.executionId')
        WHERE b.workspace_id=?1 AND b.kind='build' AND json_extract(b.body_json,'$.recordType')='receipt'
    ),
    versions AS (
        SELECT id, bytes FROM pdfs
        WHERE captured_at < (SELECT MAX(captured_at) FROM shown)
        AND (paper_id IN (SELECT paper_id FROM shown) OR id IN (
            SELECT revision FROM builds WHERE profile IN (
                SELECT profile FROM builds WHERE revision IN (SELECT id FROM shown)
            )
        ))
    )
    SELECT id, anchor_json, body, created_at, replacement FROM passage_comments
    WHERE workspace_id=?1
    AND (document_key IN (SELECT bytes FROM versions) OR document_key IN (SELECT 'revision:' || id FROM versions))
    UNION ALL
    SELECT id, json_extract(body_json,'$.selection'), json_extract(body_json,'$.body'), updated_at, NULL
    FROM project_records WHERE workspace_id=?1 AND kind='anchor'
    AND json_extract(body_json,'$.selection.page') IS NOT NULL
    AND json_extract(body_json,'$.selection.revisionId') IN (SELECT id FROM versions)
    ORDER BY 4,1";

fn comments(conn: &Connection, ws: &str, key: &str) -> WorkbenchResult<Vec<Value>> {
    let mut found = listed(conn, COMMENTS, ws, key)?;
    for mut comment in listed(conn, EARLIER_COMMENTS, ws, key)? {
        if !found.iter().any(|current| current["id"] == comment["id"]) {
            comment["earlier"] = json!(true);
            found.push(comment);
        }
    }
    Ok(found)
}

fn listed(conn: &Connection, sql: &str, ws: &str, key: &str) -> WorkbenchResult<Vec<Value>> {
    let storage = |e| WorkbenchError::storage("Could not load comments", e);
    let mut stmt = conn.prepare(sql).map_err(storage)?;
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
            CREATE TABLE paper_revisions(id TEXT,paper_id TEXT,input_kind TEXT,dependency_manifest_json TEXT,captured_at TEXT);
            CREATE TABLE research_executions(id TEXT,profile_id TEXT);
            CREATE TABLE project_records(id TEXT,workspace_id TEXT,kind TEXT,body_json TEXT,updated_at TEXT);
            INSERT INTO workspaces VALUES ('w'),('other');
            INSERT INTO papers VALUES('p','w');
            INSERT INTO paper_revisions VALUES('r','p','pdf','{\"files\":[{\"contentHash\":\"bytes\"}]}','1');
            INSERT INTO project_records VALUES('a','w','anchor','{\"body\":\"Earlier\",\"selection\":{\"revisionId\":\"r\",\"page\":1,\"quote\":\"First\"}}','2026');").unwrap();
        db.execute_batch(include_str!("../migrations/038_passage_comments.sql"))
            .unwrap();
        for (id, ws, key) in [
            ("b", "w", "pdf-bytes:bytes"),
            ("c", "other", "pdf-bytes:bytes"),
            ("d", "w", "pdf-bytes:else"),
            ("e", "w", "pdf-bytes:rebuilt"),
        ] {
            db.execute("INSERT INTO passage_comments(id,workspace_id,document_key,anchor_json,body) VALUES(?1,?2,?3,'{}','Comment')",params![id,ws,key]).unwrap();
        }
        let rows = comments(&db, "w", "pdf-bytes:bytes").unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().any(|r| r["body"] == "Earlier"));
        assert!(rows.iter().any(|r| r["id"] == "b"));
        // A rebuild has other bytes and keeps the comments made on this PDF.
        db.execute_batch("INSERT INTO paper_revisions VALUES('r2','p','pdf','{\"files\":[{\"contentHash\":\"rebuilt\"}]}','2');")
            .unwrap();
        let listed = |key: &str| -> Vec<(String, bool)> {
            comments(&db, "w", key)
                .unwrap()
                .iter()
                .map(|r| (r["id"].as_str().unwrap().into(), r["earlier"] == true))
                .collect()
        };
        let named = |rows: &[(&str, bool)]| -> Vec<(String, bool)> {
            rows.iter()
                .map(|(id, earlier)| ((*id).into(), *earlier))
                .collect()
        };
        assert_eq!(
            listed("pdf-bytes:rebuilt"),
            named(&[("e", false), ("a", true), ("b", true)])
        );
        // The first PDF, opened again, has nothing earlier than itself.
        assert_eq!(
            listed("pdf-bytes:bytes"),
            named(&[("a", false), ("b", false)])
        );
        // Builds without a document are the same paper when one configuration
        // made them.
        for (build, profile) in [("3", "one"), ("4", "two"), ("5", "one")] {
            db.execute_batch(&format!(
                "INSERT INTO papers VALUES('p{build}','w');
                 INSERT INTO paper_revisions VALUES('r{build}','p{build}','pdf','{{\"files\":[{{\"contentHash\":\"b{build}\"}}]}}','{build}');
                 INSERT INTO research_executions VALUES('x{build}','{profile}');
                 INSERT INTO project_records VALUES('build_x{build}','w','build','{{\"recordType\":\"receipt\",\"executionId\":\"x{build}\",\"pdf\":{{\"revision\":{{\"id\":\"r{build}\"}}}}}}','2026');
                 INSERT INTO passage_comments(id,workspace_id,document_key,anchor_json,body) VALUES('c{build}','w','pdf-bytes:b{build}','{{}}','Comment');"
            ))
            .unwrap();
        }
        assert_eq!(
            listed("pdf-bytes:b5"),
            named(&[("c5", false), ("c3", true)])
        );
    }
}
