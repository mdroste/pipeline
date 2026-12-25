//! The page's Send and Stop, for a turn of any model.
use super::codex::thread_supervisor;
use super::{
    record_stop, submit_turn, turn_origin, RuntimeCommandError, SendTurnRequest, SendTurnResult,
    TurnOrigin,
};
use crate::workbench::runtime_kind::RuntimeKind;
use crate::workbench::store::run_store;

pub(crate) async fn codex_send_turn(
    app: tauri::AppHandle,
    request: SendTurnRequest,
) -> Result<SendTurnResult, RuntimeCommandError> {
    submit_turn(Some(app), request, None, Default::default()).await
}

pub(crate) async fn codex_interrupt_turn(
    thread_id: String,
    turn_id: String,
) -> Result<(), crate::workbench::codex::RequestError> {
    if turn_origin(&thread_id, &turn_id) == Some(TurnOrigin::Automation) {
        return Err(crate::workbench::codex::RequestError::invalid(
            "Stop this turn from its automation.",
        ));
    }
    record_stop(&thread_id, &turn_id);
    interrupt_runtime_turn(thread_id, turn_id).await
}

pub(crate) async fn interrupt_runtime_turn(
    thread_id: String,
    turn_id: String,
) -> Result<(), crate::workbench::codex::RequestError> {
    // Whatever it was waiting to be allowed can no longer be allowed.
    crate::workbench::host_requests::withdraw_turn(&thread_id, &turn_id);
    let result = match RuntimeKind::of_thread(&thread_id) {
        // Its worker stops its own local jobs as it ends.
        RuntimeKind::Api => return crate::workbench::api::interrupt(&thread_id, &turn_id),
        RuntimeKind::Claude => crate::workbench::claude::interrupt(&thread_id, &turn_id),
        // The turn is stopped on its own conversation's connection. No other
        // conversation's turn, tools or local jobs are touched.
        RuntimeKind::Codex => match thread_supervisor(&thread_id).await {
            Some(supervisor) => supervisor.interrupt_turn(&thread_id, &turn_id).await,
            None => Err(crate::workbench::codex::RequestError::invalid(
                "This response is no longer running",
            )),
        },
    };
    let _ = run_store(move |store| {
        crate::workbench::research::cancel_executions_for_provider_turn(
            &store, &thread_id, &turn_id,
        )
    })
    .await;
    result
}
