//! A stand-in for OpenAI's sign-in and API services. No account, browser or
//! outside network.
use base64::{
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
    Engine,
};
use reqwest::Url;
use ring::signature::{KeyPair, RsaKeyPair, RSA_PKCS1_SHA256};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// Signs the stand-in's ID tokens. Made for these tests and used nowhere else.
const TEST_KEY: &str =
    "MIIEvAIBADANBgkqhkiG9w0BAQEFAASCBKYwggSiAgEAAoIBAQCRR4/tI413gd0cAe5Tfkw7UKtdXf5J72bZ\
     VU2xkMlQEMsycFRXvh2U2rKsE1sMI0SHj9OrV98uatoJUPq73nSJPSRIJWhoY+8HzawMrH4rBV79flcu1UCA\
     LK1B7/pqzs4rykWMwdCHQjUmF1z+bHG15PyDUlnkteV2FKrWfPPEOl0U05kY1Ajcu7ifP86N7YwVc7pgVdGe\
     qAUQezEPy8G4AkU/rwMcfHkpTFDP8Z0TT3Q9oAb70dFsXCPl20d2Sdq2V7rxvmecERD5jUQEXLdImi+GfIVm\
     IuC+UfwwNniSKc1UIX51jdJqsVO8OWRns5Jc6X0776P4ISlaGWngERWdAgMBAAECggEAFkf6sbTEb1n+Mpu0\
     NN93qxgz9AmkpKvAIyBzXkKVsX8l3uo98UgR6uDAyuXcDqhBDCZ5oPuE2e5e2tNt5Q7Y4ix7qkn8cZg0EocP\
     dlElN41nFGtCTUc9EXtopiZ7SlLF6Y7n7E7UX84+bwVhyI6SwQIp3S0t5scj9mB0lBlNXKCYsAEhoBgRk8me\
     70y444vCEb6EGFj2o+Rc3U4ZP+NJLTLD2L5v6bmeyDJVsA3UxL9mo9GcQPskXLt1TcfhkWGcGTRKNe1iwfBI\
     Mcv6o0VK4wMvSzZ9VkoXaIOrzSVYavWQGnMzEodwxLRa+BBsyqbgu5UUxSlCvJcjLouYY/G8yQKBgQDIRyG4\
     3SBSu7gEWx/hCUbwP//p1sfBRwj4eZt7uAa/SYmsor/xFqWCgFo20Lmy3y+RnHi5VaPsPc8EBXPpWoV8nVXJ\
     sJoSh5W/bifExfSBLVVUDFlA2b9LcsuQQ07qMSIYk76FNYx0ly3s+Y0gJPmyM8LVvkp98BSCZNrx4PZH9QKB\
     gQC5sydlJXFvfjin6Lk5RtHnZTGMEO4XJXPluZvZlhRor3u/MVMSgKpVnwQZQtvFVaT49ErP8TcJUeHKXPUf\
     LfD9l5zgFsB8wNBBfYlinBeIZaARhQGJ3oLAth6BJWlCAEWnD7Qcx81GHEbCs26gucDZ0EEqVYLEcu9s5uxR\
     j+OWCQKBgBVGiSyMQQzI6El+LKrJQ4HuKo96w4mitC9BK+U+rWjQtRFj0KQZ1cdBP1QnZDK+Rt1fE+wMTvef\
     sUgqFCAr/5Y3WI+udQ+W26+UUiEzLkAywqfFEA41k36+WSWgINf8FDUsLMcV4y/Xh4dvEzDg/K2TlhUCvAMY\
     5/TaJfAgB8mpAoGAPOXXoX/p91o5UjcrpvDmnS++U+Spb8XEgC2iQnTJNJt3xXdzernfIj0HpxEZ6VjwxQO4\
     FQFRvyivFyHs8NCsGz3BIGvVrBO/N/rnNwNhZEWPfK9VldT2pCQVVNzj69UTAnpP4rBTTQ6w1eDqAqNn7wYw\
     mKV6QNpAUkJYdVbul6ECgYB2vSSE+uYIV17Dgk1NDnV2Ya/oS2M7C4MTYuJmcRpIp6fPnPQVyNfu1Jl+Kufh\
     FcFsQc6YqaVt/4DqNu1Pg7+MCbb43OKdgpMhPntBOWD9kFl4dnVm0Ovf54AoC/efC/F3uLGbkSV/UdC6MxHE\
     A9Z0KyTBDaB6OOt7CSnQBt2NFg==";
pub(super) const PLAN_SCOPES: &str =
    "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct";

fn key() -> RsaKeyPair {
    RsaKeyPair::from_pkcs8(&STANDARD.decode(TEST_KEY).unwrap()).unwrap()
}

pub(super) fn keys() -> Value {
    let key = key();
    let public = ring::rsa::PublicKeyComponents::<Vec<u8>>::from(key.public_key());
    json!({"keys":[{"kid":"test","kty":"RSA","alg":"RS256",
        "n":URL_SAFE_NO_PAD.encode(public.n),"e":URL_SAFE_NO_PAD.encode(public.e)}]})
}

pub(super) fn sign(claims: &Value) -> String {
    let part = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let signed = format!(
        "{}.{}",
        part(&json!({"alg":"RS256","kid":"test"})),
        part(claims)
    );
    let key = key();
    let mut signature = vec![0; key.public().modulus_len()];
    key.sign(
        &RSA_PKCS1_SHA256,
        &ring::rand::SystemRandom::new(),
        signed.as_bytes(),
        &mut signature,
    )
    .unwrap();
    format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))
}

/// How the stand-in behaves, changed while a test runs.
#[derive(Clone)]
pub(super) struct Behavior {
    pub subject: String,
    pub scope: String,
    /// The nonce the last sign-in page was opened with, unless a test lies.
    pub nonce: Option<String>,
    /// Refuse renewals with this status and error code.
    pub refuse_renewal: Option<(u16, &'static str)>,
    pub refuse_revocation: bool,
    /// Hold each renewal this long before answering.
    pub renewal_delay: std::time::Duration,
}

/// Each request's path and form fields.
type Requests = Arc<Mutex<Vec<(String, HashMap<String, String>)>>>;

pub(super) struct Service {
    pub address: String,
    pub behavior: Arc<Mutex<Behavior>>,
    pub seen: Requests,
}

pub(super) async fn start() -> Service {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let behavior = Arc::new(Mutex::new(Behavior {
        subject: "alice".into(),
        scope: PLAN_SCOPES.into(),
        nonce: None,
        refuse_renewal: None,
        refuse_revocation: false,
        renewal_delay: Default::default(),
    }));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (issuer, rules, log) = (address.clone(), behavior.clone(), seen.clone());
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(answer(socket, issuer.clone(), rules.clone(), log.clone()));
        }
    });
    Service {
        address,
        behavior,
        seen,
    }
}

async fn answer(mut socket: TcpStream, issuer: String, rules: Arc<Mutex<Behavior>>, log: Requests) {
    let mut bytes = Vec::new();
    let mut chunk = [0; 4096];
    let (head, mut body) = loop {
        let count = socket.read(&mut chunk).await.unwrap_or(0);
        if count == 0 {
            return;
        }
        bytes.extend_from_slice(&chunk[..count]);
        if let Some(end) = bytes.windows(4).position(|part| part == b"\r\n\r\n") {
            break (
                String::from_utf8(bytes[..end].to_vec()).unwrap(),
                bytes[end + 4..].to_vec(),
            );
        }
    };
    let length = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map_or(0, |(_, value)| value.trim().parse().unwrap());
    while body.len() < length {
        let count = socket.read(&mut chunk).await.unwrap();
        body.extend_from_slice(&chunk[..count]);
    }
    let path = head.split_ascii_whitespace().nth(1).unwrap().to_owned();
    let form: HashMap<String, String> = Url::parse(&format!(
        "http://form/?{}",
        String::from_utf8(body).unwrap()
    ))
    .unwrap()
    .query_pairs()
    .into_owned()
    .collect();
    let count = {
        let mut log = log.lock().unwrap();
        log.push((path.clone(), form.clone()));
        log.len()
    };
    let rules = rules.lock().unwrap().clone();
    let (status, reply) = match path.as_str() {
        "/.well-known/openid-configuration" => (
            200,
            json!({"issuer":issuer,"authorization_endpoint":format!("{issuer}/authorize"),
                "token_endpoint":format!("{issuer}/token"),"revocation_endpoint":format!("{issuer}/revoke"),
                "jwks_uri":format!("{issuer}/keys")}),
        ),
        "/keys" => (200, keys()),
        "/v1/models" => (
            200,
            json!({"models":[{"slug":"fixture","display_name":"Fixture","visibility":"list","priority":1,
                "supported_reasoning_levels":[{"effort":"high","description":"High"}]}]}),
        ),
        "/revoke" if rules.refuse_revocation => (503, json!({"error":"busy"})),
        "/revoke" => (200, json!({})),
        "/token" => {
            let renewal = form["grant_type"] == "refresh_token";
            if renewal {
                tokio::time::sleep(rules.renewal_delay).await;
            }
            match rules.refuse_renewal.filter(|_| renewal) {
                Some((status, code)) => (status, json!({ "error": code })),
                None => {
                    let now = chrono::Utc::now().timestamp();
                    let id = sign(
                        &json!({"iss":issuer,"aud":form["client_id"],"sub":rules.subject,
                        "email":format!("{}@example.invalid",rules.subject),"nonce":rules.nonce,
                        "iat":now,"exp":now+3600}),
                    );
                    (
                        200,
                        json!({"access_token":format!("access-{count}"),"refresh_token":format!("refresh-{count}"),
                            "id_token":id,"token_type":"Bearer","expires_in":3600,"scope":rules.scope}),
                    )
                }
            }
        }
        other => panic!("Unexpected request {other}"),
    };
    let reply = reply.to_string();
    let _ = socket
        .write_all(
            format!(
                "HTTP/1.1 {status} Reply\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
                reply.len()
            )
            .as_bytes(),
        )
        .await;
}
