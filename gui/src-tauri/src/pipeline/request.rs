//! Per-call Review options. These never become Conversation runtime state.
/// Per-call model/effort overrides. When fields are `Some(non-empty)`, they
/// take precedence over the corresponding global settings for this single call.
/// Empty strings are treated as "no override" so callers can pass
/// step.model.as_str() directly.
#[derive(Default, Clone, Debug)]
pub struct LlmOverrides<'a> {
    /// Native Claude billing choice, frozen by connection dispatch.
    pub(crate) claude_auth: crate::agent_runtime::claude::AuthMode,
    pub model: Option<&'a str>,
    /// Human-readable resolved model provenance for the console. This can be
    /// populated even when CLI Automatic deliberately omits the model flag.
    pub model_display: Option<&'a str>,
    pub model_policy: Option<&'a str>,
    pub effort: Option<&'a str>,
    /// The caller already resolved the structured model policy. When true,
    /// `model: None` intentionally means CLI Automatic and must not fall back
    /// to a legacy settings string.
    pub model_resolved: bool,
    /// PDF to attach to the request on direct-API paths. CLI paths ignore
    /// this — there the prompt references the file path and the CLI's Read
    /// tool handles PDFs natively.
    pub pdf_attachment: Option<&'a std::path::Path>,
    /// Max output tokens on direct-API paths, where unset leaves the choice
    /// to `output_ceiling` or the service. CLI paths ignore this.
    pub max_output_tokens: Option<u32>,
    /// Optional schema for the terminal artifact. Every provider transport
    /// receives a native structured-output constraint when this is present;
    /// Pipeline still validates the original schema after the call.
    pub output_schema: Option<&'a serde_json::Value>,
    /// The run's artifact directory (absolute, forward slashes). When set,
    /// the call is allowed to write files — confined to this directory by
    /// each provider's sandbox mechanism — and callers should also set the
    /// subprocess cwd to this directory. `None` = read-only call.
    pub write_dir: Option<&'a str>,
    /// Immutable settings snapshot captured at run start. When absent (for
    /// standalone helper calls), settings are loaded normally.
    pub settings: Option<&'a crate::settings::Settings>,
    /// Run-local paper/orientation prefix. Direct APIs place it before the
    /// task-specific prompt; supported CLIs fork a warmed base session.
    pub shared_context: Option<std::sync::Arc<crate::pipeline::context_cache::PreparedContext>>,
    /// Lets a provider correct a rejected answer where it was written. One
    /// that can't continue a conversation ignores this and uses the prompt.
    pub correction: Option<crate::pipeline::correction::Correction>,
}

/// One model call as the dispatcher and every provider adapter take it.
#[derive(Clone, Copy)]
pub struct ProviderCall<'a> {
    pub app: &'a crate::emit::EventBus,
    pub prompt: &'a str,
    pub allowed_tools: &'a [&'a str],
    pub system_prompt: Option<&'a str>,
    /// Read only by the two command-line adapters.
    pub output_format: &'a str,
    pub timeout_secs: u64,
    pub label: &'a str,
    pub cwd: Option<&'a str>,
    pub read_dirs: &'a [&'a str],
    pub overrides: &'a LlmOverrides<'a>,
}

impl<'a> LlmOverrides<'a> {
    /// For the call that loads the shared context: no files to write and no
    /// form its answer must take.
    pub(crate) fn for_primer(&self) -> Self {
        Self {
            write_dir: None,
            output_schema: None,
            ..self.self_contained()
        }
    }

    /// For a call that carries the shared context in its own prompt.
    pub(crate) fn self_contained(&self) -> Self {
        Self {
            shared_context: None,
            ..self.clone()
        }
    }

    /// The reply limit sent to a service whose requests must name one. The
    /// console reports the same number.
    pub(crate) fn output_ceiling(&self) -> u32 {
        self.max_output_tokens
            .unwrap_or(crate::pipeline::api_common::DEFAULT_STEP_MAX_OUTPUT_TOKENS)
    }

    /// What the attached PDF adds to a shared context's cache key.
    pub(crate) fn attachment_key(&self) -> String {
        self.pdf_attachment
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default()
    }

    pub fn from_step_strings(model: &'a str, effort: &'a str) -> Self {
        Self {
            model: if model.trim().is_empty() {
                None
            } else {
                Some(model)
            },
            effort: if effort.trim().is_empty() {
                None
            } else {
                Some(effort)
            },
            ..Default::default()
        }
    }
}

/// The thinking level to send a model for the one chosen. A level that came
/// with another model, such as the default one, must not end the step.
pub(crate) fn thinking_for(
    app: &crate::emit::EventBus,
    label: &str,
    resolution: &crate::model_catalog::ResolvedModel,
    chosen: String,
) -> String {
    let wanted = chosen.trim();
    // A Gemini request carries only a level this build knows for the model, so
    // that decides here too, and what is recorded is what was sent.
    let gemini = resolution.connection == Some(crate::connections::ConnectionId::GeminiApi);
    let listed = if gemini {
        crate::connections::thinking::google_efforts(&resolution.resolved_model)
    } else {
        resolution.supported_efforts.clone()
    };
    if wanted.is_empty()
        || (listed.is_empty() && !gemini)
        || listed.iter().any(|level| level == wanted)
    {
        return chosen;
    }
    let sent = crate::connections::thinking::nearest(listed.iter().map(String::as_str), wanted)
        .unwrap_or_default();
    super::logging::emit(
        app,
        format!(
            "{label}: {} doesn't list {wanted} thinking; using {}",
            resolution.resolved_model,
            if sent.is_empty() { "its default" } else { sent }
        ),
    );
    sent.to_string()
}
