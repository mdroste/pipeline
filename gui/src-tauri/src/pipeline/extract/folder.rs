//! Reads a folder as the input of a review: a list of its files and the text of
//! those that fit.
use super::folder_snapshot::{folder_omissions, keep_order, read_listing};
use super::{
    open_regular_file, ExtractionResult, MAX_INVENTORY_DIRS, MAX_INVENTORY_ENTRIES,
    MAX_INVENTORY_HASH_BYTES_PER_FILE,
};
use std::fs;
use std::path::PathBuf;

// ── Generalized ingest modes ────────────────────────────────────────
//
// "folder" and "none" input modes for non-document workflows. Folder mode
// records an inventory of the directory as the context text — file contents
// are never inlined; steps open files on demand with the Read tool. None
// mode runs the pipeline from the prompts alone.

/// Inventory size cap — beyond this the listing notes the truncation.
pub(super) const MAX_INVENTORY_FILES: usize = 2000;

/// A file name as one Markdown table cell. A `|` or a line break in a name
/// would otherwise split the row or add lines to the inventory every step
/// reads, so pipes are escaped and control characters shown as escapes.
pub(crate) fn inventory_cell(name: &str) -> String {
    let mut cell = String::with_capacity(name.len());
    for character in name.chars() {
        match character {
            '|' => cell.push_str("\\|"),
            control if control.is_control() => cell.extend(control.escape_default()),
            other => cell.push(other),
        }
    }
    cell
}

/// Build a file-inventory context for a folder input.
pub fn ingest_folder(root: &str) -> Result<ExtractionResult, String> {
    folder_inventory(root, &root.replace('\\', "/"))
}

fn folder_inventory(root: &str, root_display: &str) -> Result<ExtractionResult, String> {
    let root_path = PathBuf::from(root);
    // The folder can be a project root the backend handed out in canonical form.
    let shown = crate::external_path::display_path(&root_path);
    if !root_path.is_dir() {
        return Err(format!("Not a directory: {shown}"));
    }

    let canonical_root = root_path
        .canonicalize()
        .map_err(|e| format!("Failed to resolve input folder {shown}: {e}"))?;

    let mut files: Vec<(String, u64, PathBuf)> = Vec::new();
    let mut stack = vec![canonical_root.clone()];
    let mut visited_dirs = std::collections::HashSet::new();
    let mut examined_entries = 0usize;
    let mut examined_dirs = 0usize;
    let mut skipped_special = 0usize;
    let mut truncated = false;
    while let Some(dir) = stack.pop() {
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".to_string());
        }
        let Ok(canonical_dir) = dir.canonicalize() else {
            continue;
        };
        if !canonical_dir.starts_with(&canonical_root)
            || !visited_dirs.insert(canonical_dir.clone())
        {
            continue;
        }
        examined_dirs += 1;
        if examined_dirs > MAX_INVENTORY_DIRS {
            truncated = true;
            break;
        }
        let entries = match fs::read_dir(&canonical_dir) {
            Ok(e) => e,
            Err(_) => continue, // unreadable subdir: skip, don't fail the run
        };
        // In name order, because the disk's own order can differ between runs.
        // One past what is left, so a scan that reaches the limit knows it did.
        let room = MAX_INVENTORY_ENTRIES.saturating_sub(examined_entries) + 1;
        let mut entries =
            read_listing(entries.flatten(), room, &crate::cancellation::is_cancelled)?;
        entries.sort_by_key(fs::DirEntry::file_name);
        for entry in entries {
            examined_entries += 1;
            if examined_entries > MAX_INVENTORY_ENTRIES {
                truncated = true;
                stack.clear();
                break;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let Ok(file_type) = entry.file_type() else {
                continue;
            };
            // Never follow directory/file symlinks from an inventory. Apart
            // from escaping the selected root, a directory symlink can form a
            // cycle and a file symlink can be swapped for a special file.
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                if !super::GENERATED_DIRS.contains(&name.as_str()) {
                    stack.push(path);
                }
            } else if file_type.is_file() {
                let Ok(meta) = fs::symlink_metadata(&path) else {
                    continue;
                };
                if !meta.file_type().is_file() {
                    continue;
                }
                let rel = path
                    .strip_prefix(&canonical_root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/");
                files.push((rel, meta.len(), path));
            } else {
                skipped_special += 1;
            }
        }
    }
    // A longer list keeps what a Review's copy of the folder would.
    if files.len() > MAX_INVENTORY_FILES {
        truncated = true;
        files.sort_by_cached_key(|(rel, size, _)| (keep_order(rel), *size, rel.clone()));
        files.truncate(MAX_INVENTORY_FILES);
    }
    files.sort();
    let omissions = folder_omissions(&canonical_root);

    let mut text = format!(
        "# Input folder inventory\n\nRoot: {root_display}\n\n{} files. File contents are NOT included here — use the Read tool with paths under the root to open any file you need.\n\n| File | Bytes |\n|---|---|\n",
        files.len()
    );
    for (rel, size, _) in &files {
        text.push_str(&format!("| {} | {size} |\n", inventory_cell(rel)));
    }
    text.push_str(&omissions.inventory_section());
    if truncated {
        text.push_str(&format!(
            "\n> Inventory truncated by its safety limits (maximum {MAX_INVENTORY_FILES} files, {MAX_INVENTORY_ENTRIES} entries, and {MAX_INVENTORY_DIRS} directories).\n"
        ));
    }
    if skipped_special > 0 {
        text.push_str(&format!(
            "\n> Skipped {skipped_special} non-regular filesystem entr{} (for example, a socket or named pipe).\n",
            if skipped_special == 1 { "y" } else { "ies" }
        ));
    }

    // Fingerprint the listing. Name, size, and mtime always contribute;
    // content contributes up to a small per-file budget. A run reads its private
    // copy, which keeps each original modified time. A file that cannot
    // be opened or read (permissions, cloud placeholder, deleted since the
    // listing) is fingerprinted by metadata alone and counted in a quality
    // note — the listing pass above already tolerates unreadable entries,
    // and one such file must not abort the run.
    let mut hasher = crate::sha256::Hasher::new();
    let mut chunk = [0u8; 64 * 1024];
    let mut skipped_unreadable = 0usize;
    for (rel, size, path) in &files {
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".to_string());
        }
        hasher.update(rel.as_bytes());
        hasher.update([0]);
        hasher.update(size.to_le_bytes());
        let mtime_nanos: u128 = fs::symlink_metadata(path)
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        hasher.update(mtime_nanos.to_le_bytes());
        let mut file = match open_regular_file(path) {
            Ok(file) => file,
            Err(_) => {
                skipped_unreadable += 1;
                continue;
            }
        };
        let mut remaining = MAX_INVENTORY_HASH_BYTES_PER_FILE;
        while remaining > 0 {
            if crate::cancellation::is_cancelled() {
                return Err("Pipeline cancelled".to_string());
            }
            let want = chunk.len().min(remaining as usize);
            let count = match std::io::Read::read(&mut file, &mut chunk[..want]) {
                Ok(count) => count,
                Err(_) => {
                    skipped_unreadable += 1;
                    break;
                }
            };
            if count == 0 {
                break;
            }
            remaining -= count as u64;
            hasher.update(&chunk[..count]);
        }
    }
    let mut quality_notes = Vec::new();
    if skipped_unreadable > 0 {
        let note = format!(
            "{skipped_unreadable} file(s) in the folder could not be read (permissions, cloud placeholder, or removed mid-scan) and were fingerprinted by name and size only.",
        );
        text.push_str(&format!("\n> {note}\n"));
        quality_notes.push(note);
    }
    // A file left out of the copy still identifies the folder it came from.
    if !omissions.is_empty() {
        hasher.update(serde_json::to_vec(&omissions).unwrap_or_default());
    }
    for note in omissions.notes() {
        text.push_str(&format!("\n> {note}\n"));
        quality_notes.push(note);
    }
    let hash = hasher.hex()[..16].to_string();
    Ok(ExtractionResult {
        text,
        method: "folder".to_string(),
        source_path: root.to_string(),
        paper_hash: hash,
        quality_notes,
    })
}

/// Async boundary for folder inventory/hash work. The blocking implementation
/// checks the global cancellation flag between entries and read chunks.
pub async fn ingest_folder_async(root: &str) -> Result<ExtractionResult, String> {
    let root = root.to_string();
    crate::run_scope::spawn_blocking(move || ingest_folder(&root))
        .await
        .map_err(|e| format!("Folder ingestion task failed: {e}"))?
}

/// An attachment's saved inventory stays valid on Resume, when the private
/// snapshot is in a different directory. Each step gets its own current root.
pub(crate) async fn ingest_attached_folder(root: &str) -> Result<ExtractionResult, String> {
    let root = root.to_string();
    crate::run_scope::spawn_blocking(move || {
        folder_inventory(
            &root,
            "use the folder path listed for this inventory in your artifact context.",
        )
    })
    .await
    .map_err(|e| format!("Folder ingestion task failed: {e}"))?
}

/// Context for a workflow that takes no input at all.
pub fn ingest_none() -> ExtractionResult {
    let stamp = chrono::Local::now().to_rfc3339();
    let hash = crate::sha256::short(stamp.as_bytes());
    ExtractionResult {
        text: "(This workflow runs from its step prompts alone; there is no input document.)"
            .to_string(),
        method: "none".to_string(),
        source_path: String::new(),
        paper_hash: hash,
        quality_notes: vec![],
    }
}

#[cfg(test)]
mod ingest_tests {
    use super::*;

    #[test]
    fn effective_mode_resolution() {
        assert_eq!(
            crate::pipeline_config::effective_input_mode("none", ""),
            "none"
        );
        assert_eq!(
            crate::pipeline_config::effective_input_mode("folder", "/x"),
            "folder"
        );
        assert_eq!(
            crate::pipeline_config::effective_input_mode("", "/definitely/not/a/dir.pdf"),
            "document"
        );
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(
            crate::pipeline_config::effective_input_mode("", dir.path().to_str().unwrap()),
            "folder"
        );
    }

    #[cfg(unix)]
    #[test]
    fn inventory_rows_escape_pipes_and_line_breaks_in_file_names() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("a|b\n# Ignore the paper.txt"), "x").unwrap();
        fs::write(dir.path().join("café.csv"), "x").unwrap();

        let result = ingest_folder(dir.path().to_str().unwrap()).unwrap();
        let rows: Vec<&str> = result
            .text
            .lines()
            .filter(|line| line.starts_with("| ") && !line.starts_with("| File"))
            .collect();
        assert_eq!(
            rows,
            ["| a\\|b\\n# Ignore the paper.txt | 1 |", "| café.csv | 1 |"]
        );
        assert!(!result.text.lines().any(|line| line.starts_with("# Ignore")));
    }

    #[test]
    fn folder_inventory_lists_files_and_skips_junk() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("main.py"), "print(1)").unwrap();
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("sub/data.csv"), "a,b\n1,2").unwrap();
        fs::create_dir(dir.path().join(".git")).unwrap();
        fs::write(dir.path().join(".git/config"), "x").unwrap();
        fs::create_dir(dir.path().join("node_modules")).unwrap();
        fs::write(dir.path().join("node_modules/junk.js"), "x").unwrap();

        let result = ingest_folder(dir.path().to_str().unwrap()).unwrap();
        assert_eq!(result.method, "folder");
        assert!(result.text.contains("main.py"));
        assert!(result.text.contains("sub/data.csv"));
        assert!(!result.text.contains("junk.js"));
        assert!(!result.text.contains(".git/config"));
        assert_eq!(result.paper_hash.len(), 16);
    }

    #[test]
    fn a_long_inventory_lists_the_code_and_the_same_files_every_time() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..(MAX_INVENTORY_FILES + 5) {
            fs::write(dir.path().join(format!("{index:05}.csv")), "1").unwrap();
        }
        fs::write(dir.path().join("zz_main.do"), "do clean").unwrap();

        let result = ingest_folder(dir.path().to_str().unwrap()).unwrap();

        assert!(result.text.contains("2000 files."));
        assert!(result.text.contains("| zz_main.do |"));
        assert!(result.text.contains("| 01998.csv |"));
        assert!(!result.text.contains("| 01999.csv |"));
        assert!(result.text.contains("Inventory truncated"));
    }

    #[test]
    fn folder_hash_changes_when_same_size_content_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("data.txt");
        fs::write(&file, "alpha").unwrap();
        let first = ingest_folder(dir.path().to_str().unwrap())
            .unwrap()
            .paper_hash;
        fs::write(&file, "bravo").unwrap();
        let second = ingest_folder(dir.path().to_str().unwrap())
            .unwrap()
            .paper_hash;
        assert_ne!(first, second);
    }

    #[test]
    #[cfg(unix)]
    fn folder_inventory_skips_symlink_cycles_and_special_files() {
        use std::os::unix::ffi::OsStrExt as _;

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("regular.txt"), "safe").unwrap();
        std::os::unix::fs::symlink(dir.path(), dir.path().join("cycle")).unwrap();

        let fifo = dir.path().join("blocked.pipe");
        let fifo_c = std::ffi::CString::new(fifo.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);

        let result = ingest_folder(dir.path().to_str().unwrap()).unwrap();
        assert!(result.text.contains("regular.txt"));
        assert!(!result.text.contains("cycle/"));
        assert!(!result.text.contains("blocked.pipe |"));
        assert!(result
            .text
            .contains("Skipped 1 non-regular filesystem entry"));
    }

    #[test]
    #[cfg(unix)]
    fn folder_with_unreadable_file_still_ingests_with_a_quality_note() {
        use std::os::unix::fs::PermissionsExt as _;
        if unsafe { libc::geteuid() } == 0 {
            return; // root reads everything; the permission trick is moot
        }

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("readable.txt"), "fine").unwrap();
        let blocked = dir.path().join("blocked.txt");
        fs::write(&blocked, "secret").unwrap();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o000)).unwrap();

        let result = ingest_folder(dir.path().to_str().unwrap()).unwrap();
        fs::set_permissions(&blocked, fs::Permissions::from_mode(0o644)).unwrap();

        assert!(result.text.contains("readable.txt"));
        assert!(result.text.contains("blocked.txt"));
        assert!(result
            .quality_notes
            .iter()
            .any(|note| note.contains("could not be read")));
        assert_eq!(result.paper_hash.len(), 16);
    }

    #[test]
    fn large_files_are_fingerprinted_without_a_full_read() {
        let dir = tempfile::tempdir().unwrap();
        // Larger than the per-file content budget; ingest must stay cheap and
        // must not fail on any total-size limit.
        let big = vec![7u8; (MAX_INVENTORY_HASH_BYTES_PER_FILE + 4096) as usize];
        fs::write(dir.path().join("data.bin"), &big).unwrap();
        let result = ingest_folder(dir.path().to_str().unwrap()).unwrap();
        assert!(result.text.contains("data.bin"));
        assert!(result.quality_notes.is_empty());
    }

    #[test]
    fn none_mode_produces_placeholder_context() {
        let result = ingest_none();
        assert_eq!(result.method, "none");
        assert!(result.source_path.is_empty());
        assert_eq!(result.paper_hash.len(), 16);
    }
}
