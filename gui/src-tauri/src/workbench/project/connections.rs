//! Explicit transport choice for an attached source tree. No credentials or remote I/O.
use super::{
    err, now, put, records, repository, root, version_control, ProjectRecord, Store,
    WorkbenchError, WorkbenchResult,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConnectionSettings {
    pub provider: String,
    pub remote_name: Option<String>,
    pub web_url: Option<String>,
    pub active: bool,
}

pub fn connection(store: &Store, ws: &str) -> WorkbenchResult<Option<ProjectRecord>> {
    Ok(records(store, ws, "connection")?.into_iter().next())
}

pub fn save_connection(
    store: &Store,
    ws: &str,
    expected: i64,
    settings: ConnectionSettings,
) -> WorkbenchResult<ProjectRecord> {
    let gate = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(store.root_path().join("connections.lock"))
        .map_err(err)?;
    let _gate = super::FileLock::try_new(gate).ok_or_else(|| {
        WorkbenchError::conflict("Another connection is being changed; retry shortly")
    })?;
    if !["git", "github", "overleaf", "dropbox"].contains(&settings.provider.as_str()) {
        return Err(WorkbenchError::invalid(
            "Choose Git, GitHub, Overleaf, or a local Dropbox folder",
        ));
    }
    if !settings.active {
        let old = connection(store, ws)?
            .ok_or_else(|| WorkbenchError::invalid("No connection to disconnect"))?;
        let mut body = old.body;
        body["active"] = json!(false);
        body["capabilities"] = json!([]);
        body["disconnectedAt"] = json!(now());
        return put(store, ws, &old.id, "connection", expected, &body);
    }
    let directory = root(store, ws)?;
    let identity = store.folder_identity(&store.workspace(ws)?, &directory)?;
    let mut remote_identity = Value::Null;
    let mut observed_revisions = Value::Null;
    let mut branch = None;
    if let Some(url) = &settings.web_url {
        let parsed = reqwest::Url::parse(url)
            .map_err(|_| WorkbenchError::invalid("Enter an HTTPS project link"))?;
        let host = parsed.host_str().unwrap_or("");
        let valid_host = match settings.provider.as_str() {
            "dropbox" => ["www.dropbox.com", "dropbox.com"].contains(&host),
            "overleaf" => ["www.overleaf.com", "overleaf.com"].contains(&host),
            "github" => host == "github.com",
            _ => false,
        };
        if parsed.scheme() != "https"
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || !valid_host
        {
            return Err(WorkbenchError::invalid(
                "Use the provider's HTTPS project link without sign-in details",
            ));
        }
    }
    if settings.active {
        if settings.provider == "dropbox"
            && directory.join(".pipeline-tasks").is_dir()
            && fs::read_dir(directory.join(".pipeline-tasks"))
                .map_err(err)?
                .next()
                .is_some()
        {
            return Err(WorkbenchError::conflict("This folder contains older copies of assistant edits in .pipeline-tasks. Finish or discard those edits and move any retained folder outside Dropbox before connecting. New copies use private app storage."));
        }
        if store.root_path().starts_with(&directory) {
            return Err(WorkbenchError::invalid(
                "Move Pipeline's app storage outside the connected source folder first",
            ));
        }
        if let Some(old) = connection(store, ws)? {
            if old.body["active"] == true && old.body["provider"] != settings.provider {
                return Err(WorkbenchError::conflict(
                    "Disconnect the active transport before choosing another for this source tree",
                ));
            }
        }
        // A second project can attach a parent/subfolder of the same source tree.
        let c = store.connection()?;
        let mut query = c.prepare("SELECT body_json FROM project_records WHERE kind='connection' AND workspace_id<>?1 AND json_extract(body_json,'$.active')=1").map_err(err)?;
        let rows = query
            .query_map([ws], |row| row.get::<_, String>(0))
            .map_err(err)?;
        for row in rows {
            let body: Value = serde_json::from_str(&row.map_err(err)?).map_err(err)?;
            if let Some(other) = body["localRoot"].as_str() {
                let other = Path::new(other);
                if directory.starts_with(other) || other.starts_with(&directory) {
                    return Err(WorkbenchError::conflict(
                        "Another project already manages a transport for this source tree",
                    ));
                }
            }
        }
        if settings.provider != "dropbox" {
            let status = repository::inspect(&directory)
                .ok_or_else(|| WorkbenchError::invalid("Attach an existing Git clone first"))?;
            let selected = status
                .remote
                .ok_or_else(|| WorkbenchError::invalid("Select a Git remote first"))?;
            if settings.remote_name.as_deref() != Some(&selected.name) {
                return Err(WorkbenchError::conflict(
                    "Select this remote in Version control before connecting",
                ));
            }
            if settings.provider != "git"
                && selected.provider.as_deref() != Some(&settings.provider)
            {
                return Err(WorkbenchError::invalid(
                    "The selected remote does not belong to this provider",
                ));
            }
            remote_identity =
                json!({"host":selected.host,"owner":selected.owner,"repo":selected.repo});
            branch = status.branch;
            observed_revisions = json!({"local":status.head,"remote":status.remote_head,"fetchedAt":status.fetched_at,"pendingConflicts":status.conflicts});
        }
    }
    let capabilities = if settings.provider == "dropbox" {
        vec!["open", "read", "compare", "import"]
    } else {
        vec!["open", "read", "fetch", "compare", "import", "publish"]
    };
    put(
        store,
        ws,
        &format!("connection_{ws}"),
        "connection",
        expected,
        &json!({
            "provider": settings.provider, "remoteName": settings.remote_name, "webUrl": settings.web_url,
            "remoteIdentity": remote_identity,
            "observedRevisions": observed_revisions,
            "branch": branch,
            "active": settings.active, "localRoot": directory.to_string_lossy(), "rootIdentity": identity,
            "capabilities": capabilities, "lastObservedAt": now(),
            "basis": if settings.provider == "dropbox" { "Local folder managed by Dropbox. Pipeline cannot establish upload completion or cloud revision." } else { "Local Git clone. Fetch, compare, pull, and publish are separate user actions." }
        }),
    )
}

/// Whether `branch`, which uses another remote than the connected one, used the
/// connected one when the connection was made. Each branch has its own destination,
/// so any other branch goes to its own remote as it does without a connection. A
/// record from an earlier version doesn't name its branch; there, a branch that
/// still tracks the connected remote has had its destination changed.
fn left_connected_remote(connection: &Value, directory: &Path, branch: Option<&str>) -> bool {
    let Some(branch) = branch else {
        return true;
    };
    if let Some(connected) = connection["branch"].as_str() {
        return connected == branch;
    }
    version_control::Git::open(directory)
        .and_then(|git| {
            let key = format!("branch.{branch}.remote");
            git.read_text(&["config", "--get", &key]).ok()
        })
        .is_some_and(|tracked| connection["remoteName"] == tracked.trim())
}

/// Dropbox owns synchronization for its source tree. Local commits remain available.
pub fn check_transport_action(
    store: &Store,
    ws: &str,
    action: &version_control::Action,
) -> WorkbenchResult<()> {
    if let Some(connection) = connection(store, ws)? {
        if connection.body["active"] == true {
            let saved = connection.body["rootIdentity"].as_str().unwrap_or_default();
            if !store.is_folder(ws, saved, &root(store, ws)?)? {
                return Err(WorkbenchError::conflict(
                    "This project now uses another folder than the connected one. In Project settings, choose Disconnect under Version control, then connect again",
                ));
            }
            if connection.body["provider"] == "dropbox"
                && matches!(
                    action,
                    version_control::Action::Pull
                        | version_control::Action::Push
                        | version_control::Action::Clone { .. }
                )
            {
                return Err(WorkbenchError::conflict("Dropbox manages this source tree. Disconnect it before using Git to pull or publish here."));
            }
            if matches!(
                action,
                version_control::Action::Pull | version_control::Action::Push
            ) {
                let directory = root(store, ws)?;
                let unavailable = "The connected remote is unavailable";
                let status = repository::inspect(&directory)
                    .ok_or_else(|| WorkbenchError::conflict(unavailable))?;
                // A connection never stands in for a branch's own destination.
                repository::remote_name(&status, unavailable)?;
                let (branch, selected) = (status.branch, status.remote.expect("named above"));
                let changed = if connection.body["remoteName"] == selected.name {
                    connection.body["remoteIdentity"]
                        != json!({"host":selected.host,"owner":selected.owner,"repo":selected.repo})
                } else {
                    left_connected_remote(&connection.body, &directory, branch.as_deref())
                };
                if changed {
                    return Err(WorkbenchError::conflict("The remote destination changed. Disconnect and reconnect the intended repository before pulling or publishing."));
                }
            }
        }
    }
    Ok(())
}

pub(crate) fn private_copy_parent(store: &Store, ws: &str) -> PathBuf {
    store.root_path().join("project-copies").join(ws)
}

/// A command may run in the project's folder or in one of its private task
/// copies, which live in the research store rather than under the folder (a
/// manuscript built in an edit conversation's copy, for example). Both paths
/// are canonical. Profile validation, host-execution approval and manuscript
/// input discovery all use this one rule.
pub(crate) fn workspace_owns_cwd(store: &Store, ws: &str, root: &Path, cwd: &Path) -> bool {
    cwd.starts_with(root)
        || fs::canonicalize(private_copy_parent(store, ws))
            .is_ok_and(|copies| cwd.starts_with(copies))
}
