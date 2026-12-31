//! The sandbox a Claude Code turn runs its commands in. Claude Code starts and
//! stops them; this settles whether it can, what they may read, write and reach,
//! and what the assistant is told about it. Native API commands have their own
//! policy in `shell/policy.rs`.
//!
//! Credential and private-store folders stay unreadable even when a project
//! root contains them. A narrower sandbox rule wins over a broader one. Review
//! Claude Code calls deny reads of the same list.
use crate::agent_runtime::claude::SECRET_PATHS;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Whether this platform can start the sandbox. Claude Code's sandbox uses
/// Seatbelt on macOS and bubblewrap with socat on Linux; native Windows has none.
pub(super) fn available(wsl: Option<&super::wsl::Environment>) -> bool {
    if cfg!(target_os = "macos") {
        true
    } else if cfg!(target_os = "linux") {
        ["bwrap", "socat"]
            .iter()
            .all(|tool| crate::env::resolve_command(tool).is_some())
    } else {
        wsl.is_some()
    }
}

/// Folders outside the root that a sandboxed command must not read: home and
/// user folders, mounted volumes, and Pipeline's private store.
fn denied_reads() -> Vec<String> {
    let mut denied = vec!["~/".to_string()];
    if cfg!(target_os = "macos") {
        denied.extend(["/Users", "/Volumes"].map(str::to_owned));
    } else {
        denied.extend(["/home", "/root", "/mnt", "/media", "/run/media"].map(str::to_owned));
    }
    let stores: [Result<PathBuf, String>; 2] =
        [crate::storage::local_root(), crate::storage::data_root()];
    denied.extend(
        stores
            .into_iter()
            .flatten()
            .map(|path| path.to_string_lossy().into_owned()),
    );
    denied
}

/// Settings for one turn. Starting fails rather than running unconfined, and
/// the model cannot ask to leave the sandbox. With network on and no listed
/// sites, `"*"` is Claude Code's rule for every host. Native API commands use
/// their separate policy in shell/policy.rs and require named sites.
pub(super) fn sandbox(
    root: &Path,
    access: &crate::workbench::capabilities::ConversationCapabilities,
    network: bool,
) -> Value {
    let root = root.to_string_lossy().into_owned();
    let mut denied = denied_reads();
    denied.extend(SECRET_PATHS.map(str::to_owned));
    json!({
        "enabled": true,
        "failIfUnavailable": true,
        "autoAllowBashIfSandboxed": true,
        "allowUnsandboxedCommands": false,
        "excludedCommands": [],
        "filesystem": {
            "denyRead": denied,
            "allowRead": [root],
            "denyWrite": if access.shell_write { vec![] } else { vec![root.clone()] },
            "allowWrite": if access.shell_write { vec![root.clone()] } else { vec![] },
        },
        "network": {
            "allowedDomains": if !network { vec![] } else if access.command_domains.is_empty() { vec!["*".to_string()] } else { access.command_domains.clone() },
            "strictAllowlist": true,
            "allowLocalBinding": false,
            "allowUnixSockets": [],
            "allowAllUnixSockets": false,
        },
    })
}

/// Appended to the assistant instructions when the shell is offered.
pub(super) fn instructions(
    root: &Path,
    access: &crate::workbench::capabilities::ConversationCapabilities,
    network: bool,
) -> String {
    let network = if network {
        "Command internet access follows the conversation domain policy."
    } else {
        "Commands have no internet access."
    };
    if access.private_folder {
        return format!(
            "Bash runs in a sandbox and starts in this conversation's private working folder, {}. Commands may create and change files there, and those files stay available in later messages. {network} Never write outside this folder.",
            root.display(),
        );
    }
    format!(
        "Bash runs in a sandbox rooted at {}. {} {network} Use project_read, project_edit and project_create for recoverable file changes. Run host research jobs through authorized research profiles. Never write outside the supplied roots.",
        root.display(),
        if access.shell_write { "Commands may write in this isolated working copy; changes stay there until accepted." } else { "The project folder is read-only to commands; only scratch and temporary files are writable." },
    )
}
