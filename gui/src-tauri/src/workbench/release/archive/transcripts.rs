//! Readable transcript projection for portable research archives.

use super::format::{MAX_ARCHIVE_ENTRIES, MAX_ENTRY_BYTES};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use crate::workbench::transcript_text::transcript_text;
use rusqlite::{types::Type, Connection};
use serde_json::{json, Value};
use std::cell::Cell;
use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};

fn visit_items(
    connection: &Connection,
    session_id: &str,
    mut visit: impl FnMut(Value) -> WorkbenchResult<()>,
) -> WorkbenchResult<()> {
    let mut statement = connection.prepare(
        "SELECT i.id,i.turn_id,i.provider_item_id,i.item_kind,i.payload_json,i.is_final,i.created_at,i.updated_at \
         FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id \
         WHERE b.session_id=?1 AND NOT EXISTS (\
           SELECT 1 FROM transcript_items newer JOIN session_bindings nb ON nb.id=newer.binding_id \
           WHERE nb.session_id=b.session_id AND nb.provider_thread_id=b.provider_thread_id AND newer.provider_item_id=i.provider_item_id AND nb.incarnation>b.incarnation\
         ) ORDER BY i.created_at,i.id",
    ).map_err(|error| WorkbenchError::storage("Failed to prepare transcript export", error))?;
    let items = statement
        .query_map([session_id], |row| {
            let payload: String = row.get(4)?;
            let payload = serde_json::from_str::<Value>(&payload).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(4, Type::Text, Box::new(error))
            })?;
            Ok(json!({
                "id": row.get::<_, String>(0)?,
                "turnId": row.get::<_, Option<String>>(1)?,
                "providerItemId": row.get::<_, String>(2)?,
                "itemKind": row.get::<_, String>(3)?,
                "payload": payload,
                "isFinal": row.get::<_, bool>(5)?,
                "createdAt": row.get::<_, String>(6)?,
                "updatedAt": row.get::<_, String>(7)?,
            }))
        })
        .map_err(|error| WorkbenchError::storage("Failed to read transcript", error))?;
    for item in items {
        visit(
            item.map_err(|error| WorkbenchError::storage("Failed to decode transcript", error))?,
        )?;
    }
    Ok(())
}

/// A transcript heading. The record doesn't say which system wrote a reply.
pub(crate) fn transcript_role(item_kind: &str) -> &'static str {
    if item_kind.to_ascii_lowercase().contains("user") {
        "You"
    } else {
        "Assistant"
    }
}

fn message(output: &mut impl Write, item: &Value) -> io::Result<()> {
    let kind = item.get("itemKind").and_then(Value::as_str).unwrap_or("");
    if kind.to_ascii_lowercase().contains("message") {
        if let Some(text) = item.get("payload").and_then(transcript_text) {
            let role = transcript_role(kind);
            write!(output, "## {role}\n\n{text}\n\n")?;
        }
    }
    Ok(())
}

/// Both writers draw on a single archive budget, including JSON escaping
/// and separators. Check before buffering each fragment.
struct Bounded<'a> {
    output: BufWriter<File>,
    entry_left: u64,
    total_left: &'a Cell<u64>,
}

impl Write for Bounded<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let count = bytes.len() as u64;
        if count > self.entry_left {
            return Err(io::Error::other(
                "A readable transcript exceeds the 512 MiB archive-entry limit",
            ));
        }
        if count > self.total_left.get() {
            return Err(io::Error::other("Expanded research archive exceeds 2 GiB"));
        }
        self.output.write_all(bytes)?;
        self.entry_left -= count;
        self.total_left.set(self.total_left.get() - count);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

fn failed(error: impl std::fmt::Display) -> WorkbenchError {
    WorkbenchError::storage("Failed to stage a transcript", error)
}

/// One conversation's readable transcript, rendered into staging.
pub(super) struct StagedTranscript {
    pub(super) id: String,
    pub(super) markdown: PathBuf,
    pub(super) json: PathBuf,
}

/// Renders every transcript before the archive is written, so the space they
/// need is known exactly before anything else claims it.
pub(super) fn stage_transcripts(
    snapshot: &Connection,
    staging: &Path,
    total: u64,
) -> WorkbenchResult<(Vec<StagedTranscript>, u64)> {
    stage_with_limits(snapshot, staging, total, MAX_ENTRY_BYTES)
}

fn stage_with_limits(
    snapshot: &Connection,
    staging: &Path,
    total: u64,
    entry_limit: u64,
) -> WorkbenchResult<(Vec<StagedTranscript>, u64)> {
    let folder = tempfile::tempdir_in(staging).map_err(failed)?;
    let mut statement = snapshot
        .prepare("SELECT id,title FROM sessions ORDER BY id")
        .map_err(failed)?;
    let rows = statement
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(failed)?;
    let mut staged = Vec::new();
    let left = Cell::new(total);
    for (index, row) in rows.enumerate() {
        if (index + 1) * 2 + 2 > MAX_ARCHIVE_ENTRIES {
            return Err(WorkbenchError::invalid(
                "Research archive contains too many entries",
            ));
        }
        let (id, title) = row.map_err(failed)?;
        let markdown = folder.path().join(format!("{index}.md"));
        let encoded = folder.path().join(format!("{index}.json"));
        let writer = |path: &Path| -> WorkbenchResult<Bounded<'_>> {
            Ok(Bounded {
                output: BufWriter::new(File::create(path).map_err(failed)?),
                entry_left: entry_limit,
                total_left: &left,
            })
        };
        let mut md = writer(&markdown)?;
        let mut json = writer(&encoded)?;
        write!(md, "# {title}\n\n").map_err(failed)?;
        json.write_all(b"{\n  \"schemaVersion\": 1,\n  \"session\": ")
            .map_err(failed)?;
        serde_json::to_writer(&mut json, &json!({"id": id, "title": title})).map_err(failed)?;
        json.write_all(b",\n  \"items\": [").map_err(failed)?;
        let mut first = true;
        visit_items(snapshot, &id, |item| {
            message(&mut md, &item).map_err(failed)?;
            if !first {
                json.write_all(b",").map_err(failed)?;
            }
            first = false;
            json.write_all(b"\n").map_err(failed)?;
            serde_json::to_writer_pretty(&mut json, &item).map_err(failed)?;
            Ok(())
        })?;
        json.write_all(b"\n  ]\n}").map_err(failed)?;
        md.flush().map_err(failed)?;
        json.flush().map_err(failed)?;
        staged.push(StagedTranscript {
            id,
            markdown,
            json: encoded,
        });
    }
    // The caller's enclosing staging directory owns the finished transcripts.
    let _ = folder.keep();
    Ok((staged, total - left.get()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reply_is_labelled_by_role_and_never_as_one_provider() {
        let items = [
            json!({"itemKind":"userMessage","payload":{"text":"Question"}}),
            json!({"itemKind":"agentMessage","payload":{"text":"Answer"}}),
        ];
        let mut bytes = Vec::new();
        for item in &items {
            message(&mut bytes, item).unwrap();
        }
        let markdown = String::from_utf8(bytes).unwrap();
        assert!(markdown.contains("## You\n\nQuestion"), "{markdown}");
        assert!(markdown.contains("## Assistant\n\nAnswer"), "{markdown}");
        assert!(!markdown.contains("ChatGPT"));
    }

    #[test]
    fn an_export_keeps_each_thread_item_and_only_the_newest_copy_of_one() {
        use crate::agent_runtime::events::NormalizedEvent;
        use crate::workbench::store::{CreateSessionRequest, Store};
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open_at(&directory.path().join("store")).unwrap();
        let session = store
            .create_session(CreateSessionRequest {
                workspace_id: None,
                title: "Exported".into(),
                operation_id: "create".into(),
            })
            .unwrap()
            .record
            .id;
        let answer = |namespace: &str, thread: &str, text: &str| {
            let binding = store.bind_session(&session, namespace, thread).unwrap();
            let event = NormalizedEvent::ItemCompleted {
                epoch: 1,
                thread_id: thread.into(),
                turn_id: "turn".into(),
                item_id: "item-1".into(),
                item_kind: "agentMessage".into(),
                item: json!({"id":"item-1","text":text}),
            };
            store.project_event(&binding.id, &event).unwrap();
        };
        answer("first", "thread-1", "Superseded copy");
        answer("second", "thread-1", "On the first thread");
        answer("second", "thread-2", "On the second thread");
        let connection = store.connection().unwrap();
        let (files, _) = stage_transcripts(&connection, directory.path(), 1_000_000).unwrap();
        let payload: Value = serde_json::from_reader(File::open(&files[0].json).unwrap()).unwrap();
        let items = payload["items"].as_array().unwrap();
        let texts: Vec<_> = items
            .iter()
            .map(|item| item["payload"]["text"].as_str().unwrap())
            .collect();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts.contains(&"On the first thread"), "{texts:?}");
        assert!(texts.contains(&"On the second thread"), "{texts:?}");
    }

    #[test]
    fn streamed_transcripts_charge_both_files_and_clean_up_late_overflow() {
        let directory = tempfile::tempdir().unwrap();
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE sessions(id,title); INSERT INTO sessions VALUES('s','Paper');
            CREATE TABLE session_bindings(id,session_id,provider_thread_id,incarnation);
            INSERT INTO session_bindings VALUES('b','s','thread',1);
            CREATE TABLE transcript_items(id,binding_id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at);").unwrap();
        let text = "\n\t\"sample".repeat(1000);
        for n in (0..100).rev() {
            db.execute(
                "INSERT INTO transcript_items VALUES(?1,'b',NULL,?1,'agentMessage',?2,1,?3,?3)",
                rusqlite::params![
                    format!("item-{n:03}"),
                    json!({"text":text}).to_string(),
                    n.to_string()
                ],
            )
            .unwrap();
        }
        let (files, used) = stage_transcripts(&db, directory.path(), 8_000_000).unwrap();
        let body = std::fs::read(&files[0].json).unwrap();
        let md = std::fs::read_to_string(&files[0].markdown).unwrap();
        assert_eq!(used, (body.len() + md.len()) as u64);
        let parsed: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(parsed["session"], json!({"id":"s","title":"Paper"}));
        assert_eq!(parsed["items"][0]["id"], "item-000");
        assert_eq!(parsed["items"][99]["payload"]["text"], text);
        assert_eq!(md.matches("## Assistant").count(), 100);
        let retry = tempfile::tempdir().unwrap();
        assert!(stage_with_limits(&db, retry.path(), used - 1, MAX_ENTRY_BYTES).is_err());
        assert!(stage_with_limits(&db, retry.path(), used, body.len() as u64 - 1).is_err());
        assert_eq!(std::fs::read_dir(retry.path()).unwrap().count(), 0);
        stage_with_limits(&db, retry.path(), used, body.len() as u64).unwrap();
    }
}
