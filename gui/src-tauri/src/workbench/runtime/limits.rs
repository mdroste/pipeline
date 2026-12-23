//! When a subscription's usage limit resets, for work that waits for it.
use crate::connections::ConnectionId;
use std::time::Duration;

/// Asking the account must not hold up the step that reached the limit.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

/// The latest reset among the plan's used-up windows, in Unix seconds. None
/// when the account can't be read or doesn't report a window as used up, and
/// always for ChatGPT: OpenAI doesn't tell connected apps when a limit resets.
pub(crate) async fn usage_resets_at(connection: ConnectionId) -> Option<i64> {
    let ask = async {
        match connection {
            ConnectionId::ClaudeCode => {
                let latest =
                    crate::workbench::claude::usage::workbench_claude_rate_limits().await?;
                std::iter::once(&latest)
                    .chain(&latest.windows)
                    .filter(|report| report.status == "rejected")
                    .filter_map(|report| report.resets_at)
                    .max()
            }
            _ => None,
        }
    };
    let at = tokio::time::timeout(ANSWER_WITHIN, ask).await.ok()??;
    // The account services report seconds; tolerate milliseconds.
    Some(if at > 1_000_000_000_000 {
        at / 1000
    } else {
        at
    })
}
