//! New papers on a topic for the Dashboard: an arXiv search, paced as arXiv
//! asks, and an OpenAlex search when an OpenAlex source is connected, which
//! lends its key. Results stay in memory on the page; nothing is saved.
use super::{connections, providers, request};
use crate::scholarly::{arxiv, openalex, Work};
use chrono::{Duration, Utc};
use serde::Serialize;

const DAYS: i64 = 30;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Papers {
    works: Vec<Work>,
    /// Shown when arXiv supplied any of the list, as its terms ask.
    attribution: Option<&'static str>,
    /// Sources that could not be read this time.
    problems: Vec<String>,
}

/// One arXiv request in the app's shared turn.
async fn arxiv_paced(url: reqwest::Url) -> Result<String, String> {
    arxiv::in_turn(request(url, None, None)).await
}

#[tauri::command]
pub async fn dashboard_papers(query: String) -> Result<Papers, String> {
    let url = arxiv::search_url(&query, 25)
        .ok_or("Choose search terms for this section in Customize.")?;
    let day = |at: chrono::DateTime<Utc>| at.format("%Y-%m-%d").to_string();
    let since = day(Utc::now() - Duration::days(DAYS));
    let today = day(Utc::now());
    let mut works = Vec::new();
    let mut problems = Vec::new();
    match arxiv_paced(url).await.and_then(|xml| arxiv::entries(&xml)) {
        Ok(found) => works.extend(found.into_iter().filter(|w| w.date >= since)),
        Err(message) => problems.push(format!("arXiv: {message}")),
    }
    let from_arxiv = !works.is_empty();
    if let Some(id) = connections::first_of("OpenAlex")? {
        let searched = async {
            let grant = connections::authorized(&id).await?;
            let url =
                openalex::search_url(&query, &since, &today).ok_or("Invalid search terms.")?;
            providers::get(&grant, url).await
        }
        .await;
        match searched {
            Ok(page) => works.extend(openalex::works(&page).into_iter().map(|mut w| {
                w.cites.clear();
                w
            })),
            Err(message) => problems.push(format!("OpenAlex: {message}")),
        }
    }
    Ok(Papers {
        works: merge(works, &today),
        attribution: from_arxiv.then_some(arxiv::ATTRIBUTION),
        problems,
    })
}

/// Newest first, one row per paper even when both indexes list it. An issue
/// dated ahead isn't out yet and would push today's papers out of sight.
fn merge(mut works: Vec<Work>, today: &str) -> Vec<Work> {
    works.retain(|w| w.date.as_str() <= today);
    works.sort_by(|a, b| b.date.cmp(&a.date));
    let mut seen = std::collections::HashSet::new();
    works.retain(|w| seen.insert(w.title.to_lowercase()));
    works.truncate(50);
    works
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(title: &str, date: &str, source: &'static str) -> Work {
        Work {
            id: title.into(),
            title: title.into(),
            authors: String::new(),
            venue: String::new(),
            date: date.into(),
            url: None,
            doi: None,
            cites: Vec::new(),
            source,
        }
    }

    #[test]
    fn merged_lists_are_newest_first_without_repeats() {
        let merged = merge(
            vec![
                work("Borders", "2026-12-01", "arXiv"),
                work("Wages", "2026-12-05", "OpenAlex"),
                work("borders", "2026-12-02", "OpenAlex"),
                work("Cocoa", "2027-01-18", "OpenAlex"),
            ],
            "2026-12-05",
        );
        assert_eq!(
            merged
                .iter()
                .map(|w| (w.title.as_str(), w.source))
                .collect::<Vec<_>>(),
            [("Wages", "OpenAlex"), ("borders", "OpenAlex")]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn arxiv_requests_wait_three_seconds_apart() {
        let service = Box::new(
            |_: &reqwest::Url, _: Option<&str>, _: Option<&[(&str, &str)]>| {
                serde_json::json!("<feed></feed>")
            },
        );
        crate::dashboard::sign_in_tests::SERVICE
            .scope(service, async {
                let url = arxiv::search_url("wages", 5).unwrap();
                let start = tokio::time::Instant::now();
                arxiv_paced(url.clone()).await.unwrap();
                arxiv_paced(url).await.unwrap();
                assert!(start.elapsed() >= arxiv::SPACING);
            })
            .await;
    }
}
