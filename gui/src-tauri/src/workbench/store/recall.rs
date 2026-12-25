//! What was said before in a project's other conversations, for an assistant
//! that needs it.
//!
//! The palette's message search finds a phrase as typed. An assistant asks in
//! its own words, so this matches words by their beginnings and puts the
//! messages that hold most of them first, newest first among equals. It reads
//! the same messages under the same kind of limit, and says when it stopped
//! early. The asking conversation is left out: it has its own history, and an
//! independent answer must not find the first one.
use super::history::searched_page_query;
use super::message_search::{searchable, MessageSpeaker};
use super::{validate_id, Store, WorkbenchError, WorkbenchResult};
use rusqlite::{params, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::time::Duration;
use std::time::Instant;

const PAGE_ROWS: i64 = 200;
const MAX_CONVERSATIONS: i64 = 300;
const MAX_BYTES: usize = 24 * 1024 * 1024;
const MAX_TIME: Duration = Duration::from_millis(1500);
const EXCERPT_BEFORE: usize = 80;
const EXCERPT_AFTER: usize = 320;
/// Messages shown on each side of the one asked for, and the text of each.
const AROUND: usize = 3;
const MAX_MESSAGE_BYTES: usize = 6 * 1024;

/// Words that say nothing about what is being asked.
const COMMON: &[&str] = &[
    "am", "an", "as", "at", "be", "by", "do", "he", "if", "in", "is", "it", "me", "my", "no", "of",
    "on", "or", "so", "to", "up", "us", "we", "about", "again", "and", "any", "are", "been", "but",
    "can", "did", "does", "for", "from", "had", "has", "have", "how", "into", "its", "not", "our",
    "said", "say", "should", "some", "than", "that", "the", "their", "them", "then", "there",
    "these", "they", "this", "those", "use", "used", "was", "were", "what", "when", "where",
    "which", "who", "why", "will", "with", "would", "you", "your",
];

/// The beginnings of a query's telling words, in lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Words(Vec<String>);

impl Words {
    pub(crate) fn new(query: &str) -> Self {
        let mut stems: Vec<String> = Vec::new();
        for word in query.split(|c: char| !c.is_alphanumeric()) {
            let word: String = word.chars().flat_map(char::to_lowercase).collect();
            if word.chars().count() < 2 || COMMON.contains(&word.as_str()) {
                continue;
            }
            let stem = ["ing", "ed", "es", "s", "e"]
                .iter()
                .filter_map(|end| word.strip_suffix(end))
                .find(|stem| stem.chars().count() >= 4)
                .unwrap_or(&word)
                .to_owned();
            if stems.len() < 12 && !stems.contains(&stem) {
                stems.push(stem);
            }
        }
        Self(stems)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// How many of the words `text` holds, and the part of it that holds most.
    /// `None` when it holds fewer than half of them.
    pub(crate) fn find(&self, text: &str) -> Option<(usize, String)> {
        let lower = Lowered::new(text);
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut held = 0;
        for (word, stem) in self.0.iter().enumerate() {
            let before = found.len();
            found.extend(
                lower
                    .text
                    .match_indices(stem.as_str())
                    .filter(|(at, _)| {
                        stem.starts_with(unspaced)
                            || !lower.text[..*at]
                                .chars()
                                .next_back()
                                .is_some_and(char::is_alphanumeric)
                    })
                    .take(50)
                    .map(|(at, _)| (lower.original(at), word)),
            );
            held += usize::from(found.len() > before);
        }
        if held == 0 || held * 2 < self.0.len() {
            return None;
        }
        found.sort_unstable();
        let near = |start: usize| {
            let mut seen = found
                .iter()
                .filter(|(at, _)| (start..start + EXCERPT_AFTER).contains(at))
                .map(|(_, word)| *word)
                .collect::<Vec<_>>();
            seen.sort_unstable();
            seen.dedup();
            seen.len()
        };
        let best = found
            .iter()
            .map(|(at, _)| *at)
            .max_by_key(|at| (near(*at), std::cmp::Reverse(*at)))?;
        Some((held, clip(text, best, EXCERPT_BEFORE, EXCERPT_AFTER)))
    }
}

/// A character of a script written without spaces, where a word can start
/// anywhere: Chinese, Japanese, Thai, Lao, Burmese and Khmer.
fn unspaced(c: char) -> bool {
    matches!(u32::from(c),
        0x0E00..=0x0EFF | 0x1000..=0x109F | 0x1780..=0x17FF | 0x2E80..=0x9FFF
        | 0xF900..=0xFAFF | 0x20000..=0x3FFFF)
}

/// A text in lower case that knows where each part of it was written. A few
/// letters take up more or fewer bytes in lower case.
struct Lowered {
    text: String,
    /// Where lowered and written positions part ways: each pair holds from its
    /// lowered position on.
    shifts: Vec<(usize, usize)>,
}

impl Lowered {
    fn new(written: &str) -> Self {
        if written.is_ascii() {
            return Self {
                text: written.to_ascii_lowercase(),
                shifts: Vec::new(),
            };
        }
        let mut text = String::with_capacity(written.len());
        let mut shifts: Vec<(usize, usize)> = Vec::new();
        for (at, c) in written.char_indices() {
            let (from, to) = shifts.last().copied().unwrap_or_default();
            if to + (text.len() - from) != at {
                shifts.push((text.len(), at));
            }
            text.extend(c.to_lowercase());
        }
        Self { text, shifts }
    }

    fn original(&self, at: usize) -> usize {
        let before = self.shifts.partition_point(|(from, _)| *from <= at);
        let (from, to) = before
            .checked_sub(1)
            .map_or((0, 0), |last| self.shifts[last]);
        to + (at - from)
    }
}

/// The text around `at`, on character boundaries, with dots where it is cut.
fn clip(text: &str, at: usize, before: usize, after: usize) -> String {
    let from = text.floor_char_boundary(at.saturating_sub(before));
    let to = text.ceil_char_boundary(at + after);
    format!(
        "{}{}{}",
        if from > 0 { "… " } else { "" },
        text[from..to].trim(),
        if to < text.len() { " …" } else { "" }
    )
}

fn speaker(speaker: MessageSpeaker) -> &'static str {
    match speaker {
        MessageSpeaker::You => "researcher",
        MessageSpeaker::Assistant => "assistant",
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SaidBefore {
    #[serde(skip)]
    pub words: usize,
    pub id: String,
    pub conversation: String,
    pub said_by: &'static str,
    pub date: String,
    pub excerpt: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Passage {
    pub conversation: String,
    pub messages: Vec<Value>,
    pub earlier: bool,
    pub later: bool,
}

fn failed(error: rusqlite::Error) -> WorkbenchError {
    WorkbenchError::storage("Failed to read earlier conversations", error)
}

/// The project's conversations an assistant may look back at: those in its
/// list, but the one that asks.
const OTHERS: &str = "FROM sessions s WHERE s.workspace_id=?1 AND s.id<>?2 AND s.archived_at IS NULL AND NOT EXISTS(SELECT 1 FROM discovery_roles d WHERE d.session_id=s.id)";

impl Store {
    /// The best messages for `words`, and whether every message was read.
    pub(crate) fn said_before(
        &self,
        project: &str,
        asking: &str,
        words: &Words,
        limit: usize,
    ) -> WorkbenchResult<(Vec<SaidBefore>, bool)> {
        let deadline = Instant::now() + MAX_TIME;
        let mut connection = self.pooled_connection()?;
        let snapshot = connection.transaction().map_err(failed)?;
        let conversations: Vec<(String, String)> = snapshot
            .prepare(&format!(
                "SELECT s.id,s.title {OTHERS} ORDER BY s.updated_at DESC,s.id LIMIT ?3"
            ))
            .map_err(failed)?
            .query_map(params![project, asking, MAX_CONVERSATIONS + 1], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .map_err(failed)?
            .collect::<Result<_, _>>()
            .map_err(failed)?;
        let mut complete = conversations.len() as i64 <= MAX_CONVERSATIONS;
        let mut newest = snapshot
            .prepare(&searched_page_query(false))
            .map_err(failed)?;
        let mut older = snapshot
            .prepare(&searched_page_query(true))
            .map_err(failed)?;
        let mut hits: Vec<SaidBefore> = Vec::new();
        let mut spent = 0;
        'conversations: for (session, title) in
            conversations.iter().take(MAX_CONVERSATIONS as usize)
        {
            let mut from: Option<(String, String)> = None;
            loop {
                let statement = if from.is_some() {
                    &mut older
                } else {
                    &mut newest
                };
                let mut rows = statement
                    .query(params![
                        session,
                        from.as_ref().map(|(at, _)| at),
                        from.as_ref().map(|(_, id)| id),
                        PAGE_ROWS
                    ])
                    .map_err(failed)?;
                let mut read = 0;
                while let Some(row) = rows.next().map_err(failed)? {
                    if spent > MAX_BYTES || Instant::now() >= deadline {
                        complete = false;
                        break 'conversations;
                    }
                    read += 1;
                    let id: String = row.get(0).map_err(failed)?;
                    let at: String = row.get(1).map_err(failed)?;
                    let kind: String = row.get(2).map_err(failed)?;
                    let payload: Option<String> = row.get(3).map_err(failed)?;
                    from = Some((at.clone(), id.clone()));
                    let Some(payload) = payload else { continue };
                    spent += payload.len();
                    let Some(message) = searchable(&kind, &payload) else {
                        continue;
                    };
                    let Some((held, excerpt)) = words.find(&message.text) else {
                        continue;
                    };
                    hits.push(SaidBefore {
                        words: held,
                        id: format!("message:{session}/{id}"),
                        conversation: title.clone(),
                        said_by: speaker(message.speaker),
                        date: at,
                        excerpt,
                    });
                }
                if read < PAGE_ROWS {
                    break;
                }
            }
            if hits.len() > 2_000 {
                rank(&mut hits, limit);
            }
        }
        rank(&mut hits, limit);
        Ok((hits, complete))
    }

    /// A message of one of the project's other conversations, with those
    /// around it.
    pub(crate) fn passage_before(
        &self,
        project: &str,
        asking: &str,
        session: &str,
        message: &str,
    ) -> WorkbenchResult<Passage> {
        validate_id("conversation id", session)?;
        validate_id("message id", message)?;
        let unavailable = || {
            WorkbenchError::invalid("This message isn't in another conversation of this project")
        };
        let mut connection = self.pooled_connection()?;
        let snapshot = connection.transaction().map_err(failed)?;
        let title: String = snapshot
            .query_row(
                &format!("SELECT s.title {OTHERS} AND s.id=?3"),
                params![project, asking, session],
                |row| row.get(0),
            )
            .optional()
            .map_err(failed)?
            .ok_or_else(unavailable)?;
        let mut newest = snapshot
            .prepare(&searched_page_query(false))
            .map_err(failed)?;
        let mut older = snapshot
            .prepare(&searched_page_query(true))
            .map_err(failed)?;
        // Read from the newest back, keeping the few that follow the message.
        let mut window: VecDeque<Value> = VecDeque::new();
        let (mut found, mut after, mut before) = (false, 0usize, 0usize);
        let mut from: Option<(String, String)> = None;
        'pages: loop {
            let statement = if from.is_some() {
                &mut older
            } else {
                &mut newest
            };
            let mut rows = statement
                .query(params![
                    session,
                    from.as_ref().map(|(at, _)| at),
                    from.as_ref().map(|(_, id)| id),
                    PAGE_ROWS
                ])
                .map_err(failed)?;
            let mut read = 0;
            while let Some(row) = rows.next().map_err(failed)? {
                read += 1;
                let id: String = row.get(0).map_err(failed)?;
                let at: String = row.get(1).map_err(failed)?;
                let kind: String = row.get(2).map_err(failed)?;
                let payload: Option<String> = row.get(3).map_err(failed)?;
                from = Some((at.clone(), id.clone()));
                let Some(said) = payload.and_then(|payload| searchable(&kind, &payload)) else {
                    continue;
                };
                if found && before == AROUND {
                    before += 1;
                    break 'pages;
                }
                window.push_front(json!({
                    "saidBy": speaker(said.speaker),
                    "date": at,
                    "text": clip(&said.text, 0, 0, MAX_MESSAGE_BYTES),
                }));
                if found {
                    before += 1;
                } else if id == message {
                    found = true;
                    while window.len() > AROUND + 1 {
                        window.pop_back();
                    }
                } else {
                    after += 1;
                    if window.len() > AROUND {
                        window.pop_back();
                    }
                }
            }
            if read < PAGE_ROWS {
                break;
            }
        }
        if !found {
            return Err(unavailable());
        }
        Ok(Passage {
            conversation: title,
            messages: window.into(),
            earlier: before > AROUND,
            later: after > AROUND,
        })
    }
}

fn rank(hits: &mut Vec<SaidBefore>, limit: usize) {
    hits.sort_by(|a, b| b.words.cmp(&a.words).then(b.date.cmp(&a.date)));
    hits.truncate(limit);
}

#[cfg(test)]
#[path = "recall_tests.rs"]
mod tests;
