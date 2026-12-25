//! Changing a saved conversation while other writes may be under way, and
//! clearing the draft of a message that was sent.
use crate::workbench::store::{Store, UpdateSessionRequest, WorkbenchResult, WorkbenchSession};

/// Clears a sent message from the saved draft once its turn is accepted. A draft
/// that has moved on is the researcher's newer text and stays. A title or
/// settings write can win the revision, so a conflict gets one more attempt:
/// a sent message left as the draft could come back and be sent twice.
pub(crate) fn clear_sent_draft(
    store: &Store,
    session_id: &str,
    sent: &str,
    submission_id: &str,
) -> WorkbenchResult<bool> {
    clear_sent_draft_with(store, session_id, sent, submission_id, |request| {
        store.update_session(request).map(|_| ())
    })
}

pub(crate) fn clear_sent_draft_with(
    store: &Store,
    session_id: &str,
    sent: &str,
    submission_id: &str,
    write: impl FnMut(UpdateSessionRequest) -> WorkbenchResult<()>,
) -> WorkbenchResult<bool> {
    update_retrying_with(
        store,
        session_id,
        |session| {
            Ok(
                (session.draft.trim() == sent.trim()).then(|| UpdateSessionRequest {
                    draft: Some(String::new()),
                    ..UpdateSessionRequest::at(
                        session_id,
                        session.revision,
                        format!("send-ack-{submission_id}"),
                    )
                }),
            )
        },
        write,
    )
}

/// Changes a conversation at its current revision, and once more if another
/// write wins that revision. `change` sees the conversation afresh each time
/// and returns `None` when there is nothing left to change. True when the
/// change was saved.
pub(crate) fn update_with_retry(
    store: &Store,
    session_id: &str,
    change: impl FnMut(&WorkbenchSession) -> WorkbenchResult<Option<UpdateSessionRequest>>,
) -> WorkbenchResult<bool> {
    update_retrying_with(store, session_id, change, |request| {
        store.update_session(request).map(|_| ())
    })
}

fn update_retrying_with(
    store: &Store,
    session_id: &str,
    mut change: impl FnMut(&WorkbenchSession) -> WorkbenchResult<Option<UpdateSessionRequest>>,
    mut write: impl FnMut(UpdateSessionRequest) -> WorkbenchResult<()>,
) -> WorkbenchResult<bool> {
    let mut retried = false;
    loop {
        let session = store.session_snapshot(session_id)?.session;
        let Some(request) = change(&session)? else {
            return Ok(false);
        };
        match write(request) {
            Ok(()) => return Ok(true),
            Err(error) if error.code == "storage_conflict" && !retried => retried = true,
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests;
