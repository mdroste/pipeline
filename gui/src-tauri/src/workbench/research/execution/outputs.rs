//! Declared-output checks, immutable adoption, and observed dependency evidence.

use super::file_identity::hash_regular_file;
use super::types::ExecutionProfile;
use crate::workbench::research::blobs::{copy_approved_input, copy_immutable_within};
use crate::workbench::research::{new_id, now, open_connection};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use rusqlite::params;
use serde_json::{json, Value};
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

pub(in crate::workbench::research) fn validate_execution_outputs(
    profile: &ExecutionProfile,
    outcome: &str,
) -> (Value, bool) {
    let mut checks = Vec::new();
    let mut valid = outcome == "completed";
    for relative in &profile.outputs {
        let path = Path::new(&profile.cwd).join(relative);
        let present = path.is_file();
        checks.push(json!({"path":relative,"present":present}));
        valid &= present;
    }
    if profile.adapter == "latex" {
        let pdf = profile.outputs.iter().any(|path| {
            path.to_ascii_lowercase().ends_with(".pdf")
                && Path::new(&profile.cwd).join(path).is_file()
        });
        checks.push(json!({"check":"compiledPdf","passed":pdf}));
        valid &= pdf;
    }
    if profile.adapter == "stata" {
        let mut found_log = false;
        let mut clean = true;
        let mut logs = Vec::new();
        for relative in profile
            .outputs
            .iter()
            .filter(|path| path.to_ascii_lowercase().ends_with(".log"))
        {
            found_log = true;
            // Only a regular file is opened: anything else at a declared log
            // path, such as a FIFO, would block the read.
            let path = Path::new(&profile.cwd).join(relative);
            match path.is_file().then(|| read_log(&path)).flatten() {
                Some(log) => {
                    let errors = stata_log_errors(&log);
                    clean &= errors.is_empty();
                    logs.push(json!({"path":relative,"errors":errors}));
                }
                None => {
                    clean = false;
                    logs.push(json!({"path":relative,"readable":false}));
                }
            }
        }
        clean &= found_log;
        checks.push(json!({"check":"stataLogHasNoErrorCode","passed":clean,"logs":logs}));
        valid &= clean;
    }
    (json!({"passed":valid,"checks":checks}), valid)
}

/// Why a run that exited normally still failed Pipeline's own checks, in words
/// a researcher can act on. Read from the checks `validate_execution_outputs`
/// recorded, so the receipt and its explanation can't disagree.
pub(in crate::workbench::research) fn failure_reasons(
    checks: &Value,
    inputs_changed: bool,
    stale_outputs: &[String],
) -> Vec<String> {
    let mut reasons = Vec::new();
    let mut missing = Vec::new();
    for check in checks["checks"].as_array().into_iter().flatten() {
        if let (Some(path), Some(false)) = (check["path"].as_str(), check["present"].as_bool()) {
            missing.push(path.to_string());
            reasons.push(format!("The command did not write {path}."));
        }
    }
    let missing_pdf = missing
        .iter()
        .any(|path| path.to_ascii_lowercase().ends_with(".pdf"));
    for check in checks["checks"].as_array().into_iter().flatten() {
        match (check["check"].as_str(), check["passed"].as_bool()) {
            (Some("compiledPdf"), Some(false)) if !missing_pdf => reasons
                .push("No compiled PDF was found. Add the PDF to the profile's outputs.".into()),
            (Some("stataLogHasNoErrorCode"), Some(false)) => {
                let logs = check["logs"].as_array().map(Vec::as_slice).unwrap_or(&[]);
                if logs.is_empty() {
                    reasons.push("No Stata log is listed as an output, so Pipeline can't check the run for errors. Add the .log file to the profile's outputs.".into());
                }
                for log in logs {
                    let path = log["path"].as_str().unwrap_or("the log");
                    if log["readable"] == false {
                        if !missing.iter().any(|m| m == path) {
                            reasons.push(format!("Pipeline couldn't read the Stata log {path}."));
                        }
                        continue;
                    }
                    for error in log["errors"].as_array().into_iter().flatten() {
                        let code = &error["code"];
                        reasons.push(match error["message"].as_str() {
                            Some(message) => {
                                format!("The Stata log {path} reports r({code}): {message}")
                            }
                            None => format!("The Stata log {path} reports error r({code})."),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    if !stale_outputs.is_empty() {
        reasons.push(format!(
            "The command finished without rewriting {}, so Pipeline can't confirm {} the current inputs. Delete the old output and run this again.",
            stale_outputs.join(", "),
            if stale_outputs.len() > 1 { "they match" } else { "it matches" }
        ));
    }
    if inputs_changed {
        reasons.push("A declared input changed while the command ran, so the results may not match the inputs. If the script writes to one of its inputs, list that file as an output instead.".into());
    }
    reasons.truncate(20);
    reasons
}

const STATA_LOG_LIMIT: u64 = 256 * 1024 * 1024;

/// Read a log as lossy UTF-8 (Stata 13 and earlier write Latin-1 logs). A link
/// or anything but a regular file is unreadable.
fn read_log(path: &Path) -> Option<String> {
    let file = crate::safety::open_regular_file(path).ok()?;
    let mut bytes = Vec::new();
    file.take(STATA_LOG_LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= STATA_LOG_LIMIT).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

/// Stata return codes (`r(###);` on a line of their own) with the nearest
/// preceding message line. Batch logs repeat the code after "end of do-file",
/// so identical code/message pairs are reported once.
pub(super) fn stata_log_errors(log: &str) -> Vec<Value> {
    static STATA_ERROR_CODE: OnceLock<regex::Regex> = OnceLock::new();
    let error_code = STATA_ERROR_CODE.get_or_init(|| {
        regex::Regex::new(r"^r\(([0-9]+)\);\s*$").expect("static Stata error-code regex")
    });
    let mut errors: Vec<Value> = Vec::new();
    let mut previous: Option<&str> = None;
    for line in log.lines() {
        let trimmed = line.trim_end();
        if let Some(code) = error_code
            .captures(trimmed)
            .and_then(|captures| captures[1].parse::<u32>().ok())
        {
            let message = previous.map(|text| text.chars().take(300).collect::<String>());
            let entry = json!({"code":code,"message":message});
            if !errors.contains(&entry) && errors.len() < 20 {
                errors.push(entry);
            }
            continue;
        }
        let content = trimmed.trim();
        if !content.is_empty() && content != "end of do-file" && !content.starts_with("--Break--") {
            previous = Some(content);
        }
    }
    errors
}

/// Largest single output copied into private storage.
const OUTPUT_RETENTION_LIMIT: u64 = 200 * 1024 * 1024;

/// A file copied into private storage whose artifact row is not written yet.
struct Copied {
    relative: String,
    hash: String,
    size: u64,
    suffix: String,
    destination: std::path::PathBuf,
    source: std::path::PathBuf,
}

/// Declared files hashed and copied into private storage, with no database
/// work, so a long copy holds no database worker. The rows naming the copies
/// are written by `StagedFiles::record` under the same storage gate.
pub(in crate::workbench::research) struct StagedFiles {
    copied: Vec<Copied>,
    not_retained: Vec<Value>,
}

/// Keeps what it can and reports the rest, so that nothing about one file can
/// cost a finished run its logs and outcome. Each entry in `notRetained` says
/// why; it carries the hash whenever the file could be read as itself.
fn stage_files(
    store: &Store,
    cwd: &str,
    files: &[String],
    limit: u64,
    approved: Option<&Value>,
) -> StagedFiles {
    let mut remaining = limit;
    let mut copied = Vec::new();
    let mut not_retained = Vec::new();
    for (index, relative) in files.iter().enumerate() {
        let source = Path::new(cwd).join(relative);
        if approved.is_none() && !source.is_file() {
            continue;
        }
        let (hash, size) = match hash_regular_file(&source) {
            Ok(identity) => identity,
            Err(problem) => {
                not_retained.push(
                    json!({"path":relative,"reason":format!("This file {}", problem.reason())}),
                );
                continue;
            }
        };
        if let Some(manifest) = approved {
            let entry = &manifest["files"][index];
            if entry["path"].as_str() != Some(relative.as_str())
                || entry["contentHash"].as_str() != Some(hash.as_str())
                || entry["sizeBytes"] != size
                || size > remaining
            {
                not_retained.push(json!({"path":relative,"reason":"Declared inputs changed after authorization or exceed the snapshot budget."}));
                break;
            }
            remaining -= size;
        }
        if size > limit {
            not_retained.push(json!({"path":relative,"contentHash":hash,"sizeBytes":size,"reason":format!("Larger than the {} MiB limit for kept files", limit / (1024 * 1024))}));
            continue;
        }
        let suffix = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or("bin")
            .to_string();
        let destination = store
            .root_path()
            .join("blobs")
            .join(format!("{hash}.{suffix}"));
        let copy = if approved.is_some() {
            copy_approved_input(&source, &destination, &hash, size)
        } else {
            copy_immutable_within(&source, &destination, &hash, limit)
        };
        match copy {
            Ok(()) => copied.push(Copied {
                relative: relative.clone(),
                hash,
                size,
                suffix,
                destination,
                source,
            }),
            Err(error) => not_retained.push(
                json!({"path":relative,"contentHash":hash,"sizeBytes":size,"reason":error.message}),
            ),
        }
    }
    StagedFiles {
        copied,
        not_retained,
    }
}

fn record_artifact(store: &Store, workspace_id: &str, file: &Copied) -> WorkbenchResult<String> {
    let artifact_id = new_id("artifact")?;
    open_connection(store)?.execute("INSERT OR IGNORE INTO artifacts (id, workspace_id, content_hash, media_kind, size_bytes, origin, storage_reference, original_path, created_at) VALUES (?1, ?2, ?3, ?4, ?5, 'research_execution', ?6, ?7, ?8)", params![artifact_id, workspace_id, file.hash, file.suffix, file.size as i64, file.destination.to_string_lossy(), file.source.to_string_lossy(), now()]).map_err(|error| WorkbenchError::storage("Failed to adopt execution artifact", error))?;
    open_connection(store)?
        .query_row(
            "SELECT id FROM artifacts WHERE workspace_id=?1 AND content_hash=?2 AND media_kind=?3",
            params![workspace_id, file.hash, file.suffix],
            |row| row.get(0),
        )
        .map_err(|e| WorkbenchError::storage("Failed to resolve adopted artifact", e))
}

impl StagedFiles {
    /// Writes the artifact rows and returns the manifest the receipt keeps.
    pub(in crate::workbench::research) fn record(
        self,
        store: &Store,
        workspace_id: &str,
        execution_id: &str,
    ) -> Value {
        let mut adopted = Vec::new();
        let mut not_retained = self.not_retained;
        for file in &self.copied {
            match record_artifact(store, workspace_id, file) {
                Ok(artifact_id) => adopted.push(json!({"path":file.relative,"contentHash":file.hash,"sizeBytes":file.size,"artifactId":artifact_id,"sourceExecutionId":execution_id})),
                Err(error) => not_retained.push(json!({"path":file.relative,"contentHash":file.hash,"sizeBytes":file.size,"reason":error.message})),
            }
        }
        let mut manifest = json!({"artifacts":adopted});
        if !not_retained.is_empty() {
            manifest["notRetained"] = json!(not_retained);
        }
        manifest
    }
}

/// Copies a finished run's declared outputs into private storage. Needs the
/// storage gate, not a database worker.
pub(in crate::workbench::research) fn stage_execution_outputs(
    store: &Store,
    profile: &ExecutionProfile,
) -> StagedFiles {
    stage_files(
        store,
        &profile.cwd,
        &profile.outputs,
        OUTPUT_RETENTION_LIMIT,
        None,
    )
}

pub(super) fn snapshot_execution_inputs(
    store: &Store,
    profile: &ExecutionProfile,
    execution_id: &str,
    manifest: &Value,
    budget: u64,
) -> Value {
    let staged = stage_files(store, &profile.cwd, &profile.inputs, budget, Some(manifest));
    if !staged.not_retained.is_empty() {
        return json!({"artifacts":[],"notRetained":staged.not_retained});
    }
    staged.record(store, &profile.workspace_id, execution_id)
}

/// TeX recorder observations are evidence of files opened on this run, not a closure.
pub(super) fn observed_dependencies(profile: &ExecutionProfile) -> Value {
    let mut paths = std::collections::BTreeSet::new();
    let mut truncated = false;
    for name in profile.outputs.iter().filter(|s| s.ends_with(".fls")) {
        let Ok(file) = crate::safety::open_regular_file(&Path::new(&profile.cwd).join(name)) else {
            continue;
        };
        let mut bytes = Vec::new();
        if file.take(512 * 1024 + 1).read_to_end(&mut bytes).is_err() {
            continue;
        }
        truncated |= bytes.len() > 512 * 1024;
        for line in String::from_utf8_lossy(&bytes[..bytes.len().min(512 * 1024)]).lines() {
            if let Some(path) = line.strip_prefix("INPUT ") {
                if paths.len() >= 1024 {
                    truncated = true;
                    break;
                }
                paths.insert(path.to_string());
            }
        }
    }
    json!({"method":"TeX recorder when declared as output","paths":paths,"truncated":truncated,"coverage":"observed on this run; not a complete dependency closure"})
}
