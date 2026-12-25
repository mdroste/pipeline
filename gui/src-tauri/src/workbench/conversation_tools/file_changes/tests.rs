use super::*;
use crate::agent_runtime::events::NormalizedEvent;
use crate::orchestration::tests::{disposable_workspace, exclusive_turn_state};
use crate::workbench::runtime::{self, with_session, with_turn};
use crate::workbench::store::{CreateSessionRequest, CreateWorkspaceRequest, UpdateSessionRequest};
use crate::workbench::turn_loop::RecordedEvents;
use std::time::Duration;

/// A project conversation whose turn is running, as submission leaves it.
pub(crate) struct Conversation {
    _dir: tempfile::TempDir,
    pub(crate) root: std::path::PathBuf,
    pub(crate) store: Store,
    pub(crate) session: String,
    pub(crate) thread: String,
    pub(crate) epoch: u64,
    pub(crate) events: Arc<RecordedEvents>,
}

impl Drop for Conversation {
    fn drop(&mut self) {
        runtime::turns().release(&self.session);
    }
}

fn save(store: &Store, session: &str, overrides: Value) {
    let saved = store.session_snapshot(session).unwrap().session;
    store
        .update_session(UpdateSessionRequest {
            session_id: session.into(),
            expected_revision: saved.revision,
            operation_id: format!("access-{session}-{}", saved.revision),
            title: None,
            draft: None,
            overrides: Some(overrides),
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
}

pub(crate) fn conversation(
    label: &str,
    runtime: &str,
    approval: &str,
    files: &str,
) -> Conversation {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("notes.md"), "One\nTwo\nThree\n").unwrap();
    let store = disposable_workspace();
    let workspace = store
        .create_workspace(CreateWorkspaceRequest {
            name: label.into(),
            root: Some(root.to_string_lossy().into_owned()),
            operation_id: format!("file-change-project-{label}"),
        })
        .unwrap()
        .record
        .id;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(workspace),
            title: label.into(),
            operation_id: format!("file-change-session-{label}"),
        })
        .unwrap()
        .record
        .id;
    save(
        &store,
        &session,
        json!({"runtime":runtime,"mode":"edit","fileMode":files,"approvalMode":approval}),
    );
    crate::workbench::project::conversation_copy::prepare(&store, &session).unwrap();
    let prepared = crate::workbench::research::prepare_turn(&store, &session).unwrap();
    let thread = format!("file-change-thread-{label}");
    let binding = store.bind_session(&session, "test", &thread).unwrap();
    let submission = format!("file-change-submission-{label}");
    store
        .record_turn_submission(&binding.id, &submission, "turn")
        .unwrap();
    store
        .attach_turn_snapshots(
            &binding.id,
            &submission,
            &prepared.config_snapshot_id,
            &prepared.context_snapshot_id,
        )
        .unwrap();
    let epoch = crate::workbench::claude::fresh_epoch();
    let permit = runtime::admit_turn(&session).ok().unwrap();
    runtime::begin_turn_setup(session.clone(), TurnOrigin::Composer, permit);
    runtime::accept_local_turn(&session, epoch, &thread, "turn");
    runtime::finish_turn_setup(&session, false);
    Conversation {
        _dir: dir,
        root,
        store,
        session,
        thread,
        epoch,
        events: Default::default(),
    }
}

pub(crate) type Running = tokio::task::JoinHandle<WorkbenchResult<Value>>;

impl Conversation {
    fn call(&self, id: &str, tool: &str, arguments: Value) -> Running {
        self.call_as(self.events.clone(), id, tool, arguments)
    }

    /// A call from a turn that publishes to `events`.
    fn call_as(
        &self,
        events: Arc<dyn TurnEvents>,
        id: &str,
        tool: &str,
        arguments: Value,
    ) -> Running {
        let params = json!({"threadId":self.thread,"turnId":"turn","callId":id,"tool":tool,"arguments":arguments});
        tokio::spawn(async move { Box::pin(handle(params, None, events.as_ref())).await })
    }

    /// The turn as another kind of message started it.
    fn sent_as(&self, origin: TurnOrigin) {
        with_turn(&self.session, |state| {
            state.owner.as_mut().unwrap().origin = origin;
        });
    }

    fn access(&self) -> Access {
        crate::workbench::research::resolve_access(&self.store, &self.session, None)
            .unwrap()
            .access
    }

    fn set_access(&self, key: &str, value: &str) {
        let saved = self.store.session_snapshot(&self.session).unwrap().session;
        let mut overrides = saved.overrides;
        overrides[key] = json!(value);
        save(&self.store, &self.session, overrides);
        access_saved();
    }

    fn edit(&self, id: &str, content: &str) -> Running {
        self.edit_as(self.events.clone(), id, content)
    }

    pub(crate) fn edit_as(&self, events: Arc<dyn TurnEvents>, id: &str, content: &str) -> Running {
        let hash = crate::sha256::hex(self.notes());
        self.call_as(
            events,
            id,
            "project_edit",
            json!({"path":"notes.md","expectedHash":hash,"content":content}),
        )
    }

    pub(crate) fn notes(&self) -> String {
        std::fs::read_to_string(self.root.join("notes.md")).unwrap()
    }

    pub(crate) fn pending(&self) -> Vec<NormalizedEvent> {
        host_requests::pending()
            .into_iter()
            .filter(|event| {
                matches!(event, NormalizedEvent::ServerRequest { epoch, .. } if *epoch == self.epoch)
            })
            .collect()
    }

    /// Waits for `count` requests, with their ids and what their cards show.
    pub(crate) async fn asked(&self, count: usize) -> Vec<(Value, Value)> {
        for _ in 0..1000 {
            let pending = self.pending();
            if pending.len() == count {
                return pending
                    .into_iter()
                    .map(|event| {
                        let NormalizedEvent::ServerRequest { request_id, .. } = &event else {
                            unreachable!()
                        };
                        let id = request_id.clone();
                        (id, serde_json::to_value(with_session(event)).unwrap())
                    })
                    .collect();
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        panic!("Expected {count} requests, found {:?}", self.pending());
    }

    pub(crate) fn answer(&self, id: &Value, decision: &str) -> bool {
        host_requests::resolve(
            self.epoch,
            FILE_CHANGE_APPROVAL,
            id,
            Some(&json!({"decision":decision})),
        )
        .is_ok()
    }

    fn resolved(&self) -> usize {
        let events = self.events.events.lock().unwrap();
        events
            .iter()
            .filter(|event| matches!(event, NormalizedEvent::ServerRequestResolved { .. }))
            .count()
    }
}

pub(crate) async fn finished(call: Running) -> (bool, String) {
    let value = tokio::time::timeout(Duration::from_secs(20), call)
        .await
        .expect("the call returned")
        .unwrap()
        .unwrap();
    (
        value["success"] == true,
        value["contentItems"][0]["text"].as_str().unwrap().into(),
    )
}

#[tokio::test]
async fn an_edit_changes_nothing_until_the_researcher_accepts_what_it_shows() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("accept", "codex", "ask", "direct");
    let call = f.edit("one", "One\n2\nThree\n");
    let (id, card) = f.asked(1).await.remove(0);
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
    assert_eq!(card["sessionId"], json!(f.session));
    assert_eq!(card["canRemember"], false);
    assert_eq!(card["details"]["type"], "fileChange");
    assert_eq!(card["details"]["allowOffered"], true);
    assert_eq!(
        card["details"]["changes"],
        json!([{
            "path": "notes.md",
            "created": false,
            "diff": "@@ -1,3 +1,3 @@\n One\n-Two\n+2\n Three\n",
            "notes": [],
            "source": null,
            "bytes": null,
        }])
    );
    // Another conversation's connection and another kind of request can't
    // answer it, and an accepted request is answered once.
    assert!(host_requests::resolve(
        f.epoch + 1,
        FILE_CHANGE_APPROVAL,
        &id,
        Some(&json!({"decision":"accept"}))
    )
    .is_err());
    assert!(f.answer(&id, "accept"));
    assert!(!f.answer(&id, "decline"));
    let (success, text) = finished(call).await;
    assert!(success, "{text}");
    assert_eq!(f.notes(), "One\n2\nThree\n");
    assert_eq!(f.resolved(), 1);
}

#[tokio::test]
async fn a_declined_file_is_not_created_and_the_call_is_not_asked_again() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("decline", "claude", "ask", "direct");
    let new = json!({"path":"tables/new.md","content":"A new table\n"});
    let call = f.call("one", "project_create", new.clone());
    let (id, card) = f.asked(1).await.remove(0);
    let change = &card["details"]["changes"][0];
    assert_eq!(change["created"], true);
    assert_eq!(change["diff"], "A new table\n");
    assert!(f.answer(&id, "decline"));
    let (success, text) = finished(call).await;
    assert!(!success && text.contains("declined this change"), "{text}");
    assert!(!f.root.join("tables").exists());
    // The same call answers with its record and raises nothing.
    let again = finished(f.call("one", "project_create", new)).await;
    assert_eq!(again, (false, text));
    assert!(f.pending().is_empty());
}

#[tokio::test]
async fn a_file_changed_while_the_request_waited_is_not_overwritten() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("conflict", "codex", "ask", "direct");
    let edit = f.edit("edit", "The assistant's version\n");
    let create = f.call(
        "create",
        "project_create",
        json!({"path":"new.md","content":"Mine"}),
    );
    let asked = f.asked(2).await;
    std::fs::write(f.root.join("notes.md"), "The researcher's version\n").unwrap();
    std::fs::write(f.root.join("new.md"), "Theirs").unwrap();
    for (id, _) in &asked {
        assert!(f.answer(id, "accept"));
    }
    let (success, text) = finished(edit).await;
    assert!(!success && text.contains("changed outside"), "{text}");
    let (success, text) = finished(create).await;
    assert!(!success && text.contains("already exists"), "{text}");
    assert_eq!(f.notes(), "The researcher's version\n");
    assert_eq!(
        std::fs::read_to_string(f.root.join("new.md")).unwrap(),
        "Theirs"
    );
}

#[tokio::test]
async fn an_edit_that_could_not_be_saved_is_refused_without_a_question() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("refused", "codex", "ask", "direct");
    for (id, tool, arguments, expected) in [
        (
            "stale",
            "project_edit",
            json!({"path":"notes.md","expectedHash":"0","content":"x"}),
            "changed outside",
        ),
        (
            "taken",
            "project_create",
            json!({"path":"notes.md","content":"x"}),
            "already exists",
        ),
        (
            "outside",
            "project_create",
            json!({"path":"../x.md","content":"x"}),
            "",
        ),
    ] {
        let (success, text) = finished(f.call(id, tool, arguments)).await;
        assert!(!success && text.contains(expected), "{id}: {text}");
    }
    // The file already says this, so there is nothing to allow.
    let (success, text) = finished(f.edit("same", "One\nTwo\nThree\n")).await;
    assert!(success, "{text}");
    assert!(f.events.events.lock().unwrap().is_empty());
}

#[tokio::test]
async fn stopping_the_turn_withdraws_the_request_without_writing() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("stop", "codex", "ask", "direct");
    // Stop, before the provider has confirmed it.
    let call = f.edit("one", "Changed\n");
    let (id, _) = f.asked(1).await.remove(0);
    host_requests::withdraw_turn(&f.thread, "other turn");
    assert_eq!(f.pending().len(), 1);
    let _ = runtime::interrupt_runtime_turn(f.thread.clone(), "turn".into()).await;
    assert!(!f.answer(&id, "accept"));
    let (success, text) = finished(call).await;
    assert!(!success && text.contains("Nothing was written"), "{text}");
    // The turn's own ending, and a lost connection to its provider.
    for end in ["turn", "connection"] {
        let call = f.edit(end, "Changed\n");
        let (id, _) = f.asked(1).await.remove(0);
        if end == "turn" {
            cancel(&f.thread, "turn");
        } else {
            runtime::stop_connection_tools(f.epoch).await;
        }
        let (success, _) = finished(call).await;
        assert!(!success, "{end}");
        assert!(!f.answer(&id, "accept"), "{end}");
        assert!(f.pending().is_empty(), "{end}");
    }
    assert_eq!(f.resolved(), 3);
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
}

#[tokio::test]
async fn changing_access_withdraws_the_request_and_other_saves_do_not() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("access", "codex", "ask", "direct");
    for (id, access) in [
        ("free", json!({"mode":"edit","approvalMode":"sandbox"})),
        ("read", json!({"mode":"inspect","approvalMode":"ask"})),
    ] {
        let mut overrides = f
            .store
            .session_snapshot(&f.session)
            .unwrap()
            .session
            .overrides;
        overrides["mode"] = json!("edit");
        overrides["approvalMode"] = json!("ask");
        save(&f.store, &f.session, overrides.clone());
        let call = f.edit(id, "Changed\n");
        let (request, _) = f.asked(1).await.remove(0);
        // A saved setting that leaves this conversation's access alone.
        access_saved();
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(f.pending().len(), 1, "{id}");
        for (key, value) in access.as_object().unwrap() {
            overrides[key] = value.clone();
        }
        save(&f.store, &f.session, overrides);
        access_saved();
        let (success, text) = finished(call).await;
        assert!(!success && text.contains("access changed"), "{id}: {text}");
        assert!(!f.answer(&request, "accept"));
        assert_eq!(f.notes(), "One\nTwo\nThree\n");
    }
}

#[tokio::test]
async fn access_changed_elsewhere_is_checked_again_before_writing() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("elsewhere", "codex", "ask", "direct");
    let call = f.edit("one", "Changed\n");
    let (id, _) = f.asked(1).await.remove(0);
    let mut overrides = f
        .store
        .session_snapshot(&f.session)
        .unwrap()
        .session
        .overrides;
    overrides["approvalMode"] = json!("auto");
    // Saved by another window, so nothing here was told.
    save(&f.store, &f.session, overrides);
    assert!(f.answer(&id, "accept"));
    let (success, text) = finished(call).await;
    assert!(!success && text.contains("access changed"), "{text}");
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
}

#[tokio::test]
async fn several_requests_wait_together_while_other_tools_keep_working() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("several", "codex", "ask", "direct");
    let mut calls = Vec::new();
    for n in 0..MAX_WAITING {
        calls.push(f.call(
            &format!("new-{n}"),
            "project_create",
            json!({"path":format!("new-{n}.md"),"content":format!("File {n}")}),
        ));
    }
    let mut asked = f.asked(MAX_WAITING).await;
    // More waiting requests than store workers, and none holds one.
    let (success, text) = finished(f.call("list", "project_files", json!({}))).await;
    assert!(success && text.contains("notes.md"), "{text}");
    let _project = crate::workbench::project::studio_mutate(
        &f.store,
        serde_json::from_value(json!({
            "workspaceId": f.store.session_snapshot(&f.session).unwrap().session.workspace_id,
            "operationId": "researcher-folder",
            "action": "createFolder",
            "path": "mine",
        }))
        .unwrap(),
    )
    .expect("the project lock is free");
    let (success, text) = finished(f.edit("one-more", "Changed\n")).await;
    assert!(!success && text.contains("already waiting"), "{text}");
    asked.reverse();
    for (id, _) in &asked {
        assert!(f.answer(id, "accept"));
    }
    for (n, call) in calls.into_iter().enumerate() {
        let (success, text) = finished(call).await;
        assert!(success, "{n}: {text}");
        assert_eq!(
            std::fs::read_to_string(f.root.join(format!("new-{n}.md"))).unwrap(),
            format!("File {n}")
        );
    }
}

#[tokio::test]
async fn only_ask_before_changes_with_direct_edits_asks() {
    let _turns = exclusive_turn_state().await;
    for (label, runtime, approval) in [
        ("free-codex", "codex", "sandbox"),
        ("free-claude", "claude", "sandbox"),
        ("auto-codex", "codex", "auto"),
        ("auto-claude", "claude", "auto"),
    ] {
        let f = conversation(label, runtime, approval, "direct");
        let (success, text) = finished(f.edit("one", "Changed\n")).await;
        assert!(success, "{label}: {text}");
        assert_eq!(f.notes(), "Changed\n", "{label}");
        assert!(f.events.events.lock().unwrap().is_empty(), "{label}");
    }
    // An automation has nobody to ask.
    let f = conversation("automated", "codex", "ask", "direct");
    f.sent_as(TurnOrigin::of(true, true));
    let (success, text) = finished(f.edit("one", "Changed\n")).await;
    assert!(success, "{text}");
    // In a review copy the researcher decides afterwards.
    let f = conversation("copy", "codex", "ask", "review");
    let (success, text) = finished(f.edit("one", "Changed\n")).await;
    assert!(success, "{text}");
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
    let copy = f.store.runtime_root(&f.session).unwrap();
    assert_eq!(
        std::fs::read_to_string(copy.join("notes.md")).unwrap(),
        "Changed\n"
    );
    assert!(f.events.events.lock().unwrap().is_empty());
    // A turn this process no longer runs has nobody to ask and writes nothing.
    let f = conversation("orphan", "codex", "ask", "direct");
    runtime::turns().release(&f.session);
    let (success, text) = finished(f.edit("one", "Changed\n")).await;
    assert!(!success, "{text}");
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
}

#[tokio::test]
async fn a_download_shows_its_source_and_is_saved_only_when_accepted() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("download", "claude", "ask", "direct");
    let binding = f.store.active_binding(&f.session).unwrap().unwrap().id;
    for (path, bytes, shown, decision) in [
        (
            "data.csv",
            b"a,b\n1,2\n".to_vec(),
            json!("a,b\n1,2\n"),
            "accept",
        ),
        (
            "figure.png",
            vec![0x89, b'P', 0, 0xff],
            Value::Null,
            "decline",
        ),
    ] {
        let context = Context {
            session: f.session.clone(),
            binding: binding.clone(),
            thread: f.thread.clone(),
            turn: "turn".into(),
            receipt: format!("download-{path}"),
            tool: "project_create".into(),
            access: f.access(),
            second: false,
        };
        let change = Change::Download {
            path: path.into(),
            file: Arc::new(crate::public_web::Download {
                bytes: bytes.clone(),
                url: format!("https://example.org/{path}"),
                mime: "text/csv".into(),
            }),
        };
        let events = f.events.clone();
        let call = tokio::spawn(async move {
            let call = Call::begin(&context.thread, &context.receipt);
            write(&context, &call, change, events.as_ref()).await
        });
        let (id, card) = f.asked(1).await.remove(0);
        let shown_change = &card["details"]["changes"][0];
        assert_eq!(
            shown_change["source"],
            format!("https://example.org/{path}")
        );
        assert_eq!(shown_change["bytes"], bytes.len());
        assert_eq!(shown_change["diff"], shown);
        assert!(!f.root.join(path).exists());
        assert!(f.answer(&id, decision));
        let result = call.await.unwrap();
        if decision == "accept" {
            assert_eq!(
                result.unwrap()["sourceUrl"],
                format!("https://example.org/{path}")
            );
            assert_eq!(std::fs::read(f.root.join(path)).unwrap(), bytes);
        } else {
            assert!(result.unwrap_err().message.contains("declined"));
            assert!(!f.root.join(path).exists());
        }
    }
}

#[test]
fn who_is_asked_follows_the_saved_access_and_the_connection() {
    let asks = |overrides: Value| chosen_approval_mode(&overrides).unwrap() == ApprovalMode::Ask;
    // ChatGPT asks until told otherwise, and the others only when told to.
    assert!(asks(json!({})));
    assert!(asks(json!({"runtime":"codex"})));
    assert!(!asks(json!({"runtime":"claude"})));
    assert!(!asks(json!({"runtime":"claude-code-api"})));
    assert!(asks(json!({"runtime":"claude","approvalMode":"ask"})));
    assert!(!asks(json!({"runtime":"codex","approvalMode":"auto"})));
    assert!(!asks(json!({"runtime":"local"})));
    assert!(!asks(
        json!({"runtime":"openai-api","approvalMode":"sandbox"})
    ));
    assert!(asks(json!({"runtime":"openai-api","approvalMode":"ask"})));
    // It has no reviewer, so a choice of one made on another connection asks.
    assert!(asks(json!({"runtime":"local","approvalMode":"auto"})));
}

#[tokio::test]
async fn a_queued_message_asks_about_a_direct_edit() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("queued", "claude", "ask", "direct");
    f.sent_as(TurnOrigin::of(false, true));
    let call = f.edit("one", "Changed\n");
    let (id, _) = f.asked(1).await.remove(0);
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
    assert!(f.answer(&id, "accept"));
    let (success, text) = finished(call).await;
    assert!(success, "{text}");
    assert_eq!(f.notes(), "Changed\n");
}

#[tokio::test]
async fn an_edit_with_no_review_copy_to_go_to_is_refused_and_never_asked_about() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("uncopied", "claude", "ask", "direct");
    f.set_access("fileMode", "review");
    let prepared = crate::workbench::research::prepare_turn(&f.store, &f.session).unwrap();
    let binding = f.store.active_binding(&f.session).unwrap().unwrap();
    f.store
        .attach_turn_snapshots(
            &binding.id,
            "file-change-submission-uncopied",
            &prepared.config_snapshot_id,
            &prepared.context_snapshot_id,
        )
        .unwrap();
    let (success, text) = finished(f.edit("one", "Changed\n")).await;
    assert!(!success && text.contains("review copy"), "{text}");
    assert!(f.pending().is_empty());
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
}

#[tokio::test]
async fn a_change_of_access_counts_for_the_next_edit() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("switched", "codex", "ask", "direct");
    let waiting = f.edit("one", "First\n");
    f.asked(1).await;
    f.set_access("approvalMode", "sandbox");
    let (success, text) = finished(waiting).await;
    assert!(!success && text.contains("access changed"), "{text}");
    // Work freely asks nothing, in the same response.
    let (success, text) = finished(f.edit("two", "Second\n")).await;
    assert!(success, "{text}");
    assert_eq!(f.notes(), "Second\n");
    f.set_access("approvalMode", "ask");
    let waiting = f.edit("three", "Third\n");
    let (id, _) = f.asked(1).await.remove(0);
    assert!(f.answer(&id, "decline"));
    assert!(!finished(waiting).await.0);
    assert_eq!(f.notes(), "Second\n");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn many_calls_at_once_never_raise_more_than_the_limit() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("many", "codex", "ask", "direct");
    let calls: Vec<_> = (0..30)
        .map(|n| {
            f.call(
                &format!("n{n}"),
                "project_create",
                json!({"path":format!("n{n}.md"),"content":"x"}),
            )
        })
        .collect();
    for _ in 0..1000 {
        if calls.iter().filter(|call| call.is_finished()).count() == 30 - MAX_WAITING {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(f.pending().len(), MAX_WAITING);
    host_requests::withdraw_turn(&f.thread, "turn");
    let mut full = 0;
    for call in calls {
        let (success, text) = finished(call).await;
        assert!(!success);
        full += usize::from(text.contains("already waiting"));
    }
    assert_eq!(full, 30 - MAX_WAITING);
}

#[tokio::test]
async fn a_call_its_provider_gave_up_on_can_no_longer_be_allowed() {
    let _turns = exclusive_turn_state().await;
    let f = conversation("given-up", "codex", "ask", "direct");
    let (one, two) = (
        f.edit("one", "One\n"),
        f.call(
            "two",
            "project_create",
            json!({"path":"two.md","content":"Two"}),
        ),
    );
    let asked = f.asked(2).await;
    calls::give_up(&f.thread, "someone else's call");
    calls::give_up(&f.thread, "one");
    let (success, text) = finished(one).await;
    assert!(!success && text.contains("Nothing was written"), "{text}");
    let left = f.asked(1).await.remove(0).0;
    for (id, _) in &asked {
        assert_eq!(f.answer(id, "accept"), *id == left);
    }
    let (success, text) = finished(two).await;
    assert!(success, "{text}");
    assert_eq!(f.notes(), "One\nTwo\nThree\n");
    // Given up before its card was shown, as a slow download can be.
    let context = Context {
        session: f.session.clone(),
        binding: f.store.active_binding(&f.session).unwrap().unwrap().id,
        thread: f.thread.clone(),
        turn: "turn".into(),
        receipt: "late".into(),
        tool: "project_create".into(),
        access: f.access(),
        second: false,
    };
    let call = Call::begin(&f.thread, "late");
    calls::give_up_all(&f.thread);
    let change = Change::Text {
        tool: "project_create".into(),
        args: json!({"path":"late.md","content":"Late"}),
    };
    let shown = f.events.events.lock().unwrap().len();
    let refused = write(&context, &call, change, f.events.as_ref())
        .await
        .unwrap_err();
    assert!(refused.message.contains("Nothing was written"));
    assert_eq!(f.events.events.lock().unwrap().len(), shown);
    assert!(!f.root.join("late.md").exists());
}
