//! Accept, recover, and undo project changes through the application journal.

use super::{copies::task_root_path, Application, AppliedFile, Author, Checkpoint};
use crate::workbench::project::{
    blob, blob_read, decode, err, files, hash, id, lock, now, put, record, records::put_checked,
    records_with_values, root, FileEntry, ProjectRecord,
};
use crate::workbench::{
    research,
    store::{self, Store, WorkbenchError, WorkbenchResult},
};
use rusqlite::params;
use serde::Serialize;
use std::collections::BTreeSet;

/// `Application::direction` of whole files, and of changes accepted from within
/// one file. Both move the edit's base to what was accepted, so a finished one
/// leaves the rest of its edit open.
const ACCEPT_FILES: &str = "accept_files";
const ACCEPT_CHANGES: &str = "accept_changes";
/// Whole files accepted by an earlier version, which left the edit's base alone.
const ACCEPT_LEGACY: &str = "accept";

pub(super) fn ensure_no_application(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
) -> WorkbenchResult<()> {
    if application_blocks(store, ws, checkpoint_id, "")? {
        return Err(WorkbenchError::conflict("Part of this edit was accepted, or Pipeline stopped while accepting it. Open Assistant edits and choose Undo or Restore original files, then try again."));
    }
    Ok(())
}

/// Whether an acceptance other than `except` keeps the edit from being accepted
/// further: one that stopped partway, or one from an earlier version.
fn application_blocks(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    except: &str,
) -> WorkbenchResult<bool> {
    store.connection()?.query_row("SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND kind='application' AND id<>?4 AND json_extract(body_json,'$.checkpointId')=?2 AND json_extract(body_json,'$.state') <> 'rolled_back' AND NOT (json_extract(body_json,'$.direction') <> ?3 AND json_extract(body_json,'$.state')='applied'))",params![ws,checkpoint_id,ACCEPT_LEGACY,except],|r|r.get(0)).map_err(err)
}

/// What to do about an edit made in a folder that is no longer the project's:
/// one still waiting, and one with accepted files to put back.
pub(super) const WAITING: &str = "Choose the folder this edit was made in again in Project settings. The proposed files are also in the folder named under Working copy details.";
const ACCEPTED: &str = "In Changes, choose Verify the new folder before restoring files.";
pub(super) fn another_folder(recovery: &str) -> WorkbenchError {
    WorkbenchError {
        retryable: false,
        recovery: Some(recovery.into()),
        ..WorkbenchError::conflict("This edit belongs to another folder.")
    }
}

/// The project root for paths from saved edits and their journals, which earlier
/// builds could write in the generated folder. Those paths stay reachable so that
/// old edits can still be accepted, undone, and recovered. Capture gives a new
/// edit no path there, so this reaches nothing a model has written since.
pub(super) fn original(
    store: &Store,
    ws: &str,
    identity: &str,
    recovery: &str,
) -> WorkbenchResult<files::SafeRoot> {
    let p = root(store, ws)?;
    if !store.is_folder(ws, identity, &p)? {
        return Err(another_folder(recovery));
    }
    files::SafeRoot::for_records(&p)
}
pub(in crate::workbench::project) fn changed(c: &Checkpoint) -> BTreeSet<String> {
    c.base
        .keys()
        .chain(c.proposed.keys())
        .filter(|p| {
            c.base.get(*p).map(|f| (&f.hash, f.executable))
                != c.proposed.get(*p).map(|f| (&f.hash, f.executable))
        })
        .cloned()
        .collect()
}
/// Why a project file no longer matches its edit. An acceptance stopped between
/// writing the file and updating the edit leaves that file looking changed by
/// someone else, though the change is its own and its Undo restores both.
fn external_change(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    path: &str,
    before: Option<&str>,
    current: Option<&str>,
) -> WorkbenchResult<WorkbenchError> {
    let interrupted: bool = store
        .connection()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM project_records a, json_each(a.body_json,'$.files') f WHERE a.workspace_id=?1 AND a.kind='application' AND json_extract(a.body_json,'$.checkpointId')=?2 AND json_extract(a.body_json,'$.direction')<>?3 AND json_extract(a.body_json,'$.state')='applied' AND json_extract(f.value,'$.path')=?4 AND json_extract(f.value,'$.before') IS ?5 AND json_extract(f.value,'$.after') IS ?6)",
            params![ws, checkpoint_id, ACCEPT_LEGACY, path, before, current],
            |r| r.get(0),
        )
        .map_err(err)?;
    Ok(WorkbenchError::conflict(if interrupted {
        format!("An earlier acceptance in {path} was interrupted. Its change is in the project; choose Undo under Accepted edits, then accept again.")
    } else {
        // The review offers to bring the edit up to date on this exact text
        // (`externalChangePath` in the UI); `update.rs` does that.
        format!("External change detected in {path}; no changes applied")
    }))
}
// Leaves the copy of the next direct save behind, as a folder held open by
// another program would.
#[cfg(test)]
thread_local! {
    pub(in crate::workbench::project) static FAIL_SAVE_TIDY_UP: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}
// Leaves every claim of an accepted change in place, as a share that refuses
// to remove a file would.
#[cfg(test)]
thread_local! {
    static KEEP_CLAIMS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Studio holds the project lock. Assistant tools additionally hold an
/// agent_locks::admit lease before reaching Studio. A direct editor save
/// creates its own one-file journal, so it never accepts a pending proposal.
pub(in crate::workbench::project) fn save_editor_file(
    store: &Store,
    ws: &str,
    checkpoint: Option<&str>,
    path: &str,
    expected: Option<&str>,
    bytes: &[u8],
    author: Author,
) -> WorkbenchResult<(String, Option<ProjectRecord>)> {
    if let Some(cp) = checkpoint {
        stage_file(store, ws, cp, path, expected, bytes)?;
        super::capture_changes(store, ws, cp)?;
        return Ok((cp.into(), None));
    }
    let (action, inputs, checks) = if expected.is_some() {
        (
            "Edit",
            vec![path.into()],
            vec!["Rebuild the accepted file combination".into()],
        )
    } else {
        ("Create", Vec::new(), Vec::new())
    };
    let task =
        super::create_save_task(store, ws, format!("{action} {path}"), path, checks, author)?;
    let cp = match super::checkpoint(store, ws, &task.id, inputs, "copy") {
        Ok(copy) => copy.id,
        Err(error) => {
            let _ = super::update_task(store, ws, &task.id, task.revision, "rejected");
            return Err(error);
        }
    };
    let result = (|| {
        stage_file(store, ws, &cp, path, expected, bytes)?;
        let captured = super::capture_changes(store, ws, &cp)?;
        apply_selection(store, ws, &cp, vec![path.into()], captured.revision)
    })();
    match result {
        Ok(applied) => {
            // The file has landed and its journal is committed, so the save
            // succeeded. Closing the task and removing the copy only tidy up;
            // a copy left behind stays reclaimable with Discard copy.
            let _ = super::update_task(store, ws, &task.id, task.revision, "completed");
            let discard = || {
                #[cfg(test)]
                if FAIL_SAVE_TIDY_UP.with(|fail| fail.replace(false)) {
                    return Err(WorkbenchError::storage(
                        "Failed to remove the copy",
                        "the folder is in use",
                    ));
                }
                super::copies::discard_copy(store, ws, &cp)
            };
            let _ = discard();
            Ok((cp, Some(applied)))
        }
        Err(error) => {
            // Reject refuses a live application journal. Leave that copy for
            // recovery, and keep any files outside the captured snapshots.
            if super::reject(store, ws, &cp).is_ok() {
                let _ = super::update_task(store, ws, &task.id, task.revision, "rejected");
                let _ = super::reclaim_replaced_copy(store, ws, &cp);
            }
            Err(error)
        }
    }
}

pub(in crate::workbench::project) fn stage_file(
    store: &Store,
    ws: &str,
    cp: &str,
    path: &str,
    expected: Option<&str>,
    bytes: &[u8],
) -> WorkbenchResult<()> {
    files::relative(path)?;
    let task_root = super::session_task_root(store, ws, cp)?;
    // Capture refuses a copy with a job in it, so check before writing.
    research::jobs::ensure_copy_free(ws, &task_root)?;
    super::recover_saves(store, ws, cp)?;
    let safe = files::SafeRoot::open(&task_root)?;
    super::save_to_copy(store, ws, cp, &safe, path, expected, bytes)
}

pub(in crate::workbench::project) fn apply(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    paths: Vec<String>,
    expected: i64,
) -> WorkbenchResult<ProjectRecord> {
    super::super::agent_locks::check_paths(store, ws, paths.iter().map(String::as_str))?;
    apply_selection(store, ws, checkpoint_id, paths, expected)
}

/// Accepts whole files. Like `accept_changes`, it moves the edit's base to what
/// was accepted, so the files left over can still be accepted afterwards.
fn apply_selection(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    paths: Vec<String>,
    expected: i64,
) -> WorkbenchResult<ProjectRecord> {
    if !files::REPLACEMENT {
        return Err(WorkbenchError::invalid("File acceptance is unavailable on this platform; safe replacement has not been qualified."));
    }
    ensure_no_application(store, ws, checkpoint_id)?;
    let r = record(store, ws, checkpoint_id, "checkpoint")?;
    if r.revision != expected {
        return Err(WorkbenchError::conflict(
            "Change set changed; refresh before accepting",
        ));
    }
    let mut c: Checkpoint = decode(&r)?;
    if c.state != "review" {
        return Err(WorkbenchError::invalid(
            "Capture task changes before accepting them",
        ));
    }
    let source = original(store, ws, &c.root_identity, WAITING)?;
    let changes = changed(&c);
    let selection = paths.into_iter().collect::<BTreeSet<_>>();
    if selection.is_empty() || !selection.is_subset(&changes) {
        return Err(WorkbenchError::invalid(
            "Select changed files from this review",
        ));
    }
    let app_id = id("apply")?;
    let mut files = Vec::new();
    for (n, path) in selection.iter().enumerate() {
        let before = c.base.get(path);
        let after = c.proposed.get(path);
        let before_hash = before.and_then(|f| f.hash.clone());
        let current = source.optional_read(path)?.as_deref().map(hash);
        if current != before_hash
            || source.executable(path)? != before.is_some_and(|f| f.executable)
        {
            return Err(external_change(
                store,
                ws,
                checkpoint_id,
                path,
                before_hash.as_deref(),
                current.as_deref(),
            )?);
        }
        files.push(AppliedFile {
            path: path.clone(),
            before: before_hash,
            after: after.and_then(|f| f.hash.clone()),
            before_executable: before.is_some_and(|f| f.executable),
            after_executable: after.is_some_and(|f| f.executable),
            claim: format!("{app_id}-{n}"),
            state: "pending".into(),
        });
    }
    let application = Application {
        checkpoint_id: checkpoint_id.into(),
        root_identity: c.root_identity.clone(),
        state: "applying".into(),
        files,
        direction: ACCEPT_FILES.into(),
        error: None,
        checks_valid: false,
    };
    for path in &selection {
        match c.proposed.get(path).cloned() {
            Some(accepted) => c.base.insert(path.clone(), accepted),
            None => c.base.remove(path),
        };
    }
    finish_acceptance(&mut c);
    let result = run_application(store, ws, &app_id, application, (&r, &c))?;
    super::settle_automatic_task(store, ws, &c);
    Ok(result)
}
/// An edit is over once nothing in it is left to accept.
fn finish_acceptance(c: &mut Checkpoint) {
    const LIMITATION: &str =
        "Only selected changes were accepted. Prior task checks do not certify the assembled project.";
    if changed(c).is_empty() {
        c.state = "accepted".into();
    } else if !c.limitations.iter().any(|known| known == LIMITATION) {
        c.limitations.push(LIMITATION.into());
    }
}
/// Accept part of one file's changes. `content` is the file with the selected
/// hunks applied. It reaches the project through the same journal as `apply`,
/// so Undo and recovery work, and it becomes the edit's base for that file: the
/// remaining diff shrinks, and later acceptances compare against what is now in
/// the project, which is how an external change is still refused.
pub(in crate::workbench::project) fn accept_changes(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    path: &str,
    content: &str,
    expected: i64,
) -> WorkbenchResult<ProjectRecord> {
    if !files::REPLACEMENT {
        return Err(WorkbenchError::invalid("File acceptance is unavailable on this platform; safe replacement has not been qualified."));
    }
    ensure_no_application(store, ws, checkpoint_id)?;
    let r = record(store, ws, checkpoint_id, "checkpoint")?;
    if r.revision != expected {
        return Err(WorkbenchError::conflict(
            "Change set changed; refresh before accepting",
        ));
    }
    let mut c: Checkpoint = decode(&r)?;
    if c.state != "review" {
        return Err(WorkbenchError::invalid(
            "Capture task changes before accepting them",
        ));
    }
    let before = match c.base.get(path) {
        Some(before) if c.proposed.contains_key(path) && changed(&c).contains(path) => {
            before.clone()
        }
        _ => {
            return Err(WorkbenchError::invalid(
                "Select a changed file from this review",
            ))
        }
    };
    let source = original(store, ws, &c.root_identity, WAITING)?;
    super::super::agent_locks::check_paths(store, ws, std::iter::once(path))?;
    let current = source.optional_read(path)?.as_deref().map(hash);
    if current != before.hash || source.executable(path)? != before.executable {
        return Err(external_change(
            store,
            ws,
            checkpoint_id,
            path,
            before.hash.as_deref(),
            current.as_deref(),
        )?);
    }
    let bytes = content.as_bytes();
    if before.hash.as_deref() == Some(hash(bytes).as_str()) {
        return Err(WorkbenchError::invalid("Select a change to accept"));
    }
    let after = blob(store, ws, bytes, checkpoint_id)?;
    let app_id = id("apply")?;
    let application = Application {
        checkpoint_id: checkpoint_id.into(),
        root_identity: c.root_identity.clone(),
        state: "applying".into(),
        files: vec![AppliedFile {
            path: path.into(),
            before: before.hash.clone(),
            after: Some(after.clone()),
            before_executable: before.executable,
            after_executable: before.executable,
            claim: format!("{app_id}-0"),
            state: "pending".into(),
        }],
        direction: ACCEPT_CHANGES.into(),
        error: None,
        checks_valid: false,
    };
    c.base.insert(
        path.into(),
        FileEntry {
            hash: Some(after),
            size: bytes.len() as u64,
            ..before
        },
    );
    finish_acceptance(&mut c);
    let result = run_application(store, ws, &app_id, application, (&r, &c))?;
    super::settle_automatic_task(store, ws, &c);
    Ok(result)
}
/// Project files reach or leave the project only here, so this is where an
/// edit gives way to a job that declared one of them.
fn ensure_job_free(store: &Store, ws: &str, application: &Application) -> WorkbenchResult<()> {
    research::jobs::ensure_paths_free(
        ws,
        &root(store, ws)?,
        application.files.iter().map(|f| f.path.as_str()),
    )
}
/// Saves `body` over the record `saved` was read from, in another record's
/// transaction. Accepting and undoing change both the edit and its journal, and
/// neither may be saved without the other.
fn save_with(
    tx: &rusqlite::Connection,
    saved: &ProjectRecord,
    body: &impl Serialize,
) -> WorkbenchResult<()> {
    let body = serde_json::to_string(body).map_err(err)?;
    let changed = tx
        .execute(
            "UPDATE project_records SET revision=revision+1,body_json=?1,updated_at=?2 WHERE id=?3 AND workspace_id=?4 AND kind=?5 AND revision=?6",
            params![body, now(), saved.id, saved.workspace_id, saved.kind, saved.revision],
        )
        .map_err(err)?;
    if changed == 1 {
        Ok(())
    } else {
        Err(WorkbenchError::conflict(
            "This project record changed; refresh before editing",
        ))
    }
}
/// Puts an edit's accepted files in the project. `edit` is its record, and how it
/// reads once they are there.
fn run_application(
    store: &Store,
    ws: &str,
    app_id: &str,
    mut application: Application,
    edit: (&ProjectRecord, &Checkpoint),
) -> WorkbenchResult<ProjectRecord> {
    let source = original(store, ws, &application.root_identity, WAITING)?;
    ensure_job_free(store, ws, &application)?;
    // A file another program holds open is the usual reason a replacement
    // fails. Refuse it before the journal exists, so nothing needs recovery.
    for f in application.files.iter().filter(|f| f.before.is_some()) {
        source.ensure_not_open(&f.path)?;
    }
    // Persist the complete manifest before touching any file. The per-file
    // claims and before/after identities are the durable progress record.
    // restore_files already examines every path, including a replacement
    // interrupted before any status update could have been written.
    let mut saved = put(store, ws, app_id, "application", 0, &application)?;
    for n in 0..application.files.len() {
        let f = &application.files[n];
        let bytes = f
            .after
            .as_ref()
            .map(|h| blob_read(store, ws, h))
            .transpose()?;
        if let Err(error) = source.replace(
            &f.path,
            f.before.as_deref(),
            f.before_executable,
            bytes.as_deref(),
            f.after_executable,
            &f.claim,
        ) {
            let path = f.path.clone();
            application.state = "recovery_required".into();
            application.error = Some(error.message.clone());
            saved = put(
                store,
                ws,
                app_id,
                "application",
                saved.revision,
                &application,
            )?;
            // Roll back at once: often nothing changed yet, and the researcher
            // then learns the real cause instead of being asked to recover. The
            // edit was never accepted, so its state stays as it is.
            let rolled_back =
                restore_files(store, ws, app_id, &source, &mut application).and_then(|()| {
                    application.state = "rolled_back".into();
                    application.error = None;
                    put(
                        store,
                        ws,
                        app_id,
                        "application",
                        saved.revision,
                        &application,
                    )
                });
            if rolled_back.is_ok() {
                let mut error = error;
                if !error.message.contains(path.as_str()) {
                    error.message = format!("Could not accept {path}: {}", error.message);
                }
                return Err(error);
            }
            return Err(WorkbenchError::conflict(format!("Application {app_id} needs recovery. Existing edits and original snapshots are retained.")));
        }
        application.files[n].state = "applied".into();
    }
    application.state = "applied".into();
    saved = put_checked(
        store,
        ws,
        app_id,
        "application",
        saved.revision,
        &application,
        |tx| save_with(tx, edit.0, edit.1),
    )?;
    // The files have landed and the journal says so, so the acceptance stands.
    // A claim left behind holds only the replaced original, which Undo clears.
    for f in &application.files {
        #[cfg(test)]
        if KEEP_CLAIMS.with(std::cell::Cell::get) {
            continue;
        }
        let _ = source.clear_claim(&f.path, &f.claim);
    }
    Ok(saved)
}
/// Undo reopens an edit only while its copy exists to reopen. Once the copy is
/// gone the edit is over: what was undone is back, and nothing can continue. It
/// stays accepted while another acceptance of the same edit stands.
fn state_after_undo(
    store: &Store,
    ws: &str,
    checkpoint_id: &str,
    c: &Checkpoint,
) -> WorkbenchResult<&'static str> {
    if task_root_path(store, ws, checkpoint_id, c).is_ok() {
        return Ok("review");
    }
    let stands: bool = store
        .connection()?
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM project_records WHERE workspace_id=?1 AND kind='application' AND json_extract(body_json,'$.checkpointId')=?2 AND json_extract(body_json,'$.state')='applied')",
            params![ws, checkpoint_id],
            |r| r.get(0),
        )
        .map_err(err)?;
    Ok(if stands { "accepted" } else { "undone" })
}
pub(in crate::workbench::project) fn recover(
    store: &Store,
    ws: &str,
    application_id: &str,
) -> WorkbenchResult<ProjectRecord> {
    let r = record(store, ws, application_id, "application")?;
    let mut a: Application = decode(&r)?;
    if a.state == "rolled_back" {
        return Ok(r);
    }
    if !["applying", "recovery_required"].contains(&a.state.as_str()) {
        return Err(WorkbenchError::invalid(
            "Use Undo for an already accepted application",
        ));
    }
    let source = original(store, ws, &a.root_identity, ACCEPTED)?;
    ensure_job_free(store, ws, &a)?;
    restore_files(store, ws, application_id, &source, &mut a)?;
    a.state = "rolled_back".into();
    a.error = None;
    let checkpoint = record(store, ws, &a.checkpoint_id, "checkpoint")?;
    let mut c: Checkpoint = decode(&checkpoint)?;
    if a.direction != ACCEPT_LEGACY {
        // Their project files are back, so the edit's base must follow, or the
        // next acceptance would read them as an external change.
        for f in &a.files {
            move_base(
                store,
                ws,
                &mut c,
                &f.path,
                &f.after,
                &f.before,
                f.before_executable,
            )?;
        }
        if c.state == "accepted"
            && !application_blocks(store, ws, &a.checkpoint_id, application_id)?
        {
            c.state = state_after_undo(store, ws, &a.checkpoint_id, &c)?.into();
        }
    } else {
        c.state = state_after_undo(store, ws, &a.checkpoint_id, &c)?.into();
    }
    // Saved together. An edit whose base still held an undone change would take
    // the folder's older text as the researcher's and drop the change.
    put_checked(
        store,
        ws,
        &checkpoint.id,
        "checkpoint",
        checkpoint.revision,
        &c,
        |tx| {
            // An update of the edit's copy that stopped partway still belongs to
            // this edit. It checks each file against the edit when it resumes.
            tx.execute(
                "UPDATE project_copy_updates SET revision=revision+1 WHERE workspace_id=?1 AND checkpoint_id=?2 AND revision=?3",
                params![ws, checkpoint.id, checkpoint.revision],
            )
            .map_err(err)?;
            save_with(tx, &r, &a)
        },
    )?;
    super::settle_automatic_task(store, ws, &c);
    record(store, ws, application_id, "application")
}
/// Moves the base of one file from the content `from` to `to`, where `None` is
/// no file. A base that has moved on since stays as it is.
fn move_base(
    store: &Store,
    ws: &str,
    c: &mut Checkpoint,
    path: &str,
    from: &Option<String>,
    to: &Option<String>,
    executable: bool,
) -> WorkbenchResult<()> {
    if c.base.get(path).and_then(|file| file.hash.as_ref()) != from.as_ref() {
        return Ok(());
    }
    match to {
        Some(content) => {
            let file = FileEntry {
                path: path.into(),
                size: blob_read(store, ws, content)?.len() as u64,
                hash: Some(content.clone()),
                status: "captured".into(),
                executable,
            };
            c.base.insert(path.into(), file);
        }
        None => {
            c.base.remove(path);
        }
    }
    Ok(())
}
/// Reopens every edit an earlier version closed once some of its files were
/// accepted, so the others can still be accepted. Runs when Pipeline starts. An
/// edit that can't be reopened yet, because its project is busy or missing, is
/// tried again the next time.
pub(crate) fn reopen_partly_accepted(store: &Store) -> WorkbenchResult<()> {
    let closed = {
        let connection = store.connection()?;
        let mut statement = connection
            .prepare("SELECT workspace_id,id FROM project_records WHERE kind='checkpoint' AND json_extract(body_json,'$.state')='partially_accepted' AND json_extract(body_json,'$.copyDiscarded') IS NOT 1")
            .map_err(err)?;
        let rows = statement
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(err)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(err)?;
        rows
    };
    for (ws, edit) in closed {
        let reopened = lock(store, &ws).and_then(|_guard| reopen(store, &ws, &edit));
        if let Err(error) = reopened {
            eprintln!(
                "A partly accepted edit could not be reopened: {}",
                error.message
            );
        }
    }
    Ok(())
}
/// Each acceptance moves the edit's base on, as it does now. Stopped partway,
/// this can start again: a base already moved stays where it is.
fn reopen(store: &Store, ws: &str, edit: &str) -> WorkbenchResult<()> {
    let r = record(store, ws, edit, "checkpoint")?;
    let mut c: Checkpoint = decode(&r)?;
    let mut accepted = records_with_values(store, ws, "application", "$.checkpointId", &[edit])?;
    // Newest first; the base moves through them in the order they were accepted.
    accepted.reverse();
    let mut applied = Vec::new();
    for application in &accepted {
        let a: Application = decode(application)?;
        match a.state.as_str() {
            "applied" => applied.push((application, a)),
            "rolled_back" => (),
            // An interrupted one needs recovering first.
            _ => return Ok(()),
        }
    }
    for (application, mut a) in applied {
        for f in &a.files {
            move_base(
                store,
                ws,
                &mut c,
                &f.path,
                &f.before,
                &f.after,
                f.after_executable,
            )?;
        }
        if a.direction == ACCEPT_LEGACY {
            a.direction = ACCEPT_FILES.into();
            put(
                store,
                ws,
                &application.id,
                "application",
                application.revision,
                &a,
            )?;
        }
    }
    c.state = if changed(&c).is_empty() {
        "accepted"
    } else {
        "review"
    }
    .into();
    put(store, ws, edit, "checkpoint", r.revision, &c)?;
    super::settle_automatic_task(store, ws, &c);
    Ok(())
}
/// Puts back each file an application replaced, last first, and marks it
/// restored. Saving the application is left to the caller.
fn restore_files(
    store: &Store,
    ws: &str,
    application_id: &str,
    source: &files::SafeRoot,
    a: &mut Application,
) -> WorkbenchResult<()> {
    for (n, f) in a.files.iter_mut().enumerate().rev() {
        if source.recover_claim(&f.path, &f.claim)? {
            f.state = "restored".into();
            continue;
        }
        let recovery = format!("recover-{application_id}-{n}");
        // A crash during rollback may have claimed the accepted file but not yet
        // installed the original. Restore that claim before deciding what to do.
        source.recover_claim(&f.path, &recovery)?;
        let current = source.optional_read(&f.path)?.as_deref().map(hash);
        if current == f.before && source.executable(&f.path)? == f.before_executable {
            source.clear_claim(&f.path, &f.claim)?;
            source.clear_claim(&f.path, &recovery)?;
            f.state = "restored".into();
            continue;
        }
        if current != f.after || source.executable(&f.path)? != f.after_executable {
            return Err(WorkbenchError::conflict(format!("External edit in {} prevents rollback. Keep it and resolve manually; original snapshots remain available.",f.path)));
        }
        let bytes = f
            .before
            .as_ref()
            .map(|h| blob_read(store, ws, h))
            .transpose()?;
        source.replace(
            &f.path,
            f.after.as_deref(),
            f.after_executable,
            bytes.as_deref(),
            f.before_executable,
            &recovery,
        )?;
        source.clear_claim(&f.path, &recovery)?;
        source.clear_claim(&f.path, &f.claim)?;
        f.state = "restored".into();
    }
    Ok(())
}
/// Explicitly associate a restored journal with the folder previewed in
/// Changes. This never writes project files. Undo and recovery still perform
/// their own identity and content checks at the time of use.
pub(in crate::workbench::project) fn revalidate_application(
    store: &Store,
    ws: &str,
    application_id: &str,
    revision: i64,
    expected_root: &str,
    expected_identity: &str,
) -> WorkbenchResult<ProjectRecord> {
    let r = record(store, ws, application_id, "application")?;
    let mut a: Application = decode(&r)?;
    if r.revision != revision
        || a.root_identity == expected_identity
        || !matches!(
            a.state.as_str(),
            "applied" | "applying" | "recovery_required"
        )
    {
        return Err(WorkbenchError::conflict(
            "This edit changed. Check the folder and files again.",
        ));
    }
    let folder = root(store, ws)?;
    if folder != std::path::Path::new(expected_root) {
        return Err(WorkbenchError::conflict(
            "The selected project folder changed. Check its location again.",
        ));
    }
    let source = original(store, ws, expected_identity, ACCEPTED)?;
    ensure_job_free(store, ws, &a)?;
    record(store, ws, &a.checkpoint_id, "checkpoint")?;
    for (index, file) in a.files.iter().enumerate() {
        let current = source.optional_read(&file.path)?.as_deref().map(hash);
        let mode = source.executable(&file.path)?;
        let applied = current == file.after && mode == file.after_executable;
        let original = current == file.before && mode == file.before_executable;
        if !(applied || a.state != "applied" && original)
            || source.claimed(&file.path, &file.claim)?
            || source.claimed(&file.path, &format!("recover-{application_id}-{index}"))?
        {
            return Err(WorkbenchError::invalid(format!(
                "{} does not match the saved edit or has unfinished file operations. The folder is unchanged. Check the project location and file before trying again.", file.path
            )));
        }
        if let Some(digest) = &file.before {
            blob_read(store, ws, digest)?;
        }
    }
    a.root_identity = expected_identity.to_owned();
    put_checked(
        store,
        ws,
        application_id,
        "application",
        revision,
        &a,
        |tx| {
            let unchanged: bool = tx
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM workspaces
                     WHERE id=?1 AND root=?2 AND root_identity=?3)",
                    params![ws, expected_root, expected_identity],
                    |row| row.get(0),
                )
                .map_err(err)?;
            if !unchanged || !store::is_folder(tx, ws, expected_identity, &folder)? {
                return Err(WorkbenchError::conflict(
                    "The project folder changed during verification.",
                ));
            }
            Ok(())
        },
    )
}

pub(in crate::workbench::project) fn undo(
    store: &Store,
    ws: &str,
    application_id: &str,
) -> WorkbenchResult<ProjectRecord> {
    let r = record(store, ws, application_id, "application")?;
    let mut a: Application = decode(&r)?;
    if a.state != "applied" {
        return Err(WorkbenchError::invalid(
            "Only an applied change set can be undone",
        ));
    }
    let source = original(store, ws, &a.root_identity, ACCEPTED)?;
    ensure_job_free(store, ws, &a)?;
    for f in &a.files {
        if source.optional_read(&f.path)?.as_deref().map(hash) != f.after
            || source.executable(&f.path)? != f.after_executable
        {
            return Err(WorkbenchError::conflict(format!(
                "{} has subsequent edits; undo would overwrite them",
                f.path
            )));
        }
    }
    a.state = "recovery_required".into();
    put(store, ws, application_id, "application", r.revision, &a)?;
    recover(store, ws, application_id)
}

#[cfg(test)]
mod tests;
