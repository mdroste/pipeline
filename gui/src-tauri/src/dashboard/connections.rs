//! Device-local Dashboard links, separate from exported settings and projects.
//! Each research library has its own encrypted file, found by the identity kept
//! in its data folder, so it survives a move of that folder. One saved under the
//! folder's path, as before, is adopted once, by the first library opened there. Only the session links are
//! kept in the process mutex, which also serializes read/modify/write. Apply
//! changes to a copy so a failed save never silently becomes session-only.
use super::auth::{self, Grant, Provider, Selection};
use crate::settings;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
const READ_ERROR: &str =
    "Could not read saved connections. Check this computer’s Pipeline settings and encryption key.";
const SAVE_ERROR: &str =
    "Could not save connections on this computer. Check disk space and permissions.";
const MISSING: &str = "This connection is no longer available.";
const INVALID: &str =
    "Enter a Google Calendar or Trello iCalendar link, or a public GitHub repository URL.";
static SESSION: Mutex<Vec<Source>> = Mutex::new(Vec::new());

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Connection {
    id: String,
    provider: String,
    label: String,
    project_id: String,
    busy: bool,
    minutes: u16,
    remember: bool,
    projects: BTreeMap<String, String>,
    #[serde(default)]
    account: Option<String>,
    #[serde(default)]
    resource: Option<String>,
    #[serde(default)]
    private: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub(super) struct Source {
    pub(super) address: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) grant: Option<Grant>,
    connection: Connection,
}

#[derive(Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Change {
    List,
    Save {
        id: Option<String>,
        address: Option<String>,
        selection: Option<Selection>,
        label: String,
        project_id: String,
        busy: bool,
        minutes: u16,
        remember: bool,
    },
    Assign {
        id: String,
        series: String,
        project_id: String,
    },
    Remove {
        id: String,
    },
}

fn location(local: &Path, scope: &[u8]) -> PathBuf {
    let scope = Sha256::digest(scope);
    local
        .join("providers")
        .join(format!("dashboard-v1-{scope:x}.enc"))
}

struct Store {
    path: PathBuf,
    key: fn() -> Result<[u8; 32], String>,
}

struct Writer(fs::File);

impl Drop for Writer {
    fn drop(&mut self) {
        // A forked child can hold a duplicate until exec. End the lock with
        // the transaction even if that child hasn't closed its copy yet.
        let _ = self.0.unlock();
    }
}

impl Store {
    fn current() -> Result<Self, String> {
        let local = crate::storage::local_root()?;
        let folder = crate::storage::data_root()?;
        let library = super::library().map_err(|_| READ_ERROR)?;
        let at = |scope: &[u8]| Self {
            path: location(&local, scope),
            key: settings::load_or_create_key,
        };
        let store = at(format!("library:{library}").as_bytes());
        store.adopt(&at(folder.as_os_str().as_encoded_bytes()))?;
        Ok(store)
    }

    /// Takes on the connections saved under the folder's path. The old file
    /// stays, so an earlier version still finds it, but only the first library
    /// takes it: another one opened later in that folder has its own.
    fn adopt(&self, earlier: &Self) -> Result<(), String> {
        let missing = |path: &Path| {
            fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        };
        let taken = earlier.path.with_extension("adopted");
        if !missing(&self.path) || missing(&earlier.path) || !missing(&taken) {
            return Ok(());
        }
        let _writer = self.writer()?;
        if missing(&self.path) {
            self.write(&earlier.read()?)?;
            settings::atomic_write(&taken, "").map_err(|_| SAVE_ERROR)?;
        }
        Ok(())
    }

    // Bind ciphertext to this use and folder, even if someone copies a file.
    fn file_key(&self) -> Result<[u8; 32], String> {
        let mut hash = Sha256::new();
        hash.update((self.key)()?);
        hash.update(self.path.file_name().ok_or(READ_ERROR)?.as_encoded_bytes());
        Ok(hash.finalize().into())
    }

    fn read(&self) -> Result<Vec<Source>, String> {
        match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Ok(meta) if meta.is_file() && meta.len() <= MAX_BYTES => (),
            _ => return Err(READ_ERROR.into()),
        }
        let mut encoded = String::new();
        crate::safety::open_regular_file(&self.path)
            .map_err(|_| READ_ERROR)?
            .take(MAX_BYTES + 1)
            .read_to_string(&mut encoded)
            .map_err(|_| READ_ERROR)?;
        if encoded.len() as u64 > MAX_BYTES || !encoded.starts_with("enc:") {
            return Err(READ_ERROR.into());
        }
        let plain = settings::decrypt_string(&encoded, &self.file_key().map_err(|_| READ_ERROR)?)
            .map_err(|_| READ_ERROR)?;
        serde_json::from_str(&plain).map_err(|_| READ_ERROR.to_string())
    }

    // A second app process may write a different source between read and
    // rename. Use a stable sibling as the lock, since the data file moves.
    fn writer(&self) -> Result<Writer, String> {
        let parent = self.path.parent().ok_or(SAVE_ERROR)?;
        fs::create_dir_all(parent).map_err(|_| SAVE_ERROR)?;
        if !fs::symlink_metadata(parent).is_ok_and(|m| m.is_dir()) {
            return Err(SAVE_ERROR.into());
        }
        let lock = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.path.with_extension("lock"))
            .map_err(|_| SAVE_ERROR)?;
        lock.try_lock()
            .map_err(|_| "Connections are being edited in another window. Try again.")?;
        Ok(Writer(lock))
    }

    fn write(&self, sources: &[Source]) -> Result<(), String> {
        let plain = serde_json::to_string(sources).map_err(|_| SAVE_ERROR)?;
        let encoded = settings::encrypt_string(&plain, &self.file_key().map_err(|_| SAVE_ERROR)?)
            .map_err(|_| SAVE_ERROR)?;
        if encoded.len() as u64 > MAX_BYTES {
            return Err(
                "Saved connections are too large. Remove a connection and try again.".into(),
            );
        }
        settings::atomic_write(&self.path, &encoded).map_err(|_| SAVE_ERROR.into())
    }

    fn apply(&self, session: &mut Vec<Source>, change: Change) -> Result<Vec<Connection>, String> {
        let persistent = match &change {
            Change::List => false,
            Change::Save { remember: true, .. } => true,
            Change::Save { id: None, .. } => false,
            Change::Save { id: Some(id), .. }
            | Change::Remove { id }
            | Change::Assign { id, .. } => !session.iter().any(|s| &s.connection.id == id),
        };
        let _lock = persistent.then(|| self.writer()).transpose()?;
        let mut all = self.read()?;
        all.extend_from_slice(session);
        match change {
            Change::List => return Ok(all.into_iter().map(|s| s.connection).collect()),
            Change::Remove { id } => {
                let index = find(&all, &id)?;
                all.remove(index);
            }
            Change::Assign {
                id,
                series,
                project_id,
            } => {
                let index = find(&all, &id)?;
                let connection = &mut all[index].connection;
                if !calendar(&connection.provider)
                    || series.is_empty()
                    || series.len() > 2048
                    || project_id.len() > 512
                {
                    return Err("Invalid calendar assignment.".into());
                }
                if project_id.is_empty() {
                    connection.projects.remove(&series);
                } else {
                    connection.projects.insert(series, project_id);
                }
                if connection.projects.len() > 1000 {
                    return Err("This calendar has too many project assignments.".into());
                }
            }
            Change::Save {
                id,
                address,
                selection,
                label,
                project_id,
                busy,
                minutes,
                remember,
            } => {
                let index = id.as_deref().map(|i| find(&all, i)).transpose()?;
                let old = index.map(|i| &all[i]);
                if old.is_none() && all.len() >= 32 {
                    return Err("You can connect up to 32 sources.".into());
                }
                if !matches!(minutes, 15 | 30 | 60)
                    || label.len() > 320
                    || label.contains("://")
                    || project_id.is_empty()
                    || project_id.len() > 512
                {
                    return Err("Check the connection name, project and refresh interval.".into());
                }
                let selected = selection.as_ref().map(Selection::pick).transpose()?;
                let selected = match selected {
                    Some(mut pick) => {
                        // A reused account may have refreshed or been disconnected
                        // while its picker was open. Never resurrect stale tokens.
                        if let Some(existing) = &pick.existing {
                            pick.grant = all[find(&all, existing)?]
                                .grant
                                .as_ref()
                                .filter(|g| g.id == pick.grant.id)
                                .ok_or(MISSING)?
                                .clone();
                        }
                        Some(pick)
                    }
                    None => None,
                };
                let replacement = address.as_deref().map(str::trim).filter(|a| !a.is_empty());
                if replacement.is_some()
                    && (selected.is_some() || old.is_some_and(|s| s.grant.is_some()))
                {
                    return Err("Reconnect to change the selected repository or calendar.".into());
                }
                let address = selected
                    .as_ref()
                    .map(|p| p.resource.address.as_str())
                    .or(replacement)
                    .or_else(|| old.map(|s| s.address.as_str()))
                    .ok_or(INVALID)?;
                let (grant, account, resource, private) = match selected.as_ref() {
                    Some(p) => (
                        Some(p.grant.clone()),
                        Some(p.account.clone()),
                        Some(p.resource.name.clone()),
                        p.resource.private,
                    ),
                    None => match old {
                        Some(s) => (
                            s.grant.clone(),
                            s.connection.account.clone(),
                            s.connection.resource.clone(),
                            s.connection.private,
                        ),
                        None => (None, None, None, false),
                    },
                };
                // A signed-in account names its service; a pasted link is
                // named by its host. Only links and GitHub repositories are
                // web addresses.
                let kind = grant.as_ref().map(|g| g.provider);
                let target = match kind {
                    None | Some(Provider::Github) => Some(super::target(address).ok_or(INVALID)?),
                    Some(_) => None,
                };
                let provider = match kind {
                    Some(Provider::Google) => "Google Calendar",
                    Some(Provider::Todoist) => "Todoist",
                    Some(Provider::Trello) => "Trello cards",
                    Some(Provider::OpenAlex) => "OpenAlex",
                    _ => match target.as_ref().and_then(reqwest::Url::host_str) {
                        Some("api.github.com") => "GitHub",
                        Some("trello.com") => "Trello",
                        _ => "Google Calendar",
                    },
                };
                if (kind == Some(Provider::Github) && provider != "GitHub")
                    || old.is_some_and(|s| s.connection.provider != provider)
                {
                    return Err("Use the same service or add a new connection.".into());
                }
                if all.iter().enumerate().any(|(i, s)| {
                    Some(i) != index
                        && (address == s.address
                            || target
                                .as_ref()
                                .is_some_and(|url| super::target(&s.address).as_ref() == Some(url)))
                }) {
                    return Err("Already connected. Choose Manage to edit this connection.".into());
                }
                let fallback = resource
                    .as_deref()
                    .or_else(|| {
                        target
                            .as_ref()?
                            .path()
                            .strip_prefix("/repos/")?
                            .strip_suffix("/issues")
                    })
                    .unwrap_or(provider);
                let label = match label.trim() {
                    "" => fallback.chars().take(80).collect(),
                    name => name.to_string(),
                };
                let entry = Source {
                    address: address.into(),
                    grant,
                    connection: Connection {
                        id: match id {
                            Some(id) => id,
                            None => {
                                let mut bytes = [0; 16];
                                getrandom::fill(&mut bytes)
                                    .map_err(|_| "Could not create a connection.")?;
                                format!("{:032x}", u128::from_le_bytes(bytes))
                            }
                        },
                        provider: provider.into(),
                        label,
                        account,
                        resource,
                        private,
                        project_id,
                        busy: busy && calendar(provider),
                        minutes,
                        remember,
                        projects: old
                            .filter(|s| s.address == address)
                            .map(|s| s.connection.projects.clone())
                            .unwrap_or_default(),
                    },
                };
                if let Some(i) = index {
                    all[i] = entry;
                } else {
                    all.push(entry);
                }
            }
        }
        let (mut saved, temporary): (Vec<_>, Vec<_>) =
            all.into_iter().partition(|s| s.connection.remember);
        if persistent {
            self.write(&saved)?;
        }
        *session = temporary;
        saved.extend_from_slice(session);
        Ok(saved.into_iter().map(|s| s.connection).collect())
    }
}

/// Calendars alone hide event titles and link a series to a project.
fn calendar(provider: &str) -> bool {
    matches!(provider, "Google Calendar" | "Trello")
}

fn find(sources: &[Source], id: &str) -> Result<usize, String> {
    sources
        .iter()
        .position(|s| s.connection.id == id)
        .ok_or_else(|| MISSING.into())
}

impl Source {
    pub(super) fn busy(&self) -> bool {
        self.connection.busy
    }
}

pub(super) fn resolve(id: &str) -> Result<Source, String> {
    let session = SESSION.lock().map_err(|_| READ_ERROR)?;
    if let Some(s) = session.iter().find(|s| s.connection.id == id) {
        return Ok(s.clone());
    }
    let mut sources = Store::current()?.read()?;
    let index = find(&sources, id)?;
    Ok(sources.swap_remove(index))
}

/// The first connection of a service, from this session or saved, such as
/// the OpenAlex key New papers borrows.
pub(super) fn first_of(provider: &str) -> Result<Option<String>, String> {
    let session = SESSION.lock().map_err(|_| READ_ERROR)?;
    if let Some(s) = session.iter().find(|s| s.connection.provider == provider) {
        return Ok(Some(s.connection.id.clone()));
    }
    drop(session);
    Ok(Store::current()?
        .read()?
        .into_iter()
        .find(|s| s.connection.provider == provider)
        .map(|s| s.connection.id))
}

/// The key of a connected OpenAlex source, which paper searches use too. `None`
/// without one, or when it can't be read: OpenAlex also answers without a key.
pub(crate) async fn openalex_key() -> Option<String> {
    let id = first_of("OpenAlex").ok()??;
    Some(authorized(&id).await.ok()?.access)
}

// A GitHub refresh consumes the previous refresh token. Serialize renewals
// and update every connection using that grant, including session copies.
static RENEW: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
pub(super) async fn authorized(id: &str) -> Result<Grant, String> {
    let _guard = RENEW.lock().await;
    let mut grant = resolve(id)?.grant.ok_or(MISSING)?;
    if !grant.expiring() {
        return Ok(grant);
    }
    let store = Store::current()?;
    let uses = |s: &Source| s.grant.as_ref().is_some_and(|g| g.id == grant.id);
    let durable = store.read()?.iter().any(uses);
    let _writer = durable.then(|| store.writer()).transpose()?;
    let mut saved = if durable { store.read()? } else { Vec::new() };
    if durable {
        grant = saved
            .iter()
            .find(|s| uses(s))
            .and_then(|s| s.grant.clone())
            .ok_or(MISSING)?;
    }
    if grant.expiring() {
        grant.renew().await?;
    }
    let mut session = SESSION.lock().map_err(|_| READ_ERROR)?;
    let mut matched = false;
    for s in saved.iter_mut().chain(session.iter_mut()) {
        if s.grant.as_ref().is_some_and(|g| g.id == grant.id) {
            matched |= s.connection.id == id;
            s.grant = Some(grant.clone());
        }
    }
    if durable {
        store.write(&saved)?;
    }
    if !matched {
        return Err(MISSING.into());
    }
    Ok(grant)
}

#[tauri::command]
pub(crate) async fn dashboard_connections(change: Change) -> Result<Vec<Connection>, String> {
    let attempt = match &change {
        Change::Save {
            selection: Some(selection),
            ..
        } => Some(selection.login.clone()),
        _ => None,
    };
    let _guard = RENEW.lock().await;
    let mut session = SESSION.lock().map_err(|_| READ_ERROR)?;
    let result = Store::current()?.apply(&mut session, change)?;
    if let Some(id) = attempt {
        auth::dashboard_cancel_sign_in(id);
    }
    Ok(result)
}

#[cfg(test)]
mod tests;
