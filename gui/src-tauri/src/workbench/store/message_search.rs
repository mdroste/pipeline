//! Phrase search over conversation messages, for the Command/Ctrl+K palette.
//!
//! A bounded scan, not an index. Conversations are read newest first, and each
//! one newest message first, until the page is full or the budget is spent.
//! The cursor names the message the scan stopped at, so **Search older
//! messages** continues from there without repeating or skipping one.
//!
//! A message matches when it has the phrase as typed, ignoring ASCII case. Only the researcher's messages and the
//! assistant's answers are read. Tool output and thinking are other item
//! kinds, whose payloads the page query never loads, and progress commentary
//! is left out by its phase. Archived conversations, conversations of archived
//! projects, and research discovery roles stay out, as in the conversation
//! list.

use super::history::searched_page_query;
use super::{validate_id, Store, TranscriptCursor, WorkbenchError, WorkbenchResult};
use crate::workbench::transcript_text::transcript_text;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn check_cancelled(cancelled: &AtomicBool) -> WorkbenchResult<()> {
    if cancelled.load(Ordering::Relaxed) {
        return Err(WorkbenchError::invalid("Message search stopped"));
    }
    Ok(())
}

const DEFAULT_HITS: usize = 20;
const MAX_HITS: usize = 50;
const MAX_QUERY_BYTES: usize = 500;
/// Rows of one conversation read at a time, as transcript pages are.
const PAGE_ROWS: usize = 200;
/// What a row costs the budget besides its message text, so a long run of
/// tool rows cannot be read for free.
const ROW_COST: usize = 256;
/// Text shown before and after a match. The palette trims it further.
const EXCERPT_BEFORE: usize = 60;
const EXCERPT_AFTER: usize = 220;

/// How much one call reads before it hands back a cursor.
#[derive(Debug, Clone, Copy)]
pub(super) struct ScanBudget {
    pub(super) conversations: usize,
    pub(super) bytes: usize,
    pub(super) time: Duration,
}

impl Default for ScanBudget {
    fn default() -> Self {
        Self {
            conversations: 50,
            bytes: 24 * 1024 * 1024,
            time: Duration::from_millis(1500),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSearchRequest {
    pub query: String,
    /// One project, or every active project and conversations with none.
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub cursor: Option<MessageSearchCursor>,
    #[serde(default)]
    pub limit: Option<usize>,
}

/// Where a search stopped: inside this conversation, or after it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MessageSearchCursor {
    updated_at: String,
    session_id: String,
    /// The last message read there. Absent once the conversation was finished.
    #[serde(default)]
    item: Option<TranscriptCursor>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MessageSpeaker {
    You,
    Assistant,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageHit {
    pub session_id: String,
    pub session_title: String,
    pub workspace_id: Option<String>,
    pub project_name: Option<String>,
    pub item_id: String,
    pub speaker: MessageSpeaker,
    /// The connection that answered, which the transcript names the reply by.
    pub runtime: Option<String>,
    pub created_at: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MessageSearchPage {
    pub hits: Vec<MessageHit>,
    /// Present while older messages remain unread.
    pub next_cursor: Option<MessageSearchCursor>,
    /// Conversations this call began reading, and the messages it read.
    pub conversations: usize,
    pub messages: usize,
}

struct Conversation {
    id: String,
    workspace_id: Option<String>,
    title: String,
    updated_at: String,
    project: Option<String>,
}

impl Conversation {
    fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            workspace_id: row.get(1)?,
            title: row.get(2)?,
            updated_at: row.get(3)?,
            project: row.get(4)?,
        })
    }

    /// The cursor for a search that has finished this conversation.
    fn finished(&self) -> MessageSearchCursor {
        MessageSearchCursor {
            updated_at: self.updated_at.clone(),
            session_id: self.id.clone(),
            item: None,
        }
    }
}

/// Conversations a search may read: `s` with its project `w`, in scope `?1`.
/// One with no transcript has nothing to find and takes no place in the budget.
const SEARCHABLE: &str = "SELECT s.id,s.workspace_id,s.title,s.updated_at,w.name
    FROM sessions s LEFT JOIN workspaces w ON w.id=s.workspace_id
    WHERE w.archived_at IS NULL AND s.archived_at IS NULL
    AND (?1 IS NULL OR s.workspace_id=?1)
    AND NOT EXISTS(SELECT 1 FROM discovery_roles d WHERE d.session_id=s.id)
    AND EXISTS(SELECT 1 FROM session_bindings b JOIN transcript_items i ON i.binding_id=b.id
        WHERE b.session_id=s.id)";

/// How reading one conversation ended.
enum Stop {
    /// Every message was read.
    End,
    /// The scan stopped after this message.
    After(TranscriptCursor),
    /// The page was full before anything here was read.
    Unread,
}

struct Scan<'a> {
    /// A conversation's newest page, and a page before a message.
    newest: rusqlite::Statement<'a>,
    older: rusqlite::Statement<'a>,
    needle: &'a str,
    cancelled: &'a AtomicBool,
    limit: usize,
    budget: usize,
    deadline: Instant,
    spent: usize,
    messages: usize,
    hits: Vec<MessageHit>,
}

impl Scan<'_> {
    /// Reads `conversation` newest message first, from `start` on. A match
    /// beyond the page's limit is left unread, so the next page begins with it
    /// and a cursor is returned only when there is more to find or to read.
    fn conversation(
        &mut self,
        conversation: &Conversation,
        start: Option<TranscriptCursor>,
    ) -> WorkbenchResult<Stop> {
        let mut position = start;
        loop {
            check_cancelled(self.cancelled)?;
            let statement = if position.is_some() {
                &mut self.older
            } else {
                &mut self.newest
            };
            let mut rows = statement
                .query(params![
                    conversation.id,
                    position.as_ref().map(|cursor| &cursor.created_at),
                    position.as_ref().map(|cursor| &cursor.id),
                    PAGE_ROWS as i64
                ])
                .map_err(search_error)?;
            let mut read = 0;
            while let Some(row) = rows.next().map_err(search_error)? {
                check_cancelled(self.cancelled)?;
                read += 1;
                let item = TranscriptCursor {
                    id: row.get(0).map_err(search_error)?,
                    created_at: row.get(1).map_err(search_error)?,
                };
                let kind = row.get_ref(2).map_err(search_error)?.as_str();
                let payload = row.get_ref(3).map_err(search_error)?.as_str_or_null();
                let (kind, payload) = (
                    kind.map_err(|error| WorkbenchError::invalid(error.to_string()))?,
                    payload.map_err(|error| WorkbenchError::invalid(error.to_string()))?,
                );
                let message = payload.and_then(|payload| searchable(kind, payload));
                // Lowering ASCII keeps every byte offset, so the match locates
                // the phrase in the text as it was written.
                let found = message.as_ref().and_then(|message| {
                    let start = message.text.to_ascii_lowercase().find(self.needle)?;
                    Some(excerpt(&message.text, start, start + self.needle.len()))
                });
                if found.is_some() && self.hits.len() == self.limit {
                    return Ok(position.map_or(Stop::Unread, Stop::After));
                }
                self.spent += ROW_COST + payload.map_or(0, str::len);
                self.messages += usize::from(message.is_some());
                if let (Some(message), Some(excerpt)) = (message, found) {
                    self.hits.push(MessageHit {
                        session_id: conversation.id.clone(),
                        session_title: conversation.title.clone(),
                        workspace_id: conversation.workspace_id.clone(),
                        project_name: conversation.project.clone(),
                        item_id: item.id.clone(),
                        speaker: message.speaker,
                        runtime: message.runtime,
                        created_at: item.created_at.clone(),
                        excerpt,
                    });
                }
                if self.spent >= self.budget || Instant::now() >= self.deadline {
                    return Ok(Stop::After(item));
                }
                position = Some(item);
            }
            if read < PAGE_ROWS {
                return Ok(Stop::End);
            }
        }
    }
}

/// What a plain second-opinion button press saves (`OPINION_REQUEST` in
/// `secondModel.ts`). The transcript hides it.
const OPINION_REQUEST: &str = "Second opinion on the answer above.";

pub(super) struct Message {
    pub(super) speaker: MessageSpeaker,
    pub(super) runtime: Option<String>,
    pub(super) text: String,
}

/// A final message's speaker and text. Progress commentary is not an answer,
/// so it is never searched.
pub(super) fn searchable(kind: &str, payload: &str) -> Option<Message> {
    let payload: Value = serde_json::from_str(payload).ok()?;
    let speaker = if kind.to_ascii_lowercase().contains("user") {
        MessageSpeaker::You
    } else {
        MessageSpeaker::Assistant
    };
    // A failed turn also saves its reason as a message, named after the turn.
    // The transcript shows it as the failure line instead.
    if speaker == MessageSpeaker::Assistant
        && (payload.get("phase").and_then(Value::as_str) == Some("commentary")
            || payload["id"]
                .as_str()
                .is_some_and(|id| id.ends_with("-error")))
    {
        return None;
    }
    let text = transcript_text(&payload)?;
    if speaker == MessageSpeaker::You && text.trim() == OPINION_REQUEST {
        return None;
    }
    Some(Message {
        speaker,
        runtime: payload
            .get("runtime")
            .and_then(Value::as_str)
            .map(str::to_owned),
        text,
    })
}

/// The text around a match, cut on character boundaries. Lines stay together:
/// a chat message breaks lines far more often than a paper does.
fn excerpt(text: &str, start: usize, end: usize) -> String {
    let from = text.ceil_char_boundary(start.saturating_sub(EXCERPT_BEFORE));
    let to = text.floor_char_boundary(end + EXCERPT_AFTER);
    text[from..to].trim().to_string()
}

fn search_error(error: rusqlite::Error) -> WorkbenchError {
    WorkbenchError::storage("Failed to search conversation messages", error)
}

fn validate_cursor(cursor: &MessageSearchCursor) -> WorkbenchResult<()> {
    validate_id("search cursor", &cursor.session_id)?;
    let item = cursor.item.as_ref();
    if let Some(item) = item {
        validate_id("search cursor", &item.id)?;
    }
    if cursor.updated_at.len() > 128 || item.is_some_and(|item| item.created_at.len() > 128) {
        return Err(WorkbenchError::invalid("Invalid search cursor"));
    }
    Ok(())
}

impl Store {
    /// One page of messages that contain the phrase, newest conversation first.
    pub fn search_messages(
        &self,
        request: &MessageSearchRequest,
    ) -> WorkbenchResult<MessageSearchPage> {
        self.search_messages_within(request, ScanBudget::default())
    }

    pub(super) fn search_messages_within(
        &self,
        request: &MessageSearchRequest,
        budget: ScanBudget,
    ) -> WorkbenchResult<MessageSearchPage> {
        self.scan_messages(request, budget, &AtomicBool::new(false))
    }

    pub(crate) fn search_messages_until(
        &self,
        request: &MessageSearchRequest,
        cancelled: &AtomicBool,
    ) -> WorkbenchResult<MessageSearchPage> {
        self.scan_messages(request, ScanBudget::default(), cancelled)
    }

    fn scan_messages(
        &self,
        request: &MessageSearchRequest,
        budget: ScanBudget,
        cancelled: &AtomicBool,
    ) -> WorkbenchResult<MessageSearchPage> {
        let deadline = Instant::now() + budget.time;
        check_cancelled(cancelled)?;
        let phrase = request.query.trim();
        if phrase.chars().count() < 2 || phrase.len() > MAX_QUERY_BYTES {
            return Err(WorkbenchError::invalid(
                "Enter at least 2 characters to search messages, and shorten very long phrases",
            ));
        }
        let workspace = request.workspace_id.as_deref();
        if let Some(workspace) = workspace {
            validate_id("workspace id", workspace)?;
        }
        if let Some(cursor) = &request.cursor {
            validate_cursor(cursor)?;
        }
        let needle = phrase.to_ascii_lowercase();
        let mut connection = self.pooled_connection()?;
        // One read snapshot, so the conversations and their messages agree.
        let transaction = connection.transaction().map_err(search_error)?;
        let mut conversations: Vec<(Conversation, Option<TranscriptCursor>)> = Vec::new();
        if let Some(MessageSearchCursor {
            updated_at,
            session_id,
            item: Some(item),
        }) = &request.cursor
        {
            let resumed = transaction
                .query_row(
                    &format!("{SEARCHABLE} AND s.id=?2"),
                    params![workspace, session_id],
                    Conversation::read,
                )
                .optional()
                .map_err(search_error)?;
            if let Some(mut resumed) = resumed {
                // It keeps the place it had when the search began, whatever has
                // touched it since, so the conversations after it stay the same.
                resumed.updated_at.clone_from(updated_at);
                conversations.push((resumed, Some(item.clone())));
            }
        }
        {
            let mut statement = transaction
                .prepare(&format!(
                    "{SEARCHABLE} AND (?2 IS NULL OR s.updated_at<?2 OR (s.updated_at=?2 AND s.id>?3))
                    ORDER BY s.updated_at DESC,s.id LIMIT ?4"
                ))
                .map_err(search_error)?;
            let after = request.cursor.as_ref();
            let rows = statement
                .query_map(
                    params![
                        workspace,
                        after.map(|cursor| &cursor.updated_at),
                        after.map(|cursor| &cursor.session_id),
                        budget.conversations as i64 + 1
                    ],
                    Conversation::read,
                )
                .map_err(search_error)?;
            for row in rows {
                check_cancelled(cancelled)?;
                conversations.push((row.map_err(search_error)?, None));
            }
        }
        let mut scan = Scan {
            newest: transaction
                .prepare(&searched_page_query(false))
                .map_err(search_error)?,
            older: transaction
                .prepare(&searched_page_query(true))
                .map_err(search_error)?,
            needle: &needle,
            limit: request.limit.unwrap_or(DEFAULT_HITS).clamp(1, MAX_HITS),
            budget: budget.bytes,
            deadline,
            cancelled,
            spent: 0,
            messages: 0,
            hits: Vec::new(),
        };
        let mut next_cursor = None;
        let mut begun = 0;
        // The last conversation read to its end, which a later page follows.
        let mut finished = request.cursor.clone().map(|mut cursor| {
            cursor.item = None;
            cursor
        });
        for (opened, (conversation, start)) in conversations.into_iter().enumerate() {
            if opened == budget.conversations.max(1) {
                next_cursor = finished;
                break;
            }
            let resumed = start.is_some();
            match scan.conversation(&conversation, start)? {
                Stop::End => {
                    begun += usize::from(!resumed);
                    finished = Some(conversation.finished());
                }
                Stop::After(item) => {
                    begun += usize::from(!resumed);
                    next_cursor = Some(MessageSearchCursor {
                        item: Some(item),
                        ..conversation.finished()
                    });
                    break;
                }
                Stop::Unread => {
                    next_cursor = finished;
                    break;
                }
            }
        }
        Ok(MessageSearchPage {
            hits: scan.hits,
            next_cursor,
            conversations: begun,
            messages: scan.messages,
        })
    }
}

#[cfg(test)]
mod tests;
