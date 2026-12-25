//! OpenAlex: addresses for author look-ups, an author's works, works citing
//! them, recent works on a topic, and the best matches for a question, plus
//! their parsers. Callers add a free key with `with_key`. Without one, everyone
//! on a network shares a small daily allowance.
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
/// Works on one page of an author's list.
pub(crate) const AUTHOR_PAGE: usize = 200;
/// One page of the author's works, most cited first: an author with more works
/// than Pipeline reads loses only the ones least likely to be cited.
pub(crate) fn author_works_url(author: &str, page: usize) -> Option<Url> {
    let id = short_id(author).filter(|id| id.starts_with('A'))?;
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair("filter", &format!("author.id:{id}"))
        .append_pair("sort", "cited_by_count:desc")
        .append_pair("per_page", &AUTHOR_PAGE.to_string())
        .append_pair("page", &page.to_string())
        .append_pair("select", "id,display_name");
    Some(url)
}
/// How many works one request may ask about.
pub(crate) const CITED: usize = 50;
/// Works on one page of a citing list.
pub(crate) const CITING_PAGE: usize = 100;
/// The publication dates to ask for. Journals date issues weeks ahead, so a
/// list without an end fills with papers from the future.
fn dates(since: &str, until: &str) -> Option<String> {
    let day = |value| chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok();
    (day(since) && day(until))
        .then(|| format!("from_publication_date:{since},to_publication_date:{until}"))
}
/// One page of the works citing any of `works`, published from `since` to
/// `until`, newest first.
pub(crate) fn citing_url(works: &[String], since: &str, until: &str, page: usize) -> Option<Url> {
    let ids: Vec<&str> = works
        .iter()
        .filter(|w| short_id(w).is_some_and(|id| id.starts_with('W')))
        .map(String::as_str)
        .take(CITED)
        .collect();
    if ids.is_empty() {
        return None;
    }
    let dates = dates(since, until)?;
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair("filter", &format!("cites:{},{dates}", ids.join("|")))
        .append_pair("sort", "publication_date:desc")
        .append_pair("per_page", &CITING_PAGE.to_string())
        .append_pair("page", &page.to_string())
        .append_pair("select", WORK_FIELDS);
    Some(url)
}
/// Works from `since` to `until` that best match the search words in their
/// title or abstract. A search of the full text matches almost anything.
pub(crate) fn search_url(query: &str, since: &str, until: &str) -> Option<Url> {
    let words = words(query);
    if words.is_empty() {
        return None;
    }
    let dates = dates(since, until)?;
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair(
            "filter",
            &format!("title_and_abstract.search:{},{dates}", words.join(" ")),
        )
        .append_pair("per_page", "25")
        .append_pair("select", WORK_FIELDS);
    Some(url)
}
/// The papers that best match a question, most relevant first. `None` when the
/// question has no words to search for.
pub(crate) fn matches_url(question: &str) -> Option<Url> {
    let question = plain_question(question);
    if question.is_empty() {
        return None;
    }
    let mut url = base("works");
    url.query_pairs_mut()
        .append_pair("search", &question)
        .append_pair("per_page", "10")
        .append_pair(
            "select",
            "id,display_name,publication_date,doi,cited_by_count,primary_location,best_oa_location,authorships,abstract_inverted_index",
        );
    Some(url)
}
/// A question without web-search syntax. OpenAlex searches for the words of
/// `site:nber.org`, and reads a capital OR, NOT, `*`, `?` or `~` as an operator
/// that can match millions of unrelated papers. Quoted phrases work as usual.
fn plain_question(question: &str) -> String {
    let phrases = question.matches('"').count().is_multiple_of(2);
    question
        .split_whitespace()
        .filter(|word| !word.starts_with('-'))
        .filter(|word| {
            let name = word.split_once(':').map(|(name, _)| name).unwrap_or("");
            !["site", "filetype", "inurl", "intitle", "after", "before"]
                .iter()
                .any(|filter| name.eq_ignore_ascii_case(filter))
        })
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .map(|c| match c {
            '"' if phrases => c,
            '\'' | '\u{2019}' | '-' | '.' | '&' | '+' => c,
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .map(|word| match word {
            "AND" | "OR" | "NOT" => word.to_lowercase(),
            _ => word.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}
/// One paper that matches a question.
pub(crate) struct Match {
    pub title: String,
    /// Its DOI where it has one, so a citation keeps working.
    pub url: String,
    /// A free copy, when OpenAlex knows of one elsewhere.
    pub open_copy: Option<String>,
    /// Who wrote it, where and when it appeared, and its abstract.
    pub summary: String,
}
/// `allowed` says which landing pages the caller may open.
pub(crate) fn matches(json: &Value, allowed: impl Fn(&str) -> bool) -> Vec<Match> {
    json["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let mut paper = work(row)?;
            paper.title = without_markup(&paper.title);
            let page = |place: &str| {
                row[place]["landing_page_url"]
                    .as_str()
                    .filter(|url| allowed(url))
                    .map(str::to_string)
            };
            let url = paper
                .url
                .or_else(|| page("primary_location"))
                .unwrap_or_else(|| format!("https://openalex.org/{}", paper.id));
            let cited = row["cited_by_count"].as_u64().unwrap_or(0);
            let about = [
                paper.authors,
                paper.venue,
                paper.date.get(..4).unwrap_or_default().to_string(),
                format!("cited by {cited}"),
            ];
            let about: Vec<_> = about.into_iter().filter(|part| !part.is_empty()).collect();
            Some(Match {
                title: paper.title,
                open_copy: page("best_oa_location").filter(|copy| *copy != url),
                url,
                summary: format!(
                    "{}. {}",
                    about.join(" · "),
                    abstract_text(&row["abstract_inverted_index"])
                )
                .trim()
                .to_string(),
            })
        })
        .take(10)
        .collect()
}
/// OpenAlex lists each word of an abstract with its positions.
fn abstract_text(index: &Value) -> String {
    let mut words: Vec<(u64, &str)> = index
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(word, places)| {
            places
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(move |place| Some((place.as_u64()?, word.as_str())))
        })
        .collect();
    words.sort_unstable();
    let text: Vec<_> = words.into_iter().take(400).map(|(_, word)| word).collect();
    clean(&without_markup(&text.join(" ")), 2000)
}
/// Publishers leave their own tags in titles and abstracts.
fn without_markup(text: &str) -> String {
    crate::regex_cache::regex(
        r"</?(?:i|b|em|strong|sub|sup|scp|p|jats:[a-z-]+|mml:[a-z]+)(?:\s[^<>]*)?/?>",
    )
    .replace_all(text, "")
    .into_owned()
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
        .take(CITING_PAGE)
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
        assert!(author_works_url("https://openalex.org/A5023888391", 1)
            .unwrap()
            .as_str()
            .contains("author.id%3AA5023888391"));
        assert!(author_works_url("W123", 1).is_none());
        let (since, until) = ("2026-09-01", "2026-12-23");
        let citing = citing_url(
            &["W1".into(), "W2".into(), "drop me".into()],
            since,
            until,
            1,
        )
        .unwrap();
        assert!(citing.as_str().contains(
            "cites%3AW1%7CW2%2Cfrom_publication_date%3A2026-09-01%2Cto_publication_date%3A2026-12-23"
        ));
        assert!(citing_url(&["W1".into()], "September", until, 1).is_none());
        let search = with_key(search_url("Minimum wage; DROP", since, until).unwrap(), "k");
        assert!(search.as_str().contains(
            "title_and_abstract.search%3Aminimum+wage+drop%2Cfrom_publication_date%3A2026-09-01%2Cto_publication_date%3A2026-12-23"
        ));
        assert!(search_url("wages", since, "").is_none());
        assert_eq!(search.host_str(), Some(HOST));
        assert!(search.as_str().ends_with("api_key=k"));
    }

    #[test]
    fn a_question_is_searched_as_words_and_phrases() {
        for (asked, sent) in [
            (
                "Callaway Sant'Anna difference-in-differences",
                "Callaway Sant'Anna difference-in-differences",
            ),
            (
                "\"synthetic control\" site:nber.org -germany",
                "\"synthetic control\"",
            ),
            (
                "wage AND (hours OR jobs) NOT teens*?",
                "wage and hours or jobs not teens",
            ),
            ("McCrary (2008): \"density", "McCrary 2008 density"),
            ("Jord\u{e0} projections", "Jord\u{e0} projections"),
        ] {
            assert_eq!(plain_question(asked), sent, "{asked}");
        }
        assert!(matches_url("site:nber.org ?").is_none());
        let url = matches_url("minimum wage").unwrap();
        assert_eq!(url.host_str(), Some(HOST));
        assert!(url.as_str().contains("search=minimum+wage"));
    }

    #[test]
    fn a_match_can_be_cited_and_read() {
        let page = json!({"results":[
            {"id":"https://openalex.org/W1","display_name":"The <i>China</i> Syndrome","publication_date":"2013-10-01",
             "doi":"https://doi.org/10.1257/aer.103.6.2121","cited_by_count":3000,
             "authorships":[{"author":{"display_name":"David Autor"}},{"author":{"display_name":"David Dorn"}},{"author":{"display_name":"Gordon Hanson"}}],
             "primary_location":{"source":{"display_name":"American Economic Review"},"landing_page_url":"https://doi.org/10.1257/aer.103.6.2121"},
             "best_oa_location":{"landing_page_url":"http://www.nber.org/papers/w18054"},
             "abstract_inverted_index":{"imports":[2],"We":[0],"analyze":[1],"p<0.05":[3]}},
            {"id":"https://openalex.org/W2","display_name":"No link","best_oa_location":{"landing_page_url":"javascript:alert(1)"}},
            {"display_name":"No identity"}
        ]});
        let found = matches(&page, |url| crate::public_web::url(url).is_ok());
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].title, "The China Syndrome");
        assert_eq!(found[0].url, "https://doi.org/10.1257/aer.103.6.2121");
        assert_eq!(
            found[0].open_copy.as_deref(),
            Some("http://www.nber.org/papers/w18054")
        );
        assert_eq!(
            found[0].summary,
            "David Autor et al. · American Economic Review · 2013 · cited by 3000. We analyze imports p<0.05"
        );
        assert_eq!(found[1].url, "https://openalex.org/W2");
        assert!(found[1].open_copy.is_none());
        assert_eq!(found[1].summary, "cited by 0.");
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
