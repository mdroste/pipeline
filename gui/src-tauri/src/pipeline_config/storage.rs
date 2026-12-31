//! Where workflows are kept, and how their IDs are made.
use std::fs;
use std::path::{Path, PathBuf};

pub(super) fn profiles_dir() -> Result<PathBuf, String> {
    let dir = crate::storage::data_root()?.join("profiles");
    fs::create_dir_all(&dir).map_err(|e| format!("Failed to create profiles dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Err(e) = fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)) {
            eprintln!(
                "WARNING: could not tighten permissions on {}: {e}",
                dir.display()
            );
        }
    }
    Ok(dir)
}

pub(super) fn profile_path(id: &str) -> Result<PathBuf, String> {
    validate_profile_id(id)?;
    Ok(profiles_dir()?.join(format!("{id}.json")))
}

pub(super) fn validate_profile_id(id: &str) -> Result<(), String> {
    if id.is_empty() {
        return Err("Profile ID cannot be empty".into());
    }
    if id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(
            "Profile ID must use 1–64 ASCII letters, numbers, hyphens, or underscores".into(),
        );
    }
    Ok(())
}

pub fn slugify(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Longest slug kept from a profile name, so a `-N` collision suffix always
/// fits within the 64-character id limit.
const PROFILE_ID_BASE_MAX: usize = 56;

/// A free profile id for a display name in `dir`. Names that slugify to
/// nothing (for example names written only in non-Latin scripts) use
/// `fallback`; long names are cut at a word boundary; an id that is taken
/// gets the first free `-N` suffix.
pub(super) fn profile_id_for(name: &str, fallback: &str, dir: &Path) -> Result<String, String> {
    let mut base = slugify(name);
    if base.len() > PROFILE_ID_BASE_MAX {
        // The slug is ASCII, so byte offsets are character boundaries.
        let cut = if base.as_bytes()[PROFILE_ID_BASE_MAX] == b'-' {
            PROFILE_ID_BASE_MAX
        } else {
            base[..PROFILE_ID_BASE_MAX]
                .rfind('-')
                .unwrap_or(PROFILE_ID_BASE_MAX)
        };
        base.truncate(cut);
    }
    if base.is_empty() {
        base = fallback.to_string();
    }
    validate_profile_id(&base)?;
    free_id(&base, |id| dir.join(format!("{id}.json")).exists()).ok_or_else(|| {
        format!(
            "Could not find a free profile ID for '{name}'; rename or delete some saved profiles"
        )
    })
}

/// `base`, or `base-1`, `base-2` and so on: the first that is not taken.
fn free_id(base: &str, taken: impl Fn(&str) -> bool) -> Option<String> {
    if !taken(base) {
        return Some(base.to_string());
    }
    (1..=10_000u32)
        .map(|counter| format!("{base}-{counter}"))
        .find(|id| !taken(id))
}

/// Sanitize a step ID by replacing characters reserved for internal use.
/// `/` is the step_id/agent delimiter in multi-agent composite keys;
/// allowing it in step IDs would corrupt merge grouping and multi-agent detection.
#[cfg(test)]
pub fn sanitize_step_id(id: &str) -> String {
    let sanitized: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '-'
            }
        })
        .collect();
    // Collapse consecutive dashes and trim leading/trailing
    sanitized
        .split('-')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

// ── Defaults ────────────────────────────────────────────────────────
//
// The four pipeline-level prompts (parallel_context, merge, editor_synthesis,
// validate_feedback) live in prompts/*.md and are loaded through prompts::load_prompt,
// which lets users override them at ~/.pipeline/prompts/<name>.md.

#[cfg(test)]
mod tests {
    use super::free_id;

    #[test]
    fn every_numbered_id_is_tried_before_giving_up() {
        assert_eq!(free_id("mine", |_| false).unwrap(), "mine");
        assert_eq!(free_id("mine", |id| id == "mine").unwrap(), "mine-1");
        assert_eq!(
            free_id("mine", |id| id != "mine-10000").unwrap(),
            "mine-10000"
        );
        assert_eq!(free_id("mine", |_| true), None);
    }
}
