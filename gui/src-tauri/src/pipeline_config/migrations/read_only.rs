//! Built-in review designs became read-only. Edits an earlier release saved
//! into a built-in move to a design of their own, and Paper Review (Fast)
//! retires.

use super::super::persistence::read_profile_at;
use super::super::{
    builtin_stock, customized_copy, matches_stock, profile_id_for, restore_profile_bytes,
    retired_builtin_stock, BUILTIN_PROFILES, PAPER_REVIEW_FAST_ID,
};
use super::retirement::{archive_profile_file, archive_retired_profile};
use std::fs;
use std::path::Path;

pub(super) const MARKER: &str = ".read-only-builtins-v1";

/// Run once, after every other catalog migration has brought the built-ins to
/// the current format, so only a researcher's own changes count as edits.
/// Until this marker exists, nothing overwrites a built-in file.
pub(super) fn migrate(profiles: &Path) -> Result<(), String> {
    let marker = profiles.join(MARKER);
    if marker.exists() {
        return Ok(());
    }
    for id in BUILTIN_PROFILES {
        keep_customization_as_copy(profiles, id)?;
    }
    retire_fast_review(profiles)?;
    fs::write(&marker, b"read-only-builtins\n").map_err(|error| {
        format!(
            "Failed to record the read-only built-ins migration '{}': {error}",
            crate::file_viewer::display_path(&marker)
        )
    })
}

/// Save a customized built-in as a design of its own, and keep it active if it
/// was. The built-in file itself is rewritten to the shipped definition later,
/// by `refresh_builtin_profiles`.
fn keep_customization_as_copy(profiles: &Path, id: &str) -> Result<(), String> {
    let Some(stock) = builtin_stock(id) else {
        return Ok(());
    };
    let path = profiles.join(format!("{id}.json"));
    if !path.exists() {
        return Ok(());
    }
    let saved = match read_profile_at(&path, id) {
        Ok((saved, _)) => saved,
        Err(error) => {
            // Not something Pipeline can read as a design: keep every byte
            // in the archive rather than guess at it.
            eprintln!("WARNING: archived built-in '{id}' it could not read: {error}");
            return archive_profile_file(profiles, &path, id);
        }
    };
    if matches_stock(id, &saved, &stock) {
        return Ok(());
    }
    let copy = customized_copy(id, saved, &stock);
    let copy_id = profile_id_for(&copy.name, "customized", profiles)?;
    let destination = profiles.join(format!("{copy_id}.json"));
    // Written as saved, without the validator: a customization that needs
    // repair is listed as needing repair rather than lost.
    let json = serde_json::to_string_pretty(&copy).map_err(|e| format!("Serialize error: {e}"))?;
    restore_profile_bytes(&destination, json.as_bytes()).map_err(|error| {
        format!(
            "Failed to save the customized copy of '{id}' as '{}': {error}",
            crate::file_viewer::display_path(&destination)
        )
    })?;
    let _ = crate::settings::replace_active_profile_if(id, &copy_id);
    Ok(())
}

/// Paper Review (Fast) leaves the catalog. A stock copy goes to the archive
/// and its ID resolves to Paper Review; a customized one stays where it is,
/// now an ordinary design the researcher can edit or delete.
fn retire_fast_review(profiles: &Path) -> Result<(), String> {
    let path = profiles.join(format!("{PAPER_REVIEW_FAST_ID}.json"));
    if path.exists() {
        let customized = match (
            read_profile_at(&path, PAPER_REVIEW_FAST_ID),
            retired_builtin_stock(PAPER_REVIEW_FAST_ID),
        ) {
            (Ok((saved, _)), Some((stock, _))) => {
                !matches_stock(PAPER_REVIEW_FAST_ID, &saved, &stock)
            }
            _ => false,
        };
        if customized {
            return Ok(());
        }
        archive_retired_profile(profiles, PAPER_REVIEW_FAST_ID)?;
    }
    if let Some((_, replacement)) = retired_builtin_stock(PAPER_REVIEW_FAST_ID) {
        let _ = crate::settings::replace_active_profile_if(PAPER_REVIEW_FAST_ID, replacement);
    }
    Ok(())
}
