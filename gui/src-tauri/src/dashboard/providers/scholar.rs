//! OpenAlex as a Dashboard source: the researcher's author record for
//! Citations, and the key New papers borrows for its searches. Each refresh
//! of Citations asks which works from the last 90 days cite the author's own,
//! in groups, because one request can name only so many works. The author's
//! list changes slowly, so it is read once a day.
use super::{get, Listed, Resource, INVALID};
use crate::dashboard::auth::Grant;
use crate::scholarly::openalex;
use chrono::{Duration, Utc};
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Instant;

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

/// Pages of the author's own works to read.
const AUTHOR_PAGES: usize = 2;
/// Pages of citing works to read for each group of the author's works.
const CITING_PAGES: usize = 3;
const MAX_CITING: usize = 500;
const AUTHOR_LIST_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 3600);

/// An author's works, most cited first.
struct Own {
    /// ID and title.
    works: Vec<(String, String)>,
    /// OpenAlex lists more than were read.
    more: bool,
}
/// What was read for each author, and when.
type KnownAuthors = HashMap<String, (Instant, Arc<Own>)>;
static AUTHORS: LazyLock<Mutex<KnownAuthors>> = LazyLock::new(Default::default);

async fn own_works(grant: &Grant, author: &str) -> Result<Arc<Own>, String> {
    let known = || AUTHORS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, own)) = known()
        .get(author)
        .filter(|(read, _)| read.elapsed() < AUTHOR_LIST_AGE)
    {
        return Ok(own.clone());
    }
    let mut own = Own {
        works: Vec::new(),
        more: true,
    };
    for page in 1..=AUTHOR_PAGES {
        let url = openalex::author_works_url(author, page).ok_or(INVALID)?;
        let response = get(grant, url).await?;
        let rows = response["results"].as_array().ok_or(INVALID)?;
        own.works.extend(rows.iter().filter_map(|w| {
            Some((
                openalex::short_id(w["id"].as_str()?)?,
                crate::scholarly::clean(w["display_name"].as_str()?, 200),
            ))
        }));
        if rows.len() < openalex::AUTHOR_PAGE {
            own.more = false;
            break;
        }
    }
    let own = Arc::new(own);
    known().insert(author.into(), (Instant::now(), own.clone()));
    Ok(own)
}

pub(super) async fn citations(grant: &Grant, address: &str) -> Result<Listed, String> {
    if address == SEARCH_ONLY {
        return Ok(Listed::default());
    }
    let own = own_works(grant, address).await?;
    let titles: HashMap<&str, &str> = own
        .works
        .iter()
        .map(|(id, title)| (id.as_str(), title.as_str()))
        .collect();
    let ids: Vec<String> = own.works.iter().map(|(id, _)| id.clone()).collect();
    let day = |at: chrono::DateTime<Utc>| at.format("%Y-%m-%d").to_string();
    let (since, until) = (day(Utc::now() - Duration::days(90)), day(Utc::now()));
    let mut more = own.more;
    let mut works = Vec::new();
    for group in ids.chunks(openalex::CITED) {
        for page in 1..=CITING_PAGES {
            let Some(url) = openalex::citing_url(group, &since, &until, page) else {
                break;
            };
            let response = get(grant, url).await?;
            works.extend(openalex::works(&response));
            if response["results"].as_array().ok_or(INVALID)?.len() < openalex::CITING_PAGE {
                break;
            }
            more |= page == CITING_PAGES;
        }
    }
    // One work can cite papers in several groups.
    works.sort_by(|a, b| b.date.cmp(&a.date).then_with(|| a.id.cmp(&b.id)));
    works.dedup_by(|a, b| a.id == b.id);
    more |= works.len() > MAX_CITING;
    works.truncate(MAX_CITING);
    for work in &mut works {
        work.cites = work
            .cites
            .iter()
            .filter_map(|id| titles.get(id.as_str()).map(|title| title.to_string()))
            .take(3)
            .collect();
    }
    let rows = works
        .iter()
        .map(|w| serde_json::to_value(w).map_err(|_| INVALID.to_string()))
        .collect::<Result<_, _>>()?;
    Ok(Listed { rows, more })
}
