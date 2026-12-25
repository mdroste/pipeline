//! The conversation lease every new turn takes, and the durable bookkeeping
//! an API or Claude turn writes before its prompt leaves Pipeline. The
//! bookkeeping commits as one transaction, so a send reported as not sent
//! leaves the conversation as it was: its previous binding, no turn and no
//! message. Nothing here is ever replayed.
use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::runtime::lease::{LeaseAttempt, SessionLease};
use crate::workbench::store::run_store;
use crate::workbench::store::{
    LocalTurnRecord, SessionBinding, Store, WorkbenchError, WorkbenchResult,
};
use std::time::Duration;

/// How long a new turn waits while this process itself holds the
/// conversation lease: a reconciliation, or a turn that is just finishing.
const LEASE_ATTEMPTS: u32 = 10;
const LEASE_PAUSE: Duration = Duration::from_millis(100);

/// Takes the conversation lease for a new turn. A lease held by another
/// Pipeline instance refuses at once; one this process holds is waited for
/// briefly, outside the store workers, because it is released in a moment.
pub(crate) async fn turn_lease(session: &str) -> WorkbenchResult<SessionLease> {
    let mut attempts = 0;
    loop {
        let session = session.to_owned();
        let attempt = run_store(move |store| {
            crate::workbench::runtime::lease::try_session_lease(&store, &session)
        })
        .await?;
        attempts += 1;
        match attempt {
            LeaseAttempt::Acquired(lease) => return Ok(lease),
            LeaseAttempt::HeldElsewhere => {
                return Err(WorkbenchError::conflict(
                    "Another Pipeline instance owns this conversation's turn",
                ))
            }
            LeaseAttempt::HeldHere if attempts >= LEASE_ATTEMPTS => {
                return Err(WorkbenchError::conflict(
                    "Pipeline is checking this conversation. Try again in a moment.",
                ))
            }
            LeaseAttempt::HeldHere => tokio::time::sleep(LEASE_PAUSE).await,
        }
    }
}

/// What an API or Claude turn records before its prompt is sent.
pub(crate) struct LocalSubmission {
    pub session: String,
    pub namespace: &'static str,
    pub thread: String,
    pub turn: String,
    pub client_submission: String,
    pub fingerprint: String,
    pub instruction_source: String,
    pub config_snapshot: String,
    pub context_snapshot: String,
    /// The researcher's message, saved with the turn so a cleared draft
    /// always has its transcript copy.
    pub user_item: NormalizedEvent,
}

/// Binds the conversation, records the turn and saves the researcher's
/// message in one store transaction. When any part fails, none of it is
/// kept: the binding a successful send would retire stays active, so a
/// Codex conversation still continues its own thread, and no open turn is
/// left for reconciliation to report as interrupted.
pub(crate) fn record_local_submission(
    store: &Store,
    submission: &LocalSubmission,
) -> WorkbenchResult<SessionBinding> {
    store.record_local_turn(&LocalTurnRecord {
        session_id: &submission.session,
        runtime_namespace: submission.namespace,
        provider_thread_id: &submission.thread,
        harness_fingerprint: &submission.fingerprint,
        instruction_sources: std::slice::from_ref(&submission.instruction_source),
        client_submission_id: &submission.client_submission,
        provider_turn_id: &submission.turn,
        config_snapshot_id: &submission.config_snapshot,
        context_snapshot_id: &submission.context_snapshot,
        user_item: &submission.user_item,
    })
}

#[cfg(test)]
#[path = "local_submission_tests.rs"]
mod tests;
