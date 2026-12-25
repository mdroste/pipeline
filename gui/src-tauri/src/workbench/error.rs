//! The error every Workspace service returns: a code its callers match, what to
//! tell the researcher, and whether trying again may help.
/// How a request to a provider or its program failed.
pub use crate::agent_runtime::codex::transport::RequestError;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub recovery: Option<String>,
    /// Refused only for the moment. Background work tries again rather than
    /// stopping. Never serialized: the code stays what its callers expect.
    #[serde(skip)]
    pub transient: bool,
}

impl WorkbenchError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: "invalid_input".to_string(),
            message: message.into(),
            retryable: false,
            recovery: None,
            transient: false,
        }
    }

    pub(crate) fn transient(mut self) -> Self {
        self.retryable = true;
        self.transient = true;
        self
    }

    pub(crate) fn conflict(message: impl Into<String>) -> Self {
        Self {
            code: "storage_conflict".to_string(),
            message: message.into(),
            retryable: true,
            recovery: Some("Refresh the Workbench record and retry your edit.".to_string()),
            transient: false,
        }
    }

    pub(crate) fn storage(context: &str, error: impl std::fmt::Display) -> Self {
        Self {
            code: "storage_error".to_string(),
            message: format!("{context}: {error}"),
            retryable: false,
            recovery: Some("Retry after checking local storage availability.".to_string()),
            transient: false,
        }
    }

    pub(crate) fn worker(message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: "storage_worker_failed".to_string(),
            message: message.into(),
            retryable,
            recovery: Some(
                "Retry the operation. Restart Pipeline if database workers remain unavailable."
                    .to_string(),
            ),
            transient: false,
        }
    }
}

pub type WorkbenchResult<T> = Result<T, WorkbenchError>;
