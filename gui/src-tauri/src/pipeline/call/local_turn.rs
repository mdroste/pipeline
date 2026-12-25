//! A review call's turn on a model that runs on this computer, and the time it
//! gets there. Waiting for the turn counts toward neither.

use super::OwnedRequest;
use std::sync::Arc;

/// A call's turn with a model on this computer.
pub(super) struct LocalTurn {
    _turn: crate::model_calls::Turn,
    _awake: Option<Arc<crate::local_models::keep_awake::Awake>>,
    pub(super) timeout_secs: u64,
}

/// Waits in line for a model on this computer, or returns nothing for a call
/// that goes elsewhere. As with a slot, the wait comes before the call's own
/// time limit, which is longer for a model known to be slow.
pub(super) async fn wait(
    request: &OwnedRequest,
    provider: &str,
    model: Option<&str>,
) -> Result<Option<LocalTurn>, String> {
    use crate::local_models::app_routes;
    use crate::local_models::server;
    use crate::model_calls::Place;
    if provider != "local" {
        return Ok(None);
    }
    let settings = &request.settings;
    let model = model.filter(|model| !model.trim().is_empty());
    let model = model.unwrap_or(&settings.local_model).trim();
    // An app that isn't running is the call's own error to report.
    let Ok((server, _)) = app_routes::route(settings, model).await else {
        return Ok(None);
    };
    let Some(at_once) = server::at_once(&server).await else {
        return Ok(None);
    };
    let shared = request.shared_context.as_ref();
    // What a server must see unchanged to reuse the document it has read.
    let kind = format!(
        "{} {model} {:?} {:?}",
        shared.map_or("", |context| context.key()),
        request.effort,
        request.tools
    );
    let root = server::root(&server.local_base_url);
    let turn = match crate::model_calls::line(root, at_once, &kind) {
        Place::Now(turn) => turn,
        Place::Waiting(told) => {
            crate::pipeline::logging::emit(
                &request.app,
                format!(
                    "{}: waiting for the model on this computer to finish another step",
                    request.log_label
                ),
            );
            crate::cancellation::await_or_cancel(told, Some(&request.pass_key))
                .await?
                .map_err(|_| "The wait for the local model ended unexpectedly.".to_owned())?
        }
    };
    let bytes = request.prompt.len() + shared.map_or(0, |context| context.bytes());
    Ok(Some(LocalTurn {
        _turn: turn,
        _awake: settings
            .local_keep_awake
            .then(crate::local_models::keep_awake::hold),
        timeout_secs: crate::local_models::speed::time_limit(
            request.timeout_secs,
            &app_routes::measured_as(settings, model),
            bytes as u64 / 3,
        ),
    }))
}
