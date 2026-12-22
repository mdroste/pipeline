//! OpenAlex: addresses for author look-ups, an author's works, works citing
//! them, and recent works on a topic, plus their parsers. A free key has been
//! required since February 2026; callers add it with `with_key`.
use super::{author_line, clean, words, Work};
use reqwest::Url;
use serde_json::Value;

pub(crate) const HOST: &str = "api.openalex.org";
const WORK_FIELDS: &str =
    "id,display_name,publication_date,primary_location,authorships,doi,referenced_works";

fn base(path: &str) -> Url {
    Url::parse(&format!("https://{HOST}/{path}")).expect("fixed OpenAlex address")
}
/// The key goes in the query string, as OpenAlex asks.
pub(crate) fn with_key(mut url: Url, key: &str) -> Url {
    url.query_pairs_mut().append_pair("api_key", key);
    url
}
/// An OpenAlex ID such as `A5023888391` or `W2741809807`, from its URL or bare.
pub(crate) fn short_id(value: &str) -> Option<String> {
    let id = value.rsplit('/').next()?;
    let mut chars = id.chars();
    (matches!(chars.next(), Some('A' | 'W'))
        && id.len() <= 20
        && chars.all(|c| c.is_ascii_digit())
        && id.len() > 1)
        .then(|| id.to_string())
}
pub(crate) fn orcid(value: &str) -> Option<String> {
    let value = value.trim().trim_start_matches("https://orcid.org/");
    let bytes = value.as_bytes();
    let ok = bytes.len() == 19
        && bytes.iter().enumerate().all(|(i, b)| match i {
            4 | 9 | 14 => *b == b'-',
            18 => b.is_ascii_digit() || *b == b'X',
            _ => b.is_ascii_digit(),
        });
    ok.then(|| value.to_string())
}
/// Authors to choose from: one by ORCID, or up to ten by name.
pub(crate) fn authors_url(query: &str) -> Option<Url> {
    if let Some(id) = orcid(query) {
        let mut url = base(&format!("authors/orcid:{id}"));
        url.query_pairs_mut().append_pair(
            "select",
            "id,display_name,works_count,last_known_institutions",
        );
        return Some(url);
    }
    let name = clean(query, 120);
    if name.chars().count() < 3 {
        return None;
    }
    let mut url = base("authors");
    url.query_pairs_mut()
        .append_pair("search", &name)
        .append_pair("per_page", "10")
        .append_pair(
            "select",
            "id,display_name,works_count,last_known_institutions",
        );
    Some(url)
}
/// (ID, label) for each author in a single record or a results page.
pub(crate) fn authors(json: &Value) -> Vec<(String, String)> {
    let rows: Vec<&Value> = match json["results"].as_array() {
        Some(rows) => rows.iter().collect(),
        None => vec![json],
    };
    rows.into_iter()
        .filter_map(|row| {
            let id = short_id(row["id"].as_str()?)?;
            let name = clean(row["display_name"].as_str()?, 120);
            let place = row["last_known_institutions"][0]["display_name"]
                .as_str()
                .map(|p| clean(p, 80));
            let count = row["works_count"].as_u64().unwrap_or(0);
            let label = match place {
                Some(place) => format!("{name} · {place} · {count} works"),
                None => format!("{name} · {count} works"),
            };
            Some((id, label))
        })
        .collect()
}
/// The author's most recent works, newest first.
pub(crate) fn author_works_url(author: &str) -> Option<Url> {
    let id = short_id(author).filter(|id| id.starts_with('A'))?;
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair("filter", &format!("author.id:{id}"))
        .append_pair("sort", "publication_date:desc")
        .append_pair("per_page", "50")
        .append_pair("select", "id,display_name");
    Some(url)
}
/// Works citing any of `works` published on or after `since`.
pub(crate) fn citing_url(works: &[String], since: &str) -> Option<Url> {
    let ids: Vec<&str> = works
        .iter()
        .filter(|w| short_id(w).is_some_and(|id| id.starts_with('W')))
        .map(String::as_str)
        .take(50)
        .collect();
    if ids.is_empty() || chrono::NaiveDate::parse_from_str(since, "%Y-%m-%d").is_err() {
        return None;
    }
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair(
            "filter",
            &format!("cites:{},from_publication_date:{since}", ids.join("|")),
        )
        .append_pair("sort", "publication_date:desc")
        .append_pair("per_page", "50")
        .append_pair("select", WORK_FIELDS);
    Some(url)
}
/// Recent works matching the search words, newest first.
pub(crate) fn search_url(query: &str, since: &str) -> Option<Url> {
    let words = words(query);
    if words.is_empty() || chrono::NaiveDate::parse_from_str(since, "%Y-%m-%d").is_err() {
        return None;
    }
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair("search", &words.join(" "))
        .append_pair("filter", &format!("from_publication_date:{since}"))
        .append_pair("sort", "publication_date:desc")
        .append_pair("per_page", "25")
        .append_pair("select", WORK_FIELDS);
    Some(url)
}
fn work(row: &Value) -> Option<Work> {
    let id = short_id(row["id"].as_str()?)?;
    let names: Vec<String> = row["authorships"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a["author"]["display_name"].as_str())
        .map(|n| clean(n, 80))
        .collect();
    let doi = row["doi"]
        .as_str()
        .and_then(|d| d.strip_prefix("https://doi.org/"))
        .filter(|d| d.starts_with("10."))
        .map(|d| clean(d, 200));
    let landing = row["primary_location"]["landing_page_url"]
        .as_str()
        .filter(|u| u.starts_with("https://") && u.len() <= 2000)
        .map(str::to_string);
    Some(Work {
        title: clean(row["display_name"].as_str().unwrap_or("Untitled"), 300),
        authors: author_line(&names),
        venue: clean(
            row["primary_location"]["source"]["display_name"]
                .as_str()
                .unwrap_or(""),
            160,
        ),
        date: clean(row["publication_date"].as_str().unwrap_or(""), 10),
        url: doi
            .as_ref()
            .map(|d| format!("https://doi.org/{d}"))
            .or(landing),
        doi,
        cites: row["referenced_works"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| short_id(w.as_str()?))
            .collect(),
        id,
        source: "OpenAlex",
    })
}
/// Works on a results page. `cites` holds the IDs each one references;
/// callers replace them with the titles they care about.
pub(crate) fn works(json: &Value) -> Vec<Work> {
    json["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(work)
        .take(50)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn addresses_carry_only_checked_values() {
        assert_eq!(
            orcid("https://orcid.org/0000-0002-1825-0097").as_deref(),
            Some("0000-0002-1825-0097")
        );
        assert!(orcid("0000-0002-1825-009").is_none());
        let url = authors_url("0000-0002-1825-0097").unwrap();
        assert!(url.path().ends_with("/authors/orcid:0000-0002-1825-0097"));
        assert!(authors_url("ab").is_none());
        assert!(author_works_url("https://openalex.org/A5023888391")
            .unwrap()
            .as_str()
            .contains("author.id%3AA5023888391"));
        assert!(author_works_url("W123").is_none());
        let citing =
            citing_url(&["W1".into(), "W2".into(), "drop me".into()], "2026-09-01").unwrap();
        assert!(citing
            .as_str()
            .contains("cites%3AW1%7CW2%2Cfrom_publication_date%3A2026-09-01"));
        assert!(citing_url(&["W1".into()], "September").is_none());
        let search = with_key(search_url("Minimum wage; DROP", "2026-11-20").unwrap(), "k");
        assert!(search.as_str().contains("search=minimum+wage+drop"));
        assert_eq!(search.host_str(), Some(HOST));
        assert!(search.as_str().ends_with("api_key=k"));
    }

    #[test]
    fn works_and_authors_keep_the_listed_fields() {
        let page = json!({"results":[{
            "id":"https://openalex.org/W99","display_name":" Spillovers  across borders ",
            "publication_date":"2026-12-01","doi":"https://doi.org/10.1000/xyz",
            "primary_location":{"source":{"display_name":"Journal of Labor Economics"},"landing_page_url":"http://insecure"},
            "authorships":[{"author":{"display_name":"Ada"}},{"author":{"display_name":"Bo"}},{"author":{"display_name":"Cy"}}],
            "referenced_works":["https://openalex.org/W1","https://openalex.org/W7"],
            "abstract_inverted_index":{"private":[0]}
        }]});
        let works = works(&page);
        assert_eq!(works[0].title, "Spillovers across borders");
        assert_eq!(works[0].authors, "Ada et al.");
        assert_eq!(works[0].url.as_deref(), Some("https://doi.org/10.1000/xyz"));
        assert_eq!(works[0].cites, ["W1", "W7"]);
        assert!(!serde_json::to_string(&works).unwrap().contains("private"));
        let one = json!({"id":"https://openalex.org/A7","display_name":"Ada Lovelace","works_count":12,"last_known_institutions":[{"display_name":"Uni"}]});
        assert_eq!(
            authors(&one),
            [(
                "A7".to_string(),
                "Ada Lovelace · Uni · 12 works".to_string()
            )]
        );
    }
}
