//! What a call does once its provider's plan has run out: it says so, and asks
//! the backup provider the settings name, once, in the time that is left.

use super::{
    execute_provider_once, local_turn, OwnedRequest, ProviderCallResult, Result, UsageLimitFallback,
};
use crate::pipeline::request::{thinking_for, LlmOverrides};
use std::time::Instant;

fn emit_usage_limit_event(
    request: &OwnedRequest,
    provider: &str,
    error: &str,
    status: &str,
    fallback_provider: Option<&str>,
    fallback_model: Option<&str>,
) {
    // An API key and a plan from the same provider run out separately.
    let connection = |provider: &str| {
        crate::connections::ConnectionId::for_review(provider, &request.settings).ok()
    };
    let _ = request.app.emit_event(
        "pipeline:provider-limit",
        serde_json::json!({
            "connection": connection(provider),
            "fallback_connection": fallback_provider.and_then(connection),
            "pass_key": request.pass_key,
            "label": request.log_label,
            "provider": provider,
            "message": error,
            "status": status,
            "fallback_provider": fallback_provider,
            "fallback_model": fallback_model,
        }),
    );
}

pub(super) fn announce_usage_fallback(
    request: &OwnedRequest,
    provider: &str,
    error: &str,
    fallback: Option<&str>,
) -> std::result::Result<(), String> {
    if let Some(target) = fallback {
        let primary = crate::connections::ConnectionId::for_review(provider, &request.settings);
        let backup = crate::connections::ConnectionId::for_review(target, &request.settings);
        if matches!((primary, backup), (Ok(primary), Ok(backup)) if !primary.permits_usage_fallback(backup))
        {
            let blocked = format!("[claude-auth] {error}; Claude subscription mode cannot switch to an API-billed backup. Choose an API connection explicitly to use API billing. No API fallback was attempted.");
            emit_usage_limit_event(
                request,
                provider,
                &blocked,
                "fallback_blocked",
                fallback,
                None,
            );
            return Err(blocked);
        }
    }
    emit_usage_limit_event(
        request,
        provider,
        error,
        if fallback.is_some() {
            "fallback_starting"
        } else {
            "exhausted"
        },
        fallback,
        None,
    );
    Ok(())
}

/// Ends a call whose provider reached its usage limit, through the backup
/// provider when there is one that may take it.
pub(super) async fn after_usage_limit(
    request: &OwnedRequest,
    primary_overrides: &LlmOverrides<'_>,
    primary_provider: &str,
    primary: ProviderCallResult,
    primary_error: String,
    total_started: Instant,
) -> Result {
    let fallback_provider = request.settings.usage_limit_fallback_agent();
    crate::pipeline::logging::emit(
        &request.app,
        format!(
            "ERROR: {} reached an account usage limit during {}: {}",
            primary_provider, request.log_label, primary_error
        ),
    );
    if let Err(error) =
        announce_usage_fallback(request, primary_provider, &primary_error, fallback_provider)
    {
        return primary.failed(error, total_started);
    }

    let Some(fallback_provider) = fallback_provider else {
        return primary.finish(total_started);
    };

    if request.pdf_attachment.is_some() && fallback_provider == "local" {
        let fallback_error =
            "the Local fallback cannot receive the PDF attachment required by this call";
        emit_usage_limit_event(
            request,
            primary_provider,
            &primary_error,
            "fallback_failed",
            Some(fallback_provider),
            None,
        );
        return primary.failed(
            format!("{primary_error}; usage-limit fallback was not run because {fallback_error}"),
            total_started,
        );
    }

    let selection = request
        .settings
        .usage_limit_fallback_model_selection(fallback_provider);
    let resolution = match crate::cancellation::await_or_cancel(
        crate::model_catalog::resolve(
            fallback_provider,
            request.settings.as_ref(),
            selection.as_ref(),
        ),
        Some(&request.pass_key),
    )
    .await
    {
        Ok(Ok(resolution)) => resolution,
        Ok(Err(error)) | Err(error) => {
            emit_usage_limit_event(
                request,
                primary_provider,
                &primary_error,
                "fallback_failed",
                Some(fallback_provider),
                None,
            );
            return primary.failed(format!(
                    "{primary_error}; could not resolve usage-limit fallback provider '{fallback_provider}': {error}"
                ), total_started);
        }
    };
    let effort = thinking_for(
        &request.app,
        &request.log_label,
        &resolution,
        request
            .settings
            .usage_limit_fallback_effort(fallback_provider),
    );
    let model_policy = resolution.selection.label();
    // Never surface the CLI Automatic placeholder: name the expected model
    // and who picks it.
    let fallback_model_label =
        crate::model_catalog::describe_resolution(fallback_provider, &resolution);
    let mut fallback_overrides = primary_overrides.clone();
    fallback_overrides.model = resolution.command_model.as_deref();
    fallback_overrides.model_display = Some(&resolution.resolved_model);
    fallback_overrides.model_policy = Some(&model_policy);
    fallback_overrides.model_resolved = true;
    // The next attempt starts with the primary again, so the fallback
    // neither continues a conversation nor leaves one open.
    fallback_overrides.correction = None;
    fallback_overrides.effort = (!effort.trim().is_empty()).then_some(effort.as_str());

    // A model on this computer may be busy with another step of the review.
    let model = resolution.command_model.as_deref();
    let backup_turn = match local_turn::wait(request, fallback_provider, model).await {
        Ok(turn) => turn,
        Err(error) => return primary.failed(error, total_started),
    };
    let elapsed = total_started.elapsed().as_secs();
    let remaining = backup_turn.as_ref().map_or_else(
        || request.timeout_secs.saturating_sub(elapsed).max(1),
        |turn| turn.timeout_secs,
    );
    // The primary attempt failed, so its files are not the fallback's.
    let set_aside = match request.write_dir.as_deref() {
        Some(root) => crate::pipeline::unit_files::set_aside_files(root).await,
        None => Ok(()),
    };
    if let Err(error) = set_aside {
        emit_usage_limit_event(
            request,
            primary_provider,
            &primary_error,
            "fallback_failed",
            Some(fallback_provider),
            Some(&fallback_model_label),
        );
        return primary.failed(
            format!("{primary_error}; usage-limit fallback was not run because {error}"),
            total_started,
        );
    }
    let fallback_label = format!("{} · usage-limit fallback", request.log_label);
    crate::pipeline::logging::emit(
        &request.app,
        format!(
            "WARNING: {}: continuing with usage-limit fallback {} / {}",
            request.log_label, fallback_provider, fallback_model_label
        ),
    );
    let fallback = execute_provider_once(
        request,
        &fallback_overrides,
        Some(fallback_provider),
        &fallback_label,
        remaining,
    )
    .await;
    drop(backup_turn);
    let mut total_usage = primary.usage;
    total_usage.add_usage(fallback.usage);
    let status = if fallback.output.is_ok() {
        "recovered"
    } else {
        "fallback_failed"
    };
    let fallback_model_label = fallback
        .reported_model
        .clone()
        .unwrap_or(fallback_model_label);
    emit_usage_limit_event(
        request,
        primary_provider,
        &primary_error,
        status,
        Some(fallback_provider),
        Some(&fallback_model_label),
    );
    let output = fallback.output.map_err(|fallback_error| {
        format!(
            "{primary_error}; usage-limit fallback {fallback_provider} / {fallback_model_label} also failed: {fallback_error}"
        )
    });

    Result {
        output,
        usage: total_usage,
        duration_secs: total_started.elapsed().as_secs(),
        reported_model: primary.reported_model,
        usage_limit_fallback: Some(UsageLimitFallback {
            provider: fallback_provider.to_string(),
            resolution,
            effort,
            reported_model: fallback.reported_model,
            primary_usage: primary.usage,
            primary_duration_secs: primary.duration_secs,
            fallback_usage: fallback.usage,
            fallback_duration_secs: fallback.duration_secs,
        }),
    }
}
