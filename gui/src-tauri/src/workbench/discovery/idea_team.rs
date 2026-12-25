//! One read-only idea session on the selected subscription. Provider events
//! establish child identity and completion independently of the lead's text.
use super::super::tasks::activity::Snapshot;
use super::super::{claude, codex, runtime, tasks};
use crate::connections::ConnectionId;
use tokio::sync::watch;

/// The most idea subagents one automation may use at once.
pub const MAX_IDEA_AGENTS: u8 = 8;

/// The action receipt is already durable when the coordinator calls this.
/// The permit spans preparation, the native lead and its children.
pub async fn run(
    binding: tasks::TaskBinding,
    prompt: String,
    model: Option<String>,
    effort: Option<String>,
    count: u8,
    progress: watch::Sender<Snapshot>,
    app: Option<tauri::AppHandle>,
) -> Result<serde_json::Value, String> {
    if !(1..=MAX_IDEA_AGENTS).contains(&count) {
        return Err("Invalid idea subagent count".into());
    }
    // The lead waits while its subagents work, so the team counts as them.
    let _calls = crate::model_calls::take(count.into()).await;
    let _permit = runtime::research_team_permit(
        binding.session_id.clone(),
        binding.workspace_id.clone(),
        app,
    )?;
    let (provider, model, effort) = crate::workbench::store::run_store(move |s| {
        tasks::validate_binding(&s, &binding)?;
        if !matches!(
            super::role_policy(&s, &binding.session_id)?,
            Some((false, _))
        ) {
            return Err(super::WorkbenchError::invalid(
                "Idea teams require an active read-only discovery role",
            ));
        }
        let overrides = s.session_snapshot(&binding.session_id)?.session.overrides;
        let inherit =
            |v: Option<String>, key: &str| v.or_else(|| overrides[key].as_str().map(str::to_owned));
        Ok((
            binding.connection_id,
            inherit(model, "model"),
            inherit(effort, "effort"),
        ))
    })
    .await
    .map_err(|e| e.message)?;
    let (text, children) = match provider {
        Some(ConnectionId::Chatgpt) => {
            codex::supervisor_manager()
                .connect()
                .await
                .map_err(|e| e.message)?
                .run_idea_team(prompt, model, effort, count, Some(progress))
                .await?
        }
        Some(connection @ (ConnectionId::ClaudeCode | ConnectionId::ClaudeCodeApi)) => {
            let mode = if connection == ConnectionId::ClaudeCodeApi {
                crate::agent_runtime::claude::AuthMode::Api
            } else {
                crate::agent_runtime::claude::AuthMode::Subscription
            };
            claude::plan_notice_confirmed(mode)?;
            crate::usage_allowance::claude_dispatch(
                mode == crate::agent_runtime::claude::AuthMode::Api,
            )?;
            claude::idea_team::run(mode, prompt, model, effort, count, Some(progress)).await?
        }
        _ => return Err("Idea subagents require ChatGPT or Claude Code".into()),
    };
    children.verify(count)?;
    Ok(
        serde_json::json!({"state":"completed","finalText":text,"completedIdeaAgents":children.ids().len(),"nativeIdeaAgentIds":children.ids()}),
    )
}
