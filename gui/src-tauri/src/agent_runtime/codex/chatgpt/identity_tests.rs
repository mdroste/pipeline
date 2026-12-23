use super::super::test_service::{keys, sign};
use super::*;
use serde_json::json;

const NOW: i64 = 1_800_000_000;

fn claims() -> Value {
    json!({"iss":"https://auth.example","aud":"oaiapp_1","sub":"alice","email":"alice@example.invalid",
        "nonce":"n","iat":NOW,"exp":NOW+3600})
}

fn checked(token: &str) -> Option<Identity> {
    let keys: KeySet = serde_json::from_value(keys()).unwrap();
    check(token, &keys, "https://auth.example", "oaiapp_1", "n", NOW)
}

#[test]
fn a_signed_token_for_this_sign_in_names_the_account() {
    let found = checked(&sign(&claims())).unwrap();
    assert_eq!(found.subject, "alice");
    assert_eq!(found.email.as_deref(), Some("alice@example.invalid"));
    let mut shared = claims();
    shared["aud"] = json!(["oaiapp_1", "other"]);
    assert_eq!(
        checked(&sign(&shared)),
        None,
        "says nothing about whose it is"
    );
    shared["azp"] = json!("oaiapp_1");
    assert!(checked(&sign(&shared)).is_some());
}

#[test]
fn any_other_token_is_refused() {
    for (name, value) in [
        ("iss", json!("https://elsewhere.example")),
        ("aud", json!("oaiapp_2")),
        ("nonce", json!("another")),
        ("nonce", Value::Null),
        ("exp", json!(NOW - 3600)),
        ("iat", json!(NOW + 3600)),
        ("sub", json!("")),
    ] {
        let mut wrong = claims();
        wrong[name] = value;
        assert_eq!(checked(&sign(&wrong)), None, "{name}");
    }
    let token = sign(&claims());
    let (_, signature) = token.rsplit_once('.').unwrap();
    let part = |value: Value| URL_SAFE_NO_PAD.encode(value.to_string());
    let mut other = claims();
    other["sub"] = json!("mallory");
    for header in [
        json!({"alg":"RS256","kid":"test"}),
        json!({"alg":"none","kid":"test"}),
        json!({"alg":"RS256","kid":"unknown"}),
    ] {
        let forged = format!("{}.{}.{signature}", part(header), part(other.clone()));
        assert_eq!(checked(&forged), None);
    }
    assert_eq!(checked("not-a-token"), None);
}
