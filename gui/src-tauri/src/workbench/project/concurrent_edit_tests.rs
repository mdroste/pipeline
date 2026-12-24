//! Two conversations editing one project at the same time. Each conversation
//! runs its own response, so the file tools, not a lock between turns, keep
//! one conversation's edit from replacing a file the other changed since it
//! read it.
use super::test_support::*;
use super::*;

fn direct_edits(f: &Fixture, title: &str) -> String {
    let session = f
        .store
        .create_session(crate::workbench::store::CreateSessionRequest {
            workspace_id: Some(f.ws.clone()),
            title: title.into(),
            operation_id: format!("{title}-session"),
        })
        .unwrap()
        .record;
    f.store
        .update_session(crate::workbench::store::UpdateSessionRequest {
            session_id: session.id.clone(),
            expected_revision: session.revision,
            operation_id: format!("{title}-edit"),
            overrides: Some(
                json!({"mode":"edit","fileMode":"direct","runtime":"openai-api","model":"fixture"}),
            ),
            draft: None,
            title: None,
            archived: None,
            preset_id: None,
            paper_id: None,
            clear_paper: None,
        })
        .unwrap();
    session.id
}

fn tool(
    f: &Fixture,
    session: &str,
    name: &str,
    input: Value,
    operation: &str,
) -> WorkbenchResult<Value> {
    assistant_files::call(&f.store, session, name, &input, operation)
}

#[test]
fn an_edit_over_a_file_another_conversation_changed_since_it_was_read_is_refused() {
    let f = fixture();
    fs::write(f.root.join("paper.md"), "First draft").unwrap();
    let first = direct_edits(&f, "First");
    let second = direct_edits(&f, "Second");

    // Both conversations read the file while their responses run.
    let read = |session: &str| {
        tool(
            &f,
            session,
            "project_read",
            json!({"path":"paper.md"}),
            "read",
        )
        .unwrap()["hash"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let first_hash = read(&first);
    let second_hash = read(&second);
    assert_eq!(first_hash, second_hash);

    tool(
        &f,
        &first,
        "project_edit",
        json!({"path":"paper.md","expectedHash":first_hash,"content":"First's revision"}),
        "first-edit",
    )
    .unwrap();
    let refused = tool(
        &f,
        &second,
        "project_edit",
        json!({"path":"paper.md","expectedHash":second_hash,"content":"Second's revision"}),
        "second-edit",
    )
    .unwrap_err();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "First's revision",
        "{refused:?}"
    );

    // Reading again gives the second conversation the current file to edit.
    let fresh = read(&second);
    tool(
        &f,
        &second,
        "project_edit",
        json!({"path":"paper.md","expectedHash":fresh,"content":"Second's revision"}),
        "second-retry",
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(f.root.join("paper.md")).unwrap(),
        "Second's revision"
    );
}
