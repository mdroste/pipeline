//! The last list each provider gave, kept on disk. A list is used again only for the
//! same account, address and model policy.
use super::listing::MAX_CATALOG_BYTES;
use super::policy::bundled_policy_fingerprint;
use super::types::ModelCatalog;
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub(super) const CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);

pub(super) const CACHE_SCHEMA_VERSION: u32 = 3;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub(super) struct CacheEnvelope {
    #[serde(default)]
    pub(super) schema_version: u32,
    #[serde(default)]
    pub(super) policy_fingerprint: String,
    #[serde(default)]
    pub(super) credential_fingerprint: String,
    pub(super) saved_at: u64,
    pub(super) catalog: ModelCatalog,
}

pub(super) fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub(super) fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

fn cache_dir() -> Result<PathBuf, String> {
    let home = crate::home::dir().ok_or("Cannot determine home directory")?;
    Ok(home.join(".pipeline").join("cache").join("models"))
}

fn safe_key(provider: &str, transport: &str) -> String {
    format!("{provider}-{transport}")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub(super) fn cache_path(provider: &str, transport: &str) -> Result<PathBuf, String> {
    Ok(cache_dir()?.join(format!("{}.json", safe_key(provider, transport))))
}

pub(super) fn read_file_limited(path: &Path, limit: usize) -> Option<Vec<u8>> {
    use std::io::Read as _;
    let file = crate::safety::open_regular_file(path).ok()?;
    let mut bytes = Vec::with_capacity(64 * 1024);
    file.take(limit as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= limit).then_some(bytes)
}

pub(super) fn read_cache(
    provider: &str,
    transport: &str,
    settings: &Settings,
) -> Option<CacheEnvelope> {
    let path = cache_path(provider, transport).ok()?;
    let bytes = read_file_limited(&path, MAX_CATALOG_BYTES)?;
    let envelope = serde_json::from_slice::<CacheEnvelope>(&bytes).ok()?;
    cache_matches_context(&envelope, provider, transport, settings).then_some(envelope)
}

pub(super) fn catalog_credential_fingerprint(
    provider: &str,
    transport: &str,
    settings: &Settings,
) -> String {
    let credential = if transport == "api" {
        match provider {
            "claude" => settings.anthropic_api_key.as_str(),
            "codex" => settings.openai_api_key.as_str(),
            "antigravity" => settings.google_api_key.as_str(),
            "local" => settings.local_api_key.as_str(),
            _ => "",
        }
    } else {
        "installed-cli-account"
    };
    let mut digest = crate::sha256::Hasher::new();
    digest.update(b"pipeline model catalog credential v1\0");
    digest.update(provider.as_bytes());
    digest.update(b"\0");
    digest.update(transport.as_bytes());
    digest.update(b"\0");
    digest.update(credential.as_bytes());
    digest.hex()
}

pub(super) fn cache_matches_context(
    envelope: &CacheEnvelope,
    provider: &str,
    transport: &str,
    settings: &Settings,
) -> bool {
    envelope.schema_version == CACHE_SCHEMA_VERSION
        && envelope.policy_fingerprint == bundled_policy_fingerprint()
        && envelope.credential_fingerprint
            == catalog_credential_fingerprint(provider, transport, settings)
}

pub(super) fn write_json_atomic(path: &Path, value: &impl Serialize) -> Result<(), String> {
    use crate::safety::{Folder, Step};
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("Failed to serialize model cache: {e}"))?;
    crate::safety::write_atomic(path, &bytes, true, Folder::Leave).map_err(|(step, error)| {
        let what = match step {
            Step::Parent => return "Cache path has no parent".into(),
            Step::CreateParent => "Failed to create model cache",
            Step::Create | Step::Write => "Failed to create model cache file",
            Step::Flush => "Failed to flush model cache",
            Step::Sync => "Failed to sync model cache",
            Step::Persist | Step::Folder => "Failed to persist model cache",
        };
        format!("{what}: {error}")
    })
}
