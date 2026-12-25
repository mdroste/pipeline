use super::super::{connection_opens, CreateWorkspaceRequest};
use super::*;
use rusqlite::Connection;
use serde_json::json;

struct Fixture {
    _temporary: tempfile::TempDir,
    store: Store,
    db: Connection,
}

fn fixture() -> Fixture {
    let temporary = tempfile::tempdir().unwrap();
    let store = Store::open_at(&temporary.path().join("store")).unwrap();
    let db = store.connection().unwrap();
    Fixture {
        _temporary: temporary,
        store,
        db,
    }
}

impl Fixture {
    fn project(&self, name: &str) -> String {
        self.store
            .create_legacy_workspace(CreateWorkspaceRequest {
                name: name.into(),
                root: None,
                operation_id: format!("project-{name}"),
            })
            .unwrap()
            .record
            .id
    }

    /// A conversation with one binding, last touched at `updated`.
    fn conversation(&self, id: &str, project: Option<&str>, title: &str, updated: &str) {
        self.db.execute("INSERT INTO sessions(id,workspace_id,title,overrides_json,draft,revision,created_at,updated_at) VALUES(?1,?2,?3,'{}','',1,?4,?4)",params![id,project,title,updated]).unwrap();
        self.db.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES(?1,?2,'test',?1,1,'t')",params![format!("binding-{id}"),id]).unwrap();
    }

    fn item(&self, conversation: &str, id: &str, kind: &str, payload: Value, at: &str) {
        self.item_in(
            &format!("binding-{conversation}"),
            id,
            id,
            kind,
            payload,
            at,
            true,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn item_in(
        &self,
        binding: &str,
        id: &str,
        provider_item: &str,
        kind: &str,
        payload: Value,
        at: &str,
        is_final: bool,
    ) {
        self.db.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",params![id,binding,provider_item,kind,payload.to_string(),is_final,at]).unwrap();
    }

    fn ask(&self, conversation: &str, id: &str, text: &str, at: &str) {
        self.item(
            conversation,
            id,
            "userMessage",
            json!({"type":"userMessage","content":[{"type":"text","text":text}]}),
            at,
        );
    }

    fn answer(&self, conversation: &str, id: &str, text: &str, at: &str) {
        self.item(
            conversation,
            id,
            "agentMessage",
            json!({"type":"agentMessage","text":text,"runtime":"claude","phase":"final_answer"}),
            at,
        );
    }

    fn search(&self, request: MessageSearchRequest) -> MessageSearchPage {
        self.store.search_messages(&request).unwrap()
    }

    fn find(&self, query: &str, project: Option<&str>) -> MessageSearchPage {
        self.search(request(query, project, None, None))
    }
}

fn request(
    query: &str,
    project: Option<&str>,
    cursor: Option<MessageSearchCursor>,
    limit: Option<usize>,
) -> MessageSearchRequest {
    MessageSearchRequest {
        query: query.into(),
        workspace_id: project.map(str::to_owned),
        cursor,
        limit,
    }
}

fn ids(page: &MessageSearchPage) -> Vec<&str> {
    page.hits.iter().map(|hit| hit.item_id.as_str()).collect()
}

#[test]
fn finds_prompts_and_answers_and_says_who_wrote_them() {
    let f = fixture();
    let project = f.project("Tariffs");
    f.conversation(
        "talk",
        Some(&project),
        "Standard errors",
        "2026-03-02T10:00:00Z",
    );
    f.ask(
        "talk",
        "prompt",
        "Should we use Clustered standard errors at the firm level?",
        "2026-03-01T09:00:00Z",
    );
    f.item(
        "talk",
        "progress",
        "agentMessage",
        json!({"text":"I'll check how clustered errors are computed","phase":"commentary"}),
        "2026-03-01T09:00:01Z",
    );
    f.item(
        "talk",
        "tool",
        "commandExecution",
        json!({"command":"grep clustered","aggregatedOutput":"vce(clustered firm)"}),
        "2026-03-01T09:00:02Z",
    );
    f.item(
        "talk",
        "thinking",
        "reasoning",
        json!({"text":"The clustered option matters here"}),
        "2026-03-01T09:00:03Z",
    );
    f.item_in(
        "binding-talk",
        "streaming",
        "streaming",
        "agentMessage",
        json!({"text":"clustered, still arriving","phase":"final_answer"}),
        "2026-03-01T09:00:04Z",
        false,
    );
    f.answer(
        "talk",
        "answer",
        "We settled it.\nUse CLUSTERED errors by firm, because treatment varies by firm.",
        "2026-03-01T09:00:05Z",
    );
    // Saved before answers carried a phase.
    f.item(
        "talk",
        "legacy",
        "agent_message",
        json!({"message":"Earlier we left errors clustered by state."}),
        "2026-02-01T09:00:00Z",
    );

    let page = f.find("  clustered ", None);
    assert_eq!(ids(&page), ["answer", "prompt", "legacy"]);
    assert!(page.next_cursor.is_none());
    assert_eq!((page.conversations, page.messages), (1, 3));

    let answer = &page.hits[0];
    assert_eq!(answer.speaker, MessageSpeaker::Assistant);
    assert_eq!(answer.runtime.as_deref(), Some("claude"));
    assert_eq!(answer.session_id, "talk");
    assert_eq!(answer.session_title, "Standard errors");
    assert_eq!(answer.workspace_id.as_deref(), Some(project.as_str()));
    assert_eq!(answer.project_name.as_deref(), Some("Tariffs"));
    assert_eq!(answer.created_at, "2026-03-01T09:00:05Z");
    // The text around the phrase, across the line break before it.
    assert_eq!(
        answer.excerpt,
        "We settled it.\nUse CLUSTERED errors by firm, because treatment varies by firm."
    );

    let prompt = &page.hits[1];
    assert_eq!(prompt.speaker, MessageSpeaker::You);
    assert_eq!(prompt.runtime, None);
    assert_eq!(page.hits[2].speaker, MessageSpeaker::Assistant);

    // The phrase as typed, not its words anywhere.
    assert_eq!(ids(&f.find("clustered errors", None)), ["answer"]);
    assert!(f.find("errors clustered at", None).hits.is_empty());
    assert_eq!(
        serde_json::to_value(&page.hits[1]).unwrap()["speaker"],
        "you"
    );
}

#[test]
fn excerpts_are_cut_on_character_boundaries() {
    let f = fixture();
    f.conversation("talk", None, "Notes", "2026-03-02T10:00:00Z");
    let text = format!("{}needle{}", "é".repeat(200), "日本語".repeat(200));
    f.answer("talk", "long", &text, "2026-03-01T09:00:00Z");
    let page = f.find("NEEDLE", None);
    let excerpt = &page.hits[0].excerpt;
    assert!(excerpt.contains("needle"));
    assert!(excerpt.len() <= EXCERPT_BEFORE + "needle".len() + EXCERPT_AFTER);
    assert!(excerpt.starts_with('é') && excerpt.ends_with(['日', '本', '語']));
}

#[test]
fn archived_conversations_and_discovery_roles_are_left_out() {
    let f = fixture();
    let open = f.project("Open");
    let closed = f.project("Closed");
    for (id, project) in [
        ("kept", &open),
        ("archived", &open),
        ("role", &open),
        ("shelved", &closed),
    ] {
        f.conversation(id, Some(project), id, "2026-03-02T10:00:00Z");
        f.answer(id, &format!("{id}-answer"), "the elasticity is 0.4", "t");
    }
    f.db.execute(
        "UPDATE sessions SET archived_at='2026-03-03' WHERE id='archived'",
        [],
    )
    .unwrap();
    f.db.execute(
        "UPDATE workspaces SET archived_at='2026-03-03' WHERE id=?1",
        [&closed],
    )
    .unwrap();
    f.db.execute(
        "INSERT INTO discovery_roles(session_id,workspace_id,run_key,root_key,writable,deadline_at) VALUES('role',?1,'run','root',0,0)",
        [&open],
    )
    .unwrap();
    assert_eq!(ids(&f.find("elasticity", None)), ["kept-answer"]);
    assert_eq!(ids(&f.find("elasticity", Some(&open))), ["kept-answer"]);
    assert!(f.find("elasticity", Some(&closed)).hits.is_empty());
}

#[test]
fn one_project_or_every_project_and_conversations_with_none() {
    let f = fixture();
    let (first, second) = (f.project("First"), f.project("Second"));
    f.conversation("a", Some(&first), "In first", "2026-03-03T00:00:00Z");
    f.conversation("b", Some(&second), "In second", "2026-03-02T00:00:00Z");
    f.conversation("c", None, "Unfiled", "2026-03-01T00:00:00Z");
    for id in ["a", "b", "c"] {
        f.ask(id, &format!("{id}-prompt"), "which instrument?", "t");
    }
    assert_eq!(ids(&f.find("instrument", Some(&first))), ["a-prompt"]);
    assert_eq!(ids(&f.find("instrument", Some(&second))), ["b-prompt"]);
    let all = f.find("instrument", None);
    // Newest conversation first.
    assert_eq!(ids(&all), ["a-prompt", "b-prompt", "c-prompt"]);
    assert_eq!(all.conversations, 3);
    assert_eq!(all.hits[2].workspace_id, None);
    assert_eq!(all.hits[2].project_name, None);
    assert_eq!(all.hits[2].session_title, "Unfiled");
}

#[test]
fn a_full_page_hands_back_a_cursor_only_while_matches_remain() {
    let f = fixture();
    f.conversation("new", None, "New", "2026-03-02T00:00:00Z");
    f.conversation("old", None, "Old", "2026-03-01T00:00:00Z");
    for n in 0..3 {
        f.answer(
            "new",
            &format!("new-{n}"),
            "bootstrap the errors",
            &format!("t{n}"),
        );
    }
    // The same timestamp, so only the id orders them.
    for n in 0..2 {
        f.answer("old", &format!("old-{n}"), "bootstrap again", "t");
    }
    let first = f.search(request("bootstrap", None, None, Some(2)));
    assert_eq!(ids(&first), ["new-2", "new-1"]);
    let second = f.search(request(
        "bootstrap",
        None,
        first.next_cursor.clone(),
        Some(2),
    ));
    assert_eq!(ids(&second), ["new-0", "old-1"]);
    // The first page began the newest conversation; the second began the other.
    assert_eq!((first.conversations, second.conversations), (1, 1));
    let third = f.search(request(
        "bootstrap",
        None,
        second.next_cursor.clone(),
        Some(2),
    ));
    assert_eq!(ids(&third), ["old-0"]);
    assert!(third.next_cursor.is_none());
    assert_eq!(third.conversations, 0);

    // Exactly a page of matches leaves nothing to offer.
    let exact = f.search(request("bootstrap", None, None, Some(5)));
    assert_eq!(exact.hits.len(), 5);
    assert!(exact.next_cursor.is_none());
    // A page that fills at a conversation's end resumes at the next one.
    let boundary = f.search(request("bootstrap", None, None, Some(3)));
    assert_eq!(ids(&boundary), ["new-2", "new-1", "new-0"]);
    let rest = f.search(request(
        "bootstrap",
        None,
        boundary.next_cursor.clone(),
        Some(3),
    ));
    assert_eq!(ids(&rest), ["old-1", "old-0"]);
    assert!(rest.next_cursor.is_none());
    // The limit is bounded whatever is asked for.
    assert_eq!(
        f.search(request("bootstrap", None, None, Some(0)))
            .hits
            .len(),
        1
    );
}

#[test]
fn the_newest_conversations_are_searched_first_and_older_ones_on_request() {
    let f = fixture();
    for n in 0..5 {
        let id = format!("talk-{n}");
        f.conversation(&id, None, &id, &format!("2026-03-0{}T00:00:00Z", n + 1));
        f.ask(&id, &format!("prompt-{n}"), "winsorize at 1%", "t");
    }
    // Opened and never used: nothing to read, so no place in the budget.
    f.db.execute("INSERT INTO sessions(id,title,overrides_json,draft,revision,created_at,updated_at) VALUES('empty','Empty','{}','',1,'t','2026-03-09T00:00:00Z')",[]).unwrap();
    let budget = ScanBudget {
        conversations: 2,
        ..ScanBudget::default()
    };
    let mut cursor = None;
    let mut pages = Vec::new();
    loop {
        let page = f
            .store
            .search_messages_within(&request("winsorize", None, cursor, None), budget)
            .unwrap();
        cursor = page.next_cursor.clone();
        pages.push(page);
        if cursor.is_none() {
            break;
        }
    }
    let found = pages.iter().map(ids).collect::<Vec<_>>();
    assert_eq!(
        found,
        [
            vec!["prompt-4", "prompt-3"],
            vec!["prompt-2", "prompt-1"],
            vec!["prompt-0"]
        ]
    );
    assert_eq!(
        pages.iter().map(|page| page.conversations).sum::<usize>(),
        5
    );
}

#[test]
fn a_spent_budget_stops_inside_a_conversation_and_resumes_there() {
    let f = fixture();
    f.conversation("long", None, "Long", "2026-03-02T00:00:00Z");
    f.conversation("short", None, "Short", "2026-03-01T00:00:00Z");
    // More rows than one page of a conversation, mostly tool output.
    for n in 0..(PAGE_ROWS + 50) {
        let id = format!("item-{n:04}");
        if n % 100 == 0 {
            f.answer("long", &id, "placebo test passed", "t");
        } else {
            f.item("long", &id, "toolCall", json!({"output":"placebo"}), "t");
        }
    }
    f.ask("short", "last", "run the placebo", "t");
    // Every row costs the budget, so each call reads one and returns.
    let budget = ScanBudget {
        bytes: 1,
        ..ScanBudget::default()
    };
    let mut cursor = None;
    let mut found = Vec::new();
    let (mut calls, mut conversations, mut messages) = (0, 0, 0);
    loop {
        let page = f
            .store
            .search_messages_within(&request("placebo", None, cursor, None), budget)
            .unwrap();
        found.extend(page.hits.iter().map(|hit| hit.item_id.clone()));
        calls += 1;
        conversations += page.conversations;
        messages += page.messages;
        cursor = page.next_cursor;
        if cursor.is_none() {
            break;
        }
    }
    assert_eq!(found, ["item-0200", "item-0100", "item-0000", "last"]);
    // Each conversation is counted once however many calls it took.
    assert_eq!((conversations, messages), (2, 4));
    assert!(calls > PAGE_ROWS);

    // An exhausted time budget stops the same way.
    let hurried = ScanBudget {
        time: Duration::ZERO,
        ..ScanBudget::default()
    };
    let page = f
        .store
        .search_messages_within(&request("placebo", None, None, None), hurried)
        .unwrap();
    assert!(page.hits.is_empty());
    assert!(page.next_cursor.is_some());
}

#[test]
fn a_resumed_conversation_keeps_its_place_and_a_closed_one_is_skipped() {
    let f = fixture();
    f.conversation("first", None, "First", "2026-03-03T00:00:00Z");
    f.conversation("second", None, "Second", "2026-03-02T00:00:00Z");
    f.conversation("third", None, "Third", "2026-03-01T00:00:00Z");
    for id in ["first", "second", "third"] {
        for n in 0..2 {
            f.answer(id, &format!("{id}-{n}"), "event study", &format!("t{n}"));
        }
    }
    let page = f.search(request("event study", None, None, Some(3)));
    assert_eq!(ids(&page), ["first-1", "first-0", "second-1"]);
    // The conversation the search stopped in is used again before the next page.
    f.db.execute(
        "UPDATE sessions SET updated_at='2026-03-09T00:00:00Z' WHERE id='second'",
        [],
    )
    .unwrap();
    let next = f.search(request(
        "event study",
        None,
        page.next_cursor.clone(),
        Some(3),
    ));
    assert_eq!(ids(&next), ["second-0", "third-1", "third-0"]);
    assert!(next.next_cursor.is_none());
    // Archived in the meantime, it is passed over and the search goes on.
    f.db.execute(
        "UPDATE sessions SET archived_at='2026-03-09' WHERE id='second'",
        [],
    )
    .unwrap();
    let next = f.search(request("event study", None, page.next_cursor, Some(3)));
    assert_eq!(ids(&next), ["third-1", "third-0"]);
}

#[test]
fn a_message_replaced_on_reconnection_is_found_once() {
    let f = fixture();
    f.conversation("talk", None, "Talk", "2026-03-02T00:00:00Z");
    f.answer("talk", "original", "the pre-trend is flat", "t");
    f.db.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('successor','talk','later','binding-talk',2,'t')",[]).unwrap();
    f.item_in(
        "successor",
        "replacement",
        "original",
        "agentMessage",
        json!({"text":"the pre-trend is flat","phase":"final_answer"}),
        "t",
        true,
    );
    assert_eq!(ids(&f.find("pre-trend", None)), ["replacement"]);
}

#[test]
fn short_phrases_and_malformed_cursors_are_refused() {
    let f = fixture();
    for query in ["", " a ", &"x".repeat(MAX_QUERY_BYTES + 1)] {
        let error = f
            .store
            .search_messages(&request(query, None, None, None))
            .unwrap_err();
        assert_eq!(error.code, "invalid_input");
    }
    assert!(f.find("é!", None).hits.is_empty());
    let cursor: MessageSearchCursor =
        serde_json::from_value(json!({"updatedAt":"t","sessionId":"bad id","item":null})).unwrap();
    assert!(f
        .store
        .search_messages(&request("phrase", None, Some(cursor), None))
        .is_err());
    assert!(serde_json::from_value::<MessageSearchCursor>(
        json!({"updatedAt":"t","sessionId":"s","extra":1})
    )
    .is_err());
    assert!(f
        .store
        .search_messages(&request("phrase", Some("bad id"), None, None))
        .is_err());
}

#[test]
fn conversations_are_listed_from_the_time_index() {
    let f = fixture();
    let sql = format!(
        "EXPLAIN QUERY PLAN {SEARCHABLE} AND (?2 IS NULL OR s.updated_at<?2 OR (s.updated_at=?2 AND s.id>?3)) ORDER BY s.updated_at DESC,s.id LIMIT ?4"
    );
    let plan =
        f.db.prepare(&sql)
            .unwrap()
            .query_map(
                params![None::<String>, None::<String>, None::<String>, 51],
                |row| row.get::<_, String>(3),
            )
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
            .join("\n");
    assert!(plan.contains("sessions_index_time"), "{plan}");
    assert!(!plan.contains("TEMP B-TREE"), "{plan}");
}

#[test]
fn a_cancelled_page_cannot_block_or_cancel_another_search() {
    let f = fixture();
    let query = request("phrase", None, None, None);
    let before = connection_opens();
    assert!(f
        .store
        .search_messages_until(&query, &AtomicBool::new(true))
        .is_err());
    assert_eq!(connection_opens(), before);
    assert!(f
        .store
        .search_messages_until(&query, &AtomicBool::new(false))
        .is_ok());
}

/// A result has to be a message the transcript shows, or choosing it fails.
#[test]
fn copies_and_reasons_the_transcript_hides_are_not_found() {
    let f = fixture();
    f.conversation("both", None, "Both", "2026-02-01");
    let turn = |id: &str, submission: &str| {
        f.db.execute("INSERT INTO turns(id,binding_id,client_submission_id,state,created_at,updated_at) VALUES(?1,'binding-both',?2,'completed','t','t')",params![id,submission]).unwrap();
    };
    turn("first", "submission-both-1");
    turn("second", "second-independent-1");
    f.ask(
        "both",
        "asked",
        "Is the county trend robust?",
        "2026-02-01T10:00:00Z",
    );
    f.ask(
        "both",
        "copied",
        "Is the county trend robust?",
        "2026-02-01T10:01:00Z",
    );
    f.answer(
        "both",
        "answered",
        "The county trend is robust.",
        "2026-02-01T10:02:00Z",
    );
    f.ask(
        "both",
        "opinion",
        "Second opinion on the answer above.",
        "2026-02-01T10:03:00Z",
    );
    f.item(
        "both",
        "failed",
        "agentMessage",
        json!({"id":"claude-turn-1-error","type":"agentMessage","text":"Claude could not complete this turn: county trend"}),
        "2026-02-01T10:04:00Z",
    );
    for (item, turn) in [
        ("asked", "first"),
        ("copied", "second"),
        ("answered", "second"),
    ] {
        f.db.execute(
            "UPDATE transcript_items SET turn_id=?2 WHERE id=?1",
            [item, turn],
        )
        .unwrap();
    }
    let found = |query: &str| {
        let request = MessageSearchRequest {
            query: query.into(),
            workspace_id: None,
            cursor: None,
            limit: None,
        };
        let page = f.store.search_messages(&request).unwrap();
        page.hits
            .into_iter()
            .map(|hit| hit.item_id)
            .collect::<Vec<_>>()
    };
    assert_eq!(found("county trend"), ["answered", "asked"]);
    assert!(found("Second opinion").is_empty());
}
