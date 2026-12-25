//! What each model on a local or custom server can do, in the server's own
//! words. A fact it doesn't give stays unknown, never guessed from the model's
//! name.

use super::app_routes::LocalApp;
use super::server::Server;
use serde_json::{json, Value};

/// Models asked about one by one. A longer list keeps what it said itself.
const MOST_ASKED: usize = 40;

/// Ollama's levels for a model that can think. Only gpt-oss tells them apart,
/// and it can't stop thinking.
pub(crate) const OLLAMA_LEVELS: [&str; 4] = ["none", "low", "medium", "high"];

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

/// What Ollama says about each of `ids`, given its list.
pub(crate) async fn ollama_facts(server: &Server<'_>, tags: &Value, ids: &[&str]) -> Vec<Facts> {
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

pub(crate) fn named<'a>(list: &'a Value, key: &str, id: &str) -> Option<&'a Value> {
    list.as_array()?.iter().find(|entry| entry[key] == id)
}

fn strings(list: &Value) -> Option<Vec<&str>> {
    Some(list.as_array()?.iter().filter_map(Value::as_str).collect())
}

/// `entry` is a model in Ollama's list, and `about` its own page. The list
/// leaves out what a model from a plain model file can do, so what it doesn't
/// name is unknown. The page is complete.
pub(crate) fn ollama(entry: &Value, about: Option<&Value>) -> Facts {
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

pub(crate) fn lm_studio(entry: &Value) -> Facts {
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

pub(crate) fn llama_cpp(props: &Value) -> Facts {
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

pub(crate) fn text(value: &Value) -> Option<String> {
    let text: String = value.as_str()?.trim().chars().take(120).collect();
    (!text.is_empty()).then_some(text)
}
