//! Findings read from run reports, reused while report.json is unchanged, so
//! a ledger refresh does not parse every report again.

use crate::models::FindingSet;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

const MAX_CACHED_RUNS: usize = 2_000;

#[derive(Clone, Copy, PartialEq, Eq)]
struct Signature {
    len: u64,
    modified: Option<SystemTime>,
}

type Entry = (Signature, Option<Arc<FindingSet>>);

static CACHE: LazyLock<Mutex<HashMap<String, Entry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn signature(run_id: &str) -> Option<Signature> {
    let path = crate::runs::runs_dir()
        .ok()?
        .join(run_id)
        .join("report.json");
    let metadata = std::fs::symlink_metadata(path).ok()?;
    metadata.is_file().then(|| Signature {
        len: metadata.len(),
        modified: metadata.modified().ok(),
    })
}

/// The run's canonical findings, read from report.json only when its size or
/// modification time changed since the last refresh.
pub(super) fn canonical_findings(run_id: &str) -> Result<Option<Arc<FindingSet>>, String> {
    crate::runs::validate_run_id(run_id)?;
    // Taken before reading, so a report rewritten mid-read is read again later.
    let before = signature(run_id);
    if let Some(before) = before {
        let cache = CACHE.lock().unwrap_or_else(|error| error.into_inner());
        if let Some((cached, findings)) = cache.get(run_id) {
            if *cached == before {
                return Ok(findings.clone());
            }
        }
    }
    let report = super::read_run_report(run_id)?;
    let findings = crate::findings::canonical_findings(&report).map(Arc::new);
    if let Some(before) = before {
        let mut cache = CACHE.lock().unwrap_or_else(|error| error.into_inner());
        if cache.len() >= MAX_CACHED_RUNS && !cache.contains_key(run_id) {
            cache.clear();
        }
        cache.insert(run_id.to_string(), (before, findings.clone()));
    }
    Ok(findings)
}
