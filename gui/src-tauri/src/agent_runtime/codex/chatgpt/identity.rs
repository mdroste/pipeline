//! Whose sign-in this is: checks the ID token a browser sign-in returned.
//! Signature, issuer, audience, expiry and nonce all have to match before its
//! tokens are saved.

use super::oauth::{Endpoints, Failure, Service};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use ring::signature::{RsaPublicKeyComponents, RSA_PKCS1_2048_8192_SHA256};
use serde::Deserialize;
use serde_json::Value;

/// Allowed difference between this computer's clock and OpenAI's.
const CLOCK_SLACK: i64 = 120;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Identity {
    pub subject: String,
    pub email: Option<String>,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
}

#[derive(Deserialize)]
struct KeySet {
    keys: Vec<PublicKey>,
}

#[derive(Deserialize)]
struct PublicKey {
    #[serde(default)]
    kid: String,
    #[serde(default)]
    kty: String,
    #[serde(default)]
    n: String,
    #[serde(default)]
    e: String,
}

fn decode<T: serde::de::DeserializeOwned>(part: &str) -> Option<T> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()
}

/// The account in a token that came straight from the sign-in service in
/// answer to a refresh. TLS already vouches for it, so only the claims are read.
pub(super) fn refreshed(token: &str) -> Option<Identity> {
    let claims: Value = decode(token.split('.').nth(1)?)?;
    identity(&claims)
}

fn identity(claims: &Value) -> Option<Identity> {
    let text = |name: &str| {
        claims[name]
            .as_str()
            .filter(|value| !value.is_empty() && value.len() <= 512)
            .map(str::to_owned)
    };
    Some(Identity {
        subject: text("sub")?,
        email: text("email"),
    })
}

pub(super) async fn verify(
    service: &Service,
    endpoints: &Endpoints,
    token: &str,
    client_id: &str,
    nonce: &str,
) -> Result<Identity, Failure> {
    let (status, body) = service
        .send(service.http().get(&endpoints.jwks_uri))
        .await?;
    if !status.is_success() {
        return Err(Failure::Unavailable);
    }
    let keys: KeySet = serde_json::from_slice(&body).map_err(|_| Failure::Invalid)?;
    check(
        token,
        &keys,
        service.issuer(),
        client_id,
        nonce,
        chrono::Utc::now().timestamp(),
    )
    .ok_or(Failure::Invalid)
}

fn check(
    token: &str,
    keys: &KeySet,
    issuer: &str,
    client_id: &str,
    nonce: &str,
    now: i64,
) -> Option<Identity> {
    let (signed, signature) = token.rsplit_once('.')?;
    let (header, claims) = signed.split_once('.')?;
    let header: Header = decode(header)?;
    if header.alg != "RS256" {
        return None;
    }
    let key = keys
        .keys
        .iter()
        .find(|key| key.kid == header.kid && key.kty == "RSA")?;
    RsaPublicKeyComponents {
        n: URL_SAFE_NO_PAD.decode(&key.n).ok()?,
        e: URL_SAFE_NO_PAD.decode(&key.e).ok()?,
    }
    .verify(
        &RSA_PKCS1_2048_8192_SHA256,
        signed.as_bytes(),
        &URL_SAFE_NO_PAD.decode(signature).ok()?,
    )
    .ok()?;
    let claims: Value = decode(claims)?;
    let audience = match &claims["aud"] {
        Value::String(only) => only == client_id,
        // Several audiences need the token to say who it was issued to.
        Value::Array(many) => {
            many.iter().any(|one| one == client_id)
                && (many.len() == 1 || claims["azp"] == client_id)
        }
        _ => false,
    };
    let current = claims["exp"]
        .as_i64()
        .is_some_and(|at| at > now - CLOCK_SLACK)
        && claims["iat"]
            .as_i64()
            .is_some_and(|at| at < now + CLOCK_SLACK);
    if claims["iss"] != issuer || !audience || !current || claims["nonce"] != nonce {
        return None;
    }
    identity(&claims)
}

#[cfg(test)]
#[path = "identity_tests.rs"]
mod tests;
