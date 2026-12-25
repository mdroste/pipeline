//! The folder name a step has inside a run.

/// Collision-resistant filesystem key for a step. Replacement-based slugs
/// made valid IDs such as `a.b` and `a_b` share one report file, so one step
/// could silently ingest another step's output.
pub(crate) fn step_slug(step_key: &str) -> String {
    let mut readable = String::new();
    let mut previous_dash = false;
    for character in step_key.chars() {
        let normalized = if character.is_ascii_alphanumeric() || matches!(character, '-' | '_') {
            character
        } else {
            '-'
        };
        if normalized == '-' {
            if previous_dash {
                continue;
            }
            previous_dash = true;
        } else {
            previous_dash = false;
        }
        readable.push(normalized);
        if readable.len() >= 40 {
            break;
        }
    }
    let readable = readable.trim_matches('-');
    let readable = if readable.is_empty() {
        "step"
    } else {
        readable
    };
    let digest = crate::sha256::hex(step_key.as_bytes());
    format!("{readable}--{}", &digest[..12])
}
