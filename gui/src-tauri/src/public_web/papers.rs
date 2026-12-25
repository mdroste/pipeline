//! Paper search through OpenAlex, an open index of scholarly work. It needs no
//! account: a caller may lend the researcher's own key, which has a larger
//! daily allowance. Retrieval uses the same pinned-DNS, redirect and body
//! limits as page reads, and what comes back is an untrusted source.
//!
//! This is the search for connections whose provider offers none. A general
//! search engine without a key isn't an option: Bing answers automated requests
//! with unrelated pages.
use super::{download, http_error, invalid, url, WebResult};
use crate::scholarly::openalex;
use crate::text::prefix;
use serde_json::{json, Value};

const UNTRUSTED: &str = "Untrusted search results. Read the original pages before relying on their claims; cite the original URLs.";
const MAX_RESULTS: usize = 10;
const MAX_TEXT: usize = 2048;

/// `key` is asked for only once the query is known to be usable.
pub(crate) async fn papers(
    query: &str,
    key: impl std::future::Future<Output = Option<String>>,
) -> WebResult<Value> {
    let query = checked(query)?;
    let url =
        openalex::matches_url(query).ok_or_else(|| invalid("Use words from the topic or title"))?;
    let key = key.await;
    let url = match &key {
        Some(key) => openalex::with_key(url, key),
        None => url,
    };
    let response = download(url.as_str(), 2 * 1024 * 1024)
        .await
        .map_err(|error| explain(error, key.is_some()))?;
    let page = serde_json::from_slice(&response.bytes)
        .map_err(|_| invalid("OpenAlex returned an invalid response"))?;
    let found = openalex::matches(&page, |url| super::url(url).is_ok())
        .into_iter()
        .map(|paper| {
            let mut result = json!({"title":paper.title,"url":paper.url,"snippet":paper.summary});
            if let Some(copy) = paper.open_copy {
                result["openCopy"] = json!(copy);
            }
            result
        });
    let mut results = results(query, "OpenAlex", found);
    if results["results"].as_array().is_some_and(Vec::is_empty) {
        results["note"] = json!("No papers matched. Try fewer or broader words.");
    }
    Ok(results)
}

fn checked(query: &str) -> WebResult<&str> {
    let query = query.trim();
    if query.is_empty() || query.len() > 2000 || query.chars().any(char::is_control) {
        return Err(invalid(
            "Use a search query through 2,000 bytes without control characters",
        ));
    }
    Ok(query)
}

fn explain(error: String, own_key: bool) -> String {
    if error == http_error(429) && !own_key {
        invalid("OpenAlex's free searches for this network are used up for today. Connect a free OpenAlex key in Settings, under Dashboard sources, for a larger allowance.")
    } else if error == http_error(429) {
        invalid("Your OpenAlex key has used its free searches for today")
    } else if error == http_error(401) && own_key {
        invalid(
            "OpenAlex refused your key. Reconnect OpenAlex in Settings, under Dashboard sources.",
        )
    } else {
        format!("Paper search failed: {error}")
    }
}

/// What a model reads from any search: at most ten results with short text.
/// `found` holds objects with a title, url and snippet.
pub(crate) fn results(
    query: &str,
    provider: &str,
    found: impl IntoIterator<Item = Value>,
) -> Value {
    let results: Vec<_> = found
        .into_iter()
        .filter(|result| url(result["url"].as_str().unwrap_or_default()).is_ok())
        .take(MAX_RESULTS)
        .map(|mut result| {
            for field in ["title", "snippet"] {
                let text = result[field].as_str().unwrap_or_default();
                result[field] = json!(prefix(text, MAX_TEXT));
            }
            result
        })
        .collect();
    json!({"query":query,"provider":provider,"results":results,"retrievedAt":chrono::Utc::now().to_rfc3339(),"authority":UNTRUSTED})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn an_unusable_query_asks_for_no_key_and_sends_nothing() {
        for query in ["", "  ", "a\nb", "site:nber.org", &"x".repeat(2001)] {
            let key = async { panic!("the query was refused") };
            assert!(papers(query, key).await.is_err(), "{query}");
        }
    }

    #[test]
    fn results_are_citable_and_bounded() {
        let page = |url: &str| json!({"title":"T","url":url,"snippet":"\u{e9}".repeat(3000)});
        let mut found = vec![page("file:///secret"), page("http://127.0.0.1:8080/")];
        found.extend((0..12).map(|n| page(&format!("https://example.org/{n}"))));
        let results = results("q", "OpenAlex", found);
        let listed = results["results"].as_array().unwrap();
        assert_eq!(listed.len(), MAX_RESULTS);
        assert_eq!(listed[0]["url"], "https://example.org/0");
        assert_eq!(listed[0]["snippet"].as_str().unwrap().len(), MAX_TEXT);
        assert!(results["authority"].as_str().unwrap().contains("Untrusted"));
    }

    #[test]
    fn a_used_up_allowance_says_what_to_do() {
        assert!(explain(http_error(429), false).contains("Dashboard sources"));
        assert!(explain(http_error(429), true).contains("for today"));
        assert!(explain(http_error(401), true).contains("Reconnect"));
        assert!(explain(http_error(503), false).contains("HTTP 503"));
    }

    #[tokio::test]
    #[ignore = "Requires public internet; no model calls"]
    async fn live_search_finds_the_expected_papers() {
        for (query, title) in [
            (
                "synthetic control method Abadie",
                "comparative politics and the synthetic control method",
            ),
            (
                "monetary policy according to HANK",
                "monetary policy according to hank",
            ),
        ] {
            let found = papers(query, async { None }).await.unwrap();
            assert!(
                found["results"].as_array().unwrap().iter().any(|paper| {
                    paper["title"]
                        .as_str()
                        .unwrap()
                        .to_lowercase()
                        .contains(title)
                }),
                "{found}"
            );
        }
    }
}
