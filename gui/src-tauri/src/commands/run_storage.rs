//! A run's folder: room for it on the drive, making it, saving how the run ended,
//! and clearing old ones.
use super::PipelineReport;
use std::io::Write;

const MIN_RUN_HEADROOM_BYTES: u64 = 512 * 1024 * 1024;

/// Verify that the durable run store is writable before extraction or model
/// work begins. A source-size multiplier covers temporary extraction assets;
/// the fixed floor protects no-input and small-document runs.
pub(super) fn preflight_run_storage(input: &std::path::Path) -> Result<(), String> {
    let root = crate::runs::runs_dir()?;
    let source_bytes = input
        .metadata()
        .ok()
        .filter(|metadata| metadata.is_file())
        .map(|metadata| metadata.len())
        .unwrap_or(0);
    let required = MIN_RUN_HEADROOM_BYTES.max(source_bytes.saturating_mul(4));
    if let Ok(available) = crate::disk_space::available_space(&root) {
        if available < required {
            return Err(format!(
                "Pipeline needs at least {:.1} GB of free space to prepare and durably save this run; {:.1} GB is available.",
                required as f64 / 1_000_000_000.0,
                available as f64 / 1_000_000_000.0,
            ));
        }
    }

    probe_durable_writes(&root)
}

/// One small durable write, flushed the way every run record will be.
fn probe_durable_writes(root: &std::path::Path) -> Result<(), String> {
    use std::io::Write as _;

    let mut probe = tempfile::NamedTempFile::new_in(root)
        .map_err(|error| format!("Run history is not writable: {error}"))?;
    probe
        .write_all(b"pipeline-run-storage-probe\n")
        .map_err(|error| format!("Run history is not writable: {error}"))?;
    probe
        .flush()
        .and_then(|()| crate::safety::sync_file(probe.as_file()))
        .map_err(|error| format!("Run history cannot be durably synced: {error}"))?;
    // Every saved record also flushes its folder, so a volume that cannot do
    // that must say so here rather than at the first manifest.
    #[cfg(unix)]
    std::fs::File::open(root)
        .and_then(|directory| crate::safety::sync_file(&directory))
        .map_err(|error| format!("Run history cannot be durably synced: {error}"))?;
    Ok(())
}

/// Create the required persistent workspace shared by fresh runs and re-runs.
/// A run never falls back to an unsaved execution path.
pub(super) fn create_run_workspace(
    app: &crate::emit::EventBus,
    paper_hash: &str,
    pending_meta: crate::runs::RunFinishMeta,
    preprocessing_log: Option<&std::path::Path>,
) -> Result<(crate::runs::RunWriter, String), String> {
    let writer = super::run_queue::waiting::leaving_for_folder(|| {
        let mut writer = crate::runs::RunWriter::create_unique(paper_hash)
            .map_err(|error| format!("Could not create the durable run workspace: {error}"))?;
        writer
            .set_pending_meta(pending_meta)
            .map_err(|error| format!("Could not initialize the durable run manifest: {error}"))?;
        crate::run_scope::current().set_run_id(Some(writer.run_id().to_string()));
        Ok(writer)
    })?;

    super::orchestration::mark_run(writer.dir())?;
    match adopt_run_log(&writer.dir().join("logs"), preprocessing_log) {
        Ok(file) => crate::pipeline::logging::set_log_sink(Some(file)),
        Err(error) => {
            let kept = preprocessing_log
                .map(|path| {
                    format!(
                        " The preprocessing log stays at {}.",
                        crate::external_path::display_path(path)
                    )
                })
                .unwrap_or_default();
            crate::pipeline::logging::emit(
                app,
                format!("WARNING: could not open run log file: {error}.{kept}"),
            );
        }
    }

    let dir = writer.dir().join("artifacts");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("Could not create the durable artifact directory: {error}"))?;
    let artifact_dir = crate::pipeline::cli_paths::normalize_cli_root(&dir.to_string_lossy())
        .unwrap_or_else(|| dir.to_string_lossy().replace('\\', "/"));
    crate::pipeline::api_common::reset_write_budget();
    Ok((writer, artifact_dir))
}

/// Run one review. When it stops without a report, close the record of its
/// folder: why it stopped, how long it took, its log, and its finished steps.
pub(super) async fn closing_stopped_run(
    review: impl std::future::Future<Output = Result<serde_json::Value, String>>,
) -> Result<serde_json::Value, String> {
    let start = std::time::Instant::now();
    let result = Box::pin(review).await;
    if let Err(error) = &result {
        if let Some(run_id) = crate::run_scope::current().run_id() {
            let reason = error.clone();
            let elapsed = start.elapsed();
            let closed = crate::run_scope::blocking(move || {
                crate::runs::close_stopped_run(&run_id, &reason, elapsed)
            });
            if let Err(error) = closed.await {
                eprintln!("The stopped review's record needs attention: {error}");
            }
        }
    }
    result
}

/// Open the run's `logs/run.log`, starting it with the preprocessing log.
/// The preprocessing log is removed only once its copy is in place and the
/// run log is open; on any failure it stays where it is.
fn adopt_run_log(
    logs_dir: &std::path::Path,
    preprocessing_log: Option<&std::path::Path>,
) -> std::io::Result<std::fs::File> {
    let log_path = logs_dir.join("run.log");
    std::fs::create_dir_all(logs_dir)?;
    if let Some(source) = preprocessing_log {
        std::fs::copy(source, &log_path)?;
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)?;
    if let Some(source) = preprocessing_log {
        let _ = std::fs::remove_file(source);
    }
    Ok(file)
}

/// Begin mirroring logs before extraction has produced a paper hash/run
/// directory. Failed extractions retain this transcript under
/// the active data folder's logs/preprocessing; successful runs adopt it as run.log.
pub(super) fn start_preprocessing_log() -> Option<std::path::PathBuf> {
    let root = crate::storage::data_root()
        .ok()?
        .join("logs")
        .join("preprocessing");
    std::fs::create_dir_all(&root).ok()?;
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S-%3f");
    let path = root.join(format!("extract-{stamp}-{}.log", std::process::id()));
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&path)
        .ok()?;
    crate::pipeline::logging::set_log_sink(Some(file));

    // Retain a bounded set of failed/pre-run transcripts. Successful ones are
    // moved into their run directory below.
    if let Ok(entries) = std::fs::read_dir(&root) {
        let mut files: Vec<_> = entries
            .flatten()
            .filter_map(|entry| {
                let metadata = entry.metadata().ok()?;
                metadata.is_file().then_some((
                    metadata.modified().unwrap_or(std::time::UNIX_EPOCH),
                    entry.path(),
                ))
            })
            .collect();
        files.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
        for (_, stale) in files.into_iter().skip(20) {
            let _ = std::fs::remove_file(stale);
        }
    }
    Some(path)
}

pub(super) fn write_run_input_file(
    root: &std::path::Path,
    prefix: &str,
    suffix: &str,
    content: &str,
    label: &str,
) -> Result<(tempfile::NamedTempFile, String), String> {
    let mut file = tempfile::Builder::new()
        .prefix(prefix)
        .suffix(suffix)
        .tempfile_in(root)
        .map_err(|error| format!("Failed to create {label} temp file: {error}"))?;
    let clean_content = crate::safety::strip_span_tags(content);
    file.write_all(clean_content.as_bytes())
        .map_err(|error| format!("Failed to write {label} temp file: {error}"))?;
    file.flush()
        .map_err(|error| format!("Failed to flush {label} temp file: {error}"))?;
    let path = crate::pipeline::cli_paths::normalize_cli_root(&file.path().to_string_lossy())
        .ok_or_else(|| format!("Failed to resolve {label} temp file"))?;
    Ok((file, path))
}

/// Write a completed run's artifacts and manifest into the run directory:
/// numbered per-step files, `report.md`, `report.json` (structured, for resume),
/// any model-written files, the console log, and the manifest. Returns the run
/// id on success. Shared by fresh runs and re-runs.
pub(super) fn finalize_run(
    app: &crate::emit::EventBus,
    mut w: crate::runs::RunWriter,
    report: &PipelineReport,
    markdown: &str,
    meta: crate::runs::RunFinishMeta,
) -> Result<String, String> {
    let outputs = report.outputs();
    for (i, output) in outputs.iter().enumerate() {
        let slug = output
            .step_id
            .replace('/', "_")
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let (extension, contents) = if output.structured_json {
            ("json", std::borrow::Cow::Borrowed(output.raw_text.as_str()))
        } else {
            let header = format!(
                "# {}\n\n**Phase**: {} · **Agent**: {}\n\n---\n\n",
                output.step_label,
                output.phase,
                if output.agent.is_empty() {
                    "default"
                } else {
                    &output.agent
                },
            );
            (
                "md",
                std::borrow::Cow::Owned(format!("{}{}", header, output.raw_text)),
            )
        };
        let rel = format!("artifacts/{:02}_{}.{}", i + 1, slug, extension);
        w.add_text(&rel, &output.step_label, "step", &contents)
            .map_err(|error| {
                format!(
                    "Could not durably save step '{}': {error}",
                    output.step_label
                )
            })?;
    }
    w.add_text("report.md", "Report", "report", markdown)
        .and_then(|()| crate::runs::sync_run_file(&w.dir().join("report.md")))
        .map_err(|error| format!("Could not durably save report.md: {error}"))?;
    if let Some(findings) = report.products.findings.as_ref() {
        serde_json::to_string_pretty(findings)
            .map_err(|error| format!("Failed to serialize findings: {error}"))
            .and_then(|json| w.add_text("findings.json", "Findings", "product", &json))
            .and_then(|()| crate::runs::sync_run_file(&w.dir().join("findings.json")))
            .map_err(|error| format!("Could not durably save findings.json: {error}"))?;
    }
    for product in &report.products.named {
        let extension = if product.viewer == "json" || !product.content.is_string() {
            "json"
        } else if product.viewer == "markdown" {
            "md"
        } else {
            "txt"
        };
        let contents = if extension == "json" {
            serde_json::to_string_pretty(&product.content).map_err(|error| {
                format!("Failed to serialize product '{}': {error}", product.key)
            })?
        } else {
            product.content.as_str().unwrap_or_default().to_string()
        };
        let rel_path = format!("products/{}.{}", product.key, extension);
        w.add_text(&rel_path, &product.key, "product", &contents)
            .and_then(|()| crate::runs::sync_run_file(&w.dir().join(&rel_path)))
            .map_err(|error| {
                format!(
                    "Could not durably save named product '{}': {error}",
                    product.key
                )
            })?;
    }
    // Structured report, so a re-run can reload prior step outputs. It must be
    // fsynced before the checkpoint directory below is removed.
    crate::runs::serialize_report(report)
        .and_then(|json| w.add_bytes("report.json", "Report data", "context", &json))
        .and_then(|()| crate::runs::sync_run_file(&w.dir().join("report.json")))
        .map_err(|error| format!("Could not durably save report.json: {error}"))?;
    // Structured checkpoints are only needed until report.json is durable.
    // Keep the final artifact tree uncluttered; interrupted runs retain their
    // checkpoint directory for recovery and inspection.
    let checkpoint_dir = w.dir().join("artifacts").join("checkpoints");
    if checkpoint_dir.exists() {
        std::fs::remove_dir_all(&checkpoint_dir)
            .map_err(|error| format!("Could not retire completed step checkpoints: {error}"))?;
    }
    let preserved_responses = w.register_unlisted("artifacts/agent-responses", "agent_response");
    if preserved_responses > 0 {
        crate::pipeline::logging::emit(
            app,
            format!("Registered {preserved_responses} preserved agent response(s)"),
        );
    }
    // Listed apart from accepted files, which an export may share.
    w.register_unlisted(
        crate::pipeline::unit_files::REJECTED_FILES_DIR,
        "rejected_files",
    );
    let extra_files = w.register_unlisted("artifacts", "files");
    if extra_files > 0 {
        crate::pipeline::logging::emit(
            app,
            format!("Registered {extra_files} model-written supporting files"),
        );
    }
    match w.compact_page_artifacts() {
        Ok(count) if count > 0 => {
            crate::pipeline::logging::emit(
                app,
                format!("Compacted {count} page records into one lazy artifact index"),
            );
        }
        Ok(_) => {}
        Err(error) => {
            // Keep the ordinary per-page manifest entries as a compatible
            // fallback if an imported or legacy filename is irregular.
            crate::pipeline::logging::emit(
                app,
                format!("WARNING: could not compact page artifact index: {error}"),
            );
        }
    }
    // Close the console transcript before registering it so the file is complete.
    crate::pipeline::logging::set_log_sink(None);
    let _ = w.register_existing("logs/run.log", "Console log", "context");

    w.finish(meta)
        .map(|manifest| manifest.run_id)
        .map_err(|error| format!("Could not publish the final run manifest: {error}"))
}

/// Purge old runs beyond the retention cap (0 = keep all), logging how many.
/// Runs that have expired in Trash are deleted whatever the cap.
pub(super) fn enforce_retention(app: &crate::emit::EventBus, keep: usize, max_bytes: u64) {
    empty_expired_trash(app);
    if keep == 0 && max_bytes == 0 {
        return;
    }
    match crate::runs::purge_runs_with_limits(keep, max_bytes) {
        Ok(n) if n > 0 => {
            crate::pipeline::logging::emit(
                app,
                format!("Moved {n} old run(s) to Trash to satisfy history retention limits"),
            );
        }
        Ok(_) => {}
        Err(error) => {
            // A swallowed failure here means the retention caps silently stop
            // being enforced. Surface it everywhere reachable.
            let line = format!("WARNING: run-history retention could not be enforced: {error}");
            eprintln!("{line}");
            crate::pipeline::logging::emit(app, line);
        }
    }
}

fn empty_expired_trash(app: &crate::emit::EventBus) {
    match crate::runs::empty_expired_trash() {
        Ok(n) if n > 0 => {
            crate::pipeline::logging::emit(
                app,
                format!(
                    "Permanently deleted {n} report(s) that were in Trash for {} days",
                    crate::runs::TRASH_RETENTION_DAYS
                ),
            );
        }
        Ok(_) => {}
        Err(error) => {
            let line = format!("WARNING: {error}");
            eprintln!("{line}");
            crate::pipeline::logging::emit(app, line);
        }
    }
}

#[cfg(all(test, unix))]
mod durable_write_tests {
    use super::*;

    /// A share that refuses `F_FULLFSYNC` keeps working through a plain flush,
    /// and one that refuses both is named before any work begins.
    #[test]
    fn the_preflight_flushes_the_way_a_run_record_will() {
        let folder = tempfile::tempdir().unwrap();
        crate::safety::simulate_sync_failure(Some((libc::ENOTSUP, false)));
        let adapted = probe_durable_writes(folder.path());
        crate::safety::simulate_sync_failure(Some((libc::ENOTSUP, true)));
        let refused = probe_durable_writes(folder.path());
        crate::safety::simulate_sync_failure(None);
        assert_eq!(adapted, Ok(()));
        assert!(refused
            .unwrap_err()
            .contains("Run history cannot be durably synced"));
    }
}

#[cfg(test)]
mod run_log_tests {
    use super::adopt_run_log;

    #[test]
    fn the_preprocessing_log_is_removed_only_after_the_run_log_has_it() {
        let temp = tempfile::tempdir().unwrap();
        let preprocessing = temp.path().join("extract.log");
        std::fs::write(&preprocessing, "extracted\n").unwrap();

        // A logs folder under a regular file cannot be created.
        let blocked = temp.path().join("run-file");
        std::fs::write(&blocked, "file").unwrap();
        assert!(adopt_run_log(&blocked.join("logs"), Some(&preprocessing)).is_err());
        assert!(preprocessing.is_file());

        let logs = temp.path().join("run").join("logs");
        drop(adopt_run_log(&logs, Some(&preprocessing)).unwrap());
        assert!(!preprocessing.exists());
        assert_eq!(
            std::fs::read_to_string(logs.join("run.log")).unwrap(),
            "extracted\n"
        );
    }
}
