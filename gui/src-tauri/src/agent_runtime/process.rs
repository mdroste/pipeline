//! Provider process construction.

use crate::env::configure_silent_command;
use tokio::process::Command;

/// Other providers' credentials and endpoints. Workspace removes them from
/// every provider CLI it starts, Codex App Server and Claude Code alike, so
/// neither the CLI nor a command it runs can read a key it was not given. The
/// project's own commands lose them too (`workbench/research/execution/process.rs`).
pub(crate) const SECRET_ENVIRONMENT_KEYS: &[&str] = &[
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
    "AZURE_OPENAI_API_KEY",
    "AZURE_OPENAI_ENDPOINT",
    "ANTHROPIC_API_KEY",
    "GOOGLE_API_KEY",
    "GEMINI_API_KEY",
    "CODEX_API_KEY",
    "CODEX_ACCESS_TOKEN",
];

/// Resolve an installed provider CLI and build a tokio command without
/// passing provider arguments through a shell. On Windows, npm `.cmd` shims
/// are represented as `node.exe <validated-entrypoint>` by the resolver.
pub(crate) fn build_provider_command(
    program: &str,
    cwd: Option<&str>,
    args: &[String],
) -> Result<Command, String> {
    let resolved = crate::env::resolve_command(program).ok_or_else(|| {
        format!(
            "No launchable {program} CLI was found on PATH. On Windows, reinstall it with npm if its command shim is missing or damaged."
        )
    })?;
    let mut std_cmd = resolved.command(args);
    configure_silent_command(&mut std_cmd);
    match cwd {
        Some(dir) => {
            std_cmd.current_dir(dir);
        }
        None => {
            std_cmd.current_dir(std::env::temp_dir());
        }
    }
    let mut command = Command::from(std_cmd);
    command.kill_on_drop(true);
    Ok(command)
}

// Catalog discovery has its own lifetime; stopping a Review must not kill it.
pub(crate) struct DiscoveryProcessGuard {
    pub(crate) pid: u32,
    armed: bool,
}

impl DiscoveryProcessGuard {
    pub(crate) fn terminate(&self) {
        if self.armed {
            crate::process_tree::kill_independent_process(self.pid);
        }
    }

    pub(crate) fn register(pid: u32) -> Self {
        if pid > 0 {
            crate::process_tree::register_independent_child_pid(pid);
        }
        Self {
            pid,
            armed: pid > 0,
        }
    }

    pub(crate) fn unregister(&mut self) {
        if self.armed {
            crate::process_tree::unregister_independent_child_pid(self.pid);
            self.armed = false;
        }
    }
}

impl Drop for DiscoveryProcessGuard {
    fn drop(&mut self) {
        if self.armed {
            self.terminate();
            crate::process_tree::unregister_independent_child_pid(self.pid);
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[tokio::test]
    async fn discovery_process_outlives_review_cancellation_and_is_reaped() {
        let run = crate::run_scope::ActiveScope::begin("discovery-process-isolation");
        crate::run_scope::scoped(run.scope().clone(), async {
            let mut child = crate::env::build_silent_command("/bin/sh", None)
                .args(["-c", "sleep 60"])
                .spawn()
                .unwrap();
            let mut guard = DiscoveryProcessGuard::register(child.id().unwrap());
            run.scope().cancel();
            assert!(child.try_wait().unwrap().is_none());
            guard.terminate();
            let status = tokio::time::timeout(std::time::Duration::from_secs(3), child.wait())
                .await
                .unwrap()
                .unwrap();
            assert!(!status.success());
            guard.unregister();
        })
        .await;
    }
}
