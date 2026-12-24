//! The Paper search step: recent arXiv submissions on a topic, fetched
//! through the stateless public web client in the app's shared arXiv turn.
//! OpenAlex needs a key, which belongs to the Dashboard's sources, so this
//! step reads arXiv only.
use crate::orchestration::store::Result;
use crate::scholarly::arxiv;
use serde_json::{json, Value};

/// The most papers one search returns, newest first.
const MOST: usize = 40;
const MAX_FEED: usize = 4 * 1024 * 1024;

pub(super) async fn paper_search(query: &str, days: u32) -> Result<Value> {
    let url = arxiv::search_url(query, MOST).ok_or("Paper search needs words to search for")?;
    let feed = arxiv::in_turn(crate::public_web::download(url.as_str(), MAX_FEED)).await?;
    let works = arxiv::entries(&String::from_utf8_lossy(&feed.bytes))?;
    let since = (chrono::Utc::now() - chrono::Duration::days(days.into()))
        .format("%Y-%m-%d")
        .to_string();
    let works: Vec<_> = works.into_iter().filter(|w| w.date >= since).collect();
    Ok(json!({
        "query": query,
        "since": since,
        "more": works.len() == MOST,
        "works": works,
        "attribution": arxiv::ATTRIBUTION,
    }))
}
