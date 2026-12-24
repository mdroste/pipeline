use super::*;
use crate::connections::local_server::tests::{serve, Requests};

/// A stand-in LM Studio that loads and unloads as its guide describes.
/// `already` are copies loaded by someone else.
pub(crate) fn studio(already: &[(&str, &str, u64)]) -> (String, Requests) {
    let mut copies: Vec<(String, String, u64)> = already
        .iter()
        .map(|(model, id, window)| (model.to_string(), id.to_string(), *window))
        .collect();
    let copies_now = Mutex::new(std::mem::take(&mut copies));
    let (url, requests) = serve(move |path, body| {
        let mut copies = copies_now.lock().unwrap();
        let answer = match path {
            "/api/v1/models" => {
                let model = |key: &str| {
                    let held: Vec<Value> = copies
                        .iter()
                        .filter(|(model, _, _)| model == key)
                        .map(|(_, id, window)| json!({"id":id,"config":{"context_length":window}}))
                        .collect();
                    json!({"type":"llm","key":key,"max_context_length":131_072,"loaded_instances":held})
                };
                json!({"models":[model("a"), model("b")]})
            }
            "/api/v1/models/load" if body["context_length"] == 100_000 => {
                return (
                    400,
                    "application/json",
                    json!({"error":{"message":"Not enough memory."}}).to_string(),
                )
            }
            "/api/v1/models/load" => {
                let model = body["model"].as_str().unwrap().to_owned();
                let window = body["context_length"].as_u64().unwrap();
                copies.push((model.clone(), model.clone(), window));
                json!({"instance_id":model,"status":"loaded","load_config":{"context_length":window}})
            }
            "/api/v1/models/unload" => {
                copies.retain(|(_, id, _)| body["instance_id"] != *id);
                json!({"instance_id":body["instance_id"]})
            }
            "/v1/chat/completions" => json!({
                "choices":[{"finish_reason":"stop","message":{"role":"assistant","content":"48,213 students"}}],
                "usage":{"prompt_tokens":40,"completion_tokens":4}
            }),
            _ => json!({"error":"Unexpected endpoint or method."}),
        };
        (200, "application/json", answer.to_string())
    });
    (url.trim_end_matches("/v1").to_owned(), requests)
}

fn wanted(root: &str, model: &str, window: u64) -> Wanted {
    Wanted {
        root: root.into(),
        model: model.into(),
        window,
    }
}

/// What was asked for, beyond the list.
fn changes(requests: &Requests) -> Vec<String> {
    let all = requests.lock().unwrap();
    all.iter()
        .filter_map(|(path, body)| {
            let what = path.strip_prefix("/api/v1/models/")?;
            let model = body["model"].as_str().or(body["instance_id"].as_str())?;
            Some(format!("{what} {model}"))
        })
        .collect()
}

#[tokio::test]
async fn calls_that_start_together_share_one_copy() {
    let (root, requests) = studio(&[]);
    let want = wanted(&root, "a", 32_768);
    let (one, two, three) = tokio::join!(ready(&want, ""), ready(&want, ""), ready(&want, ""));
    for ready in [&one, &two, &three] {
        let ready = ready.as_ref().unwrap();
        assert_eq!(ready.window, Some(32_768));
        assert!(ready.claim.is_some());
    }
    assert_eq!(changes(&requests), ["load a"]);
    // A larger size waits while the model is in use, and reloads it after.
    let more = wanted(&root, "a", 65_536);
    assert_eq!(ready(&more, "").await.unwrap().window, Some(32_768));
    drop((one, two, three));
    assert_eq!(ready(&more, "").await.unwrap().window, Some(65_536));
    assert_eq!(changes(&requests), ["load a", "unload a", "load a"]);
    // Another model takes its place, so only one keeps memory.
    let other = ready(&wanted(&root, "b", 16_384), "").await.unwrap();
    assert_eq!(changes(&requests)[3..], ["unload a", "load b"]);
    drop(other);
    unload(|copy| copy.wanted.root == root).await;
    assert_eq!(changes(&requests).last().unwrap(), "unload b");
}

#[tokio::test]
async fn a_copy_someone_else_loaded_is_used_and_left_alone() {
    let (root, requests) = studio(&[("a", "a", 4_096)]);
    let held = ready(&wanted(&root, "a", 32_768), "").await.unwrap();
    assert_eq!(held.window, Some(4_096));
    assert!(held.claim.is_none());
    drop(held);
    unload(|copy| copy.wanted.root == root).await;
    assert!(changes(&requests).is_empty());
}

#[tokio::test]
async fn a_window_stops_at_what_the_model_can_read() {
    let (root, _) = studio(&[]);
    let held = ready(&wanted(&root, "a", 1_000_000), "").await.unwrap();
    assert_eq!(held.window, Some(131_072));
    drop(held);
    unload(|copy| copy.wanted.root == root).await;
}

#[tokio::test]
async fn a_refusal_is_told_in_lm_studios_words() {
    let (root, _) = studio(&[]);
    let refused = ready(&wanted(&root, "a", 100_000), "").await.unwrap_err();
    assert_eq!(
        refused,
        "LM Studio couldn’t load this model. Not enough memory."
    );
    let (elsewhere, _) = serve(|_, _| (404, "text/plain", "no".into()));
    let elsewhere = elsewhere.trim_end_matches("/v1");
    let other = ready(&wanted(elsewhere, "a", 8_192), "").await.unwrap();
    assert!(other.window.is_none() && other.claim.is_none());
}
