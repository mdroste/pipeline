//! Deterministic step identity and output directories.
use super::schedule::base_id;
use crate::{pipeline::cli_paths::normalize_cli_root, runs::step_slug};

// ── Artifact write handoff ──────────────────────────────────────────

/// Allocate one producer-owned write root. Parallel agents and fan-out units
/// never share a writable namespace.
pub(super) fn step_write_dir(
    run_artifact_dir: Option<&str>,
    step_key: &str,
) -> Result<Option<String>, String> {
    let Some(root) = run_artifact_dir else {
        return Ok(None);
    };
    let base = base_id(step_key);
    let directory = std::path::Path::new(root)
        .join("by-step")
        .join(step_slug(base))
        .join(step_slug(step_key));
    std::fs::create_dir_all(&directory).map_err(|error| {
        format!("Failed to create artifact directory for step '{step_key}': {error}")
    })?;
    Ok(Some(
        normalize_cli_root(&directory.to_string_lossy())
            .unwrap_or_else(|| directory.to_string_lossy().replace('\\', "/")),
    ))
}
