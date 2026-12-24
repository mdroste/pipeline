//! Requests to OpenAI's sign-in service for "Sign in with ChatGPT".
//!
//! Written from the public protocol pages at developers.openai.com/siwc, which
//! describe ordinary OAuth with PKCE for an app that keeps no secret. The first
//! sign-in registers Pipeline for that person and returns the client ID every
//! later request uses. Tokens go only to the service's own origin, redirects
//! are refused, and nothing here retries a code or a refresh token on its own:
//! both work once. Errors never repeat what the service sent back.

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::Url;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::time::Duration;

/// The name people see when they approve the connection.
pub(super) const APP_NAME: &str = "Pipeline";
/// Starts a new registration. Never saved as a client ID.
const NEW_CLIENT: &str = "dynamic_agent_client";
/// Permission to use the person's ChatGPT plan.
pub(super) const PLAN_SCOPE: &str = "chatgpt.tokens.use.direct";
const SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";
const MAX_REPLY: usize = 256 * 1024;
const DEADLINE: Duration = Duration::from_secs(30);
pub(crate) const UNREACHABLE: &str =
    "Pipeline couldn't reach ChatGPT. Check your connection and try again.";

/// Why a request to the sign-in service failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Failure {
    /// The service refused the saved sign-in for good.
    Ended,
    /// Nothing is known to be wrong with the sign-in; try again later.
    Unavailable,
    /// The reply can't be used.
    Invalid,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Ended => "Your ChatGPT sign-in has ended. Sign in again.",
            Self::Unavailable => UNREACHABLE,
            Self::Invalid => "ChatGPT sent a sign-in reply Pipeline couldn't use. Try again.",
        })
    }
}

/// The two OpenAI services this account talks to.
#[derive(Clone)]
pub(crate) struct Service {
    issuer: String,
    api: String,
    http: reqwest::Client,
}

#[derive(Deserialize)]
pub(super) struct Endpoints {
    issuer: String,
    authorization_endpoint: String,
    token_endpoint: String,
    revocation_endpoint: String,
    pub(super) jwks_uri: String,
}

#[derive(Deserialize)]
pub(super) struct Tokens {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    #[serde(default)]
    pub earliest_refresh_at: Option<i64>,
    #[serde(default)]
    pub scope: Option<String>,
    #[serde(default)]
    pub id_token: Option<String>,
}

/// The secrets of one trip through the browser.
pub(super) struct Attempt {
    pub state: String,
    pub nonce: String,
    pub verifier: String,
}

/// What the sign-in page needs to know about this installation and person.
pub(super) struct Authorize<'a> {
    /// A saved registration, or `None` to register Pipeline for a new account.
    pub client_id: Option<&'a str>,
    pub email: Option<&'a str>,
    pub host_id: &'a str,
    pub redirect: &'a str,
    /// Ask again for permission to use the plan.
    pub consent: bool,
}

/// An unguessable value for one sign-in.
pub(super) fn random() -> Result<String, String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|_| "Could not prepare ChatGPT sign-in")?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

impl Attempt {
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            state: random()?,
            nonce: random()?,
            verifier: random()?,
        })
    }
}

impl Service {
    /// Where requests on the person's plan go.
    pub const API: &str = "https://api.openai.com/v1";

    pub fn openai() -> Result<Self, String> {
        Self::at("https://auth.openai.com", Self::API)
    }

    pub(super) fn at(issuer: &str, api: &str) -> Result<Self, String> {
        Ok(Self {
            issuer: issuer.into(),
            api: api.into(),
            http: crate::http_client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .retry(reqwest::retry::never())
                .connect_timeout(Duration::from_secs(15))
                .user_agent(concat!("Pipeline/", env!("CARGO_PKG_VERSION")))
                .build()
                .map_err(|_| "Could not set up the ChatGPT connection")?,
        })
    }

    pub fn api(&self) -> &str {
        &self.api
    }

    pub(super) fn http(&self) -> &reqwest::Client {
        &self.http
    }

    pub(super) fn issuer(&self) -> &str {
        &self.issuer
    }

    /// The service's addresses. Every one must belong to the service itself.
    pub(super) async fn endpoints(&self) -> Result<Endpoints, Failure> {
        let address = format!("{}/.well-known/openid-configuration", self.issuer);
        let (status, body) = self.send(self.http.get(address)).await?;
        if !status.is_success() {
            return Err(Failure::Unavailable);
        }
        let found: Endpoints = serde_json::from_slice(&body).map_err(|_| Failure::Invalid)?;
        let ours = Url::parse(&self.issuer).map_err(|_| Failure::Invalid)?;
        let own =
            |address: &str| Url::parse(address).is_ok_and(|url| url.origin() == ours.origin());
        if found.issuer != self.issuer
            || ![
                &found.authorization_endpoint,
                &found.token_endpoint,
                &found.revocation_endpoint,
                &found.jwks_uri,
            ]
            .into_iter()
            .all(|address| own(address))
        {
            return Err(Failure::Invalid);
        }
        Ok(found)
    }

    pub(super) async fn exchange(
        &self,
        endpoints: &Endpoints,
        client_id: &str,
        code: &str,
        verifier: &str,
        redirect: &str,
    ) -> Result<Tokens, Failure> {
        self.tokens(
            endpoints,
            &[
                ("grant_type", "authorization_code"),
                ("client_id", client_id),
                ("code", code),
                ("code_verifier", verifier),
                ("redirect_uri", redirect),
                ("resource", &self.api),
            ],
        )
        .await
    }

    pub(super) async fn refresh(
        &self,
        client_id: &str,
        refresh_token: &str,
    ) -> Result<Tokens, Failure> {
        let endpoints = self.endpoints().await?;
        self.tokens(
            &endpoints,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", client_id),
                ("refresh_token", refresh_token),
                ("resource", &self.api),
            ],
        )
        .await
    }

    /// Ends the renewable session. Only the service's own confirmation counts.
    pub(super) async fn revoke(&self, client_id: &str, refresh_token: &str) -> Result<(), Failure> {
        let endpoints = self.endpoints().await?;
        let fields = [
            ("token", refresh_token),
            ("token_type_hint", "refresh_token"),
            ("client_id", client_id),
        ];
        let (status, _) = self
            .send(self.form(&endpoints.revocation_endpoint, &fields)?)
            .await?;
        if status.is_success() {
            Ok(())
        } else {
            Err(Failure::Unavailable)
        }
    }

    async fn tokens(
        &self,
        endpoints: &Endpoints,
        fields: &[(&str, &str)],
    ) -> Result<Tokens, Failure> {
        let (status, body) = self
            .send(self.form(&endpoints.token_endpoint, fields)?)
            .await?;
        if !status.is_success() {
            return Err(refusal(status, &body));
        }
        let tokens: Tokens = serde_json::from_slice(&body).map_err(|_| Failure::Invalid)?;
        let usable = |token: &str| {
            !token.is_empty()
                && token.len() <= 32 * 1024
                && token.bytes().all(|byte| byte.is_ascii_graphic())
        };
        if !usable(&tokens.access_token)
            || !usable(&tokens.refresh_token)
            || !(1..=31_536_000).contains(&tokens.expires_in)
        {
            return Err(Failure::Invalid);
        }
        Ok(tokens)
    }

    fn form(
        &self,
        address: &str,
        fields: &[(&str, &str)],
    ) -> Result<reqwest::RequestBuilder, Failure> {
        let mut body = Url::parse("https://localhost/").map_err(|_| Failure::Invalid)?;
        body.query_pairs_mut().extend_pairs(fields.iter().copied());
        Ok(self
            .http
            .post(address)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body.query().unwrap_or_default().to_owned()))
    }

    /// One bounded request and its whole reply.
    pub(super) async fn send(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<(reqwest::StatusCode, Vec<u8>), Failure> {
        tokio::time::timeout(DEADLINE, async {
            let mut reply = request.send().await.map_err(|_| Failure::Unavailable)?;
            let mut body = Vec::new();
            while let Some(chunk) = reply.chunk().await.map_err(|_| Failure::Unavailable)? {
                if body.len() + chunk.len() > MAX_REPLY {
                    return Err(Failure::Invalid);
                }
                body.extend_from_slice(&chunk);
            }
            Ok((reply.status(), body))
        })
        .await
        .map_err(|_| Failure::Unavailable)?
    }
}

impl Endpoints {
    pub(super) fn authorize(
        &self,
        service: &Service,
        attempt: &Attempt,
        request: &Authorize<'_>,
    ) -> Result<String, String> {
        let mut url =
            Url::parse(&self.authorization_endpoint).map_err(|_| Failure::Invalid.to_string())?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(attempt.verifier.as_bytes()));
        {
            let mut query = url.query_pairs_mut();
            query
                .append_pair("client_id", request.client_id.unwrap_or(NEW_CLIENT))
                .append_pair("ext_agent_host_id", request.host_id)
                .append_pair("response_type", "code")
                .append_pair("redirect_uri", request.redirect)
                .append_pair("scope", SCOPES)
                .append_pair("resource", service.api())
                .append_pair("state", &attempt.state)
                .append_pair("nonce", &attempt.nonce)
                .append_pair("code_challenge_method", "S256")
                .append_pair("code_challenge", &challenge);
            // The name belongs to a first registration only.
            if request.client_id.is_none() {
                query.append_pair("agent_name_hint", APP_NAME);
            }
            if let Some(email) = request.email.filter(|_| request.client_id.is_some()) {
                query.append_pair("login_hint", email);
            }
            if request.consent {
                query.append_pair("prompt", "consent");
            }
        }
        Ok(url.into())
    }
}

/// A usable client ID: opaque, and not the placeholder that asks for one.
pub(super) fn issued(client_id: &str) -> bool {
    client_id != NEW_CLIENT
        && (1..=200).contains(&client_id.len())
        && client_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

/// Only the codes OpenAI documents for a dead refresh token end a sign-in. A
/// proxy's error page or an outage must never sign anyone out.
fn refusal(status: reqwest::StatusCode, body: &[u8]) -> Failure {
    let reply: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    let code = reply["error"]["code"]
        .as_str()
        .or_else(|| reply["error"].as_str())
        .or_else(|| reply["code"].as_str())
        .unwrap_or_default();
    match code {
        "invalid_grant"
        | "invalid_refresh_token"
        | "token_expired"
        | "refresh_token_expired"
        | "refresh_token_invalidated"
        | "refresh_token_reused" => Failure::Ended,
        _ if status.is_server_error() || status.as_u16() == 429 => Failure::Unavailable,
        _ if code.is_empty() => Failure::Unavailable,
        _ => Failure::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_documented_code_ends_the_sign_in() {
        let refused = |status: u16, body: &str| {
            refusal(
                reqwest::StatusCode::from_u16(status).unwrap(),
                body.as_bytes(),
            )
        };
        assert_eq!(refused(400, r#"{"error":"invalid_grant"}"#), Failure::Ended);
        assert_eq!(
            refused(400, r#"{"error":{"code":"refresh_token_reused"}}"#),
            Failure::Ended
        );
        assert_eq!(refused(400, "<html>blocked</html>"), Failure::Unavailable);
        assert_eq!(refused(503, r#"{"error":"busy"}"#), Failure::Unavailable);
        assert_eq!(
            refused(401, r#"{"error":"invalid_client"}"#),
            Failure::Invalid
        );
    }

    #[test]
    fn a_first_sign_in_registers_and_a_later_one_reuses_the_registration() {
        let service = Service::openai().unwrap();
        let endpoints = Endpoints {
            issuer: service.issuer.clone(),
            authorization_endpoint: "https://auth.openai.com/api/accounts/authorize".into(),
            token_endpoint: String::new(),
            revocation_endpoint: String::new(),
            jwks_uri: String::new(),
        };
        let attempt = Attempt::new().unwrap();
        let query = |client_id, email| {
            let url = endpoints
                .authorize(
                    &service,
                    &attempt,
                    &Authorize {
                        client_id,
                        email,
                        host_id: "urn:uuid:host",
                        redirect: "http://127.0.0.1:1/auth/callback",
                        consent: false,
                    },
                )
                .unwrap();
            assert!(!url.contains(&attempt.verifier), "the verifier stays here");
            Url::parse(&url)
                .unwrap()
                .query_pairs()
                .into_owned()
                .collect::<std::collections::HashMap<_, _>>()
        };
        let first = query(None, Some("a@example.invalid"));
        assert_eq!(first["client_id"], NEW_CLIENT);
        assert_eq!(first["agent_name_hint"], "Pipeline");
        assert!(!first.contains_key("login_hint"));
        assert!(first["scope"].contains(PLAN_SCOPE));
        let later = query(Some("oaiapp_1"), Some("a@example.invalid"));
        assert_eq!(later["client_id"], "oaiapp_1");
        assert_eq!(later["login_hint"], "a@example.invalid");
        assert!(!later.contains_key("agent_name_hint"));
        assert!(issued("oaiapp_1") && !issued(NEW_CLIENT) && !issued("a b"));
    }
}
