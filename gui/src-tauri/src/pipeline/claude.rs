//! Review Claude Code adapter and scoped CLI workspace. `argv.rs` owns the
//! command line and its permission rules; `read_probe_tests.rs` checks them
//! against the installed CLI without a model.
use super::cli_paths::normalize_cli_root;
use super::request::ProviderCall;

use super::cli_process::{
    capture_stderr, capture_text_stdout, classify_terminated_exit, emit_stderr_tail,
    extract_error_hint, finish_streams, last_stderr_hint, log, spawn_tracked, verbose_log,
    wait_for_child, MAX_STDOUT_BYTES,
};

/// Maximum characters to pass as a direct CLI argument.
/// Beyond this we write to a temp file and tell Claude to read it.
pub(crate) const MAX_DIRECT_PROMPT_LENGTH: usize = 4000;
mod argv;
mod claude_cli;
mod cli_workspace;

pub use claude_cli::call_claude;
use cli_workspace::{
    plan_cli_workspace, prepare_cli_prompt, prepare_cli_system_prompt, validate_cli_command_length,
};

#[cfg(test)]
use argv::{
    absolute_rule_path, append_claude_output_schema, cli_deny_list, cli_disallowed_tools,
    edit_rules, review_args, ClaudeSessionMode, ReviewArgs,
};
#[cfg(test)]
use claude_cli::{
    claude_failure_hint, fork_failure_uses_fallback, is_cli_session_capability_error,
    parse_claude_result, CLAUDE_LOGIN_HINT,
};

#[cfg(test)]
mod read_probe_tests;
#[cfg(test)]
mod tests;
