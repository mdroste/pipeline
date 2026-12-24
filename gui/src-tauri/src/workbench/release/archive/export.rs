//! Consistent research snapshots and portable archive publication.

use super::format::{
    ArchiveManifest, ArchiveReport, BlobManifest, ExportArchiveRequest, LeftOut,
    ARCHIVE_FORMAT_VERSION, MAX_ARCHIVE_BYTES, MAX_ARCHIVE_ENTRIES, MAX_ENTRY_BYTES,
    MAX_MANIFEST_BYTES,
};
use super::omissions::{
    archived_references, make_references_portable, missing_files, missing_files_error, FILE_COLUMNS,
};
use super::saved_files::{LeftOutFiles, SavedFiles};
use super::transcripts::stage_transcripts;
use super::{
    about_you, conversation_files, copy_and_hash, now, project_copies, validate_absolute_file,
};
use crate::workbench::research::without_page_images;
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult, CURRENT_SCHEMA_VERSION};
use rusqlite::{backup::Backup, params, Connection};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;

pub(super) fn collect_files(root: &Path) -> WorkbenchResult<Vec<PathBuf>> {
    fn visit(
        root: &Path,
        at: &Path,
        files: &mut Vec<PathBuf>,
        bytes: &mut u64,
    ) -> WorkbenchResult<()> {
        for entry in fs::read_dir(at).map_err(|error| {
            WorkbenchError::storage("Failed to enumerate immutable blobs", error)
        })? {
            let entry = entry.map_err(|error| {
                WorkbenchError::storage("Failed to read immutable blob entry", error)
            })?;
            let metadata = fs::symlink_metadata(entry.path()).map_err(|error| {
                WorkbenchError::storage("Failed to inspect immutable blob", error)
            })?;
            if metadata.file_type().is_symlink() {
                return Err(WorkbenchError::invalid(
                    "Immutable blob store contains a symbolic link",
                ));
            }
            if metadata.is_dir() {
                visit(root, &entry.path(), files, bytes)?;
            } else if metadata.is_file() {
                *bytes = bytes.saturating_add(metadata.len());
                if metadata.len() > MAX_ENTRY_BYTES
                    || *bytes > MAX_ARCHIVE_BYTES
                    || files.len() >= MAX_ARCHIVE_ENTRIES
                {
                    return Err(WorkbenchError::invalid(
                        "Research archive exceeds its entry or size limits",
                    ));
                }
                files.push(entry.path());
            }
        }
        let _ = root;
        Ok(())
    }
    let mut files = Vec::new();
    let mut bytes = 0;
    if root.exists() {
        visit(root, root, &mut files, &mut bytes)?;
    }
    Ok(files)
}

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

/// `approved` holds the portable references the researcher agreed to leave out,
/// from `missing_backup_files`. Any other missing file still stops the backup,
/// so a file lost after that choice is never left out unseen.
pub fn export_archive_without(
    store: &Store,
    request: ExportArchiveRequest,
    approved: &[String],
) -> WorkbenchResult<ArchiveReport> {
    let target = validate_absolute_file(&request.path, "pwrx")?;
    if target.starts_with(store.root_path()) {
        return Err(WorkbenchError::invalid(
            "Choose an archive destination outside Workspace private storage",
        ));
    }
    let temporary = tempfile::tempdir().map_err(|error| {
        WorkbenchError::storage("Failed to create archive staging directory", error)
    })?;
    let snapshot_path = temporary.path().join("research.sqlite3");
    let source = store.connection()?;
    snapshot_database(&source, &snapshot_path)?;
    drop(source);
    let snapshot = Connection::open(&snapshot_path)
        .map_err(|error| WorkbenchError::storage("Failed to open archive snapshot", error))?;
    // Sync identity, folder paths, and outbox bookkeeping belong to this
    // installation. A restored archive must opt in as a new sync device.
    snapshot
        .execute_batch(
            "DELETE FROM sync_config; DELETE FROM sync_versions; DELETE FROM sync_applied; DELETE FROM sync_pruned; DELETE FROM sync_blob_exports; DELETE FROM sync_devices;",
        )
        .map_err(|error| {
            WorkbenchError::storage("Failed to remove local sync settings from archive", error)
        })?;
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
    let workspace_roots = {
        let mut statement = snapshot
            .prepare("SELECT DISTINCT root FROM workspaces WHERE root IS NOT NULL ORDER BY root")
            .map_err(|error| {
                WorkbenchError::storage("Failed to prepare archive Workspace roots", error)
            })?;
        let roots = statement
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|error| {
                WorkbenchError::storage("Failed to read archive Workspace roots", error)
            })?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|error| {
                WorkbenchError::storage("Failed to decode archive Workspace roots", error)
            })?;
        roots
    };
    let blob_root = store.root_path().join("blobs");
    let blob_files = collect_files(&blob_root)?;
    let logical_blob_root = "workspace://blobs";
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
    let old_blob_root = blob_root.to_string_lossy().into_owned();
    for (table, column) in FILE_COLUMNS
        .into_iter()
        .chain([("retained_blobs", "storage_reference")])
    {
        snapshot
            .execute(
                &format!("UPDATE {table} SET {column}=?2 || substr({column},length(?1)+1) WHERE {column} IS NOT NULL AND substr({column},1,length(?1))=?1"),
                params![old_blob_root, logical_blob_root],
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to make archive blob references portable", error)
            })?;
        // Windows stores native separators; the manifest and importers use '/'.
        snapshot
            .execute(
                &format!("UPDATE {table} SET {column}=replace({column},'\\','/') WHERE {column} IS NOT NULL AND substr({column},1,length(?1))=?1"),
                params![logical_blob_root],
            )
            .map_err(|error| {
                WorkbenchError::storage("Failed to make archive blob references portable", error)
            })?;
    }
    make_references_portable(&snapshot)?;
    compact_page_receipts(&snapshot)?;
    clear_finished_job_journals(&snapshot)?;
    reclaim_free_pages(&snapshot)?;
    // A retention row left outside blobs/ keeps nothing in a restored store,
    // and its path says where this folder used to be.
    snapshot
        .execute(
            "DELETE FROM retained_blobs WHERE substr(storage_reference,1,length(?1))<>?1",
            [format!("{logical_blob_root}/")],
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
    snapshot
        .execute("UPDATE context_snapshots SET body_reference=NULL", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to remove private context paths from archive", error)
        })?;
    snapshot
        .execute("UPDATE review_handoffs SET staged_path=''", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to remove private handoff paths from archive", error)
        })?;
    snapshot
        .execute("DELETE FROM storage_trash", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to discard local trash authority", error)
        })?;
    snapshot
        .execute("DELETE FROM chat_approvals", [])
        .map_err(|error| {
            WorkbenchError::storage("Failed to discard saved chat approvals from archive", error)
        })?;
    let project_copies::Staged {
        copies: project_copies,
        left_out: left_out_edits,
    } = project_copies::stage(store, &snapshot, temporary.path())?;
    let copy_entries = project_copies
        .iter()
        .map(|copy| copy.files.len())
        .sum::<usize>();
    let copy_bytes = project_copies
        .iter()
        .flat_map(|copy| &copy.files)
        .map(|file| file.size_bytes)
        .sum::<u64>();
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
    let note="Conversations from this backup may not continue on another computer or account. If one can't, start a new conversation from your notes and evidence. Private Git edit worktrees restore as ordinary edit copies; external repository history is not included.".to_string();
    let reserved = 2 + session_count * 2 + blobs.len() + copy_entries;
    let blob_bytes = blobs.iter().map(|blob| blob.size_bytes).sum::<u64>();
    let database_bytes = fs::metadata(&snapshot_path)
        .map_err(|error| WorkbenchError::storage("Failed to inspect archive database", error))?
        .len();
    if database_bytes > MAX_ENTRY_BYTES {
        return Err(WorkbenchError::invalid(
            "Research database exceeds the 512 MiB archive-entry limit",
        ));
    }
    let (transcripts, transcript_bytes) = stage_transcripts(&snapshot, temporary.path())?;
    let mut manifest = ArchiveManifest {
        format: "pipeline-workspace-research".into(),
        format_version: ARCHIVE_FORMAT_VERSION,
        store_schema_version: CURRENT_SCHEMA_VERSION,
        created_at: now(),
        original_blob_root: logical_blob_root.into(),
        workspace_roots,
        blobs,
        conversation_files: Vec::new(),
        project_copies,
        about_you: Vec::new(),
        omitted_references,
        portability_note: archived_note(&note, &left_out_saved, &left_out_edits),
    };
    let manifest_base = serde_json::to_string_pretty(&manifest)
        .map_err(|error| {
            WorkbenchError::invalid(format!("Failed to encode archive manifest: {error}"))
        })?
        .len() as u64;
    // Everything optional shares what the rest of the archive leaves. About
    // you goes first, then conversation files, and last the original files of
    // the researcher's papers, which they still have.
    let mut budget = conversation_files::Budget {
        entries: MAX_ARCHIVE_ENTRIES.saturating_sub(reserved),
        bytes: conversation_byte_budget(
            blob_bytes.saturating_add(copy_bytes),
            database_bytes,
            transcript_bytes,
        ),
        manifest_bytes: MAX_MANIFEST_BYTES.saturating_sub(manifest_base),
    };
    let mut profile = about_you::stage(store, temporary.path(), &mut budget)?;
    let staged = conversation_files::stage(
        store,
        &snapshot,
        temporary.path(),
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
    about_you::stage_originals(&mut profile, temporary.path(), &mut budget)?;
    let mut left_out = [
        LeftOut::named("Some files inside saved document folders were left out, because Windows can't use their names or another file's name differs only by letter case. After a restore, the rest of each document still opens. Keep your own copies of these files.", left_out_saved.files),
        LeftOut::named("Every file of these saved documents was left out, because Windows can't use their names or another file's name differs only by letter case. After a restore, the documents show as unavailable. Keep your own copies.", left_out_saved.documents),
        LeftOut::named("The working copies of these finished edits were left out, because they hold files whose names other computers can't use. What you accepted, the history, and Undo are in the backup. Changes you didn't accept are there only in the history, and files written after the last check for changes are not there at all.", left_out_edits),
    ]
    .into_iter()
    .flatten()
    .chain(staged.left_out())
    .collect::<Vec<_>>();
    let mut portability_note = note;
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
    if 2 + session_count * 2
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
    let mut names = super::PortablePaths::default();
    names.insert("manifest.json")?;
    names.insert("database/research.sqlite3")?;
    for transcript in &transcripts {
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
    let mut zip = zip::ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .unix_permissions(0o600);
    for (blob, file) in manifest.blobs.iter_mut().zip(&saved.files) {
        zip.start_file(&blob.archive_path, options)
            .map_err(|e| WorkbenchError::storage("Failed to add immutable blob", e))?;
        let source =
            crate::safety::open_regular_file(&file.source).map_err(WorkbenchError::invalid)?;
        let (size, hash) = copy_and_hash(source.take(blob.size_bytes.saturating_add(1)), &mut zip)
            .map_err(|e| WorkbenchError::storage("Failed to copy immutable blob", e))?;
        if size != blob.size_bytes {
            return Err(WorkbenchError::invalid(
                "Immutable blob changed size during backup",
            ));
        }
        blob.sha256 = hash;
    }
    let manifest_json = serde_json::to_string_pretty(&manifest).map_err(|error| {
        WorkbenchError::invalid(format!("Failed to encode archive manifest: {error}"))
    })?;
    if manifest_json.len() > 4 * 1024 * 1024 {
        return Err(WorkbenchError::invalid("Archive manifest exceeds 4 MiB"));
    }
    zip.start_file("database/research.sqlite3", options)
        .map_err(|error| {
            WorkbenchError::storage("Failed to write archive database entry", error)
        })?;
    std::io::copy(
        &mut File::open(&snapshot_path)
            .map_err(|error| WorkbenchError::storage("Failed to read archive database", error))?,
        &mut zip,
    )
    .map_err(|error| WorkbenchError::storage("Failed to write archive database", error))?;
    let mut expanded_bytes = database_bytes
        .saturating_add(manifest_json.len() as u64)
        .saturating_add(transcript_bytes)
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
    expanded_bytes = expanded_bytes.saturating_add(copy_bytes);
    if expanded_bytes > MAX_ARCHIVE_BYTES {
        return Err(WorkbenchError::invalid("Expanded archive exceeds 2 GiB"));
    }
    for transcript in &transcripts {
        for (extension, path) in [("md", &transcript.markdown), ("json", &transcript.json)] {
            zip.start_file(
                format!("transcripts/{}.{extension}", transcript.id),
                options,
            )
            .map_err(|error| WorkbenchError::storage("Failed to add transcript", error))?;
            std::io::copy(
                &mut File::open(path)
                    .map_err(|error| WorkbenchError::storage("Failed to read transcript", error))?,
                &mut zip,
            )
            .map_err(|error| WorkbenchError::storage("Failed to write transcript", error))?;
        }
    }
    for file in &manifest.conversation_files {
        zip.start_file(&file.archive_path, options)
            .map_err(|e| WorkbenchError::storage("Add conversation file", e))?;
        std::io::copy(
            &mut File::open(temporary.path().join(&file.archive_path))
                .map_err(|e| WorkbenchError::storage("Open staged conversation file", e))?,
            &mut zip,
        )
        .map_err(|e| WorkbenchError::storage("Write conversation file", e))?;
    }
    for file in &manifest.about_you {
        zip.start_file(&file.archive_path, options)
            .map_err(|e| WorkbenchError::storage("Add About you file", e))?;
        std::io::copy(
            &mut File::open(temporary.path().join(&file.archive_path))
                .map_err(|e| WorkbenchError::storage("Open staged About you file", e))?,
            &mut zip,
        )
        .map_err(|e| WorkbenchError::storage("Write About you file", e))?;
    }
    for copy in &manifest.project_copies {
        for file in &copy.files {
            let name = copy.archive_path(file);
            zip.start_file(&name, options)
                .map_err(|e| WorkbenchError::storage("Add private project copy file", e))?;
            std::io::copy(
                &mut File::open(temporary.path().join(name))
                    .map_err(|e| WorkbenchError::storage("Open staged private copy file", e))?,
                &mut zip,
            )
            .map_err(|e| WorkbenchError::storage("Write private project copy file", e))?;
        }
    }
    zip.start_file("manifest.json", options).map_err(|error| {
        WorkbenchError::storage("Failed to write archive manifest entry", error)
    })?;
    zip.write_all(manifest_json.as_bytes())
        .map_err(|error| WorkbenchError::storage("Failed to write archive manifest", error))?;
    let file = zip
        .finish()
        .map_err(|error| WorkbenchError::storage("Failed to finalize research archive", error))?;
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
        workspace_count,
        session_count,
        blob_count: manifest.blobs.len(),
        bytes,
        native_bindings_retired: 0,
        portability_note,
        omitted_files,
        left_out,
    })
}
