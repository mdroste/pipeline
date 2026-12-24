//! What Pipeline keeps about the ChatGPT account, on this computer only.
//!
//! `account.enc` holds the registrations and the signed-in account's tokens,
//! encrypted with this device's key. `host.json` holds the installation's ID,
//! which outlives every sign-out. `runtime/access.json` holds the current access
//! token alone, for the credential command each Codex process runs; the refresh
//! token never leaves this process. None of it is in the research folder, so
//! backups, project packages and sync can't carry it.

use super::oauth::{issued, Tokens, PLAN_SCOPE};
use crate::agent_runtime::codex::session::{private_directory, private_write};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_BYTES: u64 = 256 * 1024;
/// Accounts kept for a later sign-in, most recent first.
const MAX_REGISTRATIONS: usize = 8;
const READ_ERROR: &str = "Could not read the saved ChatGPT sign-in. Sign in again to replace it.";

/// Pipeline's registration with one ChatGPT account and workspace. It has no
/// tokens, so it stays after a sign-out and spares the person a second one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub(super) struct Registration {
    pub client_id: String,
    pub subject: String,
    #[serde(default)]
    pub email: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Session {
    pub registration: Registration,
    pub scopes: Vec<String>,
    pub access: String,
    pub refresh: String,
    /// Unix seconds.
    pub expires_at: i64,
    pub renew_from: i64,
    pub renewed_at: i64,
}

impl Session {
    pub fn new(registration: Registration, tokens: Tokens, now: i64) -> Self {
        let mut session = Self {
            registration,
            scopes: Vec::new(),
            access: String::new(),
            refresh: String::new(),
            expires_at: 0,
            renew_from: 0,
            renewed_at: 0,
        };
        session.renew(tokens, now);
        session
    }

    pub fn renew(&mut self, tokens: Tokens, now: i64) {
        // OpenAI may leave out permissions that didn't change.
        if let Some(scope) = tokens.scope {
            self.scopes = scope.split_ascii_whitespace().map(str::to_owned).collect();
        }
        self.access = tokens.access_token;
        self.refresh = tokens.refresh_token;
        self.expires_at = now + tokens.expires_in;
        self.renew_from = tokens
            .earliest_refresh_at
            .filter(|at| (now..self.expires_at).contains(at))
            .unwrap_or(now);
        self.renewed_at = now;
    }

    /// Whether the person let Pipeline use their ChatGPT plan.
    pub fn plan(&self) -> bool {
        self.scopes.iter().any(|scope| scope == PLAN_SCOPE)
    }
}

#[derive(Default, Clone, Serialize, Deserialize)]
pub(super) struct Record {
    version: u8,
    #[serde(default)]
    pub registrations: Vec<Registration>,
    #[serde(default)]
    pub session: Option<Session>,
    /// The first-use notes this account has seen.
    #[serde(default)]
    pub seen: Vec<String>,
}

impl Record {
    /// Signs in, keeping the registration for later. One account and client ID
    /// never appear twice.
    pub fn sign_in(&mut self, session: Session) {
        let registration = session.registration.clone();
        // The account used last, even if its sign-in has ended since.
        let same = self
            .registrations
            .first()
            .is_some_and(|last| last.subject == registration.subject);
        if !same {
            self.seen.clear();
        }
        self.registrations.retain(|known| {
            known.client_id != registration.client_id && known.subject != registration.subject
        });
        self.registrations.insert(0, registration);
        self.registrations.truncate(MAX_REGISTRATIONS);
        self.session = Some(session);
    }

    pub fn registration(&self, client_id: &str) -> Option<&Registration> {
        self.registrations
            .iter()
            .find(|known| known.client_id == client_id)
    }
}

/// The token file the credential command reads.
#[derive(Serialize, Deserialize)]
pub(super) struct Access {
    pub token: String,
    pub expires_at: i64,
}

#[derive(Serialize, Deserialize)]
struct Host {
    id: String,
}

pub(super) struct Store {
    root: PathBuf,
    key: fn() -> Result<[u8; 32], String>,
}

fn random_uuid() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| "Could not create this installation's ID")?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "urn:uuid:{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// The contents of a small regular file, or `None` when there is none.
fn read_file(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match std::fs::symlink_metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Ok(metadata) if metadata.is_file() && metadata.len() <= MAX_BYTES => {}
        _ => return Err(READ_ERROR.into()),
    }
    let mut bytes = Vec::new();
    crate::safety::open_regular_file(path)
        .map_err(|_| READ_ERROR)?
        .take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| READ_ERROR)?;
    Ok(Some(bytes))
}

impl Store {
    pub fn open(root: &Path) -> Result<Self, String> {
        Self::with_key(root, crate::settings::load_or_create_key)
    }

    pub(super) fn with_key(
        root: &Path,
        key: fn() -> Result<[u8; 32], String>,
    ) -> Result<Self, String> {
        private_directory(root)?;
        private_directory(&root.join("runtime"))?;
        Ok(Self {
            root: root.to_path_buf(),
            key,
        })
    }

    fn account(&self) -> PathBuf {
        self.root.join("account.enc")
    }

    pub fn access(&self) -> PathBuf {
        self.root.join("runtime").join("access.json")
    }

    // The ciphertext is bound to this use, so a file copied from another of
    // Pipeline's encrypted stores can't be read here.
    fn file_key(&self) -> Result<[u8; 32], String> {
        let mut hash = Sha256::new();
        hash.update((self.key)()?);
        hash.update(b"chatgpt-account-v1");
        Ok(hash.finalize().into())
    }

    pub fn read(&self) -> Result<Record, String> {
        let Some(bytes) = read_file(&self.account())? else {
            return Ok(Record::default());
        };
        let text = String::from_utf8(bytes).map_err(|_| READ_ERROR)?;
        // Anything unencrypted in this file isn't ours.
        if !text.starts_with("enc:") {
            return Err(READ_ERROR.into());
        }
        let clear =
            crate::settings::decrypt_string(&text, &self.file_key()?).map_err(|_| READ_ERROR)?;
        let record: Record = serde_json::from_str(&clear).map_err(|_| READ_ERROR)?;
        if record
            .registrations
            .iter()
            .any(|known| !issued(&known.client_id))
        {
            return Err(READ_ERROR.into());
        }
        Ok(record)
    }

    pub fn write(&self, record: &Record) -> Result<(), String> {
        let failed = "Could not save the ChatGPT sign-in on this computer";
        let mut record = record.clone();
        record.version = 1;
        let clear = serde_json::to_string(&record).map_err(|_| failed)?;
        let sealed =
            crate::settings::encrypt_string(&clear, &self.file_key()?).map_err(|_| failed)?;
        private_write(&self.account(), sealed.as_bytes()).map_err(|_| failed.into())
    }

    /// Gives running Codex processes this access token, or takes it away.
    pub fn publish(&self, session: Option<&Session>) -> Result<(), String> {
        let path = self.access();
        let Some(session) = session.filter(|session| session.plan()) else {
            return match std::fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    Err("Could not remove the ChatGPT access token".into())
                }
                _ => Ok(()),
            };
        };
        let access = serde_json::to_vec(&Access {
            token: session.access.clone(),
            expires_at: session.expires_at,
        })
        .map_err(|_| "Could not prepare ChatGPT access")?;
        private_write(&path, &access)
            .map_err(|_| "Could not save ChatGPT access on this computer".into())
    }

    /// This installation's ID, made once and then kept.
    pub fn host(&self) -> Result<String, String> {
        let path = self.root.join("host.json");
        if let Some(host) = read_file(&path)?
            .and_then(|bytes| serde_json::from_slice::<Host>(&bytes).ok())
            .filter(|host| host.id.starts_with("urn:uuid:") && host.id.len() == 45)
        {
            return Ok(host.id);
        }
        let host = Host { id: random_uuid()? };
        let bytes = serde_json::to_vec(&host).map_err(|e| e.to_string())?;
        private_write(&path, &bytes)
            .map_err(|_| "Could not save this installation's ID".to_string())?;
        Ok(host.id)
    }
}

pub(super) fn read_access(path: &Path) -> Option<Access> {
    serde_json::from_slice(&read_file(path).ok()??).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(subject: &str, client_id: &str) -> Session {
        Session::new(
            Registration {
                client_id: client_id.into(),
                subject: subject.into(),
                email: Some(format!("{subject}@example.invalid")),
            },
            Tokens {
                access_token: format!("access-{subject}"),
                refresh_token: format!("refresh-{subject}"),
                expires_in: 3600,
                earliest_refresh_at: None,
                scope: Some(format!("openid {PLAN_SCOPE}")),
                id_token: None,
            },
            1_000,
        )
    }

    #[test]
    fn the_account_is_encrypted_and_only_the_access_token_is_handed_out() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::with_key(&temp.path().join("chatgpt"), || Ok([7; 32])).unwrap();
        assert!(store.read().unwrap().session.is_none());
        let mut record = Record::default();
        record.sign_in(session("alice", "oaiapp_a"));
        store.write(&record).unwrap();
        let saved = std::fs::read_to_string(store.account()).unwrap();
        assert!(!saved.contains("alice") && !saved.contains("refresh"));
        assert_eq!(
            store.read().unwrap().session.unwrap().refresh,
            "refresh-alice"
        );

        store.publish(record.session.as_ref()).unwrap();
        let handed_out = std::fs::read_to_string(store.access()).unwrap();
        assert!(handed_out.contains("access-alice") && !handed_out.contains("refresh"));
        #[cfg(unix)]
        for path in [store.account(), store.access()] {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path).unwrap().permissions().mode();
            assert_eq!(mode & 0o077, 0, "only this user can read it");
        }
        store.publish(None).unwrap();
        store.publish(None).unwrap();
        assert!(!store.access().exists());

        let other = Store::with_key(&temp.path().join("chatgpt"), || Ok([8; 32])).unwrap();
        assert!(other.read().is_err());
        std::fs::write(store.account(), "{}").unwrap();
        assert!(store.read().is_err(), "a plain file isn't ours");
    }

    #[test]
    fn a_sign_in_without_plan_use_hands_out_nothing() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::with_key(temp.path(), || Ok([7; 32])).unwrap();
        let mut declined = session("alice", "oaiapp_a");
        declined.scopes = vec!["openid".into()];
        store.publish(Some(&declined)).unwrap();
        assert!(!store.access().exists());
    }

    #[test]
    fn the_installation_id_survives_and_registrations_never_repeat() {
        let temp = tempfile::tempdir().unwrap();
        let store = Store::with_key(temp.path(), || Ok([7; 32])).unwrap();
        let host = store.host().unwrap();
        assert_eq!(store.host().unwrap(), host);

        let mut record = Record::default();
        record.sign_in(session("alice", "oaiapp_a"));
        record.seen.push("welcome".into());
        record.sign_in(session("alice", "oaiapp_a2"));
        assert_eq!(record.registrations.len(), 1);
        assert_eq!(record.seen, ["welcome"], "the same person isn't new");
        record.sign_in(session("bob", "oaiapp_b"));
        assert!(record.seen.is_empty());
        assert_eq!(
            record
                .registrations
                .iter()
                .map(|known| known.client_id.as_str())
                .collect::<Vec<_>>(),
            ["oaiapp_b", "oaiapp_a2"]
        );
        assert!(record.registration("oaiapp_a2").is_some());
    }

    #[test]
    fn renewal_keeps_permissions_the_service_leaves_out() {
        let mut session = session("alice", "oaiapp_a");
        session.renew(
            Tokens {
                access_token: "next".into(),
                refresh_token: "next-refresh".into(),
                expires_in: 3600,
                earliest_refresh_at: Some(3_000),
                scope: None,
                id_token: None,
            },
            2_000,
        );
        assert!(session.plan());
        assert_eq!((session.expires_at, session.renew_from), (5_600, 3_000));
    }
}
