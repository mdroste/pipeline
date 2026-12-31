//! Built-in workflows added after the built-ins became read-only.
//!
//! A workflow's ID comes from its name, so a researcher may already have one
//! under the ID of a built-in that a new release adds, and every launch
//! rewrites the built-in files. The first launch with such a built-in keeps
//! that workflow as a copy and records that the ID is Pipeline's from then on.

use super::super::builtins::{PANGRAM_CHECK_ID, SLIDE_REVIEW_ID};
use super::super::{
    matches_stock, restore_profile_bytes, ProfileData, BUILTIN_PROFILES, DECLAUDE_ID,
    GRANT_REVIEW_ID, PAPER_REVIEW_ID,
};
use super::read_only::{self, keep_customization_as_copy};
use std::fs;
use std::path::Path;

/// The built-in IDs this store gave to Pipeline, one per line.
const RECORD: &str = ".adopted-builtins-v1";

/// What a store with the read-only marker and no record had surely adopted:
/// the built-ins of the first release that wrote the marker.
const BEFORE_RECORD: &[&str] = &[
    PAPER_REVIEW_ID,
    SLIDE_REVIEW_ID,
    GRANT_REVIEW_ID,
    DECLAUDE_ID,
];

/// Keep a researcher's workflow that has the ID of a built-in this store has
/// not adopted yet. Runs before anything rewrites the built-in files.
pub(in crate::pipeline_config) fn adopt_new_builtins(
    profiles: &Path,
    switch: &impl Fn(&str, &str) -> Result<bool, String>,
) -> Result<(), String> {
    // Until this marker exists, nothing overwrites a built-in file.
    if !profiles.join(read_only::MARKER).exists() {
        return Ok(());
    }
    let recorded = fs::read_to_string(profiles.join(RECORD)).ok();
    if recorded.as_deref() == Some(record_text().as_str()) {
        return Ok(());
    }
    let adopted: Vec<&str> = match &recorded {
        Some(text) => text.lines().collect(),
        None => BEFORE_RECORD.to_vec(),
    };
    for id in BUILTIN_PROFILES {
        if !adopted.contains(id) {
            keep_customization_as_copy(profiles, id, written_by_pipeline, switch)?;
        }
    }
    record_adopted(profiles)
}

/// Whether the file of a built-in without a record is Pipeline's own. Pangram
/// Check joined the built-ins before stores kept a record, so the marker alone
/// cannot tell. Its analyzer came out in the same release, so no workflow
/// saved before that can hold it; unlike a comparison with the definition,
/// this does not depend on the texts in the researcher's prompts folder.
fn written_by_pipeline(id: &str, saved: &ProfileData, stock: &ProfileData) -> bool {
    let runs_pangram = || {
        matches!(saved.steps.as_slice(), [step]
            if step.analyzer.as_ref().is_some_and(|spec| spec.id == crate::pangram::ANALYZER))
    };
    matches_stock(id, saved, stock) || (id == PANGRAM_CHECK_ID && runs_pangram())
}

fn record_text() -> String {
    BUILTIN_PROFILES.join("\n") + "\n"
}

/// Record this release's built-ins, and only those: in a release without one
/// of them that ID is an ordinary workflow, which the researcher may edit.
pub(super) fn record_adopted(profiles: &Path) -> Result<(), String> {
    let record = profiles.join(RECORD);
    restore_profile_bytes(&record, record_text().as_bytes()).map_err(|error| {
        format!(
            "Failed to record the built-in workflows in '{}': {error}",
            crate::external_path::display_path(&record)
        )
    })
}

#[cfg(test)]
mod tests;
