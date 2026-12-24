//! Tries a model on the things Pipeline needs from it: finding a fact in a
//! long text, using a tool and its result, and answering in a set format. It
//! runs on this computer only and takes a minute or so.
//!
//! A server can say a model uses tools, and the model can still be bad at it.
//! The result belongs to one model with one window, and says nothing about how
//! good its judgment is.

use crate::agent_runtime::api::wire;
use crate::connections::{local_apps, ApiConnection, ApiProvider};
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(5 * 60);
/// The long text fills this much of the window, up to a size that is quick.
const FILL: f64 = 0.6;
const LONGEST: u64 = 12_000;
const FACT: &str = "48,213";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Checked {
    /// Found one number near the start of a long text.
    pub finds: bool,
    /// Called a tool it needed, and used what came back.
    pub uses_tools: bool,
    /// Answered with the JSON asked for.
    pub keeps_format: bool,
    pub window: Option<u64>,
}

type All = BTreeMap<String, Checked>;
static KNOWN: Mutex<Option<All>> = Mutex::new(None);

fn file() -> Option<std::path::PathBuf> {
    Some(super::engine::install::root()?.join("checks.json"))
}

fn known<T>(work: impl FnOnce(&mut All) -> T) -> T {
    let mut known = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    work(known.get_or_insert_with(|| {
        let saved = file().and_then(|path| std::fs::read(path).ok());
        saved
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }))
}

/// The last result for each model, by its saved name.
pub fn results() -> All {
    known(|all| all.clone())
}

pub async fn run(settings: &Settings, model: &str) -> Result<Checked, String> {
    let connection =
        ApiConnection::from_settings(ApiProvider::Local, Some(model), None, settings).await?;
    let mut connection = connection;
    connection.local.make_ready(&connection.key).await?;
    if let Some((address, key)) = connection.local.address.clone() {
        connection.endpoint = connection.local.chat_url(&address);
        connection.key = key;
    }
    let checked = Checked {
        finds: finds(&connection).await?,
        uses_tools: uses_tools(&connection).await?,
        keeps_format: keeps_format(&connection).await?,
        window: connection.local.window,
    };
    known(|all| {
        all.insert(model.to_owned(), checked.clone());
        if let (Some(path), Ok(text)) = (file(), serde_json::to_string_pretty(all)) {
            let _ = crate::settings::atomic_write(&path, &text);
        }
    });
    Ok(checked)
}

async fn ask(
    connection: &ApiConnection,
    messages: &[Value],
    tools: &[Value],
    format: Option<Value>,
) -> Result<wire::Reply, String> {
    let client = wire::client_for(connection)?;
    let mut body = wire::body(connection, "", messages, tools);
    if let Some(format) = format {
        body["response_format"] = format;
    }
    body["max_completion_tokens"] = json!(1_500);
    let reply = tokio::time::timeout(LIMIT, wire::exchange(&client, connection, &mut body, None))
        .await
        .map_err(|_| "The model took too long to answer.")??;
    wire::parse(connection.provider, reply)
}

fn start(prompt: &str) -> Vec<Value> {
    wire::initial(
        ApiProvider::Local,
        "You help a researcher. Answer briefly.",
        prompt,
    )
}

async fn finds(connection: &ApiConnection) -> Result<bool, String> {
    let window = connection.local.window.unwrap_or(8_192);
    let tokens = ((window as f64 * FILL) as u64).min(LONGEST);
    let mut text = format!("The study covers {FACT} students.\n");
    let mut line = 0u64;
    // About 3 characters a token, as text full of numbers has.
    while (text.len() as u64) < tokens * 3 {
        line += 1;
        text.push_str(&format!(
            "Table row {line}: the estimate is 0.{:02} with a standard error of 0.{:02}.\n",
            line % 97,
            line % 13
        ));
    }
    let asked = format!("{text}\nHow many students does the study cover?");
    let reply = ask(connection, &start(&asked), &[], None).await?;
    Ok(reply.text.contains(FACT) || reply.text.contains("48213"))
}

async fn uses_tools(connection: &ApiConnection) -> Result<bool, String> {
    let tool = json!({"name":"read_table","description":"Reads one table of the paper.",
        "inputSchema":{"type":"object","properties":{"number":{"type":"integer"}},"required":["number"]}});
    let tools = [tool];
    let mut messages = start("What is the sample size in Table 3 of the paper? Use the tool.");
    let reply = ask(connection, &messages, &tools, None).await?;
    let Some(call) = reply.calls.first() else {
        return Ok(false);
    };
    let right = call.name == "read_table"
        && (call.arguments["number"] == 3 || call.arguments["number"] == "3");
    if !right {
        return Ok(false);
    }
    let result = json!({"success":true,"contentItems":[{"type":"inputText","text":"Table 3. Observations: 21,907."}]});
    messages.extend(reply.history.clone());
    messages.extend(wire::tool_results(
        connection.provider,
        vec![(call, result)],
    ));
    let answer = ask(connection, &messages, &tools, None).await?;
    Ok(answer.text.contains("21,907") || answer.text.contains("21907"))
}

async fn keeps_format(connection: &ApiConnection) -> Result<bool, String> {
    let schema = json!({"type":"object","additionalProperties":false,"required":["severity","note"],
        "properties":{"severity":{"type":"string","enum":["minor","major"]},"note":{"type":"string"}}});
    let format = json!({"type":"json_schema","json_schema":{"name":"finding","strict":true,"schema":schema}});
    let asked = "The abstract says N = 48,213 and the conclusion says N = 21,907. Report this as one finding, as JSON with the keys severity (minor or major) and note.";
    let reply = ask(connection, &start(asked), &[], Some(format)).await?;
    let answer: Value = serde_json::from_str(reply.text.trim()).unwrap_or_default();
    Ok(
        matches!(answer["severity"].as_str(), Some("minor" | "major"))
            && answer["note"].is_string(),
    )
}

/// Whether a model is known to have trouble opening files.
pub fn struggles_with_tools(settings: &Settings, model: &str) -> bool {
    let model = if model.is_empty() {
        settings.local_model.trim()
    } else {
        model
    };
    let all = results();
    let name = local_apps::split(model).1;
    let result = all.get(model).or_else(|| all.get(name));
    result.is_some_and(|checked| !checked.uses_tools)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::local_server::tests::serve;

    /// A server whose model does well, or answers everything with chatter.
    async fn checked(good: bool) -> Checked {
        let (url, _) = serve(move |path, body| {
            if path != "/v1/chat/completions" {
                return (404, "text/plain", String::new());
            }
            let asked = body["messages"].to_string();
            let message = if !good {
                json!({"content":"I can help with that!"})
            } else if asked.contains("Observations: 21,907") {
                json!({"content":"The sample size is 21,907."})
            } else if body["tools"].is_array() {
                json!({"tool_calls":[{"id":"c1","type":"function","function":{"name":"read_table","arguments":"{\"number\":3}"}}]})
            } else if body["response_format"].is_object() {
                json!({"content":"{\"severity\":\"major\",\"note\":\"The sample sizes differ.\"}"})
            } else {
                json!({"content":"It covers 48,213 students."})
            };
            let finish = if message["tool_calls"].is_array() {
                "tool_calls"
            } else {
                "stop"
            };
            let mut message = message;
            message["role"] = json!("assistant");
            let tokens = asked.len() / 3;
            let answer = json!({"choices":[{"finish_reason":finish,"message":message}],
                "usage":{"prompt_tokens":tokens,"completion_tokens":9}});
            (200, "application/json", answer.to_string())
        });
        let settings = Settings {
            local_base_url: url,
            ..Default::default()
        };
        run(&settings, "m").await.unwrap()
    }

    #[tokio::test]
    async fn a_model_passes_only_what_it_shows_it_can_do() {
        let good = checked(true).await;
        assert!(
            good.finds && good.uses_tools && good.keeps_format,
            "{good:?}"
        );
        assert!(!struggles_with_tools(&Settings::default(), "m"));
        let poor = checked(false).await;
        assert!(!poor.finds && !poor.uses_tools && !poor.keeps_format);
        assert!(struggles_with_tools(&Settings::default(), "m"));
    }
}
