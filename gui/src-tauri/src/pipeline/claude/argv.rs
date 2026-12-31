//! Claude Code command line for one Review call: which tools exist, which are
//! pre-approved, what is denied, and the session flags.
//!
//! Rules:
//! - Reads need no allow rule inside the working folder and the `--add-dir`
//!   roots, and in `-p` mode a read anywhere else is denied, never prompted.
//!   A bare `Read`, `Edit`, `Write` or `NotebookEdit` allow rule approves that
//!   tool on every path, so allow rules are never bare: writes get one
//!   `Edit(//<write root>/**)` rule and search gets `WebSearch`.
//! - `--tools` lists the only built-ins the model sees: `Read`, plus
//!   `WebSearch` and `Edit,Write` when the step has them.
//! - `--disallowedTools` still denies every ambient capability by name, and
//!   denies reads of credential folders even inside a selected root. Deny
//!   rules beat working folders, allow rules and the permission mode.
//! - The process always runs in a folder the call owns: never the shared
//!   temporary folder, which holds other runs' files.
//!
//! These settings are Review-only; Workspace builds its own Claude Code
//! command line in `workbench/claude/`.

use super::cli_workspace::{same_or_descendant, CliWorkspacePlan};
use crate::pipeline::cli_paths::normalize_cli_root;

/// How one call relates to the shared-context session.
#[derive(Clone, Copy)]
pub(super) enum ClaudeSessionMode<'a> {
    Start(&'a str),
    ResumeFork { id: &'a str, workspace: &'a str },
}

/// Pipeline credentials beside `SECRET_PATHS`. The data folder itself stays
/// readable, because run folders and Review handoffs are legitimate inputs;
/// only the key, settings and sign-in homes are denied.
const PIPELINE_SECRET_FOLDERS: [&str; 2] = ["~/.pipeline/providers", "~/.pipeline/workbench/codex"];
const PIPELINE_SECRET_FILES: [&str; 2] = ["~/.pipeline/keyfile*", "~/.pipeline/settings.json*"];

/// Everything Claude Code needs for one Review call, already planned.
pub(super) struct ReviewArgs<'a> {
    /// The prompt argument (short prompt text, or the instruction to read the
    /// private prompt file).
    pub prompt: &'a str,
    pub allowed_tools: &'a [&'a str],
    pub session_mode: Option<ClaudeSessionMode<'a>>,
    pub workspace: &'a CliWorkspacePlan,
    pub write_dir: Option<&'a str>,
    pub system_prompt_file: Option<&'a str>,
    pub output_schema: Option<&'a serde_json::Value>,
    pub model: &'a str,
    pub effort: &'a str,
}

/// Build the complete Review argv (everything after the executable and the
/// authentication settings that `agent_runtime::claude` prepends).
pub(super) fn review_args(plan: &ReviewArgs<'_>) -> Result<Vec<String>, String> {
    let write_root = plan.write_dir.and_then(normalize_cli_root);
    let mut args = vec!["-p".to_string(), plan.prompt.to_string()];
    args.extend(session_args(plan.session_mode));

    args.push("--tools".to_string());
    args.push(available_tools(
        plan.allowed_tools,
        plan.write_dir.is_some(),
    ));
    let approved = approved_tools(plan.allowed_tools, write_root.as_deref());
    if !approved.is_empty() {
        args.push("--allowedTools".to_string());
        args.push(approved.join(","));
    }

    if let Some(path) = plan.system_prompt_file {
        args.push("--append-system-prompt-file".to_string());
        args.push(path.to_string());
    }
    // Non-interactive (-p, stdin closed): edits in the working folders are
    // accepted without a prompt; everything else is governed by the rules.
    args.extend(
        [
            "--permission-mode",
            "acceptEdits",
            // No hooks, plugins, or MCP servers from the user's interactive
            // Claude configuration in an untrusted-document review call.
            "--safe-mode",
            "--disable-slash-commands",
            "--no-chrome",
        ]
        .map(str::to_string),
    );
    // The only additional folders: this call's selected roots and, for a long
    // prompt, its private prompt folder.
    for dir in &plan.workspace.read_dirs {
        args.push("--add-dir".to_string());
        args.push(dir.clone());
    }

    let shared_workspace = match plan.session_mode {
        Some(ClaudeSessionMode::ResumeFork { workspace, .. }) => Some(workspace),
        _ => None,
    };
    let denies = cli_deny_list(
        plan.allowed_tools,
        &plan.workspace.read_dirs,
        plan.write_dir,
        shared_workspace,
    );
    args.push("--disallowedTools".to_string());
    args.push(denies.join(","));

    // Always request the JSON result envelope, which carries token usage.
    args.push("--output-format".to_string());
    args.push("json".to_string());
    append_claude_output_schema(&mut args, plan.output_schema)?;

    let model = crate::settings::sanitize_cli_arg(plan.model);
    if !model.is_empty() {
        args.push("--model".to_string());
        args.push(model);
    }
    let effort = crate::settings::sanitize_cli_arg(plan.effort);
    if !effort.is_empty() {
        args.push("--effort".to_string());
        args.push(effort);
    }
    Ok(args)
}

/// The built-in tools the model sees. Read is always present: steps read their
/// staged inputs, and a long prompt arrives as a private file.
pub(super) fn available_tools(allowed_tools: &[&str], write_enabled: bool) -> String {
    let mut tools = vec!["Read"];
    if allowed_tools.contains(&"WebSearch") {
        tools.push("WebSearch");
    }
    if write_enabled {
        tools.extend(["Edit", "Write"]);
    }
    tools.join(",")
}

/// Pre-approved tools. Never a bare file tool: reads inside the working
/// folders need no rule, and an `Edit(path)` rule governs Write, Edit and
/// NotebookEdit together. `//` anchors an absolute path in Claude Code's
/// gitignore-style syntax (a single `/` would be project-relative). The rule
/// comes from the write root itself, not the cwd: a fork's cwd is the shared
/// session folder.
pub(super) fn approved_tools(allowed_tools: &[&str], write_root: Option<&str>) -> Vec<String> {
    let mut approved = Vec::new();
    if allowed_tools.contains(&"WebSearch") {
        approved.push("WebSearch".to_string());
    }
    if let Some(root) = write_root {
        approved.extend(edit_rules(root));
    }
    approved
}

/// The deny list for one call. A forked call runs from the shared warm-up
/// workspace, so its write root reaches the planner as a read root: it must
/// not be denied (deny rules beat allow rules in Claude Code), while the shared
/// workspace itself must never accept edits under acceptEdits.
pub(super) fn cli_deny_list(
    allowed_tools: &[&str],
    read_dirs: &[String],
    write_dir: Option<&str>,
    shared_workspace: Option<&str>,
) -> Vec<String> {
    let write_root = write_dir.and_then(normalize_cli_root);
    let deny_roots: Vec<String> = read_dirs
        .iter()
        .filter(|root| {
            write_root
                .as_deref()
                .is_none_or(|write| !same_or_descendant(write, root))
        })
        .cloned()
        .collect();
    let mut denies = cli_disallowed_tools(allowed_tools, &deny_roots, write_dir.is_some());
    if write_dir.is_some() {
        if let Some(shared) = shared_workspace.and_then(normalize_cli_root) {
            denies.extend(edit_rules(&shared));
        }
    }
    denies.extend(secret_read_denies());
    denies
}

/// Compute the ambient-tool `--disallowedTools` rules for a Claude CLI call.
///
/// `--tools` already limits what exists, and `--setting-sources ""` keeps the
/// user's own configuration out. These denials are defense in depth: deny
/// rules outrank both allow rules and the permission mode.
pub(super) fn cli_disallowed_tools(
    allowed_tools: &[&str],
    read_dirs: &[String],
    write_enabled: bool,
) -> Vec<String> {
    let mut denies = Vec::new();
    for tool in [
        "Agent",
        "AskUserQuestion",
        "Bash",
        "BashOutput",
        "EnterPlanMode",
        "ExitPlanMode",
        "Glob",
        "Grep",
        "KillShell",
        "LSP",
        "Monitor",
        "PowerShell",
        "Skill",
        "Task",
        "TaskCreate",
        "TaskGet",
        "TaskList",
        "TaskUpdate",
        "TodoWrite",
        "WebFetch",
        "mcp__*",
    ] {
        // Never skippable from a tool list: Review steps can only add search.
        denies.push(tool.to_string());
    }
    if !allowed_tools.contains(&"WebSearch") {
        // A non-search review must not inherit search from the user's config.
        denies.push("WebSearch".to_string());
    }
    if write_enabled {
        // Writing is scoped to the producer-owned write root. Deny edits in
        // the selected read roots so writes cannot leak there.
        denies.extend(read_dirs.iter().flat_map(|root| edit_rules(root)));
    } else {
        // Read-only call: there is no producer write root, so the model must
        // not edit anything. Its cwd can be the user's real source folder (the
        // folder survey runs there), where acceptEdits would otherwise
        // auto-approve a prompt-injected write into the user's own files.
        denies.push("Edit".to_string());
        denies.push("Write".to_string());
        denies.push("NotebookEdit".to_string());
    }
    denies
}

/// `Read(...)` denials for credential folders and Pipeline's own secrets.
/// `~/` is Claude Code's home-relative rule prefix on every platform.
pub(super) fn secret_read_denies() -> Vec<String> {
    let folders = crate::agent_runtime::claude::SECRET_PATHS
        .iter()
        .chain(PIPELINE_SECRET_FOLDERS.iter());
    let mut denies: Vec<String> = folders
        .flat_map(|path| [format!("Read({path})"), format!("Read({path}/**)")])
        .collect();
    denies.extend(
        PIPELINE_SECRET_FILES
            .iter()
            .map(|path| format!("Read({path})")),
    );
    denies
}

/// Refuse a call whose working folder or selected root lies inside a
/// credential folder. The deny rules would hide every file there, so the step
/// would fail without saying why.
pub(super) fn refuse_secret_roots(
    workspace: &CliWorkspacePlan,
    write_dir: Option<&str>,
    home: Option<&str>,
) -> Result<(), String> {
    let Some(home) = home.and_then(normalize_cli_root) else {
        return Ok(());
    };
    let secrets: Vec<String> = crate::agent_runtime::claude::SECRET_PATHS
        .iter()
        .chain(PIPELINE_SECRET_FOLDERS.iter())
        .filter_map(|path| path.strip_prefix("~/"))
        .map(|rest| format!("{}/{rest}", home.trim_end_matches('/')))
        .collect();
    let roots = workspace
        .cwd
        .iter()
        .chain(workspace.read_dirs.iter())
        .cloned()
        .chain(write_dir.and_then(normalize_cli_root));
    for root in roots {
        if let Some(secret) = secrets
            .iter()
            .find(|secret| same_or_descendant(&root, secret))
        {
            return Err(format!(
                "Claude Code reviews can't read files inside {secret}, which holds sign-in credentials. Move the review's files to another folder and try again."
            ));
        }
    }
    Ok(())
}

pub(super) fn append_claude_output_schema(
    cmd_args: &mut Vec<String>,
    schema: Option<&serde_json::Value>,
) -> Result<(), String> {
    let Some(schema) = schema else {
        return Ok(());
    };
    let schema = crate::pipeline::structured::provider_schema_json(schema)?;
    cmd_args.push("--json-schema".to_string());
    cmd_args.push(schema);
    Ok(())
}

/// Session flags for one call. Only a shared-context warm-up (`Start`) is
/// saved, because forks resume it. Every other call, forks included, runs
/// with `--no-session-persistence`, so review transcripts never join the
/// user's own Claude Code history for that folder.
pub(super) fn session_args(session_mode: Option<ClaudeSessionMode<'_>>) -> Vec<String> {
    match session_mode {
        Some(ClaudeSessionMode::Start(id)) => vec!["--session-id".to_string(), id.to_string()],
        Some(ClaudeSessionMode::ResumeFork { id, .. }) => vec![
            "--resume".to_string(),
            id.to_string(),
            "--fork-session".to_string(),
            "--no-session-persistence".to_string(),
        ],
        None => vec!["--no-session-persistence".to_string()],
    }
}

/// The rules that cover every edit under a folder. Claude Code documents that
/// it compares a Windows path as `/c/Users/…`. The form with the drive's colon
/// stays beside it, because a rule that matches nothing does no harm and a
/// missing one would leave a folder open to edits.
pub(super) fn edit_rules(dir: &str) -> Vec<String> {
    let rule = absolute_rule_path(dir);
    let posix = match rule.as_bytes() {
        [b'/', b'/', drive, b':', rest @ ..]
            if drive.is_ascii_alphabetic() && matches!(rest, [] | [b'/', ..]) =>
        {
            Some(format!(
                "//{}{}",
                char::from(drive.to_ascii_lowercase()),
                &rule[4..]
            ))
        }
        _ => None,
    };
    std::iter::once(rule)
        .chain(posix)
        .map(|path| format!("Edit({path}/**)"))
        .collect()
}

/// Convert an absolute directory path (forward slashes) into the absolute
/// form Claude Code's permission rules expect: `//` anchors the filesystem
/// root (a single `/` would mean project-root-relative). A Windows drive path
/// ("C:/Users/…") gets the same prefix here; `edit_rules` adds its other form.
pub(super) fn absolute_rule_path(dir: &str) -> String {
    let d = dir.trim_end_matches('/');
    if d.starts_with("//") {
        d.to_string()
    } else if let Some(stripped) = d.strip_prefix('/') {
        format!("//{stripped}")
    } else {
        format!("//{d}")
    }
}

#[cfg(test)]
mod session_arg_tests {
    use super::{session_args, ClaudeSessionMode};

    #[test]
    fn only_the_shared_warm_up_session_is_saved() {
        let saved = |args: Vec<String>| !args.iter().any(|arg| arg == "--no-session-persistence");
        assert!(saved(session_args(Some(ClaudeSessionMode::Start("base")))));
        let fork = session_args(Some(ClaudeSessionMode::ResumeFork {
            id: "base",
            workspace: "/shared",
        }));
        assert!(!saved(fork.clone()));
        assert_eq!(fork[..3], ["--resume", "base", "--fork-session"]);
        assert!(!saved(session_args(None)));
    }
}
