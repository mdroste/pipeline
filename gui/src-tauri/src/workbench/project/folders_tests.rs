//! Conversations, edits and the map across a project's folders.
use super::super::store::{self, AddFolderRequest, CreateSessionRequest, UpdateSessionRequest};
use super::test_support::*;
use super::*;
use std::fs;
use std::path::Path;
use std::time::Instant;

struct Two {
    f: Fixture,
    code: PathBuf,
    folder: String,
}
fn two() -> Two {
    let f = fixture();
    let code = f._temp.path().join("code");
    fs::create_dir(&code).unwrap();
    fs::write(f.root.join("paper.md"), "The paper").unwrap();
    fs::write(code.join("main.do"), "use data").unwrap();
    let folder = f
        .store
        .add_project_folder(AddFolderRequest {
            workspace_id: f.ws.clone(),
            root: code.to_string_lossy().into_owned(),
            name: Some("Code".into()),
            operation_id: "folder".into(),
        })
        .unwrap()
        .id;
    Two { f, code, folder }
}
fn chat(t: &Two, mode: &str) -> String {
    let store = &t.f.store;
    let session = store
        .create_session(CreateSessionRequest {
            workspace_id: Some(t.f.ws.clone()),
            title: "Chat".into(),
            operation_id: id("session").unwrap(),
        })
        .unwrap()
        .record;
    store
        .update_session(UpdateSessionRequest {
            overrides: Some(json!({"mode":mode,"runtime":"openai-api","model":"fixture"})),
            ..UpdateSessionRequest::at(session.id.clone(), session.revision, id("mode").unwrap())
        })
        .unwrap();
    session.id
}
fn call(t: &Two, session: &str, tool: &str, input: Value) -> WorkbenchResult<Value> {
    assistant_files::call(&t.f.store, session, tool, &input, &id("call").unwrap())
}

#[test]
fn a_conversation_reads_every_folder_and_changes_only_its_own() {
    let t = two();
    let session = chat(&t, "edit");
    conversation_copy::prepare(&t.f.store, &session).unwrap();
    let listed = call(&t, &session, "project_files", json!({})).unwrap();
    assert_eq!(listed["files"][0]["path"], "paper.md");
    assert_eq!(listed["otherFolders"], json!(["@Code"]));
    let listed = call(&t, &session, "project_files", json!({"folder":"@code"})).unwrap();
    assert_eq!(listed["files"][0]["path"], "@Code/main.do");
    assert!(call(&t, &session, "project_files", json!({"folder":"@Data"})).is_err());
    let read = call(
        &t,
        &session,
        "project_read",
        json!({"path":"@Code/main.do"}),
    )
    .unwrap();
    assert_eq!(
        (read["text"].as_str(), read["path"].as_str()),
        (Some("use data"), Some("@Code/main.do"))
    );
    assert!(call(
        &t,
        &session,
        "project_read",
        json!({"path":"@Code/../../store/research.sqlite3"})
    )
    .is_err());
    let change = json!({"path":"@Code/main.do","expectedHash":read["hash"],"content":"clobber"});
    let refused = call(&t, &session, "project_edit", change)
        .unwrap_err()
        .message;
    assert!(
        refused.contains("can read @Code but not change it"),
        "{refused}"
    );
    assert!(call(
        &t,
        &session,
        "project_create",
        json!({"path":"@Code/new.do","content":"x"})
    )
    .is_err());
    assert_eq!(
        fs::read_to_string(t.code.join("main.do")).unwrap(),
        "use data"
    );
    assert!(!t.f.root.join("@Code").exists());
}

#[test]
fn a_conversation_can_work_in_a_further_folder_and_its_edit_is_accepted_there() {
    let t = two();
    let store = &t.f.store;
    let session = chat(&t, "edit");
    conversation_copy::prepare(store, &session).unwrap();
    // The untouched copy of the main folder is given back.
    let moved = conversation_copy::work_in(store, &session, Some(&t.folder)).unwrap();
    assert_eq!(moved.folder.unwrap().id, t.folder);
    assert!(moved.session.overrides["projectCheckpointId"].is_null());
    conversation_copy::prepare(store, &session).unwrap();
    let copy = store.session_snapshot(&session).unwrap().session.overrides["projectCheckpointId"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        folders::of_edit(store, &t.f.ws, &copy).unwrap(),
        Some(t.folder.clone())
    );
    let read = call(&t, &session, "project_read", json!({"path":"main.do"})).unwrap();
    let edit = json!({"path":"main.do","expectedHash":read["hash"],"content":"use data, clear"});
    call(&t, &session, "project_edit", edit).unwrap();
    let other = call(
        &t,
        &session,
        "project_read",
        json!({"path":"@research/paper.md"}),
    )
    .unwrap();
    assert_eq!(other["text"], "The paper");
    assistant_files::capture_session(store, &session).unwrap();
    assert_eq!(
        fs::read_to_string(t.code.join("main.do")).unwrap(),
        "use data"
    );

    // Unreviewed work holds the conversation and the folder where they are.
    let held = conversation_copy::work_in(store, &session, None).unwrap_err();
    assert!(
        held.message.contains("Accept or discard"),
        "{}",
        held.message
    );
    store.connection().unwrap().execute("WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<500) INSERT INTO project_records(id,workspace_id,kind,revision,body_json,updated_at) SELECT 'newer-'||i,?1,'checkpoint',1,json_object('state','discarded'),'9999' FROM n",[&t.folder]).unwrap();
    assert!(store
        .remove_project_folder(store::FolderRequest {
            workspace_id: t.f.ws.clone(),
            folder_id: t.folder.clone(),
            operation_id: "race".into()
        })
        .unwrap_err()
        .message
        .contains("unfinished"));
    assert!(folders::ensure_settled(store, &t.folder)
        .unwrap_err()
        .message
        .contains("in this folder"));
    let states = folders::states(store, &t.f.ws).unwrap();
    assert_eq!(
        states.iter().map(|s| s.edits_to_review).collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(states[1].next_edit.as_deref(), Some(copy.as_str()));

    let revision = record(store, &t.folder, &copy, "checkpoint")
        .unwrap()
        .revision;
    mutate(
        store,
        serde_json::from_value(json!({
            "workspaceId":t.folder,"operationId":"accept","action":"apply",
            "checkpointId":copy,"expectedRevision":revision,"paths":["main.do"]
        }))
        .unwrap(),
    )
    .unwrap();
    assert_eq!(
        fs::read_to_string(t.code.join("main.do")).unwrap(),
        "use data, clear"
    );
    folders::ensure_settled(store, &t.folder).unwrap();
    let back = conversation_copy::work_in(store, &session, None).unwrap();
    assert!(back.folder.is_none());
}

#[test]
fn a_lock_protects_the_folder_it_is_set_in() {
    let t = two();
    agent_locks::set(&t.f.store, &t.folder, "main.do", true).unwrap();
    let session = chat(&t, "edit");
    conversation_copy::work_in(&t.f.store, &session, Some(&t.folder)).unwrap();
    conversation_copy::prepare(&t.f.store, &session).unwrap();
    let read = call(&t, &session, "project_read", json!({"path":"main.do"})).unwrap();
    let edit = json!({"path":"main.do","expectedHash":read["hash"],"content":"x"});
    assert!(call(&t, &session, "project_edit", edit).is_err());
}

#[test]
fn the_assistant_is_told_of_the_other_folders_only_when_there_are_some() {
    let t = two();
    let session = chat(&t, "inspect");
    let with = research::resolve_harness(&t.f.store, &session).unwrap();
    assert!(with.developer_instructions.contains("@Code at "));
    let code = crate::external_path::display_path(&t.code.canonicalize().unwrap());
    assert_eq!(with.readable_folders, std::slice::from_ref(&code));
    let config = with.codex_config();
    let grants = &config[format!("permissions.{}.filesystem", with.permission_profile)];
    assert_eq!(grants, &json!({code: "read"}));
    conversation_copy::work_in(&t.f.store, &session, Some(&t.folder)).unwrap();
    let there = research::resolve_harness(&t.f.store, &session).unwrap();
    assert!(there.developer_instructions.contains("@research at "));
    assert_ne!(there.fingerprint, with.fingerprint);
    t.f.store
        .remove_project_folder(store::FolderRequest {
            workspace_id: t.f.ws.clone(),
            folder_id: t.folder.clone(),
            operation_id: "remove".into(),
        })
        .unwrap();
    let alone = research::resolve_harness(&t.f.store, &session).unwrap();
    assert!(!alone.developer_instructions.contains("several folders"));
    assert!(alone
        .codex_config()
        .get("permissions.workbench-inspect.filesystem")
        .is_none());
}

fn map(t: &Two) -> map::ProjectMap {
    let prepared = map::prepare(&t.f.store, &t.f.ws).unwrap();
    prepared
        .read_map(Instant::now())
        .unwrap()
        .remember(&t.f.store)
        .map
}
fn paper(root: &Path) {
    fs::create_dir_all(root.join("tables")).unwrap();
    fs::write(root.join("main.tex"), "\\documentclass{article}\\begin{document}\n\\begin{table}\\caption{Main}\\label{tab:main}\\input{tables/effects}\\end{table}\n\\end{document}").unwrap();
    fs::write(
        root.join("tables/effects.tex"),
        "\\begin{tabular}{lc}Effect & 0.25 \\\\\\end{tabular}",
    )
    .unwrap();
}

#[test]
fn a_table_beside_the_paper_is_tied_to_the_script_in_the_code_folder() {
    let t = two();
    paper(&t.f.root);
    fs::create_dir(t.code.join("do")).unwrap();
    // Written straight into the paper's folder, as with a synced Overleaf copy.
    fs::write(
        t.code.join("do/tables.do"),
        "esttab using \"/Users/me/Overleaf/paper/tables/effects.tex\", replace",
    )
    .unwrap();
    let read = map(&t);
    let file = &read.exhibits[0].files[0];
    assert_eq!(
        (file.path.as_str(), file.exists),
        ("tables/effects.tex", true)
    );
    assert_eq!(file.producers.len(), 1, "{:?}", read.scripts);
    assert_eq!(
        (
            file.producers[0].script.as_str(),
            file.producers[0].matched.as_str()
        ),
        ("@Code/do/tables.do", "path")
    );
    assert!(read
        .scripts
        .iter()
        .any(|script| script.path == "@Code/main.do"));

    // Or written beside the code and copied over by hand.
    fs::create_dir(t.code.join("output")).unwrap();
    fs::write(t.code.join("output/effects.tex"), "copy").unwrap();
    fs::write(
        t.code.join("do/tables.do"),
        "esttab using \"output/effects.tex\", replace",
    )
    .unwrap();
    let file = map(&t).exhibits[0].files[0].clone();
    assert_eq!(
        (
            file.producers[0].script.as_str(),
            file.producers[0].matched.as_str()
        ),
        ("@Code/do/tables.do", "file_name")
    );
}

#[test]
fn the_paper_is_the_main_folders_when_it_has_one_and_else_another_folders() {
    let t = two();
    paper(&t.code);
    // The main folder's own draft wins over a likelier name elsewhere.
    fs::write(
        t.f.root.join("old-draft.tex"),
        "\\documentclass{article}\\begin{document}Text\\end{document}",
    )
    .unwrap();
    assert_eq!(map(&t).paper.unwrap().root, "old-draft.tex");
    fs::remove_file(t.f.root.join("old-draft.tex")).unwrap();
    let read = map(&t);
    assert_eq!(read.paper.unwrap().root, "@Code/main.tex");
    assert_eq!(read.exhibits[0].files[0].path, "@Code/tables/effects.tex");
    assert!(read.exhibits[0].files[0].exists);
}

#[test]
fn a_link_opens_a_file_in_any_of_the_projects_folders() {
    let t = two();
    let session = chat(&t, "inspect");
    let open = |path: &str| preview_conversation_file(&t.f.store, &session, path);
    let own = open("paper.md").unwrap();
    assert_eq!(own.path, "paper.md");
    let full = t.code.join("main.do").to_string_lossy().into_owned();
    for link in ["@Code/main.do", "@code/main.do", full.as_str()] {
        let file = open(link).unwrap();
        assert_eq!(file.text.as_deref(), Some("use data"), "{link}");
        // The pane finds its file again by the name it asked for.
        assert_eq!(file.path, link);
        assert!(!file.editable, "{link}");
        assert_eq!(
            read_conversation_file(&t.f.store, &session, link)
                .unwrap()
                .text
                .as_deref(),
            Some("use data")
        );
        // Saving and running stay with the conversation's own folder.
        assert!(conversation_file_bytes(&t.f.store, &session, link).is_err());
    }
    let outside = t.f._temp.path().join("secret.txt");
    fs::write(&outside, "private").unwrap();
    for link in [
        outside.to_str().unwrap(),
        "@Code/../secret.txt",
        "@Other/main.do",
        "@Code/.git/config",
    ] {
        assert!(open(link).is_err(), "{link}");
    }
    #[cfg(unix)]
    {
        let elsewhere = t.f._temp.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        fs::write(elsewhere.join("secret.txt"), "private").unwrap();
        std::os::unix::fs::symlink(&elsewhere, t.code.join("away")).unwrap();
        std::os::unix::fs::symlink(&outside, t.code.join("alias.txt")).unwrap();
        let full = t.code.join("away/secret.txt");
        for link in [
            "@Code/away/secret.txt",
            "@Code/alias.txt",
            full.to_str().unwrap(),
        ] {
            assert!(open(link).is_err(), "{link}");
            assert!(read_conversation_file(&t.f.store, &session, link).is_err());
            assert!(snapshot_conversation_file(&t.f.store, &session, link).is_err());
        }
    }
    // Working in Code, its own name in a link means the same folder.
    conversation_copy::work_in(&t.f.store, &session, Some(&t.folder)).unwrap();
    let file = open("@Code/main.do").unwrap();
    assert_eq!((file.path.as_str(), file.editable), ("main.do", true));
}

#[test]
fn linked_files_report_changes_under_the_name_they_were_opened_by() {
    let t = two();
    let session = chat(&t, "inspect");
    let stat = |paths: &[&str]| {
        let paths = paths.iter().map(|path| path.to_string()).collect();
        stat_conversation_files(conversation_file_locations(&t.f.store, &session, paths).unwrap())
    };
    let paths = [
        "",
        "paper.md",
        "@Code/main.do",
        "gone.md",
        "@Code/../paper.md",
    ];
    let before = stat(&paths);
    assert_eq!(
        before.iter().map(|s| s.path.as_str()).collect::<Vec<_>>(),
        paths
    );
    let opened = preview_conversation_file(&t.f.store, &session, "@Code/main.do").unwrap();
    assert_eq!(before[2].stamp, opened.stamp);
    assert!(before[3].stamp.is_none() && before[3].unavailable.is_none());
    assert!(before[4].unavailable.is_some());
    fs::write(t.code.join("main.do"), "use data, clear").unwrap();
    let after = stat(&paths);
    assert_eq!(after[1].stamp, before[1].stamp);
    assert_ne!(after[2].stamp, before[2].stamp);
}

#[test]
fn locks_of_the_working_folder_reach_commands_and_others_do_not() {
    let t = two();
    let session = chat(&t, "edit");
    conversation_copy::work_in(&t.f.store, &session, Some(&t.folder)).unwrap();
    conversation_copy::prepare(&t.f.store, &session).unwrap();
    let writes = || {
        research::resolve_harness(&t.f.store, &session)
            .unwrap()
            .capabilities
            .shell_write
    };
    assert!(writes());
    agent_locks::set(&t.f.store, &t.f.ws, "paper.md", true).unwrap();
    assert!(writes(), "a lock in the main folder is not one in Code");
    agent_locks::set(&t.f.store, &t.folder, "main.do", true).unwrap();
    assert!(!writes());
}

#[test]
fn a_review_copy_leaves_online_only_files_out_and_names_them() {
    let t = two();
    fs::write(t.f.root.join("raw.dta"), "data").unwrap();
    let session = chat(&t, "edit");
    inventory::ONLINE_ONLY_PATHS.set(Some(&["raw.dta"]));
    let prepared = conversation_copy::prepare(&t.f.store, &session);
    inventory::ONLINE_ONLY_PATHS.set(None);
    prepared.unwrap();
    let copies = records(&t.f.store, &t.f.ws, "checkpoint").unwrap();
    let copy: Checkpoint = decode(&copies[0]).unwrap();
    assert_eq!(copy.base.keys().collect::<Vec<_>>(), ["paper.md"]);
    let out: Vec<_> = copy
        .left_out
        .iter()
        .map(|out| (out.path.as_str(), out.reason.as_str()))
        .collect();
    assert_eq!(out, [("raw.dta", "online")]);
    // A file taken into the copy and moved online since stays as the copy has it.
    inventory::ONLINE_ONLY_PATHS.set(Some(&["paper.md", "raw.dta"]));
    let again = conversation_copy::prepare(&t.f.store, &session);
    inventory::ONLINE_ONLY_PATHS.set(None);
    again.unwrap();
    let copies = records(&t.f.store, &t.f.ws, "checkpoint").unwrap();
    let copy: Checkpoint = decode(&copies[0]).unwrap();
    assert_eq!(copy.base.keys().collect::<Vec<_>>(), ["paper.md"]);
}
