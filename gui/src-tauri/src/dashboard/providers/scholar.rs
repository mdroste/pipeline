//! OpenAlex as a Dashboard source: the researcher's author record for
//! Citations, and the key New papers borrows for its searches. Each refresh
//! of Citations is two list requests: the author's works, then works that
//! cite them from the last 90 days.
use super::{get, Resource, INVALID};
use crate::dashboard::auth::Grant;
use crate::scholarly::openalex;
use chrono::{Duration, Utc};
use serde_json::Value;
use std::collections::HashMap;

/// A connection that only lends its key to New papers.
pub(super) const SEARCH_ONLY: &str = "search";

pub(super) async fn discover(grant: &Grant, hint: &str) -> Result<(String, Vec<Resource>), String> {
    let search_only = Resource {
        address: SEARCH_ONLY.into(),
        name: "Paper searches only".into(),
        private: false,
    };
    if hint.trim().is_empty() {
        // A one-row request proves the key before it is saved.
        let mut url = reqwest::Url::parse("https://api.openalex.org/works").unwrap();
        url.query_pairs_mut()
            .append_pair("per_page", "1")
            .append_pair("select", "id");
        get(grant, url).await?;
        return Ok(("OpenAlex".into(), vec![search_only]));
    }
    let url =
        openalex::authors_url(hint).ok_or("Enter an ORCID or at least three letters of a name.")?;
    let page = get(grant, url).await?;
    let mut resources: Vec<Resource> = openalex::authors(&page)
        .into_iter()
        .map(|(address, name)| Resource {
            address,
            name,
            private: false,
        })
        .collect();
    if resources.is_empty() {
        return Err("No OpenAlex author matches. Try your ORCID.".into());
    }
    resources.push(search_only);
    Ok(("OpenAlex".into(), resources))
}

pub(super) async fn citations(grant: &Grant, address: &str) -> Result<Vec<Value>, String> {
    if address == SEARCH_ONLY {
        return Ok(Vec::new());
    }
    let mine = get(grant, openalex::author_works_url(address).ok_or(INVALID)?).await?;
    let titles: HashMap<String, String> = mine["results"]
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter_map(|w| {
            Some((
                openalex::short_id(w["id"].as_str()?)?,
                crate::scholarly::clean(w["display_name"].as_str()?, 200),
            ))
        })
        .collect();
    let ids: Vec<String> = titles.keys().cloned().collect();
    let since = (Utc::now() - Duration::days(90))
        .format("%Y-%m-%d")
        .to_string();
    let Some(url) = openalex::citing_url(&ids, &since) else {
        return Ok(Vec::new());
    };
    let page = get(grant, url).await?;
    let mut works = openalex::works(&page);
    for work in &mut works {
        work.cites = work
            .cites
            .iter()
            .filter_map(|id| titles.get(id).cloned())
            .take(3)
            .collect();
    }
    works
        .iter()
        .map(|w| serde_json::to_value(w).map_err(|_| INVALID.to_string()))
        .collect()
}
