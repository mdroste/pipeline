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

impl<'a> LlmOverrides<'a> {
    /// The reply limit sent to a service whose requests must name one. The
    /// console reports the same number.
    pub(crate) fn output_ceiling(&self) -> u32 {
        self.max_output_tokens
            .unwrap_or(crate::pipeline::api_common::DEFAULT_STEP_MAX_OUTPUT_TOKENS)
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
