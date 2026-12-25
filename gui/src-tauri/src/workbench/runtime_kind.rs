//! Which runtime a conversation uses, and which one made a saved name.
//!
//! Three runtimes answer conversations: Codex for the ChatGPT plan, Claude
//! Code, and Pipeline's own loop for API and local connections. A saved
//! binding carries its runtime's namespace, and Pipeline names the API and
//! Claude threads itself. Those names are written and read only here, and they
//! never change, because saved conversations hold them.

use crate::agent_runtime::claude::AuthMode;
use crate::connections::ConnectionId;
use crate::workbench::capabilities::ApprovalMode;
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RuntimeKind {
    Codex,
    Claude,
    Api,
}

pub(crate) const API_NAMESPACE: &str = "api-local-v1";
pub(crate) const CLAUDE_NAMESPACE: &str = "claude-local-v1";
/// What a thread's name starts with, before its random part.
pub(crate) const API_THREAD: &str = "api-";
pub(crate) const CLAUDE_THREAD: &str = "claude-";
/// Every Codex binding, whatever its model provider was.
const CODEX_NAMESPACE: &str = "codex-";
/// Threads under the ChatGPT plan provider, before the number of the App
/// Server connection.
const CODEX_PLAN_NAMESPACE: &str = "codex-plan-epoch-";

impl RuntimeKind {
    /// The runtime behind a connection.
    pub(crate) fn of(connection: ConnectionId) -> Self {
        match connection {
            ConnectionId::Chatgpt => Self::Codex,
            ConnectionId::ClaudeCode | ConnectionId::ClaudeCodeApi => Self::Claude,
            ConnectionId::OpenAiApi
            | ConnectionId::AnthropicApi
            | ConnectionId::GeminiApi
            | ConnectionId::Local => Self::Api,
        }
    }

    /// The runtime that owns a thread. App Server names its own threads, so any
    /// name Pipeline did not make is Codex's.
    pub(crate) fn of_thread(thread: &str) -> Self {
        if thread.starts_with(API_THREAD) {
            Self::Api
        } else if thread.starts_with(CLAUDE_THREAD) {
            Self::Claude
        } else {
            Self::Codex
        }
    }

    /// The runtime of a saved binding. `None` is a name none of them wrote,
    /// such as the history of a conversation that arrived by sync.
    pub(crate) fn of_namespace(namespace: &str) -> Option<Self> {
        match namespace {
            API_NAMESPACE => Some(Self::Api),
            CLAUDE_NAMESPACE => Some(Self::Claude),
            _ => namespace
                .starts_with(CODEX_NAMESPACE)
                .then_some(Self::Codex),
        }
    }

    /// Whether this process owned the binding's turns, so nothing outside it
    /// knows how one ended.
    pub(crate) fn in_process(namespace: &str) -> bool {
        matches!(
            Self::of_namespace(namespace),
            Some(Self::Api | Self::Claude)
        )
    }
}

/// The namespace of threads on this App Server connection.
pub(crate) fn codex_namespace(epoch: u64) -> String {
    format!("{CODEX_PLAN_NAMESPACE}{epoch}")
}

/// Whether Codex can reopen a bound thread. Threads from before Sign in with
/// ChatGPT belong to another model provider, which Codex refuses to change.
/// They can still be read.
pub(crate) fn codex_reopens(namespace: &str) -> bool {
    namespace.starts_with(CODEX_PLAN_NAMESPACE)
}

/// The connection a conversation's settings choose; ChatGPT until one is saved.
pub(crate) fn chosen_connection(overrides: &Value) -> WorkbenchResult<ConnectionId> {
    match overrides.get("runtime") {
        None => Ok(ConnectionId::Chatgpt),
        Some(Value::String(runtime)) => {
            ConnectionId::from_runtime(runtime).map_err(WorkbenchError::invalid)
        }
        Some(_) => Err(WorkbenchError::invalid("Choose a connection.")),
    }
}

/// When a conversation's settings have its turns ask. ChatGPT asks until the
/// researcher chooses otherwise; every other connection runs without
/// questions. API and local connections have no reviewer, so a conversation
/// that had one asks the researcher instead.
pub(crate) fn chosen_approval_mode(overrides: &Value) -> WorkbenchResult<ApprovalMode> {
    let runtime = RuntimeKind::of(chosen_connection(overrides)?);
    Ok(match ApprovalMode::parse(&overrides["approvalMode"]) {
        Some(ApprovalMode::Auto) if runtime == RuntimeKind::Api => ApprovalMode::Ask,
        Some(mode) => mode,
        None if runtime == RuntimeKind::Codex => ApprovalMode::default(),
        None => ApprovalMode::Sandbox,
    })
}

/// How Claude Code signs in on this connection; `None` for any other.
pub(crate) fn claude_sign_in(connection: ConnectionId) -> Option<AuthMode> {
    match connection {
        ConnectionId::ClaudeCode => Some(AuthMode::Subscription),
        ConnectionId::ClaudeCodeApi => Some(AuthMode::Api),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::ApiProvider;
    use serde_json::json;

    /// Conversations saved by earlier versions hold these names.
    #[test]
    fn saved_names_keep_their_runtime() {
        for (namespace, runtime, reopens) in [
            ("api-local-v1", Some(RuntimeKind::Api), false),
            ("claude-local-v1", Some(RuntimeKind::Claude), false),
            ("codex-plan-epoch-12", Some(RuntimeKind::Codex), true),
            ("codex-0-147-0-epoch-3", Some(RuntimeKind::Codex), false),
            ("sync-history", None, false),
        ] {
            assert_eq!(RuntimeKind::of_namespace(namespace), runtime, "{namespace}");
            assert_eq!(codex_reopens(namespace), reopens, "{namespace}");
            assert_eq!(
                RuntimeKind::in_process(namespace),
                matches!(runtime, Some(RuntimeKind::Api | RuntimeKind::Claude)),
                "{namespace}"
            );
        }
        assert_eq!(codex_namespace(12), "codex-plan-epoch-12");
        for (thread, runtime) in [
            ("api-0a1b", RuntimeKind::Api),
            ("claude-0a1b", RuntimeKind::Claude),
            ("0199f0a2-7d1c-7a10-9c5e-2f1b", RuntimeKind::Codex),
        ] {
            assert_eq!(RuntimeKind::of_thread(thread), runtime, "{thread}");
        }
    }

    #[test]
    fn settings_choose_one_connection_and_reject_unknown_ones() {
        for (runtime, kind, api, claude) in [
            ("codex", RuntimeKind::Codex, None, None),
            (
                "claude",
                RuntimeKind::Claude,
                None,
                Some(AuthMode::Subscription),
            ),
            (
                "claude-code-api",
                RuntimeKind::Claude,
                None,
                Some(AuthMode::Api),
            ),
            (
                "openai-api",
                RuntimeKind::Api,
                Some(ApiProvider::OpenAi),
                None,
            ),
            (
                "anthropic-api",
                RuntimeKind::Api,
                Some(ApiProvider::Anthropic),
                None,
            ),
            (
                "google-api",
                RuntimeKind::Api,
                Some(ApiProvider::Google),
                None,
            ),
            ("local", RuntimeKind::Api, Some(ApiProvider::Local), None),
        ] {
            let connection = chosen_connection(&json!({"runtime":runtime})).unwrap();
            assert_eq!(RuntimeKind::of(connection), kind, "{runtime}");
            assert_eq!(connection.api(), api, "{runtime}");
            assert_eq!(claude_sign_in(connection), claude, "{runtime}");
        }
        assert_eq!(
            chosen_connection(&json!({})).unwrap(),
            ConnectionId::Chatgpt
        );
        for refused in [json!("unknown"), json!(null), json!(false)] {
            assert!(chosen_connection(&json!({"runtime":refused})).is_err());
        }
    }
}
