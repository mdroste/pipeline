use super::super::CreateSessionRequest;
use super::*;
use serde_json::json;
fn fixture() -> (tempfile::TempDir, Store, String) {
    let t = tempfile::tempdir().unwrap();
    let s = Store::open_at(&t.path().join("store")).unwrap();
    let session = s
        .create_session(CreateSessionRequest {
            workspace_id: None,
            title: "test".into(),
            operation_id: "create".into(),
        })
        .unwrap()
        .record
        .id;
    s.connection().unwrap().execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('binding',?1,'audit','native',1,'now')",[&session]).unwrap();
    (t, s, session)
}
#[test]
fn long_history_pages_and_exports_without_loss_at_equal_timestamps() {
    let (_t, s, id) = fixture();
    let mut c = s.connection().unwrap();
    let tx = c.transaction().unwrap();
    for i in 0..501 {
        tx.execute("INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at,terminal_at) VALUES(?1,'binding',?1,?1,'completed','now','now','now')",[format!("turn-{i:05}")]).unwrap();
    }
    for i in 0..10_000 {
        tx.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,'binding',?1,'agentMessage','{}',1,'now','now')",[format!("item-{i:05}")]).unwrap();
    }
    tx.commit().unwrap();
    let snap = s.conversation_snapshot(&id).unwrap();
    assert_eq!(snap.turns.len(), 500);
    assert_eq!(snap.turns.first().unwrap().id, "turn-00001");
    assert_eq!(snap.turns.last().unwrap().id, "turn-00500");
    assert_eq!(snap.items.len(), PAGE_ITEMS);
    assert_eq!(snap.items.last().unwrap().id, "item-09999");
    let mut ids = snap.items.iter().map(|i| i.id.clone()).collect::<Vec<_>>();
    let mut cursor = snap.older_cursor;
    // A new arrival must not shift the keyset for older pages.
    c.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('new','binding','new','agentMessage','{}',1,'zzz','zzz')",[]).unwrap();
    while let Some(before) = cursor {
        let page = s.transcript_page(&id, Some(&before)).unwrap();
        assert!(page.items.len() <= PAGE_ITEMS);
        ids.extend(page.items.into_iter().map(|i| i.id));
        cursor = page.next_cursor;
    }
    assert_eq!(ids.len(), 10_000);
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), 10_000);
    let mut exported = Vec::new();
    s.export_transcript(&id, |item| {
        exported.push(item.id);
        Ok(())
    })
    .unwrap();
    assert_eq!(exported.len(), 10_001);
    assert_eq!(exported.first().unwrap(), "item-00000");
    assert_eq!(exported.last().unwrap(), "new");
    assert!(s.session_snapshot(&id).is_ok());
}
#[test]
fn page_byte_limit_and_successor_deduplication_remain_bounded() {
    let (_t, s, id) = fixture();
    let c = s.connection().unwrap();
    let payload = json!({"text":"x".repeat(3*1024*1024)}).to_string();
    for i in 0..3 {
        c.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,'binding',?1,'agentMessage',?2,1,'now','now')",params![format!("item-{i}"),payload]).unwrap();
    }
    let page = s.transcript_page(&id, None).unwrap();
    assert_eq!(page.items.len(), 2);
    assert_eq!(
        s.transcript_page(&id, page.next_cursor.as_ref())
            .unwrap()
            .items
            .len(),
        1
    );
    c.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('successor',?1,'later-connection','native',2,'now')",[&id]).unwrap();
    c.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('replacement','successor','item-2','agentMessage','{}',1,'now','now')",[]).unwrap();
    let page = s.transcript_page(&id, None).unwrap();
    assert!(!page.items.iter().any(|i| i.id == "item-2"));
    assert!(page.items.iter().any(|i| i.id == "replacement"));
    // The same id on another thread is another item, not a newer copy.
    c.execute("INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at) VALUES('other',?1,'later-connection','other-thread',3,'now')",[&id]).unwrap();
    c.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES('other-item','other','item-2','agentMessage','{}',1,'now','now')",[]).unwrap();
    let page = s.transcript_page(&id, None).unwrap();
    assert!(page.items.iter().any(|i| i.id == "replacement"));
    assert!(page.items.iter().any(|i| i.id == "other-item"));
}

#[test]
fn a_page_is_chosen_without_reading_payloads() {
    let (_t, s, id) = fixture();
    let c = s.connection().unwrap();
    let plan = c
        .prepare(&format!(
            "EXPLAIN QUERY PLAN {}",
            page_query("<", "DESC", true)
        ))
        .unwrap()
        .query_map(params![id, None::<String>, None::<String>, 10], |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        plan.iter()
            .any(|row| row.contains("COVERING INDEX transcript_items_page")
                && row.contains("created_at")),
        "{plan:?}"
    );
}

#[test]
fn the_message_walk_reads_no_tool_payloads_and_chooses_pages_from_the_index() {
    let (_t, s, id) = fixture();
    let c = s.connection().unwrap();
    let plan = c
        .prepare(&format!("EXPLAIN QUERY PLAN {}", message_page_query(true)))
        .unwrap()
        .query_map(params![id, None::<String>, None::<String>, 10], |row| {
            row.get::<_, String>(3)
        })
        .unwrap()
        .collect::<Result<Vec<_>, _>>()
        .unwrap();
    assert!(
        plan.iter()
            .any(|row| row.contains("COVERING INDEX transcript_items_page")
                && row.contains("created_at")),
        "{plan:?}"
    );
    for (item, kind, is_final) in [
        ("tool", "toolCall", 1),
        ("streaming", "agentMessage", 0),
        ("final", "agentMessage", 1),
    ] {
        c.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,'binding',?1,?2,'{}',?3,'now','now')",params![item,kind,is_final]).unwrap();
    }
    let mut visited = Vec::new();
    s.visit_messages_newest_first(&id, None, |kind, payload| {
        visited.push((kind.to_owned(), payload.to_owned()));
        true
    })
    .unwrap();
    assert_eq!(visited, [("agentMessage".to_owned(), "{}".to_owned())]);
}

#[test]
fn first_page_preserves_replay_and_cursor_order_across_many_reconnections() {
    let (_t, s, id) = fixture();
    let c = s.connection().unwrap();
    c.execute("UPDATE session_bindings SET retired_at='1'", [])
        .unwrap();
    c.execute("WITH RECURSIVE j(i) AS (VALUES(2) UNION ALL SELECT i+1 FROM j WHERE i<50)
        INSERT INTO session_bindings(id,session_id,runtime_namespace,provider_thread_id,incarnation,created_at,retired_at)
        SELECT 'b'||i,?1,'x'||i,CASE WHEN i=2 THEN 'other' ELSE 'native' END,i,'0',CASE WHEN i<50 THEN '1' END FROM j",[&id]).unwrap();
    c.execute_batch("WITH RECURSIVE j(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM j WHERE i<490)
        INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at)
        SELECT 'm'||i,'b'||(2+(i-1)/10),'k'||(i%250),'agentMessage','{}',1,'now','now' FROM j;
        INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at)
        VALUES('old','b3','a','p','completed','0','0'),('new','b50','b','p','completed','0','0'),
        ('other','b2','c','p','completed','0','0'),('pending','b4','d',NULL,'inProgress','1','1');").unwrap();
    assert!(fragmented(&c, &id).unwrap());
    let snap = s.conversation_snapshot(&id).unwrap();
    assert_eq!(snap.turns.len(), 3);
    assert!(!snap.turns.iter().any(|t| t.id == "old"));
    let page = s.transcript_page(&id, None).unwrap();
    assert_eq!(snap.items, page.items);
    assert_eq!(snap.older_cursor, page.next_cursor);
    assert!(page.next_cursor.is_some());
}

#[test]
fn initial_read_includes_a_retired_binding_and_detects_unfinished_work() {
    let (_temp, store, id) = fixture();
    let c = store.connection().unwrap();
    assert!(!store.has_unfinished_turn(&id).unwrap());
    c.execute_batch("INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at,terminal_at)
        VALUES ('one','binding','a','duplicate','completed','0','0','1'),
               ('two','binding','b','duplicate','completed','0','0','1'),
               ('pending','binding','c',NULL,'inProgress','1','1',NULL);
        INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at)
        VALUES ('z','binding','z','agentMessage','{}',1,'0','0'),('a','binding','a','userMessage','{}',1,'0','0');
        UPDATE session_bindings SET retired_at='2';").unwrap();
    assert!(store.has_unfinished_turn(&id).unwrap());
    let snap = store.conversation_snapshot(&id).unwrap();
    assert!(snap.active_binding.is_none());
    assert_eq!(snap.items, store.transcript_page(&id, None).unwrap().items);
    assert_eq!(
        snap.turns
            .iter()
            .map(|turn| turn.id.as_str())
            .collect::<Vec<_>>(),
        ["one", "two", "pending"]
    );
    let second = store.bind_session(&id, "second", "other").unwrap();
    assert_ne!(second.id, "binding");
    assert!(store.has_unfinished_turn(&id).unwrap());
    assert_eq!(store.conversation_snapshot(&id).unwrap().turns, snap.turns);
    c.execute("UPDATE turns SET terminal_at='3' WHERE id='pending'", [])
        .unwrap();
    assert!(!store.has_unfinished_turn(&id).unwrap());
}

#[test]
fn an_empty_conversation_does_not_inherit_another_sessions_activity() {
    let (_tmp, store, first) = fixture();
    let c = store.connection().unwrap();
    c.execute_batch("INSERT INTO turns(id,binding_id,client_submission_id,provider_turn_id,state,created_at,updated_at)
        VALUES('turn','binding','client','provider','inProgress','1','1');
        INSERT INTO sessions(id,title,created_at,updated_at) VALUES('empty','Empty','0','0');").unwrap();
    assert!(store.has_unfinished_turn(&first).unwrap());
    assert!(!store.has_unfinished_turn("empty").unwrap());
    let empty = store.conversation_snapshot("empty").unwrap();
    assert!(
        empty.active_binding.is_none()
            && empty.turns.is_empty()
            && empty.items.is_empty()
            && empty.older_cursor.is_none()
    );
    assert!(store.conversation_snapshot("missing").is_err());
}

#[test]
fn message_windows_seek_both_ways_and_skip_tool_bodies() {
    let (_dir, store, id) = fixture();
    let mut connection = store.connection().unwrap();
    let tx = connection.transaction().unwrap();
    for i in 0..1000 {
        let kind = if i % 2 == 0 {
            "agentMessage"
        } else {
            "commandExecution"
        };
        tx.execute("INSERT INTO transcript_items(id,binding_id,provider_item_id,item_kind,payload_json,is_final,created_at,updated_at) VALUES(?1,'binding',?1,?2,'{}',1,'now','now')",params![format!("item-{i:04}"),kind]).unwrap();
    }
    tx.commit().unwrap();
    for missing in ["missing", "item-0001"] {
        assert!(store
            .message_window(&id, Some(missing), None, None)
            .unwrap()
            .items
            .is_empty());
    }
    let page = store
        .message_window(&id, Some("item-0004"), None, None)
        .unwrap();
    assert_eq!(page.items.len(), PAGE_ITEMS);
    assert_eq!(page.items[0].id, "item-0004");
    assert!(page.items.iter().all(|i| i.item_kind == "agentMessage"));
    let next = store
        .message_window(&id, None, None, page.next_cursor.as_ref())
        .unwrap();
    assert_eq!(next.items[0].id, "item-0404");
    let start = TranscriptCursor {
        created_at: "now".into(),
        id: "item-0004".into(),
    };
    let earlier = store.message_window(&id, None, Some(&start), None).unwrap();
    assert_eq!(earlier.items.len(), 2);
    assert_eq!(earlier.items[1].id, "item-0002");
}
