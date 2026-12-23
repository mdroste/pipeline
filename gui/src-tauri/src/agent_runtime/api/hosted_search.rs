//! OpenAI's own web search, asked for as one separate request.
//!
//! The caller's model decides what to look for; this sends the query to a small
//! model that can do nothing but search, and hands back the pages OpenAI found
//! with their extracts. Stateless: the caller supplies the client, credential
//! and model, and owns admission, budgets, cancellation and records. What comes
//! back is untrusted web text.

use reqwest::StatusCode;
use serde_json::{json, Value};
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(60);
const MAX_REPLY: usize = 4 * 1024 * 1024;
const MAX_RESULTS: usize = 20;
const MAX_EXTRACT: usize = 4 * 1024;
const MAX_PAGE: usize = 128 * 1024;
const MAX_QUERY: usize = 2000;

/// Input and output tokens to set aside for one search before it runs. Two
/// queries in one request took 8,700 input tokens on the fast model.
pub(crate) const EXPECTED_TOKENS: [u64; 2] = [12_000, 1_000];

/// Where a request goes and on whose account.
pub(crate) struct Route<'a> {
    pub client: &'a reqwest::Client,
    /// The API's base address, such as `https://api.openai.com/v1`.
    pub api: &'a str,
    pub token: &'a str,
    pub model: &'a str,
    /// OpenAI refuses this limit on a ChatGPT plan and takes it with a key.
    pub max_tool_calls: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Found {
    pub title: String,
    pub url: String,
    pub extract: String,
}

/// A search that produced nothing usable. `code` is OpenAI's own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refused {
    pub status: Option<StatusCode>,
    pub code: String,
    pub message: String,
}

impl Refused {
    fn plain(message: &str) -> Self {
        Self {
            status: None,
            code: String::new(),
            message: message.into(),
        }
    }

    /// OpenAI's explanation, wherever this kind of reply keeps it.
    fn from_reply(status: Option<StatusCode>, reply: &Value) -> Self {
        let error = &reply["error"];
        let message = error["message"]
            .as_str()
            .or_else(|| reply["detail"].as_str())
            .map(|text| text.chars().take(300).collect())
            .unwrap_or_else(|| match status {
                Some(status) => format!("OpenAI's search returned HTTP {}", status.as_u16()),
                None => "OpenAI's search failed".into(),
            });
        Self {
            status,
            code: error["code"].as_str().unwrap_or_default().into(),
            message,
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.message)
    }
}

pub(crate) async fn search(route: &Route<'_>, query: &str) -> Result<Vec<Found>, Refused> {
    Ok(search_counted(route, query).await?.0)
}

/// `search`, with the tokens the request used (input, output, cached input and
/// cache writes) for a caller that pays by the token.
pub(crate) async fn search_counted(
    route: &Route<'_>,
    query: &str,
) -> Result<(Vec<Found>, Option<[u64; 4]>), Refused> {
    let query = query.trim();
    if query.is_empty() || query.len() > MAX_QUERY || query.chars().any(char::is_control) {
        return Err(Refused::plain(
            "Use a search query through 2,000 bytes without control characters",
        ));
    }
    let request = format!(
        "Run one web search with exactly this query and no other:\n{query}\nDo not open pages. \
         After the search, reply only: done."
    );
    let (items, usage) = send(route, &request).await?;
    let mut found: Vec<Found> = Vec::new();
    for result in items
        .iter()
        .filter(|item| item["type"] == "web_search_call")
        .flat_map(|item| item["results"].as_array().into_iter().flatten())
    {
        let Some(url) = result["url"].as_str().and_then(address) else {
            continue;
        };
        if found.iter().any(|known| known.url == url) {
            continue;
        }
        let text =
            |name: &str, limit| shorten(clean(result[name].as_str().unwrap_or_default()), limit);
        found.push(Found {
            title: text("title", 500),
            url,
            extract: text("snippet", MAX_EXTRACT),
        });
        if found.len() == MAX_RESULTS {
            break;
        }
    }
    Ok((found, super::responses::tokens(&usage)))
}

/// What a counted search is known to have used. A refusal OpenAI answered with
/// an HTTP error used nothing. `None` when the request may have run anyway.
pub(crate) fn spent(
    searched: &Result<(Vec<Found>, Option<[u64; 4]>), Refused>,
) -> Option<[u64; 4]> {
    match searched {
        Ok((_, tokens)) => *tokens,
        Err(refused) => refused.status.map(|_| [0; 4]),
    }
}

/// Reads one page through OpenAI, for a site that refuses this computer.
pub(crate) async fn open(route: &Route<'_>, url: &str) -> Result<String, Refused> {
    let address =
        address(url).ok_or_else(|| Refused::plain("Use a public http or https address"))?;
    let request = format!(
        "Open {address} and read it. Open no other page and run no search. Then reply only: done."
    );
    let (items, _) = send(route, &request).await?;
    let page = items
        .iter()
        .filter(|item| item["type"] == "web_search_call")
        .flat_map(|item| item["results"].as_array().into_iter().flatten())
        .map(|result| clean(result["snippet"].as_str().unwrap_or_default()))
        .collect::<Vec<_>>()
        .join("\n\n");
    if page.trim().is_empty() {
        return Err(Refused::plain("OpenAI could not read this page either"));
    }
    Ok(shorten(page, MAX_PAGE))
}

async fn send(route: &Route<'_>, text: &str) -> Result<(Vec<Value>, Value), Refused> {
    let mut body = json!({
        "model": route.model,
        "input": [{"role":"user","content":text}],
        "tools": [{"type":"web_search","search_context_size":"low"}],
        "tool_choice": "required",
        "include": ["web_search_call.results"],
        "reasoning": {"effort":"low"},
        "store": false,
        "stream": true,
    });
    if let Some(limit) = route.max_tool_calls {
        body["max_tool_calls"] = json!(limit);
    }
    let request = route
        .client
        .post(format!("{}/responses", route.api))
        .bearer_auth(route.token)
        .json(&body);
    tokio::time::timeout(DEADLINE, async {
        let lost = |_| Refused::plain("Pipeline couldn't reach OpenAI's search");
        let mut reply = request.send().await.map_err(lost)?;
        let status = reply.status();
        let mut bytes = Vec::new();
        while let Some(chunk) = reply.chunk().await.map_err(lost)? {
            if bytes.len() + chunk.len() > MAX_REPLY {
                return Err(Refused::plain("OpenAI's search reply was too large"));
            }
            bytes.extend_from_slice(&chunk);
        }
        if !status.is_success() {
            let reply = serde_json::from_slice(&bytes).unwrap_or_default();
            return Err(Refused::from_reply(Some(status), &reply));
        }
        decode(&bytes)
    })
    .await
    .map_err(|_| Refused::plain("OpenAI's search took too long"))?
}

/// The finished items of a streamed reply, and its usage. Only OpenAI's own
/// completion counts: a stream that stops early may be missing results.
fn decode(bytes: &[u8]) -> Result<(Vec<Value>, Value), Refused> {
    let text = String::from_utf8_lossy(bytes);
    let mut items = Vec::new();
    for event in text
        .lines()
        .filter_map(|line| line.strip_prefix("data:"))
        .filter_map(|data| serde_json::from_str::<Value>(data.trim()).ok())
    {
        match event["type"].as_str() {
            Some("response.output_item.done") => items.push(event["item"].clone()),
            Some("response.completed") => return Ok((items, event["response"]["usage"].clone())),
            Some("response.failed" | "response.incomplete") => {
                return Err(Refused::from_reply(None, &event["response"]))
            }
            Some("error") => return Err(Refused::from_reply(None, &json!({ "error": event }))),
            _ => {}
        }
    }
    Err(Refused::plain("OpenAI's search ended before it finished"))
}

/// A public web address without the tracking OpenAI adds.
fn address(text: &str) -> Option<String> {
    let mut url = reqwest::Url::parse(text.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() {
        return None;
    }
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, value)| !(name == "utm_source" && value == "openai"))
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    if kept.len() != url.query_pairs().count() {
        url.set_query(None);
        if !kept.is_empty() {
            url.query_pairs_mut().extend_pairs(kept);
        }
    }
    Some(url.into())
}

/// Drops the marks OpenAI's models use to cite these results, which mean
/// nothing to another reader.
fn clean(text: &str) -> String {
    let mut text = text.to_owned();
    for (mark, kept) in [
        (r"\x{e200}[^\x{e201}]*\x{e201}", ""),
        (r"^\s*\[wordlim: \d+\]", ""),
        (r"(?m)^L\d+: ?", ""),
        (r"\x{3010}\d+\x{2020}([^\x{3011}]*)\x{3011}", "$1"),
    ] {
        text = crate::regex_cache::regex(mark)
            .replace_all(&text, kept)
            .into_owned();
    }
    text.trim().to_owned()
}

fn shorten(mut text: String, limit: usize) -> String {
    if text.len() > limit {
        let mut end = limit;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push('…');
    }
    text
}

#[cfg(test)]
#[path = "hosted_search_tests.rs"]
pub(crate) mod tests;
