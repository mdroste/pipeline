//! What a job has printed: kept in memory while it runs, then read from its
//! receipt a page at a time.
use super::{
    get_execution, open_connection, validate_id, Store, WorkbenchError, WorkbenchResult, LOGS,
};
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::sync::Mutex;

#[derive(Default)]
pub(super) struct JobLog {
    generation: u64,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
}
/// Only a new execution may create its output sink. Late writes from a
/// closed generation cannot recreate a log or enter a replacement sink.
pub(crate) fn start_log(id: &str) -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let generation = NEXT.fetch_add(1, Ordering::Relaxed);
    LOGS.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(
            id.into(),
            JobLog {
                generation,
                ..JobLog::default()
            },
        );
    generation
}

pub(crate) fn append_log(id: &str, generation: u64, stream: &str, bytes: &[u8]) {
    let mut logs = LOGS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some(log) = logs.get_mut(id).filter(|log| log.generation == generation) else {
        return;
    };
    let target = if stream == "stdout" {
        &mut log.stdout
    } else {
        &mut log.stderr
    };
    let take = bytes
        .len()
        .min((4 * 1024 * 1024usize).saturating_sub(target.len()));
    target.extend_from_slice(&bytes[..take]);
    log.truncated |= take < bytes.len();
}
pub(crate) fn artifact_log(id: &str) -> (String, String, bool) {
    let logs = LOGS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let Some(log) = logs.get(id) else {
        return Default::default();
    };
    let (stdout, a) = super::super::artifact_runs::output_tail(&log.stdout);
    let (stderr, b) = super::super::artifact_runs::output_tail(&log.stderr);
    (stdout, stderr, log.truncated || a || b)
}
pub(crate) fn forget_artifact_log(id: &str) {
    LOGS.get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .remove(id);
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobLogPage {
    pub text: String,
    pub next_offset: usize,
    pub truncated: bool,
}
#[derive(Debug, Serialize)]
pub struct ExecutionOutput {
    pub stdout: Option<String>,
    pub stderr: Option<String>,
}
/// The saved output of one run, which execution lists leave out.
pub fn execution_output(store: &Store, ws: &str, id: &str) -> WorkbenchResult<ExecutionOutput> {
    let receipt = get_execution(store, id)?;
    if receipt.workspace_id != ws {
        return Err(WorkbenchError::invalid(
            "Job log is not available in this project",
        ));
    }
    Ok(ExecutionOutput {
        stdout: receipt.stdout,
        stderr: receipt.stderr,
    })
}
const LOG_PAGE_BYTES: usize = 64 * 1024;
/// Backs `limit` up to the start of a character it would split, so that character
/// arrives whole on the next page. Output that isn't valid UTF-8 has no boundary to
/// find and stays where it is.
pub(super) fn page_end(bytes: &[u8], start: usize, limit: usize) -> usize {
    for back in 1..=(limit - start).min(3) {
        let byte = bytes[limit - back];
        let width = match byte {
            0x80..=0xBF => continue,
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => return limit,
        };
        return if width > back { limit - back } else { limit };
    }
    limit
}
pub fn log_page(
    store: &Store,
    ws: &str,
    id: &str,
    stream: &str,
    offset: usize,
) -> WorkbenchResult<JobLogPage> {
    // Check scope on every read without decoding the receipt and its manifests.
    validate_id("execution id", id)?;
    let connection = open_connection(store)?;
    let owner: String = connection
        .query_row(
            "SELECT workspace_id FROM research_executions WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read research execution", error))?
        .ok_or_else(|| WorkbenchError::invalid("Research execution was not found"))?;
    if owner != ws || !matches!(stream, "stdout" | "stderr") {
        return Err(WorkbenchError::invalid(
            "Job log is not available in this project",
        ));
    }
    {
        let logs = LOGS
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if let Some(log) = logs.get(id) {
            let bytes = if stream == "stdout" {
                log.stdout.as_slice()
            } else {
                log.stderr.as_slice()
            };
            return Ok(log_page_of(bytes, offset, log.truncated));
        }
    }
    let column = if stream == "stdout" {
        "stdout_text"
    } else {
        "stderr_text"
    };
    saved_page(&connection, ws, id, column, offset)
        .map_err(|error| WorkbenchError::storage("Failed to read research execution", error))?
        .ok_or_else(|| WorkbenchError::invalid("Research execution was not found"))
}

/// Read the requested byte range from the saved TEXT column. The row stays
/// open through the read so the rowid and the bytes use one SQLite snapshot.
fn saved_page(
    connection: &rusqlite::Connection,
    ws: &str,
    id: &str,
    column: &str,
    offset: usize,
) -> rusqlite::Result<Option<JobLogPage>> {
    let encoding: String = connection.query_row("PRAGMA encoding", [], |row| row.get(0))?;
    let scope = "FROM research_executions WHERE id = ?1 AND workspace_id = ?2";
    if encoding != "UTF-8" {
        // An imported database may need SQLite's conversion to UTF-8 first.
        return connection
            .query_row(&format!("SELECT {column} {scope}"), [id, ws], |row| {
                let text = row.get::<_, Option<String>>(0)?.unwrap_or_default();
                Ok(log_page_of(text.as_bytes(), offset, false))
            })
            .optional();
    }
    // typeof needs only the record header. Selecting the result of an IS
    // NULL expression can make SQLite materialize the whole stream.
    connection
        .query_row(
            &format!("SELECT rowid, typeof({column}) {scope}"),
            [id, ws],
            |row| {
                match row.get::<_, String>(1)?.as_str() {
                    "null" => return Ok(log_page_of(&[], 0, false)),
                    "text" => {}
                    _ => return Err(rusqlite::Error::InvalidQuery),
                }
                let log = connection.blob_open(
                    rusqlite::MAIN_DB,
                    "research_executions",
                    column,
                    row.get(0)?,
                    true,
                )?;
                let start = offset.min(log.len());
                // A live offset may have to skip up to three continuation bytes.
                let mut bytes = vec![0; (log.len() - start).min(LOG_PAGE_BYTES + 3)];
                log.read_at_exact(&mut bytes, start)?;
                let mut page = log_page_of(&bytes, 0, false);
                page.next_offset += start;
                Ok(page)
            },
        )
        .optional()
}
/// One page of a log from `offset`, ending on a character boundary.
fn log_page_of(bytes: &[u8], offset: usize, truncated: bool) -> JobLogPage {
    let start = offset.min(bytes.len());
    // Live and saved text can differ by a few bytes, so an offset may land inside
    // a character of the saved copy.
    let start = start
        + bytes[start..]
            .iter()
            .take(3)
            .take_while(|byte| **byte & 0xC0 == 0x80)
            .count();
    let end = page_end(bytes, start, (start + LOG_PAGE_BYTES).min(bytes.len()));
    JobLogPage {
        text: String::from_utf8_lossy(&bytes[start..end]).into_owned(),
        next_offset: end,
        truncated,
    }
}

#[cfg(test)]
mod tests {
    use super::{log_page_of, saved_page, LOG_PAGE_BYTES};

    #[test]
    fn saved_ranges_match_whole_text_even_when_live_offsets_split_characters() {
        let text = format!(
            "🖋{}é{}尾",
            "a".repeat(LOG_PAGE_BYTES - 5),
            "b".repeat(LOG_PAGE_BYTES)
        );
        for encoding in ["UTF-8", "UTF-16le"] {
            let db = rusqlite::Connection::open_in_memory().unwrap();
            db.pragma_update(None, "encoding", encoding).unwrap();
            db.execute_batch(
                "CREATE TABLE research_executions (
                id TEXT PRIMARY KEY, workspace_id TEXT, stdout_text TEXT, stderr_text TEXT
            )",
            )
            .unwrap();
            db.execute(
                "INSERT INTO research_executions VALUES ('run','ws',?1,NULL)",
                [&text],
            )
            .unwrap();
            for offset in [
                0,
                1,
                2,
                3,
                4,
                LOG_PAGE_BYTES - 1,
                LOG_PAGE_BYTES,
                text.len(),
                usize::MAX,
            ] {
                let expected = log_page_of(text.as_bytes(), offset, false);
                let actual = saved_page(&db, "ws", "run", "stdout_text", offset)
                    .unwrap()
                    .unwrap();
                assert_eq!(actual.text, expected.text);
                assert_eq!(actual.next_offset, expected.next_offset);
            }
            let empty = saved_page(&db, "ws", "run", "stderr_text", 12)
                .unwrap()
                .unwrap();
            assert_eq!((empty.text.as_str(), empty.next_offset), ("", 0));
            assert!(saved_page(&db, "other", "run", "stdout_text", 0)
                .unwrap()
                .is_none());
        }
    }
}
