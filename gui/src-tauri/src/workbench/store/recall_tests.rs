use super::*;

fn say(store: &Store, session: &str, at: &str, who: &str, text: &str) -> String {
    let id = format!("item-{session}-{at}").replace([':', '+'], "-");
    let kind = if who == "you" {
        "user_message"
    } else {
        "agent_message"
    };
    let connection = store.connection().unwrap();
    connection.execute("INSERT OR IGNORE INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('b-'||?1,?1,'codex','t-'||?1,1,?2)", params![session, at]).unwrap();
    connection.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,'b-'||?2,?1,?3,?4,1,?5,?5)", params![id, session, kind, json!({"text":text}).to_string(), at]).unwrap();
    id
}
fn fixture() -> (tempfile::TempDir, Store) {
    let temp = tempfile::tempdir().unwrap();
    let store = Store::open_at(temp.path()).unwrap();
    store.connection().unwrap().execute_batch("INSERT INTO workspaces(id,name,created_at,updated_at) VALUES('p','Study','2026-01-01','2026-01-01'),('q','Other','2026-01-01','2026-01-01');
        INSERT INTO sessions(id,workspace_id,title,archived_at,created_at,updated_at) VALUES
        ('now','p','Asking now',NULL,'2026-05-01','2026-05-01'),('old','p','Standard errors',NULL,'2026-02-01','2026-02-01'),
        ('new','p','Robustness',NULL,'2026-04-01','2026-04-01'),('gone','p','Archived','2026-03-01','2026-03-01','2026-03-01'),('far','q','Elsewhere',NULL,'2026-04-02','2026-04-02');").unwrap();
    (temp, store)
}

#[test]
fn a_question_in_other_words_finds_what_was_decided_and_only_in_this_project() {
    let (_temp, store) = fixture();
    let decided = say(
        &store,
        "old",
        "2026-02-01T10:01:00+00:00",
        "assistant",
        "Then we cluster standard errors by county, since treatment varies by county.",
    );
    say(
        &store,
        "old",
        "2026-02-01T10:00:00+00:00",
        "you",
        "How should we handle inference?",
    );
    say(
        &store,
        "new",
        "2026-04-01T10:00:00+00:00",
        "you",
        "The clustering is unrelated to weather here.",
    );
    for other in ["now", "gone", "far"] {
        say(
            &store,
            other,
            "2026-04-03T10:00:00+00:00",
            "you",
            "Cluster standard errors by county",
        );
    }
    let words = Words::new("What did we decide about clustering the standard errors?");
    let (hits, complete) = store.said_before("p", "now", &words, 8).unwrap();
    assert!(complete);
    assert_eq!(hits.len(), 1, "{hits:?}");
    assert_eq!(hits[0].id, format!("message:old/{decided}"));
    assert_eq!(
        (hits[0].conversation.as_str(), hits[0].said_by),
        ("Standard errors", "assistant")
    );
    // One word asked for finds both, the newest first.
    let (hits, _) = store
        .said_before("p", "now", &Words::new("clustered"), 8)
        .unwrap();
    assert_eq!(
        hits.iter()
            .map(|h| h.conversation.as_str())
            .collect::<Vec<_>>(),
        ["Robustness", "Standard errors"]
    );
    assert_eq!(
        store
            .said_before("p", "now", &Words::new("clustered"), 1)
            .unwrap()
            .0
            .len(),
        1
    );
}

#[test]
fn words_match_at_their_start_and_common_ones_are_dropped() {
    assert!(Words::new("what did we say about the").is_empty());
    let find = |query: &str, text: &str| Words::new(query).find(text).map(|(held, _)| held);
    assert_eq!(
        find("IV first stage", "The first-stage F is 24 with this iv."),
        Some(3)
    );
    assert_eq!(find("iv", "The division is arrived at."), None);
    assert_eq!(find("wages", "log wage"), Some(1));
    assert_eq!(find("Größe", "Die GRÖSSE und die Größe"), Some(1));
    let long = format!("{}cluster by county{}", "é ".repeat(400), " z".repeat(900));
    let (_, excerpt) = Words::new("county").find(&long).unwrap();
    assert!(
        excerpt.starts_with("… ")
            && excerpt.ends_with(" …")
            && excerpt.contains("cluster by county")
    );
}

#[test]
fn a_result_is_read_with_the_messages_around_it() {
    let (_temp, store) = fixture();
    let ids: Vec<String> = (0..12)
        .map(|n| {
            say(
                &store,
                "old",
                &format!("2026-02-01T10:{n:02}:00+00:00"),
                if n % 2 == 0 { "you" } else { "assistant" },
                &format!("message {n}"),
            )
        })
        .collect();
    let read = |id: &str| store.passage_before("p", "now", "old", id).unwrap();
    let texts = |passage: &Passage| {
        passage
            .messages
            .iter()
            .map(|m| m["text"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    let middle = read(&ids[5]);
    assert_eq!(
        texts(&middle),
        (2..=8).map(|n| format!("message {n}")).collect::<Vec<_>>()
    );
    assert!(middle.earlier && middle.later);
    let first = read(&ids[0]);
    assert_eq!(
        texts(&first),
        (0..=3).map(|n| format!("message {n}")).collect::<Vec<_>>()
    );
    assert!(!first.earlier && first.later);
    let last = read(&ids[11]);
    assert_eq!(texts(&last).last().unwrap(), "message 11");
    assert!(last.earlier && !last.later);
    let far = say(
        &store,
        "far",
        "2026-04-03T10:00:00+00:00",
        "you",
        "private to another project",
    );
    for (session, id) in [
        ("far", far.as_str()),
        ("old", "item-nowhere"),
        ("gone", "x"),
    ] {
        assert!(store.passage_before("p", "now", session, id).is_err());
    }
    assert!(
        store.passage_before("p", "old", "old", &ids[5]).is_err(),
        "the asking conversation"
    );
}

#[test]
fn accented_capitals_and_scripts_without_spaces_are_found() {
    let found = |query: &str, text: &str| Words::new(query).find(text).map(|(_, text)| text);
    for (query, text) in [
        ("Übergang", "Der Übergang zur Steuer."),
        ("übergang", "ÜBERGANG zur Steuer"),
        ("économétrie", "Économétrie appliquée"),
        ("Μεταρρύθμιση", "Η Μεταρρύθμιση του 2010"),
        ("聚类标准误", "我们决定按县聚类标准误。"),
        ("標準誤差", "郡ごとに標準誤差をクラスターした"),
    ] {
        assert_eq!(found(query, text).as_deref(), Some(text), "{query}");
    }
    // Elsewhere a word still counts only from its start.
    assert!(found("gang", "Der Übergang").is_none());
    // Letters that change length in lower case leave the excerpt in place.
    let text = format!("{}County clusters", "İ".repeat(200));
    let excerpt = found("clusters", &text).unwrap();
    assert!(excerpt.ends_with("County clusters"), "{excerpt}");
    assert!(excerpt.starts_with("… İ"));
}
