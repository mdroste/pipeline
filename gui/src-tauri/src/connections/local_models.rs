//! What each model on a local or custom server can do, in the server's own
//! words. A fact it doesn't give stays unknown and is left out of the
//! description, never guessed from the model's name.

use crate::local_models::app_routes::LocalApp;
use crate::local_models::server::Server;
use crate::model_catalog::ModelCatalogEntry;
use crate::settings::Settings;
use serde_json::{json, Value};

/// Models asked about one by one. A longer list keeps what it said itself.
const MOST_ASKED: usize = 40;

/// Ollama's levels for a model that can think. Only gpt-oss tells them apart,
/// and it can't stop thinking.
const OLLAMA_LEVELS: [&str; 4] = ["none", "low", "medium", "high"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// `Some(false)` for a model that only makes embeddings or helps another.
    pub chats: Option<bool>,
    pub tools: Option<bool>,
    pub images: Option<bool>,
    pub thinks: Option<bool>,
    pub levels: Vec<String>,
    /// Tokens the running copy reads at once.
    pub window: Option<u64>,
    /// The most it could read, given the memory.
    pub longest: Option<u64>,
    pub parameters: Option<String>,
    pub bytes: Option<u64>,
    /// Another computer this server passes the text to.
    pub elsewhere: Option<String>,
}

/// Adds what the server knows to the models it listed, and leaves out any that
/// can't chat.
pub async fn describe(settings: &Settings, models: &mut Vec<ModelCatalogEntry>) {
    let server = Server::of(settings);
    let mut described = Vec::with_capacity(models.len());
    if server.is_ollama().await {
        let tags = server.ask("/api/tags", None).await.unwrap_or_default();
        let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
        for (model, facts) in models.iter().zip(ollama_facts(&server, &tags, &ids).await) {
            described.push((model.clone(), None, facts));
        }
    } else {
        let (studio, props) = tokio::join!(
            server.ask("/api/v1/models", None),
            server.ask("/props", None)
        );
        let (studio, props) = (studio.unwrap_or_default(), props.unwrap_or_default());
        // llama.cpp describes the one model it runs.
        let only = models.len() == 1 && props["default_generation_settings"].is_object();
        for model in models.iter() {
            let (shown, facts) = match named(&studio["models"], "key", &model.id) {
                Some(entry) => (text(&entry["display_name"]), lm_studio(entry)),
                None if only => (None, llama_cpp(&props)),
                None => (None, Facts::default()),
            };
            described.push((model.clone(), shown, facts));
        }
        // LM Studio's common list can leave out what isn't loaded.
        let downloaded = studio["models"].as_array().into_iter().flatten();
        for entry in downloaded {
            let id = entry["key"].as_str().unwrap_or_default();
            if id.is_empty() || models.iter().any(|model| model.id == id) {
                continue;
            }
            let shown = text(&entry["display_name"]);
            let model = ModelCatalogEntry {
                id: id.to_owned(),
                display_name: id.to_owned(),
                ..Default::default()
            };
            described.push((model, shown, lm_studio(entry)));
        }
    }
    *models = described
        .into_iter()
        .filter(|(_, _, facts)| facts.chats != Some(false))
        .map(|(mut model, shown, facts)| {
            if let Some(shown) = shown.filter(|_| model.display_name == model.id) {
                model.display_name = shown;
            }
            apply(&mut model, facts);
            model
        })
        .collect();
}

/// The chat models of an app on this computer: the name its server knows, the
/// name to show, and what each can do.
pub async fn installed(app: LocalApp, address: &str, key: &str) -> Vec<(String, String, Facts)> {
    if app == LocalApp::Pipeline {
        let models = crate::local_models::store::listed().await;
        let named = models
            .into_iter()
            .map(|model| (model.id, model.name, model.facts));
        return named.collect();
    }
    let server = Server::at(address, key);
    let listed: Vec<(String, String, Facts)> = match app {
        LocalApp::Ollama => {
            let tags = server.ask("/api/tags", None).await.unwrap_or_default();
            let entries = tags["models"].as_array().into_iter().flatten();
            let ids: Vec<&str> = entries.filter_map(|entry| entry["name"].as_str()).collect();
            let facts = ollama_facts(&server, &tags, &ids).await;
            let named = ids.iter().zip(facts);
            named
                .map(|(id, facts)| (id.to_string(), id.to_string(), facts))
                .collect()
        }
        LocalApp::LmStudio => {
            let list = server.ask("/api/v1/models", None).await.unwrap_or_default();
            let entries = list["models"].as_array().into_iter().flatten();
            entries
                .filter_map(|entry| {
                    let id = entry["key"].as_str()?.to_owned();
                    let shown = text(&entry["display_name"]).unwrap_or_else(|| id.clone());
                    Some((id, shown, lm_studio(entry)))
                })
                .collect()
        }
        LocalApp::Pipeline => Vec::new(),
    };
    let chats = |(_, _, facts): &(String, String, Facts)| facts.chats != Some(false);
    listed.into_iter().filter(chats).collect()
}

/// An entry for a model list, described in one line.
pub fn entry(id: String, shown: String, facts: Facts) -> ModelCatalogEntry {
    let mut model = ModelCatalogEntry {
        id,
        display_name: shown,
        ..Default::default()
    };
    apply(&mut model, facts);
    model
}

/// What Ollama says about each of `ids`, given its list.
async fn ollama_facts(server: &Server<'_>, tags: &Value, ids: &[&str]) -> Vec<Facts> {
    let questions = ids.iter().take(MOST_ASKED);
    let questions = questions.map(|id| json!({ "model": id })).collect();
    let mut pages = server.ask_each("/api/show", questions).await.into_iter();
    ids.iter()
        .map(|id| {
            let page = pages.next().flatten();
            let entry = named(&tags["models"], "name", id).unwrap_or(&Value::Null);
            ollama(entry, page.as_ref())
        })
        .collect()
}

fn named<'a>(list: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|entry| entry[key] == id)
}

fn strings(list: &Value) -> Option<Vec<&str>> {
    Some(list.as_array()?.iter().filter_map(Value::as_str).collect())
}

/// `entry` is a model in Ollama's list, and `about` its own page. The list
/// leaves out what a model from a plain model file can do, so what it doesn't
/// name is unknown. The page is complete.
fn ollama(entry: &Value, about: Option<&Value>) -> Facts {
    let listed = strings(&entry["capabilities"]).unwrap_or_default();
    let full = about.and_then(|about| strings(&about["capabilities"]));
    let able = |name: &str| match &full {
        Some(all) => Some(all.contains(&name)),
        None => listed.contains(&name).then_some(true),
    };
    let longest = about
        .and_then(|about| about["model_info"].as_object())
        .and_then(|info| {
            let mut facts = info.iter();
            facts.find(|(name, _)| name.ends_with(".context_length"))
        })
        .and_then(|(_, tokens)| tokens.as_u64());
    let details = &entry["details"];
    let levels = match able("thinking") {
        Some(true) if details["family"] == "gptoss" => &OLLAMA_LEVELS[1..],
        Some(true) => &OLLAMA_LEVELS[..],
        _ => &[],
    };
    Facts {
        chats: full
            .as_ref()
            .filter(|all| !all.is_empty())
            .map(|all| all.contains(&"completion")),
        tools: able("tools"),
        images: able("vision"),
        thinks: able("thinking"),
        levels: levels.iter().map(|level| level.to_string()).collect(),
        window: None,
        longest,
        parameters: text(&details["parameter_size"]),
        bytes: entry["size"].as_u64().filter(|bytes| *bytes > 0),
        elsewhere: text(&entry["remote_host"]),
    }
}

fn lm_studio(entry: &Value) -> Facts {
    let can = &entry["capabilities"];
    let levels: Vec<String> = strings(&can["reasoning"]["allowed_options"])
        .unwrap_or_default()
        .into_iter()
        .filter_map(|level| match level {
            "off" => Some("none"),
            "low" | "medium" | "high" => Some(level),
            _ => None,
        })
        .map(str::to_owned)
        .collect();
    Facts {
        chats: entry["type"].as_str().map(|kind| kind == "llm"),
        tools: can["trained_for_tool_use"].as_bool(),
        images: can["vision"].as_bool(),
        thinks: can["reasoning"].is_object().then_some(true),
        levels,
        window: entry["loaded_instances"].as_array().and_then(|copies| {
            copies
                .iter()
                .filter_map(|copy| copy["config"]["context_length"].as_u64())
                .min()
        }),
        longest: entry["max_context_length"].as_u64(),
        parameters: text(&entry["params_string"]),
        bytes: entry["size_bytes"].as_u64(),
        elsewhere: None,
    }
}

fn llama_cpp(props: &Value) -> Facts {
    let template = &props["chat_template_caps"];
    let levels = strings(&template["reasoning_effort_levels"]).unwrap_or_default();
    Facts {
        tools: template["supports_tools"].as_bool(),
        images: props["modalities"]["vision"].as_bool(),
        thinks: (!levels.is_empty()).then_some(true),
        levels: levels.into_iter().map(str::to_owned).collect(),
        window: props["default_generation_settings"]["n_ctx"].as_u64(),
        ..Facts::default()
    }
}

fn text(value: &Value) -> Option<String> {
    let text: String = value.as_str()?.trim().chars().take(120).collect();
    (!text.is_empty()).then_some(text)
}

fn apply(model: &mut ModelCatalogEntry, facts: Facts) {
    for (name, known) in [
        ("tools", facts.tools),
        ("vision", facts.images),
        ("thinking", facts.thinks),
    ] {
        match known {
            Some(true) => model.capabilities.push(name.to_string()),
            Some(false) => model.capabilities.push(format!("no_{name}")),
            None => (),
        }
    }
    if model.supported_efforts.is_empty() {
        model.supported_efforts.clone_from(&facts.levels);
    }
    if model.description.is_empty() {
        model.description = sentences(&facts);
    }
}

/// The line a model list shows for the highlighted model.
fn sentences(facts: &Facts) -> String {
    let mut said = Vec::new();
    if let Some(host) = &facts.elsewhere {
        said.push(format!(
            "Runs on {}, so your text leaves this computer.",
            host.trim_start_matches("https://").trim_end_matches('/')
        ));
    }
    said.extend(
        match (facts.tools, facts.images) {
            (Some(false), _) => {
                Some("Can’t use tools, so it can’t open files or run most review steps.")
            }
            (Some(true), Some(true)) => Some("Uses tools and reads images."),
            (Some(true), Some(false)) => Some("Uses tools. Can’t read images."),
            (Some(true), None) => Some("Uses tools."),
            (None, Some(true)) => Some("Reads images."),
            (None, _) => None,
        }
        .map(str::to_owned),
    );
    match (facts.window, facts.longest) {
        (Some(window), _) => said.push(format!("Reads {} tokens at once.", grouped(window))),
        (None, Some(longest)) => said.push(format!("Can read up to {} tokens.", grouped(longest))),
        (None, None) => (),
    }
    let size = facts
        .bytes
        .map(|bytes| format!("{:.1} GB", bytes as f64 / 1e9));
    match (&facts.parameters, size) {
        (Some(parameters), Some(size)) => said.push(format!("{parameters} parameters, {size}.")),
        (Some(one), None) => said.push(format!("{one} parameters.")),
        (None, Some(size)) => said.push(format!("{size}.")),
        (None, None) => (),
    }
    said.join(" ")
}

fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::capabilities::{feature, Support};
    use crate::local_models::server::tests::serve;
    use serde_json::json;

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
}
