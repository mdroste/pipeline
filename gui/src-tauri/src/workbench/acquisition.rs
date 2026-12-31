//! Host-owned literature acquisition. Network waits occur outside database workers.
use super::{
    desk::{self, err, DeskRecord},
    store::{Store, WorkbenchError, WorkbenchResult},
};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    pub title: String,
    pub doi: Option<String>,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub url: Option<String>,
    pub abstract_text: Option<String>,
    pub metadata: Value,
}
pub fn network_enabled(store: &Store, ws: &str) -> WorkbenchResult<bool> {
    store.workspace(ws)?;
    Ok(store
        .connection()?
        .query_row(
            "SELECT enabled FROM acquisition_settings WHERE workspace_id=?1",
            [ws],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?
        .unwrap_or(false))
}
pub fn set_network(store: &Store, ws: &str, enabled: bool) -> WorkbenchResult<bool> {
    store.workspace(ws)?;
    store.connection()?.execute("INSERT INTO acquisition_settings VALUES(?1,?2) ON CONFLICT(workspace_id) DO UPDATE SET enabled=?2",params![ws,enabled]).map_err(err)?;
    Ok(enabled)
}
pub fn normalize_doi(value: &str) -> Option<String> {
    let s = value.trim().to_lowercase();
    let address = s
        .strip_prefix("https://")
        .or_else(|| s.strip_prefix("http://"))
        .unwrap_or(&s);
    let s = ["doi.org/", "dx.doi.org/", "www.doi.org/", "doi:"]
        .iter()
        .find_map(|prefix| address.strip_prefix(prefix))
        .unwrap_or(&s)
        .trim();
    if s.starts_with("10.")
        && s.contains('/')
        && !s.chars().any(char::is_whitespace)
        && s.len() <= 300
    {
        Some(s.into())
    } else {
        None
    }
}
pub(crate) fn client() -> WorkbenchResult<reqwest::Client> {
    crate::http_client::builder()
        .timeout(Duration::from_secs(30))
        .redirect(reqwest::redirect::Policy::none())
        .user_agent("Pipeline-Academic-Workspace/1.0")
        .build()
        .map_err(|_| WorkbenchError::invalid("Unable to initialize acquisition client"))
}
async fn send(request: reqwest::RequestBuilder) -> WorkbenchResult<reqwest::Response> {
    request
        .send()
        .await
        .map_err(|_| WorkbenchError::invalid("Acquisition connection failed or timed out"))
}
async fn body(mut response: reqwest::Response, max: usize) -> WorkbenchResult<(Vec<u8>, String)> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(WorkbenchError::invalid(
            "Acquisition response exceeds its byte limit",
        ));
    }
    let mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_ascii_lowercase();
    let mut data = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| WorkbenchError::invalid("Acquisition response was interrupted"))?
    {
        if data.len() + chunk.len() > max {
            return Err(WorkbenchError::invalid(
                "Acquisition response exceeds its byte limit",
            ));
        }
        data.extend_from_slice(&chunk);
    }
    Ok((data, mime))
}
async fn bytes(request: reqwest::RequestBuilder, max: usize) -> WorkbenchResult<(Vec<u8>, String)> {
    let response = send(request).await?;
    if !response.status().is_success() {
        return Err(WorkbenchError::invalid(format!(
            "Acquisition returned HTTP {}; no content was imported",
            response.status().as_u16()
        )));
    }
    body(response, max).await
}
const CROSSREF_CONTACT: &str = "crossref_contact";
/// The researcher's own Crossref contact, sent as `mailto` when set.
pub fn crossref_contact(store: &Store) -> WorkbenchResult<Option<String>> {
    Ok(store
        .preference(CROSSREF_CONTACT)?
        .and_then(|v| v.as_str().map(str::to_string)))
}
/// Crossref lookup; `contact` selects Crossref's per-contact polite pool.
pub async fn crossref_with_contact(
    query: &str,
    contact: Option<&str>,
) -> WorkbenchResult<Vec<Candidate>> {
    desk::check_text(query, 1000)?;
    let client = client()?;
    let mut url = if let Some(doi) = normalize_doi(query) {
        let mut url = reqwest::Url::parse("https://api.crossref.org/works/").map_err(err)?;
        url.path_segments_mut()
            .map_err(|_| WorkbenchError::invalid("Invalid Crossref endpoint"))?
            .pop_if_empty()
            .push(&doi);
        url
    } else {
        let mut url = reqwest::Url::parse("https://api.crossref.org/works").map_err(err)?;
        url.query_pairs_mut()
            .append_pair("query.bibliographic", query)
            .append_pair("rows", "20");
        url
    };
    if let Some(contact) = contact {
        url.query_pairs_mut().append_pair("mailto", contact);
    }
    let (body, mime) = bytes(client.get(url), 2 * 1024 * 1024).await?;
    if !mime.contains("json") {
        return Err(WorkbenchError::invalid(
            "Crossref returned non-JSON metadata",
        ));
    }
    let data: Value = serde_json::from_slice(&body).map_err(err)?;
    let items = data["message"]["items"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| vec![data["message"].clone()]);
    items.into_iter().take(20).map(|m|{let title=m["title"][0].as_str().unwrap_or("Untitled work").to_string();let doi=m["DOI"].as_str().and_then(normalize_doi);let authors=m["author"].as_array().into_iter().flatten().take(100).filter_map(author).collect();
        let abstract_text=m["abstract"].as_str().map(|s|crate::text::prefix(s,16000).to_string());
        Ok(Candidate{title,doi,authors,year:m["issued"]["date-parts"][0][0].as_i64(),url:m["URL"].as_str().map(str::to_string),abstract_text,metadata:json!({"type":m["type"],"containerTitle":m["container-title"],"license":m["license"],"relation":m["relation"],"published":m["published"]})})}).collect()
}
/// A Crossref author's name. An organization has one name, not two.
fn author(entry: &Value) -> Option<String> {
    let parts = [&entry["given"], &entry["family"]].map(|part| part.as_str().unwrap_or("").trim());
    let name = parts.join(" ");
    let name = match name.trim() {
        "" => entry["name"].as_str().unwrap_or("").trim(),
        name => name,
    };
    (!name.is_empty()).then(|| name.to_owned())
}
pub fn record_lookup(
    store: &Store,
    ws: &str,
    query: &str,
    result: WorkbenchResult<Vec<Candidate>>,
    operation: &str,
) -> WorkbenchResult<DeskRecord> {
    if let Some(previous) = desk::operation_record(store, ws, operation)? {
        if previous.kind == "acquisition"
            && previous.body["provider"] == "crossref"
            && previous.body["query"] == query
        {
            return Ok(previous);
        }
        return Err(WorkbenchError::conflict(
            "Acquisition operation was reused with different inputs",
        ));
    }
    let body = match result {
        Ok(candidates) => fit_lookup(query, candidates)?,
        Err(e) => {
            json!({"provider":"crossref","query":query,"retrievedAt":desk::now(),"state":"failed","error":e.message})
        }
    };
    desk::insert(
        store,
        ws,
        "acquisition",
        crate::text::prefix(query, 500),
        body,
        None,
        operation,
    )
}
/// A desk record holds 256 KiB; this leaves room for the record's own fields.
const LOOKUP_BUDGET: usize = 250 * 1024;
const TRIMMED_ABSTRACT: usize = 6000;
/// The lookup body, made to fit one desk record: when the candidates are too
/// large, shorten abstracts and drop relation and license metadata, then drop
/// trailing candidates. Marked `truncated` when anything was cut.
fn fit_lookup(query: &str, mut candidates: Vec<Candidate>) -> WorkbenchResult<Value> {
    let retrieved = desk::now();
    let body = |candidates: &[Candidate], truncated: bool| {
        let mut body = json!({"provider":"crossref","query":query,"retrievedAt":retrieved,"state":"new","access":"metadata","candidates":candidates});
        if truncated {
            body["truncated"] = json!(true);
        }
        body
    };
    let fits = |body: &Value| -> WorkbenchResult<bool> {
        Ok(serde_json::to_string(body).map_err(err)?.len() <= LOOKUP_BUDGET)
    };
    let full = body(&candidates, false);
    if fits(&full)? {
        return Ok(full);
    }
    for candidate in &mut candidates {
        if let Some(metadata) = candidate.metadata.as_object_mut() {
            metadata.remove("relation");
            metadata.remove("license");
        }
        if let Some(text) = &mut candidate.abstract_text {
            let kept = crate::text::prefix(text, TRIMMED_ABSTRACT).len();
            text.truncate(kept);
        }
    }
    while !candidates.is_empty() {
        let trimmed = body(&candidates, true);
        if fits(&trimmed)? {
            return Ok(trimmed);
        }
        candidates.pop();
    }
    Ok(
        json!({"provider":"crossref","query":query,"retrievedAt":retrieved,"state":"failed","error":"Crossref returned more metadata than one lookup record can hold; narrow the query"}),
    )
}
pub fn inbox_state(
    store: &Store,
    ws: &str,
    id: &str,
    state: &str,
    operation: &str,
) -> WorkbenchResult<DeskRecord> {
    if !["read", "excluded", "ready_to_read", "metadata_only"].contains(&state) {
        return Err(WorkbenchError::invalid("Invalid reading inbox state"));
    }
    let previous = desk::record(store, ws, id)?;
    if previous.kind != "acquisition" || previous.body["sourceVersionId"].as_str().is_none() {
        return Err(WorkbenchError::invalid(
            "Import a source before changing its reading state",
        ));
    }
    if state == "ready_to_read" && previous.body["access"] == "metadata_or_abstract" {
        return Err(WorkbenchError::invalid("Attach readable full text first"));
    }
    let mut body = previous.body;
    body["state"] = json!(state);
    desk::insert(
        store,
        ws,
        "acquisition",
        &previous.title,
        body,
        Some(id),
        operation,
    )
}

/// A paper in a project's reading inbox, as the Dashboard lists it.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueuedReading {
    pub id: String,
    pub workspace_id: String,
    pub title: String,
    pub provider: String,
    pub retrieved_at: Option<String>,
    pub url: Option<String>,
}
/// Papers waiting to be read in each project, newest first: current inbox
/// records whose full text is ready. Nothing is fetched or changed.
pub fn reading_queue(
    store: &Store,
    workspace_ids: &[String],
    limit: usize,
) -> WorkbenchResult<Vec<QueuedReading>> {
    if workspace_ids.len() > 100 {
        return Err(WorkbenchError::invalid("Too many projects for one read"));
    }
    let limit = limit.clamp(1, 20) as i64;
    let connection = store.connection()?;
    let mut statement = connection
        .prepare(
            "SELECT id, workspace_id, title, body_json FROM desk_records a
             WHERE workspace_id=?1 AND kind='acquisition'
               AND json_extract(body_json,'$.state')='ready_to_read'
               AND NOT EXISTS(SELECT 1 FROM desk_records n WHERE n.supersedes=a.id)
             ORDER BY created_at DESC, id LIMIT ?2",
        )
        .map_err(err)?;
    let mut queue = Vec::new();
    for ws in workspace_ids {
        if ws.is_empty() || ws.len() > 200 {
            return Err(WorkbenchError::invalid("Invalid project ID"));
        }
        let rows = statement
            .query_map(params![ws, limit], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                ))
            })
            .map_err(err)?;
        for row in rows {
            let (id, workspace_id, title, body) = row.map_err(err)?;
            let body: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
            queue.push(QueuedReading {
                id,
                workspace_id,
                title,
                provider: body["provider"].as_str().unwrap_or("").into(),
                retrieved_at: body["retrievedAt"].as_str().map(String::from),
                url: body["canonicalUrl"]
                    .as_str()
                    .filter(|u| u.starts_with("https://"))
                    .map(String::from),
            });
        }
    }
    Ok(queue)
}

#[cfg(test)]
mod tests;
