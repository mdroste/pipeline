//! What each kind of server says about its models, and how a list puts it.
use super::*;
use crate::connections::capabilities::{feature, Support};
use crate::local_models::facts::{ollama, OLLAMA_LEVELS};
use crate::local_models::server::tests::serve;
use serde_json::{json, Value};

async fn described(
    ids: &[&str],
    answer: impl Fn(&str, &Value) -> Option<Value> + Send + 'static,
) -> Vec<ModelCatalogEntry> {
    let (url, _) = serve(move |path, body| match answer(path, body) {
        Some(value) => (200, "application/json", value.to_string()),
        None => (404, "text/plain", String::new()),
    });
    let settings = Settings {
        local_base_url: url,
        ..Default::default()
    };
    let mut models: Vec<_> = ids
        .iter()
        .map(|id| ModelCatalogEntry {
            id: id.to_string(),
            ..Default::default()
        })
        .collect();
    describe(&settings, &mut models).await;
    models
}

#[tokio::test]
async fn ollama_models_say_what_they_can_do_and_where_they_run() {
    let ids = [
        "qwen3.6:latest",
        "gemma:2b",
        "big:cloud",
        "gpt-oss:20b",
        "from-file:latest",
    ];
    let models = described(&ids, |path, body| {
        match path {
            "/api/version" => Some(json!({"version":"0.31.1"})),
            "/api/tags" => Some(json!({"models":[
                {"name":"qwen3.6:latest","size":23938337816u64,"details":{"family":"qwen35moe","parameter_size":"36.0B"},"capabilities":["completion","vision","tools","thinking"]},
                {"name":"gemma:2b","size":1678456656u64,"details":{"parameter_size":"3B"},"capabilities":["completion"]},
                {"name":"big:cloud","remote_host":"https://ollama.com:443","details":{},"capabilities":["completion","tools"]},
                {"name":"gpt-oss:20b","size":13793441244u64,"details":{"family":"gptoss","parameter_size":"20.9B"},"capabilities":["completion","tools","thinking"]},
                {"name":"from-file:latest","details":{},"capabilities":["completion"]}
            ]})),
            "/api/show" => match body["model"].as_str().unwrap() {
                "qwen3.6:latest" => Some(json!({"capabilities":["completion","vision","tools","thinking"],"model_info":{"qwen35moe.context_length":262144}})),
                "gemma:2b" => Some(json!({"capabilities":["completion"],"model_info":{}})),
                "from-file:latest" => Some(json!({"capabilities":["tools","thinking","completion"]})),
                _ => None,
            },
            _ => None,
        }
    })
    .await;
    assert_eq!(
        models[0].description,
        "Uses tools and reads images. Can read up to 262,144 tokens. 36.0B parameters, 23.9 GB."
    );
    assert_eq!(models[0].supported_efforts, OLLAMA_LEVELS);
    assert_eq!(feature(&models[0], "vision"), Support::Supported);
    assert!(models[1].description.starts_with("Can’t use tools"));
    assert_eq!(feature(&models[1], "tools"), Support::Unsupported);
    assert!(models[1].supported_efforts.is_empty());
    assert!(models[2]
        .description
        .starts_with("Runs on ollama.com:443, so your text leaves this computer."));
    assert_eq!(models[3].supported_efforts, ["low", "medium", "high"]);
    // Its own page knows better than the list.
    assert!(models[4].description.starts_with("Uses tools."));
    assert_eq!(models[4].supported_efforts, OLLAMA_LEVELS);
}

/// An ability the list doesn't name is unknown until the page answers.
#[test]
fn a_missing_ability_is_never_read_as_cannot() {
    let entry = json!({"name":"m","capabilities":["completion"]});
    assert_eq!(ollama(&entry, None).tools, None);
    assert_eq!(sentences(&ollama(&entry, None)), "");
    let page = json!({"capabilities":["completion"]});
    assert_eq!(ollama(&entry, Some(&page)).tools, Some(false));
}

#[tokio::test]
async fn lm_studio_and_llama_cpp_describe_theirs() {
    let models = described(&["google/gemma-4-26b-a4b"], |path, _| {
        (path == "/api/v1/models").then(|| {
            json!({"models":[{"key":"google/gemma-4-26b-a4b","params_string":"26B-A4B","size_bytes":17990911801u64,
                "loaded_instances":[{"config":{"context_length":4096}}],
                "capabilities":{"vision":true,"trained_for_tool_use":true,"reasoning":{"allowed_options":["off","on"]}}}]})
        })
    })
    .await;
    assert_eq!(
        models[0].description,
        "Uses tools and reads images. Reads 4,096 tokens at once. 26B-A4B parameters, 18.0 GB."
    );
    assert_eq!(models[0].supported_efforts, ["none"]);
    let models = described(&["muse"], |path, _| {
        (path == "/props").then(|| {
            json!({"default_generation_settings":{"n_ctx":32768},"modalities":{"vision":true},
                "chat_template_caps":{"supports_tools":true,"reasoning_effort_levels":["low","medium","high","xhigh"]}})
        })
    })
    .await;
    assert_eq!(
        models[0].description,
        "Uses tools and reads images. Reads 32,768 tokens at once."
    );
    assert_eq!(
        models[0].supported_efforts,
        ["low", "medium", "high", "xhigh"]
    );
}

#[tokio::test]
async fn lm_studio_models_are_listed_before_they_are_loaded() {
    let models = described(&["loaded"], |path, _| {
        (path == "/api/v1/models").then(|| {
            json!({"models":[
                {"type":"llm","key":"loaded","display_name":"Loaded"},
                {"type":"llm","key":"on-disk","display_name":"On Disk"},
                {"type":"embedding","key":"embed"}
            ]})
        })
    })
    .await;
    let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
    assert_eq!(ids, ["loaded", "on-disk"]);
    assert_eq!(models[1].display_name, "On Disk");
}

#[tokio::test]
async fn a_model_that_cannot_chat_is_left_out() {
    let models = described(
        &["nomic-embed-text:latest", "gemma:2b"],
        |path, body| match path {
            "/api/version" => Some(json!({"version":"0.31.1"})),
            "/api/show" if body["model"] == "gemma:2b" => {
                Some(json!({"capabilities":["completion"]}))
            }
            "/api/show" => Some(json!({"capabilities":["embedding"]})),
            _ => None,
        },
    )
    .await;
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "gemma:2b");
}

#[tokio::test]
async fn a_server_that_says_nothing_leaves_everything_unknown() {
    let models = described(&["m"], |_, _| None).await;
    assert_eq!(models[0].description, "");
    assert_eq!(feature(&models[0], "tools"), Support::Unknown);
    assert!(models[0].capabilities.is_empty());
}
