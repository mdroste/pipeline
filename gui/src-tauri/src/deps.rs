//! Dependency detection for the GUI startup check.

use crate::env::{
    self, configure_probe_command, find_on_path, probe_resolved, resolve_command, ResolvedCommand,
    PROBE_OUTPUT_LIMIT, PROBE_TIMEOUT,
};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct DepStatus {
    pub name: String,
    pub found: bool,
    pub version: String,
    pub path: String,
    pub required: bool,
    pub hint: String,
    /// Optional official setup documentation. Windows uses this instead of
    /// presenting npm commands that may not be available on a fresh system.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help_url: Option<String>,
    /// Whether the provider has usable authentication, either through its CLI
    /// session or a configured direct-API key. None = not applicable or the
    /// result could not be verified.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub authenticated: Option<bool>,
    /// Sign-in state reported by the installed CLI itself. This stays
    /// separate from `authenticated`: a configured direct-API key can make a
    /// provider ready without saying anything about the CLI's own session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_auth_status: Option<CliAuthStatus>,
    /// When the CLI's saved sign-in ends for good, as an ISO 8601 time.
    /// Renewing its access token does not move this date. None when signed
    /// out, or when the CLI does not report one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in_ends: Option<String>,
    /// The Claude subscription is selected and its plan notice has not been
    /// confirmed on this computer. Sign-in state stays in `cli_auth_status`.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plan_notice_needed: bool,
    /// Claude Code is signed in to a plan whose notice has not been confirmed,
    /// whatever reviews are billed to: a conversation can still use the plan.
    /// It says nothing about readiness.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub plan_waits_for_notice: bool,
}

fn cli_setup_recommendation(
    product: &str,
    npm_command: &str,
    upgrade: bool,
    windows: bool,
) -> (String, Option<String>) {
    let action = if upgrade { "Upgrade" } else { "Install" };
    if windows {
        let url = match product {
            "Claude Code" => "https://code.claude.com/docs/en/installation",
            "Codex CLI" => "https://developers.openai.com/codex/cli/",
            _ => {
                return (
                    format!("{action} {product} using its official Windows instructions."),
                    None,
                )
            }
        };
        return (
            format!("{action} {product} using the official Windows instructions."),
            Some(url.to_string()),
        );
    }
    (format!("{action} {product}: {npm_command}"), None)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CliAuthStatus {
    SignedIn,
    SignedOut,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct DepsReport {
    pub deps: Vec<DepStatus>,
    pub ready: bool,
}

fn dependency_available(dependency: &DepStatus) -> bool {
    if !dependency.found || dependency.plan_notice_needed {
        return false;
    }
    if let Some(authenticated) = dependency.authenticated {
        return authenticated;
    }
    match dependency.cli_auth_status {
        Some(CliAuthStatus::SignedIn) => true,
        Some(CliAuthStatus::SignedOut) => false,
        Some(CliAuthStatus::Unknown) => false,
        // Native binaries and managed engines have no authentication state.
        None => true,
    }
}

pub fn dependency_ready(dependency: &DepStatus) -> bool {
    !dependency.required || dependency_available(dependency)
}

/// The configured usage-limit backup when it couldn't run right now. A backup
/// is only needed after a limit, so this warns instead of blocking the run; if
/// the limit does arrive, the call fails with both errors.
pub fn unavailable_backup(
    settings: &crate::settings::Settings,
    report: &DepsReport,
) -> Option<String> {
    let backup = settings.usage_limit_fallback_agent()?;
    let names: &[&str] = match backup {
        "claude" => &["Claude CLI"],
        "codex" => &["Codex CLI", "ChatGPT (reviews)"],
        "antigravity" => &["Google API"],
        "local" => &["Local LLM server"],
        _ => return None,
    };
    report
        .deps
        .iter()
        .find(|dependency| names.contains(&dependency.name.as_str()))
        .filter(|dependency| !dependency_available(dependency))
        .map(|_| backup.to_string())
}

mod checks;

pub use checks::run_providers;
pub(crate) use checks::{check_snapshot, uses_model_extraction, ProbeScope};

#[cfg(all(test, unix))]
use checks::check_claude_auth;
#[cfg(test)]
use checks::{
    cli_auth_status, google_dependency, parse_host_port, pdf_dependency_requirements,
    pdf_extraction_may_run, required_providers,
};

#[cfg(test)]
mod tests;
