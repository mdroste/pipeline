//! Interactive Edit turns acquire a review copy without creating another chat.
//! The turn permit and project lock cover preparation. Existing manual copies
//! and automation scopes are never redirected. Acceptance/undo remain in tasks.
//! A settled copy is reclaimed here, when the next turn moves off it, rather
//! than at acceptance: until then the conversation can undo back onto it.
use super::super::store;
use super::*;

pub(crate) fn prepare(store: &Store, session_id: &str) -> WorkbenchResult<()> {
    if crate::workbench::discovery::is_role(store, session_id)? {
        return Ok(());
    }
    let snapshot = store.session_snapshot(session_id)?;
    // Settings are the project's; files are those of the folder it works in.
    let project = snapshot.workspace.as_ref().map(|w| w.id.clone());
    let Some(workspace) = snapshot
        .working_folder()
        .filter(|w| w.root.is_some())
        .cloned()
    else {
        return Ok(());
    };
    let mut session = snapshot.session;
    let mut mode = "inspect".to_owned();
    let mut file_mode = "review".to_owned();
    for values in [
        research::load_config(store, None)?.body,
        research::load_config(store, project.as_deref())?.body,
        session.overrides.clone(),
    ] {
        if let Some(value) = values["mode"].as_str() {
            mode = value.into();
        }
        if let Some(value) = values["fileMode"].as_str() {
            file_mode = value.into();
        }
    }
    let automatic = session.overrides["automaticWorkingCopy"].as_bool() == Some(true);
    let existing = session.overrides["projectCheckpointId"]
        .as_str()
        .map(str::to_owned);
    if existing.is_some() && !automatic {
        return Ok(());
    }
    // With no copy to keep or make there is only housekeeping, so a turn never
    // waits on, or fails over, a background scan holding the project lock.
    let needs_copy = mode == "edit" && file_mode == "review";
    if existing.is_none() && !needs_copy {
        if let Ok(_guard) = lock(store, &workspace.id) {
            close_settled_conversation_tasks(store, &workspace.id);
        }
        return Ok(());
    }
    let _guard = lock_waiting(store, &workspace.id)?;
    close_settled_conversation_tasks(store, &workspace.id);
    let mut replaced = None;
    if let Some(cp) = existing {
        let checkpoint: Checkpoint = decode(&record(store, &workspace.id, &cp, "checkpoint")?)?;
        if ["isolated", "review"].contains(&checkpoint.state.as_str()) {
            session_task_root(store, &workspace.id, &cp)?;
            // The assistant must not find a file an unfinished save set aside
            // missing from its copy.
            tasks::recover_saves(store, &workspace.id, &cp)?;
            if file_mode == "direct" {
                return Err(WorkbenchError::conflict("Accept or discard this conversation's changes in Review edits before switching to direct edits."));
            }
            return Ok(());
        }
        session
            .overrides
            .as_object_mut()
            .ok_or_else(|| WorkbenchError::invalid("Invalid conversation settings"))?
            .remove("projectCheckpointId");
        session
            .overrides
            .as_object_mut()
            .unwrap()
            .remove("automaticWorkingCopy");
        replaced = Some(cp);
    }
    let mut created = None;
    if needs_copy {
        let source = store.registered_root(&workspace)?;
        let settings: ProjectHomeSettings = decode(&home_record(store, &workspace.id)?)?;
        let inventory = capture_inventory_at(&source, &settings.ignored_paths)?;
        if !inventory.complete {
            return Err(WorkbenchError::invalid("This project is too large or contains files that cannot be copied safely. Select files in Review edits, exclude large data folders in Project settings, or choose Direct edits under File changes in Assistant settings. Each copied file must fit within 32 MB and the copy within 256 MB."));
        }
        let task = tasks::create_conversation_task(
            store,
            &workspace.id,
            format!("Conversation: {}", session.title),
        )?;
        let cp = match tasks::checkpoint(
            store,
            &workspace.id,
            &task.id,
            inventory.files.into_iter().map(|f| f.path).collect(),
            "copy",
        ) {
            Ok(cp) => cp,
            Err(error) => {
                // Without a copy the task is empty; a retry makes a new one.
                let _ =
                    tasks::update_task(store, &workspace.id, &task.id, task.revision, "rejected");
                return Err(error);
            }
        };
        session.overrides["projectCheckpointId"] = json!(cp.id);
        session.overrides["automaticWorkingCopy"] = json!(true);
        created = Some(cp.id);
    }
    let bind = || -> WorkbenchResult<()> {
        if session.overrides != store.session_snapshot(session_id)?.session.overrides {
            store.update_session(super::super::store::UpdateSessionRequest {
                session_id: session.id.clone(),
                expected_revision: session.revision,
                operation_id: id("conversation-copy")?,
                overrides: Some(session.overrides.clone()),
                title: None,
                draft: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })?;
        }
        Ok(())
    };
    if let Err(error) = bind() {
        if let Some(cp) = created {
            // No conversation refers to the new copy: reject it, which also
            // closes its task, and take its folder back.
            if tasks::reject(store, &workspace.id, &cp).is_ok() {
                let _ = tasks::reclaim_replaced_copy(store, &workspace.id, &cp);
            }
        }
        return Err(error);
    }
    if let Some(cp) = replaced {
        // Only disk space is at stake, so a copy that can't go yet never stops
        // the turn. It stays where the researcher can still find it.
        let _ = tasks::reclaim_replaced_copy(store, &workspace.id, &cp);
    }
    Ok(())
}

/// Moves a conversation to another of its project's folders. `None` is the main
/// one. Unreviewed changes stay with the folder they were made in, so they are
/// settled first; a copy with none is given back.
pub(crate) fn work_in(
    store: &Store,
    session_id: &str,
    folder_id: Option<&str>,
) -> WorkbenchResult<store::SessionSnapshot> {
    let snapshot = store.session_snapshot(session_id)?;
    let project = snapshot
        .workspace
        .as_ref()
        .ok_or_else(|| WorkbenchError::invalid("Move this conversation to a project first"))?;
    let folder = store
        .project_folders(&project.id)?
        .into_iter()
        .find(|folder| folder_id.map_or(folder.main, |id| folder.id == id))
        .ok_or_else(|| WorkbenchError::invalid("This folder is not in the project"))?;
    if folder.root.is_none() {
        return Err(WorkbenchError::invalid(
            "Choose where this folder is on this computer first",
        ));
    }
    let current = snapshot.working_folder().cloned();
    if current.as_ref().is_some_and(|w| w.id == folder.id) {
        return Ok(snapshot);
    }
    let mut session = snapshot.session;
    let copy = session.overrides["projectCheckpointId"]
        .as_str()
        .map(str::to_owned);
    if let (Some(copy), Some(current)) = (&copy, &current) {
        if session.overrides["automaticWorkingCopy"].as_bool() != Some(true) {
            return Err(WorkbenchError::invalid(
                "This conversation works on one edit and stays in its folder. Start a new conversation to work in another folder.",
            ));
        }
        settle_unchanged_copy(store, &current.id, copy)?;
    }
    let overrides = session
        .overrides
        .as_object_mut()
        .ok_or_else(|| WorkbenchError::invalid("Invalid conversation settings"))?;
    for key in [
        "projectCheckpointId",
        "automaticWorkingCopy",
        store::SESSION_FOLDER,
    ] {
        overrides.remove(key);
    }
    if !folder.main {
        overrides.insert(store::SESSION_FOLDER.into(), json!(folder.id));
    }
    store.update_session(store::UpdateSessionRequest {
        session_id: session.id.clone(),
        expected_revision: session.revision,
        operation_id: id("conversation-folder")?,
        overrides: Some(session.overrides.clone()),
        title: None,
        draft: None,
        archived: None,
        preset_id: None,
        paper_id: None,
        clear_paper: None,
    })?;
    if let (Some(copy), Some(current)) = (copy, current) {
        // Only disk space is at stake now.
        let _ = tasks::reclaim_replaced_copy(store, &current.id, &copy);
    }
    store.session_snapshot(session_id)
}

/// Closes an automatic copy nobody has changed, or refuses.
pub(super) fn settle_unchanged_copy(store: &Store, ws: &str, copy: &str) -> WorkbenchResult<()> {
    let saved: Checkpoint = decode(&record(store, ws, copy, "checkpoint")?)?;
    if !["isolated", "review"].contains(&saved.state.as_str()) {
        return Ok(());
    }
    {
        let _guard = lock_waiting(store, ws)?;
        let captured: Checkpoint = decode(&tasks::capture_changes(store, ws, copy)?)?;
        let hashes = |files: &BTreeMap<String, FileEntry>| {
            files
                .iter()
                .map(|(path, file)| (path.clone(), file.hash.clone()))
                .collect::<Vec<_>>()
        };
        if hashes(&captured.base) != hashes(&captured.proposed) {
            return Err(WorkbenchError::conflict(
                "Accept or discard this conversation's changes before it works in another folder.",
            ));
        }
    }
    tasks::reject(store, ws, copy).map(|_| ())
}

/// Close automatic tasks whose edit settled or whose copy failed. Older tasks
/// lack the automatic flag. Only a conversation still bound to its automatic
/// copy proves ownership in that case. A manual task can have any title.
/// Runs under the project lock, so no copy is being created meanwhile.
fn close_settled_conversation_tasks(store: &Store, ws: &str) {
    let _ = (|| -> WorkbenchResult<()> {
        let stale: Vec<String> = {
            let conn = store.connection()?;
            let mut statement = conn.prepare(
                "SELECT t.id FROM project_records t
                 WHERE t.workspace_id=?1 AND t.kind='task' AND json_extract(t.body_json,'$.status')='open'
                   AND (json_extract(t.body_json,'$.automatic')=1 OR (
                       json_type(t.body_json,'$.automatic') IS NULL AND t.id IN (
                           SELECT json_extract(c.body_json,'$.taskId') FROM sessions s
                           JOIN project_records c ON c.workspace_id=?1
                             AND c.id=json_extract(s.overrides_json,'$.projectCheckpointId')
                           WHERE s.workspace_id=(SELECT COALESCE(parent_id,id) FROM workspaces WHERE id=?1) AND c.kind='checkpoint'
                             AND json_extract(s.overrides_json,'$.automaticWorkingCopy')=1
                       )
                   ))
                   AND NOT EXISTS (
                       SELECT 1 FROM project_records c WHERE c.workspace_id=?1 AND c.kind='checkpoint'
                         AND json_extract(c.body_json,'$.taskId')=t.id
                         AND json_extract(c.body_json,'$.state') IN ('isolated','review')
                   )"
            ).map_err(err)?;
            let ids = statement
                .query_map([ws], |row| row.get(0))
                .map_err(err)?
                .collect::<Result<_, _>>()
                .map_err(err)?;
            ids
        };
        for task_id in stale {
            let accepted = records_with_values(store, ws, "checkpoint", "$.taskId", &[&task_id])?
                .iter()
                .any(|c| {
                    ["accepted", "partially_accepted"]
                        .contains(&c.body["state"].as_str().unwrap_or(""))
                });
            let task = record(store, ws, &task_id, "task")?;
            let status = if accepted { "completed" } else { "rejected" };
            let _ = tasks::update_task(store, ws, &task_id, task.revision, status);
        }
        Ok(())
    })();
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use super::*;
    fn session(f: &Fixture, mode: &str) -> String {
        let session = f
            .store
            .create_session(crate::workbench::store::CreateSessionRequest {
                workspace_id: Some(f.ws.clone()),
                title: "Paper chat".into(),
                operation_id: id("session").unwrap(),
            })
            .unwrap()
            .record;
        f.store
            .update_session(crate::workbench::store::UpdateSessionRequest {
                session_id: session.id.clone(),
                expected_revision: session.revision,
                operation_id: id("edit").unwrap(),
                overrides: Some(json!({"mode":mode,"runtime":"openai-api","model":"fixture"})),
                draft: Some("Keep my draft".into()),
                title: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        session.id
    }
    #[test]
    fn ordinary_chat_reuses_copy_and_acceptance_and_undo_preserve_originals() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        prepare(&f.store, &session).unwrap();
        let snapshot = f.store.session_snapshot(&session).unwrap();
        assert_eq!(snapshot.session.draft, "Keep my draft");
        assert_eq!(snapshot.session.overrides["model"], "fixture");
        let cp = snapshot.session.overrides["projectCheckpointId"]
            .as_str()
            .unwrap();
        let root = f.store.runtime_root(&session).unwrap();
        fs::write(root.join("paper.md"), "revised").unwrap();
        fs::write(root.join("new.md"), "new").unwrap();
        let file = preview_conversation_file(&f.store, &session, "paper.md").unwrap();
        save_conversation_file(
            &f.store,
            ConversationFileSave {
                session_id: session.clone(),
                path: file.path,
                scope_root: file.scope_root.unwrap(),
                expected_hash: file.hash,
                content: "researcher revision".into(),
            },
        )
        .unwrap();
        prepare(&f.store, &session).unwrap();
        assert_eq!(f.store.runtime_root(&session).unwrap(), root);
        assistant_files::capture_session(&f.store, &session).unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
        let captured = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            cp,
            vec!["paper.md".into(), "new.md".into()],
            captured.revision,
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "researcher revision"
        );
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
        assert!(!f.root.join("new.md").exists());
    }
    #[test]
    fn inspect_stays_in_project_and_accepted_copy_is_replaced_next_turn() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let inspect = session(&f, "inspect");
        prepare(&f.store, &inspect).unwrap();
        assert_eq!(
            f.store.runtime_root(&inspect).unwrap(),
            f.root.canonicalize().unwrap()
        );
        let edit = session(&f, "edit");
        prepare(&f.store, &edit).unwrap();
        let root = f.store.runtime_root(&edit).unwrap();
        let cp = f.store.session_snapshot(&edit).unwrap().session.overrides["projectCheckpointId"]
            .as_str()
            .unwrap()
            .to_owned();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        prepare(&f.store, &edit).unwrap();
        assert_ne!(f.store.runtime_root(&edit).unwrap(), root);
    }
    fn working_copy(f: &Fixture, session: &str) -> (String, PathBuf) {
        prepare(&f.store, session).unwrap();
        let cp = f.store.session_snapshot(session).unwrap().session.overrides
            ["projectCheckpointId"]
            .as_str()
            .unwrap()
            .to_owned();
        (cp, f.store.runtime_root(session).unwrap())
    }
    #[test]
    fn the_next_turn_removes_a_settled_copy_and_undo_still_works() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        assert!(root.exists(), "kept until the conversation moves on");
        let (next, next_root) = working_copy(&f, &session);
        assert_ne!(next, cp);
        assert!(!root.exists());
        assert!(next_root.exists());
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
        // With no folder left, Undo finishes the edit instead of reopening it.
        let undone = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        assert_eq!(undone.body["state"], "undone");
        assert!(session_task_root(&f.store, &f.ws, &cp).is_err());
        assert!(tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            undone.revision
        )
        .is_err());
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "original"
        );
    }
    #[test]
    fn a_reviewable_edit_whose_copy_vanished_says_so_plainly() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        fs::remove_dir_all(&root).unwrap();
        let error = session_task_root(&f.store, &f.ws, &cp).unwrap_err();
        assert!(error.message.contains("Task copy is missing"), "{error:?}");
    }
    #[test]
    fn a_copy_from_an_earlier_build_still_settles_with_a_generated_file_in_it() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        // Earlier builds copied Pipeline's generated inputs with everything else.
        let generated = ".pipeline-workbench/generated/a/plot.py";
        let saved = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let mut body: Checkpoint = decode(&saved).unwrap();
        let entry = body.base["paper.md"].clone();
        body.base.insert(generated.to_string(), entry);
        put(&f.store, &f.ws, &cp, "checkpoint", saved.revision, &body).unwrap();

        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        // Selecting every change must not reach a file nothing can read.
        tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        let settled: Checkpoint =
            decode(&record(&f.store, &f.ws, &cp, "checkpoint").unwrap()).unwrap();
        assert_eq!(settled.state, "accepted");
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "revised"
        );
    }

    #[test]
    fn files_in_build_and_cache_folders_keep_their_copy() {
        for unseen in [
            "output/target/estimates.csv",
            "table1.out",
            ".cache/results.bin",
            "node_modules/x/y.js",
        ] {
            let f = fixture();
            fs::write(f.root.join("paper.md"), "original").unwrap();
            let session = session(&f, "edit");
            let (cp, root) = working_copy(&f, &session);
            let file = root.join(unseen);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(&file, "work the review never showed").unwrap();
            fs::write(root.join("paper.md"), "revised").unwrap();
            assistant_files::capture_session(&f.store, &session).unwrap();
            let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
            let body: Checkpoint = decode(&captured).unwrap();
            assert!(!body.proposed.contains_key(unseen), "the review skips it");
            tasks::apply(
                &f.store,
                &f.ws,
                &cp,
                vec!["paper.md".into()],
                captured.revision,
            )
            .unwrap();
            let (next, _) = working_copy(&f, &session);
            assert_ne!(next, cp);
            assert_eq!(
                fs::read_to_string(&file).unwrap(),
                "work the review never showed",
                "{unseen}"
            );
        }
    }
    #[test]
    fn a_discarded_copy_goes_but_undo_can_return_before_the_next_turn() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        // Undo reopened the edit, so its copy is still the conversation's.
        assert_eq!(working_copy(&f, &session), (cp.clone(), root.clone()));
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &session);
        assert!(!root.exists());
    }
    #[test]
    fn unaccepted_edits_keep_their_copy() {
        let f = fixture();
        fs::write(f.root.join("a.md"), "a").unwrap();
        fs::write(f.root.join("b.md"), "b").unwrap();
        // Part of the edit was never accepted.
        let partial = session(&f, "edit");
        let (cp, root) = working_copy(&f, &partial);
        fs::write(root.join("a.md"), "a2").unwrap();
        fs::write(root.join("b.md"), "b2").unwrap();
        assistant_files::capture_session(&f.store, &partial).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        tasks::apply(&f.store, &f.ws, &cp, vec!["a.md".into()], captured.revision).unwrap();
        working_copy(&f, &partial);
        assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "b2");
        // Nobody has reviewed what changed after the last capture.
        let unreviewed = session(&f, "edit");
        let (cp, root) = working_copy(&f, &unreviewed);
        assistant_files::capture_session(&f.store, &unreviewed).unwrap();
        fs::write(root.join("b.md"), "written after review").unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &unreviewed);
        assert_eq!(
            fs::read_to_string(root.join("b.md")).unwrap(),
            "written after review"
        );
        let never_captured = session(&f, "edit");
        let (cp, root) = working_copy(&f, &never_captured);
        fs::write(root.join("new.md"), "never reviewed").unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &never_captured);
        assert!(root.join("new.md").exists());
    }
    #[test]
    fn a_copy_another_conversation_is_bound_to_stays() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let first = session(&f, "edit");
        let (cp, root) = working_copy(&f, &first);
        let other = session(&f, "edit");
        let current = f.store.session_snapshot(&other).unwrap().session;
        f.store
            .update_session(crate::workbench::store::UpdateSessionRequest {
                session_id: other,
                expected_revision: current.revision,
                operation_id: id("bind").unwrap(),
                overrides: Some(json!({"mode":"edit","projectCheckpointId":cp})),
                title: None,
                draft: None,
                archived: None,
                preset_id: None,
                paper_id: None,
                clear_paper: None,
            })
            .unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        working_copy(&f, &first);
        assert!(root.exists());
    }
    fn open_tasks(f: &Fixture) -> Vec<String> {
        let mut open: Vec<String> = records(&f.store, &f.ws, "task")
            .unwrap()
            .into_iter()
            .filter(|t| t.body["status"] == "open")
            .map(|t| t.body["objective"].as_str().unwrap().to_owned())
            .collect();
        open.sort();
        open
    }
    fn task_status(f: &Fixture, cp: &str) -> String {
        let checkpoint = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
        let task = checkpoint.body["taskId"].as_str().unwrap();
        record(&f.store, &f.ws, task, "task").unwrap().body["status"]
            .as_str()
            .unwrap()
            .to_owned()
    }
    #[test]
    fn a_conversation_task_follows_its_edit_and_leaves_the_researchers_tasks_alone() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let mine = tasks::create_task(&f.store, &f.ws, "Draft intro".into(), None, vec![], vec![])
            .unwrap();
        let manual =
            tasks::checkpoint(&f.store, &f.ws, &mine.id, vec!["paper.md".into()], "copy").unwrap();
        tasks::reject(&f.store, &f.ws, &manual.id).unwrap();
        let session = session(&f, "edit");
        let (cp, root) = working_copy(&f, &session);
        assert_eq!(open_tasks(&f), ["Conversation: Paper chat", "Draft intro"]);
        fs::write(root.join("paper.md"), "revised").unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        let captured = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let app = tasks::apply(
            &f.store,
            &f.ws,
            &cp,
            vec!["paper.md".into()],
            captured.revision,
        )
        .unwrap();
        assert_eq!(task_status(&f, &cp), "completed");
        // Undo while the copy is still there reopens the edit, and its task.
        tasks::undo(&f.store, &f.ws, &app.id).unwrap();
        assert_eq!(task_status(&f, &cp), "open");
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        assert_eq!(task_status(&f, &cp), "rejected");
        assert_eq!(open_tasks(&f), ["Draft intro"]);
        // The next turn's copy has its own task; the settled one stays closed.
        let (next, _) = working_copy(&f, &session);
        assert_ne!(next, cp);
        assert_eq!(open_tasks(&f), ["Conversation: Paper chat", "Draft intro"]);
    }
    #[test]
    fn only_confirmed_conversation_tasks_are_closed_on_send() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        // A legacy edit still belongs to the session, but its task predates
        // the automatic flag and won't be settled by reject().
        let (cp, _) = working_copy(&f, &session(&f, "edit"));
        let checkpoint = record(&f.store, &f.ws, &cp, "checkpoint").unwrap();
        let task_id = checkpoint.body["taskId"].as_str().unwrap();
        let mut legacy = record(&f.store, &f.ws, task_id, "task").unwrap();
        legacy.body.as_object_mut().unwrap().remove("automatic");
        put(
            &f.store,
            &f.ws,
            task_id,
            "task",
            legacy.revision,
            &legacy.body,
        )
        .unwrap();
        tasks::reject(&f.store, &f.ws, &cp).unwrap();
        let orphan =
            tasks::create_conversation_task(&f.store, &f.ws, "Conversation: Old chat".into())
                .unwrap();
        let title = "Conversation: discuss robustness with coauthor";
        tasks::create_task(&f.store, &f.ws, title.into(), None, vec![], vec![]).unwrap();
        assert_eq!(open_tasks(&f).len(), 3);
        prepare(&f.store, &session(&f, "inspect")).unwrap();
        assert_eq!(open_tasks(&f), [title]);
        assert_eq!(task_status(&f, &cp), "rejected");
        assert_eq!(
            record(&f.store, &f.ws, &orphan.id, "task").unwrap().body["status"],
            "rejected"
        );
    }
    #[test]
    fn a_turn_waits_briefly_for_a_scan_and_needs_no_lock_without_a_copy() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let held = lock(&f.store, &f.ws).unwrap();
        // An inspect turn has no copy to make, so a running scan cannot stop it.
        prepare(&f.store, &session(&f, "inspect")).unwrap();
        // An edit turn waits for the scan to finish instead of failing.
        let edit = session(&f, "edit");
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(300));
            drop(held);
        });
        prepare(&f.store, &edit).unwrap();
        release.join().unwrap();
        assert!(
            f.store.session_snapshot(&edit).unwrap().session.overrides["projectCheckpointId"]
                .is_string()
        );
    }
    #[test]
    fn a_copy_that_cannot_be_made_leaves_no_open_task() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        // The folder for private copies cannot be created, so the copy fails
        // after its task exists.
        fs::write(f.store.root_path().join("project-copies"), "").unwrap();
        let session = session(&f, "edit");
        for _ in 0..2 {
            assert!(prepare(&f.store, &session).is_err());
        }
        assert!(open_tasks(&f).is_empty());
        assert_eq!(records(&f.store, &f.ws, "task").unwrap().len(), 2);
        assert!(records(&f.store, &f.ws, "checkpoint").unwrap().is_empty());
    }
    #[test]
    fn oversized_input_fails_without_binding_a_partial_copy() {
        let f = fixture();
        let file = fs::File::create(f.root.join("data.bin")).unwrap();
        file.set_len(MAX_FILE + 1).unwrap();
        let session = session(&f, "edit");
        assert!(prepare(&f.store, &session).is_err());
        assert!(f
            .store
            .session_snapshot(&session)
            .unwrap()
            .session
            .overrides["projectCheckpointId"]
            .is_null());
        assert!(records(&f.store, &f.ws, "checkpoint").unwrap().is_empty());
    }

    #[test]
    fn concurrent_project_edits_are_never_overwritten() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        prepare(&f.store, &session).unwrap();
        let snapshot = f.store.session_snapshot(&session).unwrap();
        let cp = snapshot.session.overrides["projectCheckpointId"]
            .as_str()
            .unwrap();
        fs::write(
            f.store.runtime_root(&session).unwrap().join("paper.md"),
            "assistant",
        )
        .unwrap();
        assistant_files::capture_session(&f.store, &session).unwrap();
        fs::write(f.root.join("paper.md"), "researcher").unwrap();
        let record = record(&f.store, &f.ws, cp, "checkpoint").unwrap();
        assert!(tasks::apply(
            &f.store,
            &f.ws,
            cp,
            vec!["paper.md".into()],
            record.revision
        )
        .is_err());
        assert_eq!(
            fs::read_to_string(f.root.join("paper.md")).unwrap(),
            "researcher"
        );
    }

    #[test]
    fn direct_edits_and_manually_scoped_copies_are_preserved() {
        let f = fixture();
        fs::write(f.root.join("paper.md"), "original").unwrap();
        let session = session(&f, "edit");
        let set = |overrides| {
            let current = f.store.session_snapshot(&session).unwrap().session;
            f.store
                .update_session(crate::workbench::store::UpdateSessionRequest {
                    session_id: session.clone(),
                    expected_revision: current.revision,
                    operation_id: id("settings").unwrap(),
                    overrides: Some(overrides),
                    title: None,
                    draft: None,
                    archived: None,
                    preset_id: None,
                    paper_id: None,
                    clear_paper: None,
                })
                .unwrap();
        };
        set(json!({"mode":"edit","fileMode":"direct"}));
        prepare(&f.store, &session).unwrap();
        assert_eq!(
            f.store.runtime_root(&session).unwrap(),
            f.root.canonicalize().unwrap()
        );
        let cp = copy(&f, &["paper.md"]);
        set(json!({"mode":"edit","projectCheckpointId":cp.id}));
        prepare(&f.store, &session).unwrap();
        assert_eq!(
            f.store
                .session_snapshot(&session)
                .unwrap()
                .session
                .overrides["projectCheckpointId"],
            cp.id
        );
        assert_eq!(records(&f.store, &f.ws, "checkpoint").unwrap().len(), 1);
    }
}
