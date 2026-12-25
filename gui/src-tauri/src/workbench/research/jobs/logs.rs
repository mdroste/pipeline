//! What a job has printed: kept in memory while it runs, then read from its
//! receipt a page at a time.
use super::{
    get_execution, get_execution_summary, open_connection, Store, WorkbenchError, WorkbenchResult,
    LOGS,
};
use rusqlite::OptionalExtension;
use serde::Serialize;
use std::sync::Mutex;

#[derive(Default)]
pub(super) struct JobLog {
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    truncated: bool,
}
pub(crate) fn append_log(id: &str, stream: &str, bytes: &[u8]) {
    let mut logs = LOGS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let log = logs.entry(id.into()).or_default();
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
    // The scope check needs no output; the saved text is read below only when
    // no live log serves the page, and then only the one stream asked for.
    let receipt = get_execution_summary(store, id)?;
    if receipt.workspace_id != ws || !matches!(stream, "stdout" | "stderr") {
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
    let saved: Option<String> = open_connection(store)?
        .query_row(
            &format!("SELECT {column} FROM research_executions WHERE id = ?1"),
            [id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|error| WorkbenchError::storage("Failed to read research execution", error))?
        .flatten();
    Ok(log_page_of(
        saved.as_deref().unwrap_or("").as_bytes(),
        offset,
        false,
    ))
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
