//! A transcript a page at a time, for the screen. A long history never stops a
//! conversation from opening. What a model is sent is `workbench/history.rs`.
use super::{
    load_session, validate_id, SessionBinding, Store, TranscriptItem, WorkbenchError,
    WorkbenchResult,
};
use rusqlite::{params, Connection, OptionalExtension as _};
use serde::{Deserialize, Serialize};
use serde_json::Value;
const PAGE_ITEMS: usize = 200;
const PAGE_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TranscriptCursor {
    pub created_at: String,
    pub id: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TranscriptPage {
    pub items: Vec<TranscriptItem>,
    pub next_cursor: Option<TranscriptCursor>,
}

impl Store {
    pub fn transcript_page(
        &self,
        session_id: &str,
        before: Option<&TranscriptCursor>,
    ) -> WorkbenchResult<TranscriptPage> {
        validate_id("session id", session_id)?;
        let connection = self.pooled_connection()?;
        load_session(&connection, session_id)?;
        read_page(&connection, session_id, before, false)
    }
    /// A search jump reads one page of messages directly from its target.
    /// Older and newer pages use the same ordering and incarnation rules.
    /// Tool payloads stay in the regular transcript and artifact readers.
    pub(crate) fn message_window(
        &self,
        session: &str,
        target: Option<&str>,
        before: Option<&TranscriptCursor>,
        after: Option<&TranscriptCursor>,
    ) -> WorkbenchResult<TranscriptPage> {
        validate_id("session id", session)?;
        let mut connection = self.pooled_connection()?;
        let tx = connection
            .transaction()
            .map_err(|e| WorkbenchError::storage("Failed to read messages", e))?;
        load_session(&tx, session)?;
        let empty = || TranscriptPage {
            items: vec![],
            next_cursor: None,
        };
        let (cursor, comparison, direction) = match (target, before, after) {
            (Some(id), None, None) => {
                validate_id("message id", id)?;
                let created_at = tx.query_row(
                    "SELECT i.created_at FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id WHERE i.id=?1 AND b.session_id=?2",
                    params![id,session], |row| row.get(0)
                ).optional().map_err(|e| WorkbenchError::storage("Failed to locate message",e))?;
                let Some(created_at) = created_at else {
                    return Ok(empty());
                };
                (
                    TranscriptCursor {
                        id: id.into(),
                        created_at,
                    },
                    ">=",
                    "ASC",
                )
            }
            (None, Some(cursor), None) => (cursor.clone(), "<", "DESC"),
            (None, None, Some(cursor)) => (cursor.clone(), ">", "ASC"),
            _ => return Err(WorkbenchError::invalid("Expected one message position")),
        };
        validate_id("transcript cursor", &cursor.id)?;
        if cursor.created_at.len() > 128 {
            return Err(WorkbenchError::invalid("Invalid transcript cursor"));
        }
        let sql = select_page(
            ITEM_COLUMNS,
            comparison,
            direction,
            true,
            "AND (lower(i.item_kind) LIKE '%message%' OR i.item_kind='pipelineOmission')",
        );
        let page = decode_page(&tx, session, Some(&cursor), direction == "ASC", &sql)?;
        if target.is_some() && page.items.first().map(|i| i.id.as_str()) != target {
            return Ok(empty()); // A newer incarnation superseded that row.
        }
        Ok(page)
    }

    pub(crate) fn export_transcript(
        &self,
        session_id: &str,
        mut visit: impl FnMut(TranscriptItem) -> WorkbenchResult<()>,
    ) -> WorkbenchResult<()> {
        let mut connection = self.pooled_connection()?;
        let tx = connection
            .transaction()
            .map_err(|e| WorkbenchError::storage("Failed to read transcript", e))?;
        load_session(&tx, session_id)?;
        let mut cursor = None;
        loop {
            let page = read_page(&tx, session_id, cursor.as_ref(), true)?;
            for item in page.items {
                visit(item)?;
            }
            cursor = page.next_cursor;
            if cursor.is_none() {
                return Ok(());
            }
        }
    }

    /// Hands each final message to `visit`, newest first, until it returns
    /// false. Tool and usage rows only move the cursor, so a long run of them
    /// neither hides older messages nor costs their payloads.
    pub(crate) fn visit_messages_newest_first(
        &self,
        session_id: &str,
        before: Option<TranscriptCursor>,
        mut visit: impl FnMut(&str, &str) -> bool,
    ) -> WorkbenchResult<()> {
        validate_id("session id", session_id)?;
        let error = |e| WorkbenchError::storage("Failed to read conversation history", e);
        let mut connection = self.pooled_connection()?;
        let tx = connection.transaction().map_err(error)?;
        load_session(&tx, session_id)?;
        let mut first = tx.prepare(&message_page_query(false)).map_err(error)?;
        let mut older = tx.prepare(&message_page_query(true)).map_err(error)?;
        let mut cursor = before;
        loop {
            let statement = if cursor.is_some() {
                &mut older
            } else {
                &mut first
            };
            let mut rows = statement
                .query(params![
                    session_id,
                    cursor.as_ref().map(|c| &c.created_at),
                    cursor.as_ref().map(|c| &c.id),
                    PAGE_ITEMS as i64
                ])
                .map_err(error)?;
            let mut read = 0;
            while let Some(row) = rows.next().map_err(error)? {
                read += 1;
                cursor = Some(TranscriptCursor {
                    id: row.get(0).map_err(error)?,
                    created_at: row.get(1).map_err(error)?,
                });
                let kind = row.get_ref(2).map_err(error)?.as_str();
                let payload = row.get_ref(3).map_err(error)?.as_str_or_null();
                let (kind, payload) = (
                    kind.map_err(|e| WorkbenchError::invalid(e.to_string()))?,
                    payload.map_err(|e| WorkbenchError::invalid(e.to_string()))?,
                );
                if payload.is_some_and(|payload| !visit(kind, payload)) {
                    return Ok(());
                }
            }
            if read < PAGE_ITEMS {
                return Ok(());
            }
        }
    }
}

/// One page of a transcript. The page is chosen from the covering index alone
/// and payloads are joined afterwards, so a long conversation costs one page of
/// payloads rather than all of them.
const ITEM_COLUMNS: &str = "i.id,i.turn_id,i.provider_item_id,i.item_kind,i.payload_json,i.is_final,i.created_at,i.updated_at";
fn page_query(comparison: &str, direction: &str, has_cursor: bool) -> String {
    select_page(ITEM_COLUMNS, comparison, direction, has_cursor, "")
}

/// A page of every item kind, so its last row can carry the cursor. The index
/// has no kind or final flag, and only final messages read their payloads.
pub(super) fn message_page_query(has_cursor: bool) -> String {
    select_page(
        "i.id,i.created_at,i.item_kind,CASE WHEN lower(i.item_kind) LIKE '%message%' AND i.is_final=1 THEN i.payload_json END",
        "<",
        "DESC",
        has_cursor,
        "",
    )
}

/// `message_page_query` for a search. When both models answer a question, the
/// second one's turn saves it again. The transcript hides that copy, so a
/// search must not lead to it.
pub(super) fn searched_page_query(has_cursor: bool) -> String {
    select_page(
        "i.id,i.created_at,i.item_kind,CASE WHEN lower(i.item_kind) LIKE '%message%' AND i.is_final=1 AND NOT (lower(i.item_kind) LIKE '%user%' AND EXISTS(SELECT 1 FROM turns t WHERE t.id=i.turn_id AND t.client_submission_id GLOB 'second-independent-*')) THEN i.payload_json END",
        "<",
        "DESC",
        has_cursor,
        "",
    )
}

fn select_page(
    columns: &str,
    comparison: &str,
    direction: &str,
    has_cursor: bool,
    filter: &str,
) -> String {
    let cursor = if has_cursor {
        format!("AND (i.created_at,i.id) {comparison} (?2,?3)")
    } else {
        String::new()
    };
    format!("WITH page(item) AS (SELECT i.rowid FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id WHERE b.session_id=?1 {cursor} {filter} AND NOT EXISTS (SELECT 1 FROM transcript_items newer JOIN session_bindings nb ON nb.id=newer.binding_id WHERE nb.session_id=b.session_id AND nb.provider_thread_id=b.provider_thread_id AND newer.provider_item_id=i.provider_item_id AND nb.incarnation>b.incarnation) ORDER BY i.created_at {direction}, i.id {direction} LIMIT ?4) SELECT {columns} FROM page JOIN transcript_items i ON i.rowid=page.item ORDER BY i.created_at {direction}, i.id {direction}")
}

// The window plan scans all keys. Reserve it for initial hydration where
// repeated same-thread probes dominate. Exports and cursors stay incremental.
pub(super) const RANK_THRESHOLD: i64 = 32;
pub(super) fn fragmented(c: &Connection, session: &str) -> WorkbenchResult<bool> {
    c.query_row(
        "SELECT EXISTS(SELECT 1 FROM session_bindings WHERE session_id=?1
         GROUP BY provider_thread_id HAVING count(*) >= ?2)",
        params![session, RANK_THRESHOLD],
        |r| r.get(0),
    )
    .map_err(|e| WorkbenchError::storage("Failed to inspect conversation bindings", e))
}

/// Decide once inside the snapshot transaction. Even a single retired
/// binding can hold history. The active incarnation alone cannot prove
/// that no other binding exists.
pub(super) enum History<'a> {
    Empty,
    One(String),
    Several(&'a str),
    Ranked(&'a str),
}

pub(super) fn history_for<'a>(
    c: &Connection,
    session: &'a str,
    active: Option<&SessionBinding>,
) -> WorkbenchResult<History<'a>> {
    let error = |e| WorkbenchError::storage("Failed to inspect conversation bindings", e);
    let mut statement = c
        .prepare("SELECT id FROM session_bindings WHERE session_id=?1 LIMIT 2")
        .map_err(error)?;
    let mut rows = statement.query([session]).map_err(error)?;
    let Some(first) = rows.next().map_err(error)? else {
        return Ok(History::Empty);
    };
    let id: String = first.get(0).map_err(error)?;
    if rows.next().map_err(error)?.is_none() {
        return Ok(History::One(id));
    }
    if active.is_none_or(|binding| binding.incarnation >= RANK_THRESHOLD) && fragmented(c, session)?
    {
        Ok(History::Ranked(session))
    } else {
        Ok(History::Several(session))
    }
}

pub(super) fn first_page(c: &Connection, history: &History<'_>) -> WorkbenchResult<TranscriptPage> {
    let session = match history {
        History::Empty => return Ok(TranscriptPage {items: vec![], next_cursor: None}),
        History::One(binding) => return decode_page(c, binding, None, false,
            "SELECT id,turn_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at
             FROM transcript_items WHERE binding_id=?1 ORDER BY created_at DESC,id DESC LIMIT ?4"),
        History::Several(session) => return read_page(c, session, None, false),
        History::Ranked(session) => session,
    };
    // Keep only keys in the sorter and preserve all ties in the winning binding.
    let sql = "WITH candidates AS (
        SELECT i.rowid AS item,i.id,i.created_at,b.incarnation,
        MAX(b.incarnation) OVER (PARTITION BY b.provider_thread_id,i.provider_item_id) AS newest
        FROM transcript_items i JOIN session_bindings b ON b.id=i.binding_id WHERE b.session_id=?1),
        page(item) AS (SELECT item FROM candidates WHERE incarnation=newest ORDER BY created_at DESC,id DESC LIMIT ?4)
        SELECT i.id,i.turn_id,i.provider_item_id,i.item_kind,i.payload_json,i.is_final,i.created_at,i.updated_at
        FROM page JOIN transcript_items i ON i.rowid=page.item ORDER BY i.created_at DESC,i.id DESC";
    decode_page(c, session, None, false, sql)
}

pub(super) fn read_page(
    connection: &Connection,
    session: &str,
    cursor: Option<&TranscriptCursor>,
    ascending: bool,
) -> WorkbenchResult<TranscriptPage> {
    if let Some(cursor) = cursor {
        validate_id("transcript cursor", &cursor.id)?;
        if cursor.created_at.len() > 128 {
            return Err(WorkbenchError::invalid("Invalid transcript cursor"));
        }
    }
    let (comparison, direction) = if ascending {
        (">", "ASC")
    } else {
        ("<", "DESC")
    };
    let sql = page_query(comparison, direction, cursor.is_some());
    decode_page(connection, session, cursor, ascending, &sql)
}

fn decode_page(
    connection: &Connection,
    session: &str,
    cursor: Option<&TranscriptCursor>,
    ascending: bool,
    sql: &str,
) -> WorkbenchResult<TranscriptPage> {
    let error = |e| WorkbenchError::storage("Failed to read transcript page", e);
    let mut statement = connection.prepare(sql).map_err(error)?;
    let mut rows = statement
        .query(params![
            session,
            cursor.map(|c| &c.created_at),
            cursor.map(|c| &c.id),
            (PAGE_ITEMS + 1) as i64
        ])
        .map_err(error)?;
    let mut items: Vec<TranscriptItem> = Vec::new();
    let mut bytes = 0;
    let mut more = false;
    while let Some(row) = rows.next().map_err(error)? {
        let payload = row
            .get_ref(4)
            .map_err(error)?
            .as_str()
            .map_err(|e| WorkbenchError::invalid(e.to_string()))?;
        if payload.len() > PAGE_BYTES {
            return Err(WorkbenchError::invalid(
                "A transcript item exceeds the 8 MiB read limit",
            ));
        }
        if items.len() == PAGE_ITEMS || bytes + payload.len() > PAGE_BYTES {
            more = true;
            break;
        }
        bytes += payload.len();
        items.push(TranscriptItem {
            id: row.get(0).map_err(error)?,
            turn_id: row.get(1).map_err(error)?,
            provider_item_id: row.get(2).map_err(error)?,
            item_kind: row.get(3).map_err(error)?,
            payload: serde_json::from_str(payload).unwrap_or(Value::Null),
            is_final: row.get::<_, i64>(5).map_err(error)? != 0,
            created_at: row.get(6).map_err(error)?,
            updated_at: row.get(7).map_err(error)?,
        });
    }
    let next_cursor = more.then(|| {
        let last = items.last().expect("nonempty bounded page");
        TranscriptCursor {
            created_at: last.created_at.clone(),
            id: last.id.clone(),
        }
    });
    if !ascending {
        items.reverse();
    }
    Ok(TranscriptPage { items, next_cursor })
}

#[cfg(test)]
mod tests;
