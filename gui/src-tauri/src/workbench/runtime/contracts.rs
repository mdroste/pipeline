//! Application-owned turn contracts. Wire names remain stable.
use super::kind::chosen_connection;
use crate::connections::ConnectionId;
use crate::workbench::store::WorkbenchError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeCommandError {
    pub(crate) code: String,
    pub(crate) message: String,
    pub(crate) retryable: bool,
    pub(crate) recovery: Option<String>,
}

impl From<WorkbenchError> for RuntimeCommandError {
    fn from(error: WorkbenchError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            retryable: error.retryable,
            recovery: error.recovery,
        }
    }
}

impl From<crate::workbench::codex::RequestError> for RuntimeCommandError {
    fn from(error: crate::workbench::codex::RequestError) -> Self {
        Self {
            code: error.code,
            message: error.message,
            retryable: error.retryable,
            recovery: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SendTurnRequest {
    pub(crate) session_id: String,
    pub(crate) text: String,
    pub(crate) client_submission_id: String,
    pub(crate) model: Option<String>,
    pub(crate) effort: Option<String>,
    /// The renderer's primary selection. Automation bindings are checked separately.
    #[serde(default)]
    pub(crate) expected_primary: Option<PrimaryTurn>,
    /// Set when the conversation's second model takes this turn.
    #[serde(default)]
    pub(crate) second: Option<SecondTurn>,
    /// Set by the host when the message waited in the conversation's queue.
    #[serde(skip)]
    pub(crate) queued: Option<QueuedTurn>,
}

/// A message that waited for a response. It is sent like a typed one, except
/// that whatever the message box holds by now is not its text.
#[derive(Debug, Clone)]
pub struct QueuedTurn {
    /// The connection and project it was written for. It goes to no other.
    pub(crate) connection: ConnectionId,
    pub(crate) workspace_id: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrimaryTurn {
    pub(crate) runtime: String,
    pub(crate) revision: i64,
    /// A generated request to respond to a second opinion has no composer draft.
    #[serde(default)]
    pub(crate) generated_reply: bool,
}

/// What the second model is asked for. The renderer reads the same kind from
/// the submission ID, which starts with `second-<kind>-`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SecondKind {
    /// An opinion on an answer already in the conversation.
    Opinion,
    /// An answer to a message the first model is answering separately.
    Independent,
    /// A message the researcher addressed to the second model.
    Reply,
}

impl SecondKind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Opinion => "opinion",
            Self::Independent => "independent",
            Self::Reply => "reply",
        }
    }
}

/// One read-only turn by the conversation's second model. The renderer sends
/// the kind and the subject; `workbench::second::prepare` fills in the rest.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecondTurn {
    pub(crate) kind: SecondKind,
    /// The recipient shown when the action was taken. Never used as authority.
    #[serde(default)]
    pub(crate) expected: Value,
    /// The answer an opinion is about. The latest answer when absent.
    #[serde(default)]
    pub(crate) subject_item_id: Option<String>,
    /// Text the researcher selected in that answer, for an opinion on it
    /// alone. As shown on screen, so it may differ from the saved Markdown.
    #[serde(default)]
    pub(crate) passage: Option<String>,
    /// The conversation's settings as this turn sees them: the second model's
    /// connection, model and thinking, with read-only access.
    #[serde(skip)]
    pub(crate) overrides: Value,
    /// Sent with the history for this turn only; never saved as the message.
    #[serde(skip)]
    pub(crate) instructions: String,
    /// First half of a message addressed to both models.
    #[serde(default)]
    pub(crate) first_submission_id: Option<String>,
    /// Exclusive history boundary derived by the host for that submission.
    #[serde(skip)]
    pub(crate) history_before: Option<crate::workbench::store::TranscriptCursor>,
}

/// Refuses a queued message whose conversation has moved on from what it was
/// written for.
pub(crate) const QUEUED_FOR_ANOTHER: &str = "The conversation's project or connection changed after this message was queued. Choose Edit to check the message, then send it again.";

impl SendTurnRequest {
    /// Generated prompts and queued messages leave the researcher's own draft
    /// in place.
    pub(crate) fn keeps_draft(&self) -> bool {
        if self.queued.is_some() {
            return true;
        }
        match &self.second {
            Some(second) => second.kind != SecondKind::Reply,
            None => self
                .expected_primary
                .as_ref()
                .is_some_and(|primary| primary.generated_reply),
        }
    }

    /// Draft acknowledgement and working-copy preparation may advance the
    /// revision after admission. Recheck the exact routing fields at dispatch.
    pub(crate) fn check_primary(&self, saved: &Value) -> Result<(), WorkbenchError> {
        let connection = chosen_connection(saved)?;
        if let Some(queued) = &self.queued {
            if queued.connection != connection {
                return Err(WorkbenchError::conflict(QUEUED_FOR_ANOTHER));
            }
        }
        if let Some(primary) = &self.expected_primary {
            if ConnectionId::from_runtime(&primary.runtime) != Ok(connection)
                || self.model.as_deref().unwrap_or_default()
                    != saved["model"].as_str().unwrap_or_default()
                || self.effort.as_deref().unwrap_or_default()
                    != saved["effort"].as_str().unwrap_or_default()
            {
                return Err(WorkbenchError::conflict(
                    "The conversation's model changed. Check the connection and model before sending again.",
                ));
            }
        }
        Ok(())
    }

    // An explicit model choice does not inherit another model's effort.
    pub(crate) fn inherit_selection(&mut self, overrides: &Value) {
        if self.model.is_none() {
            self.model = overrides["model"].as_str().map(str::to_owned);
            if self.effort.is_none() {
                self.effort = overrides["effort"].as_str().map(str::to_owned);
            }
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendTurnResult {
    pub(crate) epoch: u64,
    pub(crate) thread_id: String,
    pub(crate) turn_id: String,
    pub(crate) draft_cleared: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolveServerRequest {
    pub(crate) epoch: u64,
    pub(crate) request_id: Value,
    pub(crate) method: String,
    pub(crate) result: Option<Value>,
    pub(crate) decline_message: Option<String>,
}
