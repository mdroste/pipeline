//! Interactive, cancellable sign-in. The UI receives the browser prompt and
//! display names, then selects a resource by index. Access and refresh tokens
//! stay native. One short-lived picker is available at a time.
mod browser;
#[cfg(test)]
#[path = "auth/flow_tests.rs"]
mod flow_tests;
use super::{
    connections,
    providers::{self, Resource},
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use chrono::Utc;
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::ipc::Channel;
use tokio_util::sync::CancellationToken;

const EXPIRED: &str = "Sign-in expired or was cancelled. Sign in again.";
const INVALID: &str = "Could not authorize this account. Check the app settings and try again.";
const GITHUB_TOKEN: &str = "https://github.com/login/oauth/access_token";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(super) enum Provider {
    Github,
    Google,
    /// A personal API token, sent as a bearer token to api.todoist.com.
    Todoist,
    /// The researcher's own API key (kept as `client_id`) and a token.
    Trello,
    /// A free API key; OpenAlex takes it in the query string.
    OpenAlex,
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Grant {
    pub(super) id: String,
    pub(super) provider: Provider,
    client_id: String,
    client_secret: String,
    pub(super) access: String,
    refresh: Option<String>,
    expires: Option<i64>,
}

#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
}

fn random() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| INVALID)?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

async fn post(endpoint: &str, fields: &[(&str, &str)]) -> Result<serde_json::Value, String> {
    let body = super::request(
        Url::parse(endpoint).map_err(|_| INVALID)?,
        None,
        Some(fields),
    )
    .await?;
    serde_json::from_str(&body).map_err(|_| INVALID.into())
}

impl Grant {
    fn new(
        provider: Provider,
        client_id: String,
        client_secret: String,
        tokens: Tokens,
    ) -> Result<Self, String> {
        let mut grant = Grant {
            id: random()?,
            provider,
            client_id,
            client_secret,
            access: String::new(),
            refresh: None,
            expires: None,
        };
        grant.update(tokens)?;
        Ok(grant)
    }

    fn update(&mut self, tokens: Tokens) -> Result<(), String> {
        if tokens.access_token.is_empty()
            || tokens.access_token.len() > 8192
            || !tokens.access_token.bytes().all(|b| b.is_ascii_graphic())
        {
            return Err(INVALID.into());
        }
        self.access = tokens.access_token;
        if let Some(refresh) = tokens.refresh_token {
            self.refresh = Some(refresh);
        }
        self.expires = tokens
            .expires_in
            .map(|s| Utc::now().timestamp() + s.min(31_536_000) as i64);
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn for_test(provider: Provider, access: &str) -> Grant {
        token_grant(provider, String::new(), access.into()).unwrap()
    }

    /// Trello's API key, which the researcher created and pasted.
    pub(super) fn key(&self) -> &str {
        &self.client_id
    }

    pub(super) fn expiring(&self) -> bool {
        self.expires
            .is_some_and(|exp| exp <= Utc::now().timestamp() + 120)
    }

    pub(super) async fn renew(&mut self) -> Result<(), String> {
        let refresh = self
            .refresh
            .as_deref()
            .ok_or("Access expired. Reconnect in Manage.")?;
        let mut fields = vec![
            ("client_id", self.client_id.as_str()),
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh),
        ];
        let url = match self.provider {
            Provider::Google => {
                if !self.client_secret.is_empty() {
                    fields.push(("client_secret", &self.client_secret));
                }
                GOOGLE_TOKEN
            }
            Provider::Github => GITHUB_TOKEN,
            Provider::Todoist | Provider::Trello | Provider::OpenAlex => {
                return Err("Access expired. Reconnect in Manage.".into())
            }
        };
        let json = post(url, &fields).await?;
        let tokens =
            serde_json::from_value(json).map_err(|_| "Access expired. Reconnect in Manage.")?;
        self.update(tokens)
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "method",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Login {
    Github {
        client_id: String,
    },
    Google {
        client_id: String,
        client_secret: String,
    },
    Token {
        token: String,
    },
    Todoist {
        token: String,
    },
    Trello {
        key: String,
        token: String,
    },
    /// `author` is an ORCID or a name to look up.
    #[serde(rename = "openalex")]
    OpenAlex {
        key: String,
        author: String,
    },
    Existing {
        id: String,
    },
}
/// A pasted key or token: one line of visible ASCII, no longer than `most`.
fn pasted(value: &str, most: usize, message: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > most || !value.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(message.into());
    }
    Ok(value.into())
}
fn token_grant(provider: Provider, key: String, token: String) -> Result<Grant, String> {
    Grant::new(
        provider,
        key,
        String::new(),
        Tokens {
            access_token: token,
            refresh_token: None,
            expires_in: None,
        },
    )
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Prompt {
    url: String,
    user_code: Option<String>,
}

#[derive(Serialize)]
pub(crate) struct Catalog {
    pub(super) account: String,
    pub(super) resources: Vec<Resource>,
}

struct Ready {
    grant: Grant,
    choices: Catalog,
    existing: Option<String>,
    expires: Instant,
}

struct Attempt {
    id: String,
    cancel: CancellationToken,
    ready: Option<Ready>,
}
static ATTEMPT: Mutex<Option<Attempt>> = Mutex::new(None);

#[derive(Deserialize)]
pub(crate) struct Selection {
    pub(super) login: String,
    index: usize,
}

pub(super) struct Pick {
    pub(super) grant: Grant,
    pub(super) account: String,
    pub(super) resource: Resource,
    pub(super) existing: Option<String>,
}
impl Selection {
    pub(super) fn pick(&self) -> Result<Pick, String> {
        let lock = ATTEMPT.lock().map_err(|_| EXPIRED)?;
        let ready = lock
            .as_ref()
            .filter(|a| a.id == self.login)
            .and_then(|a| a.ready.as_ref())
            .filter(|r| Instant::now() < r.expires)
            .ok_or(EXPIRED)?;
        Ok(Pick {
            grant: ready.grant.clone(),
            account: ready.choices.account.clone(),
            resource: ready
                .choices
                .resources
                .get(self.index)
                .ok_or(EXPIRED)?
                .clone(),
            existing: ready.existing.clone(),
        })
    }
}

fn client(value: String, default: Option<&str>, google: bool) -> Result<String, String> {
    let id = if value.trim().is_empty() {
        default.unwrap_or("")
    } else {
        value.trim()
    };
    if id.is_empty()
        || id.len() > 256
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        || (google && !id.ends_with(".apps.googleusercontent.com"))
    {
        return Err(if google {
            "Enter a Google Desktop app client ID to sign in."
        } else {
            "Enter a GitHub App client ID or use a fine-grained token."
        }
        .into());
    }
    Ok(id.into())
}

async fn sign_in(login: Login, prompt: Channel<Prompt>) -> Result<Ready, String> {
    let mut existing = None;
    let mut hint = String::new();
    let grant = match login {
        Login::Github { client_id } => {
            browser::github(
                client(client_id, option_env!("PIPELINE_GITHUB_CLIENT_ID"), false)?,
                prompt,
            )
            .await?
        }
        Login::Google {
            client_id,
            client_secret,
        } => {
            if client_secret.len() > 512 {
                return Err(INVALID.into());
            }
            browser::google(
                client(client_id, option_env!("PIPELINE_GOOGLE_CLIENT_ID"), true)?,
                client_secret.trim().into(),
                prompt,
            )
            .await?
        }
        Login::Token { token } => {
            let token = token.trim();
            if !token.starts_with("github_pat_") {
                return Err("Use a fine-grained GitHub token with read access to Issues.".into());
            }
            Grant::new(
                Provider::Github,
                String::new(),
                String::new(),
                Tokens {
                    access_token: token.into(),
                    refresh_token: None,
                    expires_in: None,
                },
            )?
        }
        Login::Todoist { token } => token_grant(
            Provider::Todoist,
            String::new(),
            pasted(
                &token,
                256,
                "Paste a Todoist API token from Settings → Integrations → Developer.",
            )?,
        )?,
        Login::Trello { key, token } => token_grant(
            Provider::Trello,
            pasted(&key, 128, "Paste your Trello API key.")?,
            pasted(
                &token,
                512,
                "Paste the Trello token you allowed for Pipeline.",
            )?,
        )?,
        Login::OpenAlex { key, author } => {
            hint = author.chars().take(200).collect();
            token_grant(
                Provider::OpenAlex,
                String::new(),
                pasted(&key, 128, "Paste your OpenAlex API key.")?,
            )?
        }
        Login::Existing { id } => {
            let grant = connections::authorized(&id).await?;
            existing = Some(id);
            grant
        }
    };
    let (account, resources) = providers::discover(&grant, &hint).await?;
    Ok(Ready {
        grant,
        choices: Catalog { account, resources },
        existing,
        expires: Instant::now() + Duration::from_secs(600),
    })
}

#[tauri::command]
pub(crate) async fn dashboard_sign_in(
    attempt: String,
    login: Login,
    prompt: Channel<Prompt>,
) -> Result<Catalog, String> {
    if attempt.len() != 36 {
        return Err(INVALID.into());
    }
    let cancel = CancellationToken::new();
    if let Some(previous) = ATTEMPT.lock().map_err(|_| EXPIRED)?.replace(Attempt {
        id: attempt.clone(),
        cancel: cancel.clone(),
        ready: None,
    }) {
        previous.cancel.cancel();
    }
    let ready = tokio::select! {
        _ = cancel.cancelled() => return Err(EXPIRED.into()),
        result = tokio::time::timeout(Duration::from_secs(900), sign_in(login,prompt)) => result.map_err(|_|EXPIRED)??,
    };
    let list = Catalog {
        account: ready.choices.account.clone(),
        resources: ready.choices.resources.clone(),
    };
    {
        let mut lock = ATTEMPT.lock().map_err(|_| EXPIRED)?;
        let active = lock.as_mut().filter(|a| a.id == attempt).ok_or(EXPIRED)?;
        active.ready = Some(ready);
    }
    tokio::spawn(async move {
        tokio::select! {
            _ = cancel.cancelled() => (),
            _ = tokio::time::sleep(Duration::from_secs(600)) => dashboard_cancel_sign_in(attempt),
        }
    });
    Ok(list)
}

#[tauri::command]
pub(crate) fn dashboard_cancel_sign_in(attempt: String) {
    if let Ok(mut lock) = ATTEMPT.lock() {
        if let Some(active) = lock.take_if(|a| a.id == attempt) {
            active.cancel.cancel();
        }
    }
}

#[cfg(test)]
pub(super) fn test_catalog() -> Selection {
    let grant = Grant::new(
        Provider::Github,
        "client".into(),
        String::new(),
        Tokens {
            access_token: "opaque-access".into(),
            refresh_token: Some("opaque-refresh".into()),
            expires_in: Some(3600),
        },
    )
    .unwrap();
    let choices = Catalog {
        account: "@researcher".into(),
        resources: vec![Resource {
            address: "https://github.com/team/private".into(),
            name: "team/private".into(),
            private: true,
        }],
    };
    let login = random().unwrap();
    *ATTEMPT.lock().unwrap() = Some(Attempt {
        id: login.clone(),
        cancel: CancellationToken::new(),
        ready: Some(Ready {
            grant,
            choices,
            existing: None,
            expires: Instant::now() + Duration::from_secs(120),
        }),
    });
    Selection { login, index: 0 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_preserves_google_token_and_replaces_rotated_github_token() {
        let tokens = |refresh: Option<&str>, expires| Tokens {
            access_token: "access".into(),
            refresh_token: refresh.map(Into::into),
            expires_in: Some(expires),
        };
        let mut grant = Grant::new(
            Provider::Google,
            "client".into(),
            String::new(),
            tokens(Some("first"), 1),
        )
        .unwrap();
        assert!(grant.expiring());
        grant.update(tokens(None, 3600)).unwrap();
        assert!(!grant.expiring());
        assert_eq!(grant.refresh.as_deref(), Some("first"));
        grant.update(tokens(Some("second"), 3600)).unwrap();
        assert_eq!(grant.refresh.as_deref(), Some("second"));
    }
}
