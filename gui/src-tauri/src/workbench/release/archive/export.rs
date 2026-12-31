//! Consistent research snapshots and portable archive publication.

use super::format::{
    strings, ArchiveManifest, ArchiveReport, BlobManifest, ExportArchiveRequest, LeftOut,
    ARCHIVE_FORMAT_VERSION, MAX_ARCHIVE_BYTES, MAX_ARCHIVE_ENTRIES, MAX_ENTRY_BYTES,
    MAX_MANIFEST_BYTES,
};
use super::omissions::{
    archived_references, make_references_portable, missing_files, missing_files_error, FILE_COLUMNS,
};
use super::saved_files::{files_in_use, grouped, size, LeftOutFiles, SavedFiles, OTHER_COPY};
use super::transcripts::{stage_transcripts, StagedTranscript};
use super::{
    about_you, conversation_files, local_state, now, project_copies, validate_absolute_file,
};
use crate::workbench::research::without_page_images;
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult, CURRENT_SCHEMA_VERSION};
use rusqlite::{backup::Backup, params, Connection};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

fn snapshot_database(source: &Connection, target: &Path) -> WorkbenchResult<()> {
    let mut destination = Connection::open(target).map_err(|error| {
        WorkbenchError::storage("Failed to create consistent archive snapshot", error)
    })?;
    let backup = Backup::new(source, &mut destination).map_err(|error| {
        WorkbenchError::storage("Failed to start consistent archive snapshot", error)
    })?;
    super::restore::copy_database(&backup).map_err(|error| {
        WorkbenchError::storage("Failed to finish consistent archive snapshot", error)
    })?;
    Ok(())
}

/// Kept free for zip headers and deflate's overhead on incompressible files.
const ZIP_OVERHEAD_RESERVE: u64 = 16 * 1024 * 1024;

/// What is left of the archive limit for conversation files, which are the only
/// optional content: everything else is measured first, so they can never push
/// a finished backup over the limit.
pub(super) fn conversation_byte_budget(
    blob_bytes: u64,
    database_bytes: u64,
    transcript_bytes: u64,
) -> u64 {
    MAX_ARCHIVE_BYTES
        .saturating_sub(blob_bytes)
        .saturating_sub(database_bytes)
        .saturating_sub(transcript_bytes)
        .saturating_sub(MAX_MANIFEST_BYTES)
        .saturating_sub(ZIP_OVERHEAD_RESERVE)
}

/// Receipts from before pages stopped being stored inline can fill the database
/// on their own. The images are blobs in this same archive, so the backup
/// carries locators, and replay reads the image back from the blob.
fn compact_page_receipts(snapshot: &Connection) -> WorkbenchResult<()> {
    let ids = {
        let mut statement = snapshot
            .prepare("SELECT id FROM tool_receipts WHERE tool_name='workbench_paper_page' AND instr(result_json,'base64,')>0")
            .map_err(|error| WorkbenchError::storage("Failed to read page receipts", error))?;
        let ids = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| WorkbenchError::storage("Failed to read page receipts", error))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| WorkbenchError::storage("Failed to decode page receipts", error))?;
        ids
    };
    // One at a time: together these rows may not fit in memory.
    for id in ids {
        let result: String = snapshot
            .query_row(
                "SELECT result_json FROM tool_receipts WHERE id=?1",
                [&id],
                |row| row.get(0),
            )
            .map_err(|error| WorkbenchError::storage("Failed to read page receipts", error))?;
        let Ok(response) = serde_json::from_str::<serde_json::Value>(&result) else {
            continue;
        };
        snapshot
            .execute(
                "UPDATE tool_receipts SET result_json=?2 WHERE id=?1",
                params![id, without_page_images(&response).to_string()],
            )
            .map_err(|error| WorkbenchError::storage("Failed to compact page receipts", error))?;
    }
    Ok(())
}

/// A finished job's journal repeats its receipt. A run with no final outcome
/// keeps its own, which is what lets it be reconciled after a restore.
fn clear_finished_job_journals(snapshot: &Connection) -> WorkbenchResult<()> {
    snapshot
        .execute("UPDATE execution_jobs SET finalization_json=NULL WHERE finalization_json IS NOT NULL AND execution_id IN (SELECT id FROM research_executions WHERE outcome IN ('completed','failed','interrupted','timed_out'))", [])
        .map_err(|error| WorkbenchError::storage("Failed to compact job journals", error))?;
    Ok(())
}

/// A copied database brings its free pages with it, so space given back by the
/// steps above or already free in the live store would still count toward the
/// archive-entry limit.
fn reclaim_free_pages(snapshot: &Connection) -> WorkbenchResult<()> {
    let free: i64 = snapshot
        .query_row("PRAGMA freelist_count", [], |row| row.get(0))
        .map_err(|error| WorkbenchError::storage("Failed to compact archive snapshot", error))?;
    if free == 0 {
        return Ok(());
    }
    snapshot
        .execute_batch("VACUUM")
        .map_err(|error| WorkbenchError::storage("Failed to compact archive snapshot", error))
}

/// What a later restore should know: the note, and the files it won't bring back
/// to a document or an edit that otherwise looks whole.
fn archived_note(note: &str, saved: &LeftOutFiles, edits: &[String]) -> String {
    const NAMED: usize = 10;
    let mut archived = note.to_string();
    for (what, items) in [
        ("Files left out of saved document folders", &saved.files[..]),
        ("Documents left out with every file", &saved.documents[..]),
        ("Working copies of finished edits that were left out", edits),
    ] {
        if items.is_empty() {
            continue;
        }
        let names = items[..items.len().min(NAMED)].join("; ");
        archived.push_str(&format!(
            "\n\n{what}, because other computers can't use their names: {names}"
        ));
        if items.len() > NAMED {
            archived.push_str(&format!("; and {} more", items.len() - NAMED));
        }
        archived.push('.');
    }
    archived
}

#[cfg(test)]
pub fn export_archive(
    store: &Store,
    request: ExportArchiveRequest,
) -> WorkbenchResult<ArchiveReport> {
    export_archive_without(store, request, &[])
}

#[cfg(test)]
pub fn export_archive_without(
    store: &Store,
    request: ExportArchiveRequest,
    approved: &[String],
) -> WorkbenchResult<ArchiveReport> {
    stage_archive(store, request, approved)?.finish()
}

/// The sealed database file and the counts the report needs. No live file
/// paths or open SQLite connections leave the storage worker.
struct Sealed {
    path: PathBuf,
    bytes: u64,
    workspace_count: usize,
    session_count: usize,
    omitted_files: Vec<String>,
}

/// Everything still needed to publish a backup after leaving the live store.
/// Drop open handles before their enclosing temporary directories on Windows.
pub(in crate::workbench) struct PendingArchive {
    zip: zip::ZipWriter<File>,
    prepared: Sealed,
    staged: StagedFiles,
    temporary: tempfile::TempDir,
    temporary_archive: tempfile::NamedTempFile,
    target: PathBuf,
}

/// `approved` holds the portable references the researcher agreed to leave out,
/// from `missing_backup_files`. Any other missing file still stops the backup,
/// so a file lost after that choice is never left out unseen.
pub(in crate::workbench) fn stage_archive(
    store: &Store,
    request: ExportArchiveRequest,
    approved: &[String],
) -> WorkbenchResult<PendingArchive> {
    let target = validate_absolute_file(&request.path, "pwrx")?;
    if target.starts_with(store.root_path()) {
        return Err(WorkbenchError::invalid(
            "Choose an archive destination outside Workspace private storage",
        ));
    }
    let temporary = crate::private_temp::dir("backup-").map_err(|error| {
        WorkbenchError::storage("Failed to create archive staging directory", error)
    })?;
    crate::workbench::project::prepare_backup(store)?;
    let mut prepared = prepare_database(store, temporary.path(), approved)?;
    let mut staged = stage_files(store, temporary.path(), &mut prepared)?;
    check_names(&staged)?;
    let parent = target
        .parent()
        .ok_or_else(|| WorkbenchError::invalid("Archive destination has no parent directory"))?;
    fs::create_dir_all(parent)
        .map_err(|error| WorkbenchError::storage("Failed to create archive destination", error))?;
    let temporary_archive = tempfile::Builder::new()
        .prefix(".workspace-research-")
        .suffix(".pwrx.partial")
        .tempfile_in(parent)
        .map_err(|error| WorkbenchError::storage("Failed to create research archive", error))?;
    let file = temporary_archive
        .reopen()
        .map_err(|error| WorkbenchError::storage("Failed to open research archive", error))?;
    // The saved blobs are the last live inputs. Compress those directly to
    // the temporary archive here to avoid a second multi-gigabyte disk copy.
    let zip = write_blobs(file, &prepared, &mut staged)?;
    Ok(PendingArchive {
        zip,
        prepared: Sealed {
            path: prepared.path,
            bytes: prepared.bytes,
            workspace_count: prepared.workspace_count,
            session_count: prepared.session_count,
            omitted_files: prepared.omitted_files,
        },
        staged,
        temporary,
        temporary_archive,
        target,
    })
}

impl PendingArchive {
    pub(in crate::workbench) fn finish(self) -> WorkbenchResult<ArchiveReport> {
        let Self {
            zip,
            prepared,
            staged,
            temporary,
            temporary_archive,
            target,
        } = self;
        let file = write_zip(zip, temporary.path(), &prepared, &staged)?;
        if file
            .metadata()
            .map_err(|e| WorkbenchError::storage("Inspect staged archive", e))?
            .len()
            > MAX_ARCHIVE_BYTES
        {
            return Err(WorkbenchError::invalid("Research archive exceeds 2 GiB"));
        }
        crate::safety::sync_file(&file)
            .map_err(|error| WorkbenchError::storage("Failed to sync research archive", error))?;
        drop(file);
        crate::safety::persist_file(temporary_archive, &target).map_err(|error| {
            WorkbenchError::storage("Failed to publish research archive", error.error)
        })?;
        let bytes = fs::metadata(&target)
            .map_err(|error| WorkbenchError::storage("Failed to inspect research archive", error))?
            .len();
        Ok(ArchiveReport {
            path: target.to_string_lossy().into_owned(),
            workspace_count: prepared.workspace_count,
            session_count: prepared.session_count,
            blob_count: staged.manifest.blobs.len(),
            bytes,
            native_bindings_retired: 0,
            portability_note: staged.portability_note,
            omitted_files: prepared.omitted_files,
            left_out: staged.left_out,
        })
    }
}

/// Where a backup says private storage was, on any computer.
const LOGICAL_BLOB_ROOT: &str = "workspace://blobs";

/// What a backup says about conversations and edit copies that cannot go on
/// elsewhere.
const PORTABILITY_NOTE: &str = "Conversations from this backup may not continue on another computer or account. If one can't, start a new conversation from your notes and evidence. Private Git edit worktrees restore as ordinary edit copies; external repository history is not included.";

/// The store as the backup holds it: a sealed copy without what belongs to this
/// computer, and what goes with it.
struct Prepared {
    path: PathBuf,
    snapshot: Connection,
    bytes: u64,
    workspace_count: usize,
    session_count: usize,
    workspace_roots: Vec<String>,
    saved: SavedFiles,
    /// One for each of `saved`, in the same order.
    blobs: Vec<BlobManifest>,
    left_out_saved: LeftOutFiles,
    omitted_references: Vec<String>,
    omitted_files: Vec<String>,
    project_copies: Vec<project_copies::CopyManifest>,
    left_out_edits: Vec<String>,
}

fn prepare_database(
    store: &Store,
    staging: &Path,
    approved: &[String],
) -> WorkbenchResult<Prepared> {
    let snapshot_path = staging.join("research.sqlite3");
    let source = store.connection()?;
    snapshot_database(&source, &snapshot_path)?;
    drop(source);
    let snapshot = Connection::open(&snapshot_path)
        .map_err(|error| WorkbenchError::storage("Failed to open archive snapshot", error))?;
    // Sync identity, folder paths, and outbox bookkeeping belong to this
    // installation. A restored archive must opt in as a new sync device.
    local_state::SYNC.leave_out(&snapshot)?;
    let workspace_count = snapshot
        .query_row("SELECT COUNT(*) FROM workspaces", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| WorkbenchError::storage("Failed to count archived Workspaces", error))?
        as usize;
    let session_count = snapshot
        .query_row("SELECT COUNT(*) FROM sessions", [], |row| {
            row.get::<_, i64>(0)
        })
        .map_err(|error| WorkbenchError::storage("Failed to count archived conversations", error))?
        as usize;
    let workspace_roots = strings(
        &snapshot,
        "SELECT DISTINCT root FROM workspaces WHERE root IS NOT NULL ORDER BY root",
        "Failed to prepare archive Workspace roots",
        "archive Workspace roots",
    )?;
    let blob_root = store.root_path().join("blobs");
    // Read from the snapshot, so the files kept are the ones its records use.
    let blob_files = files_in_use(&snapshot, store.root_path())?;
    // Restore refuses a reference with no file in the archive, so a backup that
    // kept one quietly could never be used. Stop before any file is read.
    let missing = missing_files(
        &snapshot,
        &archived_references(&blob_root, blob_files.iter())?,
    )?;
    let unapproved = missing
        .iter()
        .filter(|file| !approved.contains(&file.reference))
        .cloned()
        .collect::<Vec<_>>();
    if !unapproved.is_empty() {
        return Err(missing_files_error(&unapproved));
    }
    let saved = SavedFiles::plan(&blob_root, blob_files)?;
    let left_out_saved = saved.left_out(&snapshot)?;
    // The missing ones, and any saved folder left without a file.
    let archived = archived_references(&blob_root, saved.files.iter().map(|file| &file.source))?;
    let omitted_references = missing_files(&snapshot, &archived)?
        .into_iter()
        .map(|file| file.reference)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let omitted_files = missing
        .into_iter()
        .map(|file| file.description)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut blobs = Vec::new();
    for file in &saved.files {
        let metadata = fs::metadata(&file.source)
            .map_err(|error| WorkbenchError::storage("Failed to inspect archive blob", error))?;
        if metadata.len() > MAX_ENTRY_BYTES {
            return Err(WorkbenchError::invalid(
                "Immutable blob exceeds the archive entry limit",
            ));
        }
        blobs.push(BlobManifest {
            archive_path: file.archive_path.clone(),
            original_reference: file.reference.clone(),
            size_bytes: metadata.len(),
            // Reserve the exact manifest space before optional files are staged.
            sha256: "0".repeat(64),
        });
    }
    make_portable(&snapshot, &blob_root)?;
    let project_copies::Staged {
        copies: project_copies,
        left_out: left_out_edits,
    } = project_copies::stage(store, &snapshot, staging)?;
    // SQLite checkpoints all WAL frames before switching to DELETE. Require the
    // actual mode returned, then close the only writer before opening the image.
    let mode: String = snapshot
        .query_row("PRAGMA journal_mode=DELETE", [], |row| row.get(0))
        .map_err(|e| WorkbenchError::storage("Failed to seal archive database", e))?;
    if !mode.eq_ignore_ascii_case("delete") {
        return Err(WorkbenchError::invalid("Failed to seal archive database"));
    }
    snapshot
        .close()
        .map_err(|(_, e)| WorkbenchError::storage("Failed to close archive database", e))?;
    let snapshot =
        Connection::open_with_flags(&snapshot_path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .map_err(|e| WorkbenchError::storage("Failed to read sealed archive database", e))?;
    let database_bytes = fs::metadata(&snapshot_path)
        .map_err(|error| WorkbenchError::storage("Failed to inspect archive database", error))?
        .len();
    if database_bytes > MAX_ENTRY_BYTES {
        return Err(WorkbenchError::invalid(
            "Research database exceeds the 512 MiB archive-entry limit",
        ));
    }
    Ok(Prepared {
        path: snapshot_path,
        snapshot,
        bytes: database_bytes,
        workspace_count,
        session_count,
        workspace_roots,
        saved,
        blobs,
        left_out_saved,
        omitted_references,
        omitted_files,
        project_copies,
        left_out_edits,
    })
}

/// Rewrites references to private storage so that any computer can follow them,
/// and leaves out what belongs to this one.
fn make_portable(snapshot: &Connection, blob_root: &Path) -> WorkbenchResult<()> {
    let old_blob_root = blob_root.to_string_lossy().into_owned();
    for (table, column) in FILE_COLUMNS
        .into_iter()
        .chain([("retained_blobs", "storage_reference")])
    {
        snapshot
            .execute(
                &format!("UPDATE {table} SET {column}=?2 || substr({column},length(?1)+1) WHERE {column} IS NOT NULL AND substr({column},1,length(?1))=?1"),
                params![old_blob_root, LOGICAL_BLOB_ROOT],
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to make archive blob references portable", error)
            })?;
        // Windows stores native separators; the manifest and importers use '/'.
        snapshot
            .execute(
                &format!("UPDATE {table} SET {column}=replace({column},'\\','/') WHERE {column} IS NOT NULL AND substr({column},1,length(?1))=?1"),
                params![LOGICAL_BLOB_ROOT],
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to make archive blob references portable", error)
            })?;
    }
    make_references_portable(snapshot)?;
    compact_page_receipts(snapshot)?;
    clear_finished_job_journals(snapshot)?;
    reclaim_free_pages(snapshot)?;
    // A retention row left outside blobs/ keeps nothing in a restored store,
    // and its path says where this folder used to be.
    snapshot
        .execute(
            "DELETE FROM retained_blobs WHERE substr(storage_reference,1,length(?1))<>?1",
            [format!("{LOGICAL_BLOB_ROOT}/")],
        )
        .map_err(|error| {
            WorkbenchError::storage(
                "Failed to remove private retention paths from archive",
                error,
            )
        })?;
    snapshot
        .execute("DELETE FROM store_location", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to remove the data folder from archive", error)
        })?;
    local_state::CONTEXT_PATHS.leave_out(snapshot)?;
    local_state::HANDOFF_PATHS.leave_out(snapshot)?;
    local_state::TRASH.leave_out(snapshot)?;
    local_state::CHAT_APPROVALS.leave_out(snapshot)?;
    Ok(())
}

/// What goes into the archive beside the database, copied to a staging folder.
struct StagedFiles {
    manifest: ArchiveManifest,
    transcripts: Vec<StagedTranscript>,
    transcript_bytes: u64,
    copy_bytes: u64,
    /// The note shown after the backup; the manifest's own says more.
    portability_note: String,
    left_out: Vec<LeftOut>,
}

/// Refuses a store whose required content can't fit in one backup, before any
/// of it is staged. Everything else is optional and fits in what this leaves.
fn require_room(
    prepared: &Prepared,
    files: usize,
    copy_files: usize,
    blob_bytes: u64,
    copy_bytes: u64,
) -> WorkbenchResult<()> {
    if files > MAX_ARCHIVE_ENTRIES {
        return Err(WorkbenchError::invalid(format!(
            "No backup was saved. It would hold {} files and a backup can hold {}, which is {} too many. Saved files your research uses: {}. Conversation transcripts: {}. Assistant edit copies: {}. To make room, delete conversations you no longer need, or choose Delete retained copy for finished edits under Changes → Assistant edits.",
            grouped(files),
            grouped(MAX_ARCHIVE_ENTRIES),
            grouped(files - MAX_ARCHIVE_ENTRIES),
            grouped(prepared.blobs.len()),
            grouped(prepared.session_count * 2),
            grouped(copy_files),
        )));
    }
    let bytes = blob_bytes
        .saturating_add(copy_bytes)
        .saturating_add(prepared.bytes);
    if bytes > MAX_ARCHIVE_BYTES {
        return Err(WorkbenchError::invalid(format!(
            "No backup was saved. It would take {} and a backup can hold {}, which is {} too much: {} of saved files your research uses, {} of project and conversation records, and {} in assistant edit copies. {OTHER_COPY}",
            size(bytes),
            size(MAX_ARCHIVE_BYTES),
            size(bytes - MAX_ARCHIVE_BYTES),
            size(blob_bytes),
            size(prepared.bytes),
            size(copy_bytes),
        )));
    }
    Ok(())
}

fn stage_files(
    store: &Store,
    staging: &Path,
    prepared: &mut Prepared,
) -> WorkbenchResult<StagedFiles> {
    let copy_entries = prepared
        .project_copies
        .iter()
        .map(|copy| copy.files.len())
        .sum::<usize>();
    let copy_bytes = prepared
        .project_copies
        .iter()
        .flat_map(|copy| &copy.files)
        .map(|file| file.size_bytes)
        .sum::<u64>();
    let reserved = 2 + prepared.session_count * 2 + prepared.blobs.len() + copy_entries;
    let blob_bytes = prepared
        .blobs
        .iter()
        .map(|blob| blob.size_bytes)
        .sum::<u64>();
    require_room(prepared, reserved, copy_entries, blob_bytes, copy_bytes)?;
    let transcript_budget = MAX_ARCHIVE_BYTES
        .saturating_sub(blob_bytes)
        .saturating_sub(copy_bytes)
        .saturating_sub(prepared.bytes);
    let (transcripts, transcript_bytes) =
        stage_transcripts(&prepared.snapshot, staging, transcript_budget)?;
    let mut manifest = ArchiveManifest {
        format: "pipeline-workspace-research".into(),
        format_version: ARCHIVE_FORMAT_VERSION,
        store_schema_version: CURRENT_SCHEMA_VERSION,
        created_at: now(),
        original_blob_root: LOGICAL_BLOB_ROOT.into(),
        workspace_roots: std::mem::take(&mut prepared.workspace_roots),
        blobs: std::mem::take(&mut prepared.blobs),
        conversation_files: Vec::new(),
        project_copies: std::mem::take(&mut prepared.project_copies),
        about_you: Vec::new(),
        omitted_references: std::mem::take(&mut prepared.omitted_references),
        portability_note: archived_note(
            PORTABILITY_NOTE,
            &prepared.left_out_saved,
            &prepared.left_out_edits,
        ),
    };
    let manifest_base = serde_json::to_string_pretty(&manifest)
        .map_err(|error| {
            WorkbenchError::invalid(format!("Failed to encode archive manifest: {error}"))
        })?
        .len() as u64;
    // Each file is also listed, with its name and checksum, so many files can
    // fill the list before they reach the other limits.
    if manifest_base > MAX_MANIFEST_BYTES {
        return Err(WorkbenchError::invalid(format!(
            "No backup was saved. Its list of files would take {} and can take at most {}. Saved files your research uses: {}. Assistant edit copies: {}. {OTHER_COPY}",
            size(manifest_base),
            size(MAX_MANIFEST_BYTES),
            grouped(manifest.blobs.len()),
            grouped(copy_entries),
        )));
    }
    // Everything optional shares what the rest of the archive leaves. About
    // you goes first, then conversation files, and last the original files of
    // the researcher's papers, which they still have.
    let mut budget = conversation_files::Budget {
        entries: MAX_ARCHIVE_ENTRIES.saturating_sub(reserved),
        bytes: conversation_byte_budget(
            blob_bytes.saturating_add(copy_bytes),
            prepared.bytes,
            transcript_bytes,
        ),
        manifest_bytes: MAX_MANIFEST_BYTES.saturating_sub(manifest_base),
    };
    let mut profile = about_you::stage(store, staging, &mut budget)?;
    let staged = conversation_files::stage(
        store,
        &prepared.snapshot,
        staging,
        conversation_files::Budget {
            entries: budget.entries,
            bytes: budget.bytes,
            manifest_bytes: budget.manifest_bytes,
        },
    )?;
    budget.entries = budget.entries.saturating_sub(staged.files.len());
    budget.bytes = budget
        .bytes
        .saturating_sub(staged.files.iter().map(|file| file.size_bytes).sum());
    budget.manifest_bytes = budget.manifest_bytes.saturating_sub(
        staged
            .files
            .iter()
            .map(conversation_files::manifest_cost)
            .sum(),
    );
    about_you::stage_originals(&mut profile, staging, &mut budget)?;
    let mut left_out = [
        LeftOut::named("Some files inside saved document folders were left out, because Windows can't use their names or another file's name differs only by letter case. After a restore, the rest of each document still opens. Keep your own copies of these files.", std::mem::take(&mut prepared.left_out_saved.files)),
        LeftOut::named("Every file of these saved documents was left out, because Windows can't use their names or another file's name differs only by letter case. After a restore, the documents show as unavailable. Keep your own copies.", std::mem::take(&mut prepared.left_out_saved.documents)),
        LeftOut::named("The working copies of these finished edits were left out, because they hold files whose names other computers can't use. What you accepted, the history, and Undo are in the backup. Changes you didn't accept are there only in the history, and files written after the last check for changes are not there at all.", std::mem::take(&mut prepared.left_out_edits)),
    ]
    .into_iter()
    .flatten()
    .chain(staged.left_out())
    .collect::<Vec<_>>();
    let mut portability_note = PORTABILITY_NOTE.to_string();
    if let Some(about_you) = profile.note() {
        if profile.left_something_out() {
            left_out.push(LeftOut {
                reason: about_you,
                items: Vec::new(),
            });
        } else {
            portability_note.push_str("\n\n");
            portability_note.push_str(&about_you);
        }
    }
    manifest.conversation_files = staged.files;
    manifest.about_you = profile.files;
    if 2 + prepared.session_count * 2
        + manifest.blobs.len()
        + manifest.conversation_files.len()
        + manifest.about_you.len()
        + copy_entries
        > MAX_ARCHIVE_ENTRIES
    {
        return Err(WorkbenchError::invalid(
            "Research archive contains too many entries",
        ));
    }
    Ok(StagedFiles {
        manifest,
        transcripts,
        transcript_bytes,
        copy_bytes,
        portability_note,
        left_out,
    })
}

/// Refuses an archive two of whose files some computer would call the same.
fn check_names(staged: &StagedFiles) -> WorkbenchResult<()> {
    let manifest = &staged.manifest;
    let mut names = super::PortablePaths::default();
    names.insert("manifest.json")?;
    names.insert("database/research.sqlite3")?;
    for transcript in &staged.transcripts {
        for extension in ["md", "json"] {
            names.insert(&format!("transcripts/{}.{extension}", transcript.id))?;
        }
    }
    for file in manifest
        .blobs
        .iter()
        .chain(&manifest.conversation_files)
        .chain(&manifest.about_you)
    {
        names.insert(&file.archive_path)?;
    }
    for copy in &manifest.project_copies {
        for file in &copy.files {
            names.insert(&copy.archive_path(file))?;
        }
    }
    Ok(())
}

fn entry_options() -> SimpleFileOptions {
    SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600)
}

/// Adds a staged file. `failed` says what went wrong when it cannot be added,
/// opened or copied.
fn add_staged(
    zip: &mut zip::ZipWriter<File>,
    name: &str,
    from: &Path,
    failed: [&str; 3],
) -> WorkbenchResult<()> {
    zip.start_file(name, entry_options())
        .map_err(|error| WorkbenchError::storage(failed[0], error))?;
    std::io::copy(
        &mut File::open(from).map_err(|error| WorkbenchError::storage(failed[1], error))?,
        zip,
    )
    .map_err(|error| WorkbenchError::storage(failed[2], error))?;
    Ok(())
}

/// Saved files go first, since their hashes are taken as they are read.
fn write_blobs(
    file: File,
    prepared: &Prepared,
    staged: &mut StagedFiles,
) -> WorkbenchResult<zip::ZipWriter<File>> {
    let manifest = &mut staged.manifest;
    let mut zip = zip::ZipWriter::new(file);
    for (blob, file) in manifest.blobs.iter_mut().zip(&prepared.saved.files) {
        zip.start_file(&blob.archive_path, entry_options())
            .map_err(|e| WorkbenchError::storage("Failed to add immutable blob", e))?;
        let source =
            crate::safety::open_regular_file(&file.source).map_err(WorkbenchError::invalid)?;
        let (hash, size) =
            crate::sha256::copy(source.take(blob.size_bytes.saturating_add(1)), &mut zip)
                .map_err(|e| WorkbenchError::storage("Failed to copy immutable blob", e))?;
        if size != blob.size_bytes {
            return Err(WorkbenchError::invalid(
                "Immutable blob changed size during backup",
            ));
        }
        blob.sha256 = hash;
    }
    Ok(zip)
}

/// Only staged files remain. This phase must never reopen live store paths.
fn write_zip(
    mut zip: zip::ZipWriter<File>,
    staging: &Path,
    prepared: &Sealed,
    staged: &StagedFiles,
) -> WorkbenchResult<File> {
    let manifest = &staged.manifest;
    let manifest_json = serde_json::to_string_pretty(manifest).map_err(|error| {
        WorkbenchError::invalid(format!("Failed to encode archive manifest: {error}"))
    })?;
    if manifest_json.len() > 4 * 1024 * 1024 {
        return Err(WorkbenchError::invalid("Archive manifest exceeds 4 MiB"));
    }
    add_staged(
        &mut zip,
        "database/research.sqlite3",
        &prepared.path,
        [
            "Failed to write archive database entry",
            "Failed to read archive database",
            "Failed to write archive database",
        ],
    )?;
    let mut expanded_bytes = prepared
        .bytes
        .saturating_add(manifest_json.len() as u64)
        .saturating_add(staged.transcript_bytes)
        .saturating_add(
            manifest
                .blobs
                .iter()
                .map(|blob| blob.size_bytes)
                .sum::<u64>(),
        );
    expanded_bytes = expanded_bytes.saturating_add(
        manifest
            .conversation_files
            .iter()
            .map(|f| f.size_bytes)
            .sum::<u64>(),
    );
    expanded_bytes = expanded_bytes.saturating_add(
        manifest
            .about_you
            .iter()
            .map(|file| file.size_bytes)
            .sum::<u64>(),
    );
    expanded_bytes = expanded_bytes.saturating_add(staged.copy_bytes);
    if expanded_bytes > MAX_ARCHIVE_BYTES {
        return Err(WorkbenchError::invalid("Expanded archive exceeds 2 GiB"));
    }
    for transcript in &staged.transcripts {
        for (extension, path) in [("md", &transcript.markdown), ("json", &transcript.json)] {
            add_staged(
                &mut zip,
                &format!("transcripts/{}.{extension}", transcript.id),
                path,
                [
                    "Failed to add transcript",
                    "Failed to read transcript",
                    "Failed to write transcript",
                ],
            )?;
        }
    }
    for file in &manifest.conversation_files {
        let name = &file.archive_path;
        let failed = [
            "Add conversation file",
            "Open staged conversation file",
            "Write conversation file",
        ];
        add_staged(&mut zip, name, &staging.join(name), failed)?;
    }
    for file in &manifest.about_you {
        let name = &file.archive_path;
        let failed = [
            "Add About you file",
            "Open staged About you file",
            "Write About you file",
        ];
        add_staged(&mut zip, name, &staging.join(name), failed)?;
    }
    for copy in &manifest.project_copies {
        for file in &copy.files {
            let name = copy.archive_path(file);
            let failed = [
                "Add private project copy file",
                "Open staged private copy file",
                "Write private project copy file",
            ];
            add_staged(&mut zip, &name, &staging.join(&name), failed)?;
        }
    }
    zip.start_file("manifest.json", entry_options())
        .map_err(|error| {
            WorkbenchError::storage("Failed to write archive manifest entry", error)
        })?;
    zip.write_all(manifest_json.as_bytes())
        .map_err(|error| WorkbenchError::storage("Failed to write archive manifest", error))?;
    zip.finish()
        .map_err(|error| WorkbenchError::storage("Failed to finalize research archive", error))
}

#[cfg(test)]
mod tests;
