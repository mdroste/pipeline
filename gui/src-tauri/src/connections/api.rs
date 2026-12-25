//! API connection resolution from a caller-owned settings snapshot.
//! Credentials stay in memory and are never serialized with connection metadata.
use serde_json::Value;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiProvider {
    OpenAi,
    Anthropic,
    Google,
    Local,
}
impl ApiProvider {
    pub fn connection(self) -> super::ConnectionId {
        match self {
            Self::OpenAi => super::ConnectionId::OpenAiApi,
            Self::Anthropic => super::ConnectionId::AnthropicApi,
            Self::Google => super::ConnectionId::GeminiApi,
            Self::Local => super::ConnectionId::Local,
        }
    }
    pub fn runtime(self) -> &'static str {
        match self {
            Self::OpenAi => "openai-api",
            Self::Anthropic => "anthropic-api",
            Self::Google => "google-api",
            Self::Local => "local",
        }
    }
}

#[derive(Clone)]
pub struct ApiConnection {
    pub provider: ApiProvider,
    pub endpoint: String,
    pub key: String,
    /// As saved. [`Self::sent_model`] is the name its server knows.
    pub model: String,
    pub effort: Option<String>,
    pub thinking: Option<Value>,
    /// What answers at a local or custom address. Empty for other providers.
    pub local: crate::local_models::server::LocalServer,
}

impl ApiConnection {
    /// The model's name in a request.
    pub fn sent_model(&self) -> &str {
        match self.provider {
            ApiProvider::Local => crate::local_models::app_routes::split(&self.model).1,
            _ => &self.model,
        }
    }
}

impl ApiProvider {
    pub fn key(self, settings: &crate::settings::Settings) -> Result<&str, String> {
        let key = match self {
            Self::OpenAi => &settings.openai_api_key,
            Self::Anthropic => &settings.anthropic_api_key,
            Self::Google => &settings.google_api_key,
            Self::Local => &settings.local_api_key,
        };
        if self != Self::Local && key.trim().is_empty() {
            return Err("Add an API key in Settings → Models.".into());
        }
        Ok(key)
    }
    pub fn endpoint(
        self,
        settings: &crate::settings::Settings,
        model: &str,
    ) -> Result<String, String> {
        if self == Self::Local {
            crate::settings::validate_local_base_url(&settings.local_base_url)?;
        }
        Ok(match self {
            Self::OpenAi => "https://api.openai.com/v1/responses".into(),
            Self::Anthropic => "https://api.anthropic.com/v1/messages".into(),
            Self::Google => {
                let mut url =
                    reqwest::Url::parse("https://generativelanguage.googleapis.com/v1beta/models/")
                        .unwrap();
                url.path_segments_mut()
                    .unwrap()
                    .pop_if_empty()
                    .push(&format!(
                        "{}:generateContent",
                        model.trim_start_matches("models/")
                    ));
                url.to_string()
            }
            Self::Local => format!(
                "{}/chat/completions",
                settings.local_base_url.trim().trim_end_matches('/')
            ),
        })
    }
}
