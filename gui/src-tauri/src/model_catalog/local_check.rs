//! Tries a local model on the things Pipeline needs from it: finding a fact in a
//! long text, using a tool and its result, and answering in a set format. It
//! runs on this computer only and takes a minute or so.
//!
//! A server can say a model uses tools, and the model can still be bad at it.

use super::api_connection;
use crate::agent_runtime::api::wire;
use crate::connections::{ApiConnection, ApiProvider};
use crate::local_models::check::{record, Checked};
use crate::settings::Settings;
use serde_json::{json, Value};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(5 * 60);
/// The long text fills this much of the window, up to a size that is quick.
const FILL: f64 = 0.6;
const LONGEST: u64 = 12_000;
const FACT: &str = "48,213";

pub async fn run(settings: &Settings, model: &str) -> Result<Checked, String> {
    let connection = api_connection(ApiProvider::Local, Some(model), None, settings).await?;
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
    record(model, &checked);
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

#[tauri::command]
pub async fn local_model_check(model: String) -> Result<Checked, String> {
    let settings = crate::settings::load_persisted_required()?;
    run(&settings, &model).await
}

#[cfg(test)]
mod tests;
