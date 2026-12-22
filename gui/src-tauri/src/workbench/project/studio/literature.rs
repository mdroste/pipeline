use super::*;
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BibEntry {
    pub id: String,
    pub key: String,
    pub entry_type: String,
    pub fields: BTreeMap<String, String>,
    pub raw: String,
    pub start: usize,
    pub end: usize,
    pub warnings: Vec<String>,
}
fn split_top_level(text: &str, delimiter: u8) -> WorkbenchResult<Vec<&str>> {
    let mut depth = 0i32;
    let mut quoted = false;
    let mut escaped = false;
    let mut start = 0;
    let mut parts = Vec::new();
    for (i, b) in text.bytes().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if b == b'\\' {
            escaped = true;
            continue;
        }
        if b == b'"' && depth == 0 {
            quoted = !quoted;
            continue;
        }
        if !quoted {
            match b {
                b'{' => depth += 1,
                b'}' => {
                    depth -= 1;
                    if depth < 0 {
                        return Err(WorkbenchError::invalid("Unbalanced BibTeX field"));
                    }
                }
                _ => {}
            }
        }
        if b == delimiter && depth == 0 && !quoted {
            parts.push(&text[start..i]);
            start = i + 1;
        }
    }
    if depth != 0 || quoted {
        return Err(WorkbenchError::invalid("Unterminated BibTeX field"));
    }
    parts.push(&text[start..]);
    Ok(parts)
}
pub fn parse_bibtex(text: &str) -> WorkbenchResult<Vec<BibEntry>> {
    if text.len() > 2 * 1024 * 1024 {
        return Err(WorkbenchError::invalid("Bibliography exceeds 2 MiB"));
    }
    let bytes = text.as_bytes();
    let mut cursor = 0;
    let mut entries = Vec::new();
    let mut keys = BTreeSet::new();
    while cursor < bytes.len() {
        if bytes[cursor] == b'%' {
            cursor += text[cursor..].find('\n').unwrap_or(bytes.len() - cursor);
            if cursor < bytes.len() {
                cursor += 1;
            }
            continue;
        }
        if bytes[cursor] != b'@' {
            cursor += 1;
            continue;
        }
        let start = cursor;
        cursor += 1;
        let kind_start = cursor;
        while cursor < bytes.len() && bytes[cursor].is_ascii_alphabetic() {
            cursor += 1;
        }
        let kind = text[kind_start..cursor].to_ascii_lowercase();
        while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= bytes.len() || !matches!(bytes[cursor], b'{' | b'(') {
            return Err(WorkbenchError::invalid(
                "BibTeX entry needs an opening brace or parenthesis",
            ));
        }
        let open = bytes[cursor];
        let close = if open == b'{' { b'}' } else { b')' };
        cursor += 1;
        let body_start = cursor;
        let mut depth = 0i32;
        let mut quote = false;
        let mut escaped = false;
        while cursor < bytes.len() {
            let b = bytes[cursor];
            if escaped {
                escaped = false;
                cursor += 1;
                continue;
            }
            if b == b'\\' {
                escaped = true;
                cursor += 1;
                continue;
            }
            if b == b'"' && depth == 0 {
                quote = !quote;
                cursor += 1;
                continue;
            }
            if !quote {
                if b == close && depth == 0 {
                    break;
                }
                if b == b'{' {
                    depth += 1;
                } else if b == b'}' {
                    depth -= 1;
                }
            }
            cursor += 1;
        }
        if cursor >= bytes.len() {
            return Err(WorkbenchError::invalid("Unterminated BibTeX entry"));
        }
        let body = &text[body_start..cursor];
        cursor += 1;
        let raw = text[start..cursor].to_string();
        if matches!(kind.as_str(), "comment" | "preamble" | "string") {
            continue;
        }
        let parts = split_top_level(body, b',')?;
        let key = parts[0].trim().to_string();
        bounded(&key, 300)?;
        let mut fields = BTreeMap::new();
        let mut warnings = Vec::new();
        if !keys.insert(key.clone()) {
            warnings.push("Duplicate citation key; entries remain distinct".into());
        }
        for field in parts.iter().skip(1).filter(|s| !s.trim().is_empty()) {
            let (name, value) = field
                .split_once('=')
                .ok_or_else(|| WorkbenchError::invalid("BibTeX field lacks '='"))?;
            let name = name.trim().to_ascii_lowercase();
            bounded(&name, 100)?;
            let value = value.trim();
            if value == "\"" {
                return Err(WorkbenchError::invalid(format!(
                    "BibTeX field {name} in {key} has an unclosed quote"
                )));
            }
            let operands = split_top_level(value, b'#')?;
            let mut joined = String::new();
            let mut literal = true;
            for operand in operands {
                let operand = operand.trim();
                if operand.len() >= 2
                    && ((operand.starts_with('{') && operand.ends_with('}'))
                        || (operand.starts_with('"') && operand.ends_with('"')))
                {
                    joined.push_str(&operand[1..operand.len() - 1]);
                } else {
                    literal = false;
                    break;
                }
            }
            let value = if literal {
                joined
            } else {
                warnings.push(format!(
                    "{name}: bare value or macro retained without expansion"
                ));
                value.to_string()
            };
            if fields.insert(name.clone(), value).is_some() {
                return Err(WorkbenchError::invalid(format!(
                    "Duplicate field {name}; original bibliography remains unchanged"
                )));
            }
        }
        entries.push(BibEntry {
            id: hash(raw.as_bytes()),
            key,
            entry_type: kind,
            fields,
            raw,
            start,
            end: cursor,
            warnings,
        });
        if entries.len() > 2000 {
            return Err(WorkbenchError::invalid("Bibliography exceeds 2000 entries"));
        }
    }
    Ok(entries)
}
pub fn preview_bibliography(store: &Store, ws: &str, revision: &str) -> WorkbenchResult<Value> {
    let entries = parse_bibtex(&exact_text(store, ws, revision)?)?;
    let keys = entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>();
    let duplicates = records_with_values(store, ws, "bibliography", "$.entry.key", &keys)?
        .iter()
        .filter_map(|r| r.body["entry"]["key"].as_str().map(str::to_string))
        .collect::<BTreeSet<_>>();
    Ok(
        json!({"revisionId":revision,"entries":entries,"existingKeys":duplicates,"limitations":"Original directives, unknown fields and macro expressions are retained in the immutable bibliography. Macro expansion is not performed."}),
    )
}
pub(super) fn import_bibliography(
    store: &Store,
    ws: &str,
    revision: &str,
    selected: &[String],
) -> WorkbenchResult<Value> {
    let entries = parse_bibtex(&exact_text(store, ws, revision)?)?;
    if selected.is_empty() || selected.iter().any(|s| !entries.iter().any(|e| &e.id == s)) {
        return Err(WorkbenchError::invalid(
            "Select entries from the bibliography preview",
        ));
    }
    let mut result = Vec::new();
    for entry in entries.into_iter().filter(|e| selected.contains(&e.id)) {
        let object_id = format!("bib_{}", hash(format!("{ws}\0{}", entry.id).as_bytes()));
        if let Ok(old) = record(store, ws, &object_id, "bibliography") {
            result.push(old);
            continue;
        }
        let imported = result.len();
        let attributed = |mut error: WorkbenchError| {
            error.message = format!(
                "Citation {}: {}.{}",
                entry.key,
                error.message.trim_end_matches('.'),
                if imported > 0 {
                    " The entries before it were imported, and importing again keeps them."
                } else {
                    ""
                }
            );
            error
        };
        // BibTeX leaves `url = {}` in place of a value that was never filled in.
        let field = |name: &str| {
            entry
                .fields
                .get(name)
                .filter(|value| !value.trim().is_empty())
                .cloned()
        };
        let source = research::import_source(
            store,
            research::ImportSourceRequest {
                workspace_id: ws.into(),
                title: field("title").unwrap_or_else(|| entry.key.clone()),
                citation_key: Some(entry.key.clone()),
                identifiers: field("doi")
                    .map(|doi| json!({"doi":doi,"bibtexEntryHash":entry.id}))
                    .unwrap_or_else(|| json!({"bibtexEntryHash":entry.id})),
                version_label: field("year"),
                path: None,
                locator: field("url"),
                access_state: "metadata".into(),
                acquired_via: "local_bibtex".into(),
                operation_id: id("bib_source")?,
            },
        )
        .map_err(attributed)?;
        result.push(put(store,ws,&object_id,"bibliography",0,&json!({"origin":"bibtex","revisionId":revision,"entry":entry,"source":source.source,"duplicateCandidates":source.duplicate_candidates,"projectNotesStoredSeparately":true}))?);
    }
    Ok(json!(result))
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LiteratureNote {
    pub question: String,
    pub statement: String,
    pub citation_key: String,
    pub source_version_id: Option<String>,
    pub start: Option<usize>,
    pub end: Option<usize>,
    pub quote: String,
    pub identity_checked: bool,
    pub support: String,
    pub method: String,
    pub related_version_ids: Vec<String>,
}
fn source_identity(store: &Store, ws: &str, version: &str) -> WorkbenchResult<Value> {
    type SourceIdentityRow = (String, String, String, Option<String>, Option<String>);
    let row:Option<SourceIdentityRow>=store.connection()?.query_row("SELECT s.title,v.access_state,v.acquired_via,v.content_hash,v.version_label FROM source_versions v JOIN sources s ON s.id=v.source_id WHERE v.id=?1 AND s.workspace_id=?2",params![version,ws],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?))).optional().map_err(err)?;
    let (title, access, method, digest, label) = row
        .ok_or_else(|| WorkbenchError::invalid("Source version is unavailable in this project"))?;
    Ok(
        json!({"versionId":version,"title":title,"access":access,"acquiredVia":method,"contentHash":digest,"versionLabel":label}),
    )
}
pub(super) fn save_literature(
    store: &Store,
    ws: &str,
    object_id: Option<&str>,
    expected: i64,
    n: LiteratureNote,
) -> WorkbenchResult<ProjectRecord> {
    bounded(&n.question, 4000)?;
    bounded(&n.statement, 32000)?;
    if !matches!(
        n.support.as_str(),
        "unsupported" | "relevant" | "supports" | "contradicts"
    ) || !matches!(
        n.method.as_str(),
        "manual" | "model_assessment" | "deterministic_identity"
    ) || n.related_version_ids.len() > 30
    {
        return Err(WorkbenchError::invalid("Unknown source-support assessment"));
    }
    let mut source = None;
    if let Some(version) = &n.source_version_id {
        source = Some(source_identity(store, ws, version)?);
        if !n.quote.is_empty() {
            let start = n
                .start
                .ok_or_else(|| WorkbenchError::invalid("Passage needs an exact byte start"))?;
            let end = n
                .end
                .ok_or_else(|| WorkbenchError::invalid("Passage needs an exact byte end"))?;
            if end <= start || end - start > 64 * 1024 {
                return Err(WorkbenchError::invalid("Passage exceeds 64 KiB"));
            }
            let read = research::source_read(store, ws, version, start, end - start)?;
            if read.text != n.quote {
                return Err(WorkbenchError::invalid(
                    "Passage does not match this exact source version",
                ));
            }
        }
    }
    if n.support != "unsupported"
        && (n.quote.is_empty()
            || source
                .as_ref()
                .is_none_or(|s| matches!(s["access"].as_str(), Some("metadata" | "unavailable"))))
    {
        return Err(WorkbenchError::invalid("Support requires an exact accessible passage; metadata-only entries remain unsupported"));
    }
    for version in &n.related_version_ids {
        source_identity(store, ws, version)?;
    }
    put(
        store,
        ws,
        &new_or_id(object_id)?,
        "literature",
        expected,
        &json!({"note":n,"source":source,"checklist":{"identity":if n.identity_checked{"researcher_checked"}else{"unknown"},"access":source.as_ref().map(|s|s["access"].clone()).unwrap_or(json!("unavailable")),"passageRelevance":n.support,"assessmentMethod":n.method,"freshness":"exact retained version; later versions require a new assessment"}}),
    )
}
/// Blank inactive TeX spans without moving the byte offsets used to open citations.
pub(crate) fn citation_source(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut visible = bytes.to_vec();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        match bytes[i] {
            b'%' => {
                i += bytes[i..]
                    .iter()
                    .position(|&b| b == b'\n')
                    .unwrap_or(bytes.len() - i);
            }
            b'\\' => {
                let tail = &text[i..];
                if let Some(env) = ["verbatim", "verbatim*", "lstlisting", "minted"]
                    .into_iter()
                    .find(|env| tail.starts_with(&format!(r"\begin{{{env}}}")))
                {
                    let end = format!(r"\end{{{env}}}");
                    i += tail.find(&end).map_or(tail.len(), |n| n + end.len());
                } else if let Some(rest) = tail
                    .strip_prefix(r"\verb")
                    .filter(|rest| !rest.starts_with(|c: char| c.is_ascii_alphabetic()))
                {
                    let rest = rest.strip_prefix('*').unwrap_or(rest);
                    let line = rest.split('\n').next().unwrap_or("");
                    let length = line.chars().next().map_or(0, |delimiter| {
                        let n = delimiter.len_utf8();
                        line[n..]
                            .find(delimiter)
                            .map_or(line.len(), |at| at + 2 * n)
                    });
                    i += tail.len() - rest.len() + length;
                } else {
                    if bytes.get(i + 1) == Some(&b'\\') {
                        visible[i..i + 2].fill(b' ');
                        i += 2;
                    } else if bytes.get(i + 1) == Some(&b'%') {
                        i += 2;
                    } else {
                        i += 1;
                    }
                    continue;
                }
            }
            _ => {
                i += 1;
                continue;
            }
        }
        visible[start..i].fill(b' ');
    }
    String::from_utf8(visible).expect("masked complete UTF-8 spans")
}
const MAX_CITATION_COMMANDS: usize = 2000;
pub fn citation_navigation(store: &Store, ws: &str, revision: &str) -> WorkbenchResult<Value> {
    let text = exact_text(store, ws, revision)?;
    // Any case and an optional star: \\citep*, \\Citet, \\autocite.
    let re = regex::Regex::new(r"(?i)\\(?:[a-z]*cite[a-z]*)\*?(?:\[[^\]]*\])*\{([^}]+)\}")
        .expect("citation regex");
    let visible = citation_source(&text);
    let captures = re
        .captures_iter(&visible)
        .take(MAX_CITATION_COMMANDS + 1)
        .collect::<Vec<_>>();
    let capped = captures.len() > MAX_CITATION_COMMANDS;
    let captures = &captures[..captures.len().min(MAX_CITATION_COMMANDS)];
    let keys = captures
        .iter()
        .flat_map(|capture| capture.get(1).expect("citation keys").as_str().split(','))
        .map(str::trim)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let bib = records_with_values(store, ws, "bibliography", "$.entry.key", &keys)?;
    let notes = records_with_values(store, ws, "literature", "$.note.citationKey", &keys)?;
    let mut citations = Vec::new();
    for capture in captures {
        let whole = capture.get(0).expect("whole citation");
        for key in capture[1].split(',').map(str::trim) {
            citations.push(json!({"key":key,"start":whole.start(),"end":whole.end(),"sources":bib.iter().filter(|b|b.body["entry"]["key"]==key).collect::<Vec<_>>(),"notes":notes.iter().filter(|n|n.body["note"]["citationKey"]==key).collect::<Vec<_>>()}));
        }
    }
    let mut coverage =
        "Finds citation commands written out in the TeX source. Citations made through your own macros or generated keys need looking up by hand."
            .to_string();
    if capped {
        coverage.push_str(&format!(
            " Only the first {MAX_CITATION_COMMANDS} commands are listed."
        ));
    }
    Ok(json!({"revisionId":revision,"citations":citations,"coverage":coverage}))
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroPreview {
    pub server_id: Option<String>,
    pub collection: String,
    pub start: usize,
    pub items: Vec<Value>,
    pub has_more: bool,
}
fn zotero_collection(collection: &Option<String>) -> WorkbenchResult<()> {
    if collection.as_ref().is_some_and(|s| {
        s.len() != 8
            || !s
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
    }) {
        return Err(WorkbenchError::invalid(
            "Choose an eight-character Zotero collection key",
        ));
    }
    Ok(())
}
/// One read of the Zotero desktop app's local API: a fixed loopback
/// endpoint, GET only, at most 100 items and 4 MiB, no credentials or
/// redirects. Returns the database identity and the items.
async fn zotero_get(
    path: String,
    expected_server: Option<String>,
) -> WorkbenchResult<(Option<String>, Vec<Value>)> {
    let client = crate::http_client::builder()
        .timeout(Duration::from_secs(5))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(err)?;
    let mut request = client
        .get(format!("http://127.0.0.1:23119/api/{path}"))
        .header("Zotero-API-Version", "3");
    if let Some(server) = &expected_server {
        bounded(server, 200)?;
        request = request.header("Zotero-Server-ID", server);
    }
    let mut response=request.send().await.map_err(|_|WorkbenchError::invalid("Zotero local API is unavailable. Open Zotero and enable local application communication, or import BibTeX."))?;
    if !response.status().is_success() {
        return Err(WorkbenchError::invalid(format!(
            "Zotero returned {}. No library changes were requested.",
            response.status()
        )));
    }
    let server_id = response
        .headers()
        .get("Zotero-Server-ID")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    if expected_server.is_some() && expected_server != server_id {
        return Err(WorkbenchError::conflict(
            "Zotero database identity changed; start a new preview",
        ));
    }
    if response
        .headers()
        .get("Zotero-API-Version")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v != "3")
    {
        return Err(WorkbenchError::invalid(
            "Zotero API version is not supported",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(err)? {
        if bytes.len() + chunk.len() > 4 * 1024 * 1024 {
            return Err(WorkbenchError::invalid("Zotero preview exceeded 4 MiB"));
        }
        bytes.extend_from_slice(&chunk);
    }
    let items: Vec<Value> = serde_json::from_slice(&bytes).map_err(err)?;
    if items.len() > 100 {
        return Err(WorkbenchError::invalid(
            "Zotero ignored the requested result limit",
        ));
    }
    Ok((server_id, items))
}
pub async fn zotero_preview(
    collection: Option<String>,
    start: usize,
    expected_server: Option<String>,
) -> WorkbenchResult<ZoteroPreview> {
    if start > 100_000 {
        return Err(WorkbenchError::invalid("Zotero page offset is too large"));
    }
    zotero_collection(&collection)?;
    let endpoint = collection
        .as_ref()
        .map(|c| format!("users/0/collections/{c}/items/top"))
        .unwrap_or_else(|| "users/0/collections".into());
    let (server_id, items) = zotero_get(
        format!("{endpoint}?format=json&limit=100&start={start}"),
        expected_server,
    )
    .await?;
    Ok(ZoteroPreview {
        server_id,
        collection: collection.unwrap_or_default(),
        start,
        has_more: items.len() == 100,
        items,
    })
}
/// A library item as the Dashboard's Reading queue lists it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ZoteroItem {
    pub key: String,
    pub title: String,
    pub authors: String,
    pub year: String,
    pub added: String,
    pub doi: Option<String>,
    pub url: Option<String>,
}
fn zotero_item(item: &Value) -> Option<ZoteroItem> {
    let data = &item["data"];
    if matches!(
        data["itemType"].as_str(),
        Some("note" | "attachment" | "annotation")
    ) {
        return None;
    }
    let text = |value: &Value, most: usize| -> String {
        value
            .as_str()
            .unwrap_or("")
            .trim()
            .chars()
            .take(most)
            .collect()
    };
    let names: Vec<String> = data["creators"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["lastName"].as_str().or(c["name"].as_str()))
        .map(|name| name.chars().take(80).collect())
        .collect();
    let authors = match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} and {}", names[0], names[1]),
        _ => format!("{} et al.", names[0]),
    };
    let year = text(&data["date"], 64)
        .split(|c: char| !c.is_ascii_digit())
        .find(|part| part.len() == 4)
        .unwrap_or("")
        .to_string();
    let doi = Some(text(&data["DOI"], 200)).filter(|d| d.starts_with("10."));
    let url = Some(text(&data["url"], 2000)).filter(|u| u.starts_with("https://"));
    let title = text(&data["title"], 300);
    Some(ZoteroItem {
        key: item["key"].as_str()?.chars().take(16).collect(),
        title: if title.is_empty() {
            "Untitled".into()
        } else {
            title
        },
        authors,
        year,
        added: text(&data["dateAdded"], 40),
        doi,
        url,
    })
}
/// The items added most recently to the library or one collection, newest
/// first, for the Dashboard. Read only, through the same guarded request.
pub async fn zotero_recent(
    collection: Option<String>,
    limit: usize,
) -> WorkbenchResult<Vec<ZoteroItem>> {
    zotero_collection(&collection)?;
    let limit = limit.clamp(1, 25);
    let endpoint = collection
        .map(|c| format!("users/0/collections/{c}/items/top"))
        .unwrap_or_else(|| "users/0/items/top".into());
    let (_, items) = zotero_get(
        format!("{endpoint}?format=json&limit={limit}&sort=dateAdded&direction=desc"),
        None,
    )
    .await?;
    Ok(items.iter().filter_map(zotero_item).collect())
}
#[cfg(test)]
#[test]
fn zotero_items_keep_only_what_the_queue_shows() {
    let item = json!({"key":"ABCD2345","data":{"itemType":"journalArticle","title":"  Minimum Wages and Jobs ","creators":[{"lastName":"Card"},{"lastName":"Krueger"}],"date":"Sept 1994","dateAdded":"2026-12-01T10:00:00Z","DOI":"10.1257/aer.84.4.772","url":"http://insecure.example","abstractNote":"PRIVATE"}});
    let slim = zotero_item(&item).unwrap();
    assert_eq!(slim.title, "Minimum Wages and Jobs");
    assert_eq!(slim.authors, "Card and Krueger");
    assert_eq!(slim.year, "1994");
    assert_eq!(slim.doi.as_deref(), Some("10.1257/aer.84.4.772"));
    assert_eq!(slim.url, None);
    assert!(!serde_json::to_string(&slim).unwrap().contains("PRIVATE"));
    assert!(zotero_item(&json!({"key":"N","data":{"itemType":"note"}})).is_none());
}
pub fn import_zotero(
    store: &Store,
    ws: &str,
    preview: ZoteroPreview,
    selected: &[String],
) -> WorkbenchResult<Value> {
    scope(store, ws)?;
    let _guard = lock(store, ws)?;
    if preview.collection.is_empty()
        || preview.items.len() > 100
        || serde_json::to_vec(&preview).map_err(err)?.len() > 4 * 1024 * 1024
    {
        return Err(WorkbenchError::invalid(
            "Select a bounded collection preview",
        ));
    }
    let mut result = Vec::new();
    for item in preview.items.iter().filter(|i| {
        i["key"]
            .as_str()
            .is_some_and(|k| selected.iter().any(|s| s == k))
    }) {
        let key = item["key"]
            .as_str()
            .ok_or_else(|| WorkbenchError::invalid("Zotero item lacks a key"))?;
        let version = item["version"]
            .as_u64()
            .ok_or_else(|| WorkbenchError::invalid("Zotero item lacks a version"))?;
        let fingerprint = format!(
            "{}\0{}\0{key}\0{version}\0{}",
            preview.server_id.as_deref().unwrap_or("legacy-local"),
            item["library"],
            hash(&serde_json::to_vec(item).map_err(err)?)
        );
        let (object_id, old) = scoped_record(store, ws, "zotero", "bibliography", &fingerprint);
        if let Some(old) = old {
            result.push(old);
            continue;
        }
        let source = research::import_source(
            store,
            research::ImportSourceRequest {
                workspace_id: ws.into(),
                title: item["data"]["title"]
                    .as_str()
                    .filter(|title| !title.trim().is_empty())
                    .unwrap_or(key)
                    .into(),
                citation_key: None,
                identifiers: json!({"zoteroKey":key,"zoteroVersion":version,"serverId":preview.server_id,"library":item["library"],"doi":item["data"]["DOI"]}),
                version_label: Some(format!("Zotero item version {version}")),
                path: None,
                locator: None,
                access_state: "metadata".into(),
                acquired_via: "manual".into(),
                operation_id: id("zotero_source")?,
            },
        )?;
        result.push(put(store,ws,&object_id,"bibliography",0,&json!({"origin":"zotero_local_preview","item":item,"serverId":preview.server_id,"collection":preview.collection,"source":source.source,"access":"metadata","attachmentAcquisition":"not_requested"}))?);
    }
    Ok(json!(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lone_quote_as_a_field_value_is_refused_by_name() {
        let error = parse_bibtex("@article{k, \"=\"}").unwrap_err();
        assert!(
            error.message.contains("unclosed quote"),
            "{}",
            error.message
        );
        assert!(error.message.contains('k'), "{}", error.message);
        let entries = parse_bibtex("@article{k, title=\"\"}").unwrap();
        assert_eq!(entries[0].fields["title"], "");
    }
}

#[cfg(test)]
mod source_syntax_tests {
    use super::*;
    #[test]
    fn concatenation_preserves_literals_and_warns_on_macros() {
        let entry = parse_bibtex(r#"@article{k,title={Markets} # " and Growth",journal=j # {x}}"#)
            .unwrap()
            .remove(0);
        assert_eq!(entry.fields["title"], "Markets and Growth");
        assert_eq!(entry.fields["journal"], "j # {x}");
        assert_eq!(entry.warnings.len(), 1);
    }
    #[test]
    fn commented_and_verbatim_citations_preserve_live_offsets() {
        let slashes = r"\\cite{literal} \\\cite{real}";
        let visible = citation_source(slashes);
        assert_eq!(
            visible
                .match_indices(r"\cite")
                .map(|x| x.0)
                .collect::<Vec<_>>(),
            vec![slashes.find(r"\cite{real}").unwrap()]
        );

        let text="% é \\cite{old}\n\\verb|\\cite{verbatim}| \\begin{verbatim}\\cite{example}\\end{verbatim} \\% \\cite{live}";
        let visible = citation_source(text);
        assert_eq!(visible.len(), text.len());
        assert_eq!(
            visible
                .match_indices(r"\cite")
                .map(|x| x.0)
                .collect::<Vec<_>>(),
            vec![text.find(r"\cite{live}").unwrap()]
        );
    }
}
