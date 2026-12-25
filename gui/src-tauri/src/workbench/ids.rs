//! What a Workspace identifier may look like, how new ones are made, and the two
//! forms a time is saved in. Each area wraps these with its own error message.
//! Saved times are compared as text, so an area keeps the form it has.

/// A row of the Workspace store: 1 to 128 letters, digits, `-` and `_`.
pub(crate) fn is_store_id(value: &str) -> bool {
    (1..=128).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// A project or research object: 1 to 200 of those characters and `.`.
pub(crate) fn is_object_id(value: &str) -> bool {
    (1..=200).contains(&value.len())
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// `prefix_` and 32 random hexadecimal digits.
pub(crate) fn random(prefix: &str) -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(named(prefix, bytes))
}

/// The same, with the digits of a version 4 UUID.
pub(crate) fn random_uuid(prefix: &str) -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Ok(named(prefix, bytes))
}

fn named(prefix: &str, bytes: [u8; 16]) -> String {
    let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    format!("{prefix}_{digits}")
}

/// Now, as `2026-01-02T03:04:05.678901+00:00`.
pub(crate) fn now_offset() -> String {
    chrono::Utc::now().to_rfc3339()
}

/// Now, as `2026-01-02T03:04:05.678Z`.
pub(crate) fn now_millis() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}
