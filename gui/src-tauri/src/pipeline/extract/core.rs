//! What every extraction method shares: bounded reading, text encodings, private
//! copies of a PDF, and running a converter under a time limit.

use regex::Regex;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command as StdCommand;
use std::sync::LazyLock;

/// Maximum total output size for extracted LaTeX (10 MB).
pub(super) const MAX_LATEX_SIZE: usize = 10_000_000;
pub(super) const MAX_SCOPED_SOURCE_FILES: usize = 512;
/// Per-file and total bounds on the source a run copies: a LaTeX project's
/// closure, or the private copy of a selected folder.
pub(super) const MAX_SCOPED_SOURCE_FILE_BYTES: u64 = 32 * 1024 * 1024;
pub(super) const MAX_SCOPED_SOURCE_TOTAL_BYTES: u64 = 256 * 1024 * 1024;
/// Folder inventories are context, not an archival crawler. Bound every
/// dimension independently so a directory-only tree cannot evade the file
/// cap and a small number of huge files cannot monopolize a run indefinitely.
pub(super) const MAX_INVENTORY_ENTRIES: usize = 100_000;
pub(super) const MAX_INVENTORY_DIRS: usize = 10_000;
/// The inventory fingerprint is a run id, not an integrity proof: hash at
/// most this much of each file's content (name, size, and mtime always
/// contribute), so replication folders with multi-gigabyte datasets neither
/// fail the run nor get fully re-read on every launch.
pub(super) const MAX_INVENTORY_HASH_BYTES_PER_FILE: u64 = 1024 * 1024;
/// Page images are useful artifacts but can consume substantial disk space.
/// Keep this aligned with the documented run-artifact contract.
pub const MAX_RENDERED_PDF_PAGES: u32 = 300;
pub(super) const PADDLE_REGION_WARNING_PREFIX: &str =
    "PaddleOCR-VL warning: this visual region remained degenerate";
pub(super) const PADDLE_STRUCTURE_SCHEMA: u32 = 2;
pub(super) const PADDLE_STRUCTURE_FILE: &str = "pipeline-paddle-structure.json";
pub(super) const PADDLE_FULL_STRUCTURE_FILE: &str = "pipeline-paddle-full-structure.json";
pub(super) const PADDLE_FULL_ACTIVE_FILE: &str = "active.json";

pub(super) static ANSI_ESCAPE_SEQUENCE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1b\[[0-?]*[ -/]*[@-~]").expect("ANSI escape regex must compile")
});
pub(super) fn extraction_log(app: &crate::emit::EventBus, line: impl Into<String>) {
    crate::pipeline::logging::emit(app, line.into());
}

pub(super) fn clean_paddle_diagnostic(line: &str) -> Option<String> {
    let clean = ANSI_ESCAPE_SEQUENCE.replace_all(line, "");
    let clean = clean.trim();
    if clean.is_empty() {
        return None;
    }
    let lower = clean.to_ascii_lowercase();
    // These are expected implementation warnings from the managed dependency
    // stack. They do not describe degraded extraction and their following
    // Python source line otherwise doubles the console noise.
    if lower.contains("userwarning: no ccache found")
        || lower.contains("'llama-cpp-server' does not support `min_pixels`")
        || lower.contains("'llama-cpp-server' does not support `max_pixels`")
        || matches!(clean, "warnings.warn(warning_message)" | "warnings.warn(")
    {
        return None;
    }
    Some(clean.to_string())
}

pub(super) fn paddle_diagnostic_lines(stderr: &str, limit: usize) -> Vec<String> {
    let mut seen = HashSet::new();
    stderr
        .lines()
        .filter_map(clean_paddle_diagnostic)
        .filter(|line| seen.insert(line.clone()))
        .take(limit)
        .collect()
}

pub(super) fn open_regular_file(path: &Path) -> Result<fs::File, String> {
    crate::safety::open_regular_file(path)
}

fn size_limit(path: &Path, limit: usize) -> String {
    format!(
        "{} exceeds the {} MB safety limit",
        crate::external_path::display_path(path),
        limit / 1_000_000
    )
}

/// A successful read with too many bytes returns None. Nested LaTeX
/// expansion must distinguish this from an unreadable chapter.
fn read_capped(path: &Path, limit: usize) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read as _;
    let file = open_regular_file(path)?;
    let mut bytes = Vec::with_capacity(64 * 1024);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| {
            format!(
                "Failed to read {}: {e}",
                crate::external_path::display_path(path)
            )
        })?;
    Ok((bytes.len() <= limit).then_some(bytes))
}

pub(super) fn read_utf8_capped(path: &Path, limit: usize) -> Result<String, String> {
    String::from_utf8(read_capped(path, limit)?.ok_or_else(|| size_limit(path, limit))?).map_err(
        |e| {
            format!(
                "{} is not valid UTF-8: {e}",
                crate::external_path::display_path(path)
            )
        },
    )
}

/// The bytes 0x80 to 0x9F of Windows-1252. Latin-1 differs only here, so
/// decoding as Windows-1252 also covers it. Five bytes have no character.
const WINDOWS_1252_HIGH: [char; 32] = [
    '€', '\u{FFFD}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{FFFD}', 'Ž',
    '\u{FFFD}', '\u{FFFD}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{FFFD}',
    'ž', 'Ÿ',
];

fn decode_windows_1252(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&byte| match byte {
            0x80..=0x9F => WINDOWS_1252_HIGH[usize::from(byte - 0x80)],
            _ => char::from(byte),
        })
        .collect()
}

/// The encoding named by `\usepackage[...]{inputenc}` or `\inputencoding{...}`.
fn declared_input_encoding(source: &str) -> Option<String> {
    let declaration = crate::regex_cache::regex(
        r"\\usepackage\s*\[([^\]]*)\]\s*\{inputenc\}|\\inputencoding\s*\{([^}]*)\}",
    );
    let visible = crate::latex_text::latex_without_comments(source);
    let declared = declaration
        .captures_iter(&visible)
        .filter_map(|capture| capture.get(1).or(capture.get(2)))
        .filter_map(|options| options.as_str().rsplit(',').next())
        .map(|encoding| encoding.trim().to_ascii_lowercase())
        .find(|encoding| !encoding.is_empty());
    declared
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| crate::external_path::display_path(path))
}

fn legacy_encoding_note(path: &Path) -> String {
    format!(
        "{} is not UTF-8, so it was read as Windows-1252. Check accented characters and symbols against the source.",
        file_label(path)
    )
}

/// Text for a file that is not valid UTF-8, and the quality note that says
/// how it was read. Scripts and notes do not declare their encoding, so they
/// are read as Windows-1252, the usual legacy default.
pub(super) fn decode_legacy_text(bytes: &[u8], path: &Path) -> (String, String) {
    (decode_windows_1252(bytes), legacy_encoding_note(path))
}

/// The same for a LaTeX file, which can declare its encoding. One that
/// declares UTF-8 keeps its intact characters.
fn decode_legacy_latex(bytes: &[u8], path: &Path) -> (String, String) {
    let name = file_label(path);
    let windows_1252 = decode_windows_1252(bytes);
    match declared_input_encoding(&windows_1252).as_deref() {
        Some("utf8" | "utf8x" | "utf-8") => (
            String::from_utf8_lossy(bytes).into_owned(),
            format!(
                "{name} declares UTF-8 but contains invalid bytes; the characters they stood for were replaced."
            ),
        ),
        Some("latin1" | "latin9" | "ansinew" | "cp1252" | "ascii") | None => {
            (windows_1252, legacy_encoding_note(path))
        }
        Some(declared) => {
            let note = format!(
                "{name} declares the {declared} encoding, which Pipeline cannot read, so it was read as Windows-1252. Accented characters and symbols may be wrong."
            );
            (windows_1252, note)
        }
    }
}

/// Read LaTeX source in whatever encoding it was saved. The second value is a
/// quality note, present when the file was not valid UTF-8.
pub(super) fn read_latex_capped(
    path: &Path,
    limit: usize,
) -> Result<(String, Option<String>), String> {
    read_latex_with_limit(path, limit)?.ok_or_else(|| size_limit(path, limit))
}

pub(super) fn read_latex_with_limit(
    path: &Path,
    limit: usize,
) -> Result<Option<(String, Option<String>)>, String> {
    let Some(bytes) = read_capped(path, limit)? else {
        return Ok(None);
    };
    let bytes = match String::from_utf8(bytes) {
        Ok(text) => return Ok(Some((text, None))),
        Err(error) => error.into_bytes(),
    };
    // NUL never occurs in an 8-bit text file: this is UTF-16 or binary data,
    // and decoding it as text would hand reviewers noise.
    if bytes.contains(&0) {
        return Err(format!(
            "{} is not a text file",
            crate::external_path::display_path(path)
        ));
    }
    let (text, note) = decode_legacy_latex(&bytes, path);
    Ok((text.len() <= limit).then_some((text, Some(note))))
}

#[derive(Debug)]
pub(super) struct BoundedOutput {
    pub(super) status: std::process::ExitStatus,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) stdout_truncated: bool,
    pub(super) stderr_truncated: bool,
}

pub(super) fn drain_capped<R: std::io::Read>(
    mut reader: R,
    limit: usize,
    mut observe: impl FnMut(&[u8]),
) -> (Vec<u8>, bool) {
    let mut kept = Vec::new();
    let mut truncated = false;
    let mut chunk = [0u8; 16 * 1024];
    loop {
        let count = match reader.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(count) => count,
        };
        observe(&chunk[..count]);
        let remaining = limit.saturating_sub(kept.len());
        let take = count.min(remaining);
        kept.extend_from_slice(&chunk[..take]);
        truncated |= take < count;
    }
    (kept, truncated)
}

/// The most of one stdout line handed to an observer.
const MAX_OBSERVED_LINE_BYTES: usize = 4 * 1024;
/// Lines waiting for the poll loop. A longer backlog loses lines rather than
/// stalling the child on its own pipe.
const MAX_OBSERVED_LINE_BACKLOG: usize = 256;

/// Split a child's output into bounded lines for the poll loop.
struct LineForwarder {
    sender: std::sync::mpsc::SyncSender<String>,
    line: Vec<u8>,
}

impl LineForwarder {
    fn push(&mut self, mut bytes: &[u8]) {
        while let Some(end) = bytes.iter().position(|byte| *byte == b'\n') {
            self.extend(&bytes[..end]);
            self.finish_line();
            bytes = &bytes[end + 1..];
        }
        self.extend(bytes);
    }

    fn extend(&mut self, bytes: &[u8]) {
        let room = MAX_OBSERVED_LINE_BYTES.saturating_sub(self.line.len());
        self.line.extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    fn finish_line(&mut self) {
        let line = String::from_utf8_lossy(&self.line);
        let _ = self
            .sender
            .try_send(line.trim_end_matches('\r').to_string());
        self.line.clear();
    }

    fn finish(&mut self) {
        if !self.line.is_empty() {
            self.finish_line();
        }
    }
}

fn deliver_lines(
    lines: &std::sync::mpsc::Receiver<String>,
    on_stdout_line: &mut Option<&mut dyn FnMut(&str)>,
) {
    if let Some(on_stdout_line) = on_stdout_line {
        for line in lines.try_iter() {
            on_stdout_line(&line);
        }
    }
}

/// Run a blocking extraction subprocess with bounded capture, cancellation,
/// timeout, process-tree termination, and PID cleanup.
pub(super) fn run_bounded_output(
    command: StdCommand,
    label: &str,
    timeout: std::time::Duration,
    output_limit: usize,
    watched_output_dir: Option<&Path>,
) -> Result<BoundedOutput, String> {
    run_bounded_output_observed(
        command,
        label,
        timeout,
        output_limit,
        watched_output_dir,
        None,
    )
}

/// What a child may write into a watched directory before it is stopped.
const MAX_GENERATED_OUTPUT_BYTES: u64 = 250_000_000;

/// Like `run_bounded_output`, for a directory that already holds `baseline`
/// bytes of inputs: only what the child adds counts toward the limit.
pub(super) fn run_bounded_output_after(
    command: StdCommand,
    label: &str,
    timeout: std::time::Duration,
    output_limit: usize,
    watched_output_dir: &Path,
    baseline: u64,
) -> Result<BoundedOutput, String> {
    run_bounded(
        command,
        label,
        timeout,
        output_limit,
        Some((watched_output_dir, baseline)),
        None,
    )
}

/// Like `run_bounded_output`, and hands each stdout line to `on_stdout_line`
/// while the child runs. The callback runs on this thread, inside its run
/// scope, so it can log. Lines are best effort and stdout is still captured.
pub(super) fn run_bounded_output_observed(
    command: StdCommand,
    label: &str,
    timeout: std::time::Duration,
    output_limit: usize,
    watched_output_dir: Option<&Path>,
    on_stdout_line: Option<&mut dyn FnMut(&str)>,
) -> Result<BoundedOutput, String> {
    run_bounded(
        command,
        label,
        timeout,
        output_limit,
        watched_output_dir.map(|dir| (dir, 0)),
        on_stdout_line,
    )
}

fn run_bounded(
    mut command: StdCommand,
    label: &str,
    timeout: std::time::Duration,
    output_limit: usize,
    watched_output: Option<(&Path, u64)>,
    mut on_stdout_line: Option<&mut dyn FnMut(&str)>,
) -> Result<BoundedOutput, String> {
    use std::process::Stdio;

    crate::env::configure_silent_command(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // On Windows own the Job Object before a converter can start children.
    let mut child = crate::process_tree::spawn_independent(&mut command)
        .map_err(|e| format!("Failed to start {label}: {e}"))?;
    let pid = child.id();
    // Releases the job `spawn_independent` made, however this returns.
    let _job = crate::process_tree::ProcessJobRelease(pid);
    if pid > 0 {
        crate::process_tree::register_child_pid(pid);
    }

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (stdout_tx, stdout_rx) = std::sync::mpsc::sync_channel(1);
    let (stderr_tx, stderr_rx) = std::sync::mpsc::sync_channel(1);
    let (line_tx, line_rx) = std::sync::mpsc::sync_channel(MAX_OBSERVED_LINE_BACKLOG);
    let mut forwarder = on_stdout_line.is_some().then(|| LineForwarder {
        sender: line_tx,
        line: Vec::new(),
    });
    let stdout_thread = std::thread::spawn(move || {
        let result = stdout
            .map(|pipe| {
                drain_capped(pipe, output_limit, |bytes| {
                    if let Some(forwarder) = forwarder.as_mut() {
                        forwarder.push(bytes);
                    }
                })
            })
            .unwrap_or_default();
        if let Some(forwarder) = forwarder.as_mut() {
            forwarder.finish();
        }
        let _ = stdout_tx.send(result);
    });
    let stderr_thread = std::thread::spawn(move || {
        let result = stderr
            .map(|pipe| drain_capped(pipe, output_limit, |_| {}))
            .unwrap_or_default();
        let _ = stderr_tx.send(result);
    });

    let started = crate::run_scope::paddle::Clock::start();
    let mut last_output_scan = std::time::Instant::now();
    let result = loop {
        deliver_lines(&line_rx, &mut on_stdout_line);
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if crate::cancellation::is_cancelled() => {
                if pid > 0 {
                    crate::process_tree::kill_process(pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                break Err("Pipeline cancelled".to_string());
            }
            Ok(None) if started.elapsed() >= timeout => {
                if pid > 0 {
                    crate::process_tree::kill_process(pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("{label} timed out after {}s", timeout.as_secs()));
            }
            Ok(None) => {
                if let Err(error) = crate::pipeline::budget::review::check() {
                    if pid > 0 {
                        crate::process_tree::kill_process(pid);
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err(error);
                }
                if let Some((dir, baseline)) = watched_output {
                    if last_output_scan.elapsed() >= std::time::Duration::from_millis(250) {
                        last_output_scan = std::time::Instant::now();
                        let mut walk = crate::safety::WalkBudget::new_cancellable(
                            "Extraction output directory",
                            crate::cancellation::is_cancelled,
                        );
                        match directory_bytes_bounded(dir, &mut walk)
                            .map(|bytes| bytes.saturating_sub(baseline))
                        {
                            Ok(bytes) if bytes <= MAX_GENERATED_OUTPUT_BYTES => {}
                            Ok(bytes) => {
                                if pid > 0 {
                                    crate::process_tree::kill_process(pid);
                                }
                                let _ = child.kill();
                                let _ = child.wait();
                                break Err(format!(
                                    "{label} generated {bytes} bytes; the safety limit is {MAX_GENERATED_OUTPUT_BYTES}"
                                ));
                            }
                            Err(error) => {
                                if pid > 0 {
                                    crate::process_tree::kill_process(pid);
                                }
                                let _ = child.kill();
                                let _ = child.wait();
                                break Err(error);
                            }
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                if pid > 0 {
                    crate::process_tree::kill_process(pid);
                }
                let _ = child.kill();
                let _ = child.wait();
                break Err(format!("Failed waiting for {label}: {e}"));
            }
        }
    };

    // A successful leader can leave descendants holding its pipes. Bound the
    // drain just like provider CLIs, then terminate the still-owned group/job.
    let mut stdout_result = stdout_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .ok();
    let mut stderr_result = stderr_rx
        .recv_timeout(std::time::Duration::from_secs(1))
        .ok();
    if stdout_result.is_none() || stderr_result.is_none() {
        if pid > 0 {
            crate::process_tree::kill_process(pid);
        }
        let _ = child.kill();
        let _ = child.wait();
        if stdout_result.is_none() {
            stdout_result = stdout_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .ok();
        }
        if stderr_result.is_none() {
            stderr_result = stderr_rx
                .recv_timeout(std::time::Duration::from_secs(2))
                .ok();
        }
    }
    if pid > 0 {
        crate::process_tree::unregister_child_pid(pid);
    }
    if stdout_result.is_some() {
        let _ = stdout_thread.join();
    }
    if stderr_result.is_some() {
        let _ = stderr_thread.join();
    }
    deliver_lines(&line_rx, &mut on_stdout_line);
    // A stop can reap the process before the poll loop sees cancellation.
    if crate::cancellation::is_cancelled() {
        return Err("Pipeline cancelled".into());
    }
    let (stdout, stdout_truncated) = stdout_result
        .ok_or_else(|| format!("{label} stdout pipe did not close after termination"))?;
    let (stderr, stderr_truncated) = stderr_result
        .ok_or_else(|| format!("{label} stderr pipe did not close after termination"))?;
    let status = result?;
    Ok(BoundedOutput {
        status,
        stdout,
        stderr,
        stdout_truncated,
        stderr_truncated,
    })
}

pub(super) fn directory_bytes_bounded(
    root: &Path,
    walk: &mut crate::safety::WalkBudget,
) -> Result<u64, String> {
    let mut bytes = 0u64;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = fs::read_dir(&dir).map_err(|error| {
            format!(
                "Failed to inspect {}: {error}",
                crate::external_path::display_path(&dir)
            )
        })?;
        for entry in entries {
            walk.entry()?;
            let entry = entry.map_err(|error| format!("Failed to inspect output: {error}"))?;
            let file_type = entry
                .file_type()
                .map_err(|error| format!("Failed to inspect output: {error}"))?;
            if file_type.is_symlink() {
                continue;
            }
            if file_type.is_dir() {
                walk.directory()?;
                stack.push(entry.path());
            } else if file_type.is_file() {
                bytes = bytes.saturating_add(
                    entry
                        .metadata()
                        .map_err(|error| format!("Failed to inspect output: {error}"))?
                        .len(),
                );
            }
        }
    }
    Ok(bytes)
}

/// Case-insensitive extension check (handles .PDF, .Tex, etc.).
pub(super) fn ext_eq(path: &Path, expected: &str) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case(expected))
        .unwrap_or(false)
}

/// Compute SHA-256 hash of file contents, first 16 hex chars.
pub(crate) fn compute_hash(path: &Path) -> Result<String, String> {
    let file = open_regular_file(path)?;
    let mut reader = std::io::BufReader::new(file);
    let mut hasher = crate::sha256::Hasher::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let count = std::io::Read::read(&mut reader, &mut chunk).map_err(|e| {
            format!(
                "Failed to read {}: {e}",
                crate::external_path::display_path(path)
            )
        })?;
        if count == 0 {
            break;
        }
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".to_string());
        }
        hasher.update(&chunk[..count]);
    }
    Ok(hasher.hex()[..16].to_string())
}

/// PDFs get their own staging budget and message — the LaTeX source-closure
/// per-file cap does not apply to them (scanned documents routinely exceed
/// 32 MB), and the error must name the actual constraint.
pub(super) const MAX_STAGED_PDF_BYTES: u64 = 256 * 1024 * 1024;

/// Put the selected PDF in a private, single-purpose directory before any
/// helper child (pdftotext, pdftoppm, the Paddle sidecar, provider CLIs)
/// touches it. Granting the original parent would expose every unrelated
/// sibling in locations such as Downloads, and on macOS the in-process copy
/// is covered by the user's file-picker grant while a child reading the
/// original path needs its own TCC folder permission and can be silently
/// denied.
pub(super) fn stage_pdf_input(source: &Path, root: &Path) -> Result<PathBuf, String> {
    copy_pdf(source, root, None)
}

/// Return exactly the existing short SHA-256 representation, computed over
/// the bytes delivered to the private parser workspace.
pub(super) fn stage_hashed_pdf(source: &Path, root: &Path) -> Result<(PathBuf, String), String> {
    let mut hash = crate::sha256::Hasher::new();
    let path = copy_pdf(source, root, Some(&mut hash))?;
    Ok((path, hash.hex()[..16].to_string()))
}

fn same_pdf(before: &fs::Metadata, after: &fs::Metadata) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if (
            before.dev(),
            before.ino(),
            before.ctime(),
            before.ctime_nsec(),
        ) != (after.dev(), after.ino(), after.ctime(), after.ctime_nsec())
        {
            return false;
        }
    }
    after.is_file()
        && before.len() == after.len()
        && before
            .modified()
            .is_ok_and(|time| after.modified().ok() == Some(time))
}

fn copy_pdf(
    source: &Path,
    root: &Path,
    hash: Option<&mut crate::sha256::Hasher>,
) -> Result<PathBuf, String> {
    use std::io::{Read as _, Write as _};
    let mut file = open_regular_file(source)?;
    let before = file.metadata().map_err(|error| {
        format!(
            "Failed to inspect {}: {error}",
            crate::external_path::display_path(source)
        )
    })?;
    let len = before.len();
    if len > MAX_STAGED_PDF_BYTES {
        // Every extraction method (pdftotext included) stages through this
        // cap, so the message must not recommend one as a way around it.
        return Err(format!(
            "PDF is {} MB; PDFs above {} MB are not supported. Reduce the file size (e.g. split the PDF or downsample scanned pages) and retry",
            len / 1024 / 1024,
            MAX_STAGED_PDF_BYTES / 1024 / 1024
        ));
    }
    let name = source
        .file_name()
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| std::ffi::OsStr::new("document.pdf"));
    let destination = root.join(name);
    let error = |error: std::io::Error| {
        format!(
            "Failed to stage {}: {error}",
            crate::external_path::display_path(source)
        )
    };
    let mut out = tempfile::NamedTempFile::new_in(root).map_err(error)?;
    let mut limited = (&mut file).take(MAX_STAGED_PDF_BYTES + 1);
    let copied = if let Some(hash) = hash {
        let mut chunk = [0u8; 64 * 1024];
        let mut copied = 0;
        loop {
            let count = limited.read(&mut chunk).map_err(error)?;
            if count == 0 {
                break;
            }
            if crate::cancellation::is_cancelled() {
                return Err("Pipeline cancelled".to_string());
            }
            out.write_all(&chunk[..count]).map_err(error)?;
            hash.update(&chunk[..count]);
            copied += count as u64;
        }
        copied
    } else {
        std::io::copy(&mut limited, &mut out).map_err(error)?
    };
    if copied > MAX_STAGED_PDF_BYTES {
        return Err(format!(
            "PDF grew past the {} MB staging limit while being copied",
            MAX_STAGED_PDF_BYTES / 1024 / 1024
        ));
    }
    if copied != len
        || !same_pdf(&before, &file.metadata().map_err(error)?)
        || !same_pdf(&before, &fs::symlink_metadata(source).map_err(error)?)
    {
        return Err("PDF changed while it was being copied. Retry after the file settles.".into());
    }
    out.persist(&destination).map_err(|e| error(e.error))?;
    Ok(destination)
}

#[test]
fn staged_pdf_identity_matches_every_copied_byte() {
    let src = tempfile::tempdir().unwrap();
    let dest = tempfile::tempdir().unwrap();
    let input = src.path().join("paper.pdf");
    let data = vec![123; 64 * 1024 * 3 + 7];
    fs::write(&input, &data).unwrap();
    let (staged, hash) = stage_hashed_pdf(&input, dest.path()).unwrap();
    assert_eq!(fs::read(&staged).unwrap(), data);
    assert_eq!(hash, compute_hash(&input).unwrap());
    assert_eq!(hash, compute_hash(&staged).unwrap());
    let before = fs::metadata(&input).unwrap();
    fs::write(&input, b"replaced").unwrap();
    assert!(!same_pdf(&before, &fs::metadata(&input).unwrap()));
}

/// The only source paths exposed to orientation and review calls. A selected
/// folder is already an explicit user-granted scope. A selected file is copied
/// into a private directory, and LaTeX projects receive a bounded closure of
/// local dependencies rather than the whole containing directory.
#[derive(Debug, Default)]
pub(crate) struct ScopedSourceContext {
    pub(crate) source_path: Option<PathBuf>,
    pub(crate) read_root: Option<PathBuf>,
}

impl ScopedSourceContext {
    /// The source file and the folder a step may read, as a provider command
    /// line needs them.
    pub(crate) fn cli_roots(&self) -> (String, Option<String>) {
        let root =
            |path: &Path| crate::pipeline::cli_paths::normalize_cli_root(&path.to_string_lossy());
        (
            self.source_path
                .as_deref()
                .and_then(root)
                .unwrap_or_default(),
            self.read_root.as_deref().and_then(root),
        )
    }
}
