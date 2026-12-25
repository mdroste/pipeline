//! arXiv: the search address for recent submissions on a topic and a parser
//! for its Atom feed. arXiv asks for at most one request every three seconds
//! on one connection, and for an acknowledgement wherever its data appears.
use super::{author_line, clean, words, Work};
use reqwest::Url;

pub(crate) const HOST: &str = "export.arxiv.org";
pub(crate) const ATTRIBUTION: &str =
    "Thank you to arXiv for use of its open access interoperability.";
/// The least time between two requests, from arXiv's terms of use.
pub(crate) const SPACING: std::time::Duration = std::time::Duration::from_secs(3);

/// When the app's last arXiv request left. arXiv's limit covers everything
/// one user runs, so the Dashboard and Automations share this one turn.
static TURN: tokio::sync::Mutex<Option<std::time::Instant>> = tokio::sync::Mutex::const_new(None);

/// Run one arXiv request in its turn: one at a time, at least SPACING apart.
pub(crate) async fn in_turn<T>(request: impl std::future::Future<Output = T>) -> T {
    let mut last = TURN.lock().await;
    if let Some(at) = *last {
        tokio::time::sleep(SPACING.saturating_sub(at.elapsed())).await;
    }
    let result = request.await;
    *last = Some(std::time::Instant::now());
    result
}

/// The newest submissions matching every search word.
pub(crate) fn search_url(query: &str, most: usize) -> Option<Url> {
    let words = words(query);
    if words.is_empty() {
        return None;
    }
    let terms = words
        .iter()
        .map(|w| format!("all:{w}"))
        .collect::<Vec<_>>()
        .join(" AND ");
    let mut url = Url::parse(&format!("https://{HOST}/api/query")).expect("fixed arXiv address");
    url.query_pairs_mut()
        .append_pair("search_query", &terms)
        .append_pair("sortBy", "submittedDate")
        .append_pair("sortOrder", "descending")
        .append_pair("max_results", &most.clamp(1, 50).to_string());
    Some(url)
}

/// Entries of an Atom feed, newest first as arXiv sends them.
pub(crate) fn entries(xml: &str) -> Result<Vec<Work>, String> {
    use quick_xml::{events::Event, Reader};
    const INVALID: &str = "arXiv returned an invalid response.";
    let mut reader = Reader::from_str(xml);
    let mut works = Vec::new();
    let mut entry: Option<(String, String, String, Vec<String>, String, String)> = None;
    let mut field = String::new();
    let mut text = String::new();
    let mut feed = false;
    loop {
        match reader.read_event().map_err(|_| INVALID)? {
            Event::Start(tag) => {
                let name = tag.name().as_ref().to_owned();
                match name.as_str() {
                    "feed" => feed = true,
                    "entry" => entry = Some(Default::default()),
                    "id" | "title" | "published" | "name" | "arxiv:journal_ref"
                        if entry.is_some() =>
                    {
                        field = name;
                        text.clear();
                    }
                    _ => (),
                }
            }
            Event::Empty(tag) if entry.is_some() && tag.name().as_ref() == "link" => {
                let mut alternate = false;
                let mut href = String::new();
                for attribute in tag.attributes().flatten() {
                    match attribute.key.as_ref() {
                        "rel" => alternate = attribute.value.as_ref() == "alternate",
                        "href" => href = attribute.value.into_owned(),
                        _ => (),
                    }
                }
                if alternate && href.starts_with("https://arxiv.org/abs/") {
                    if let Some(e) = &mut entry {
                        e.5 = href;
                    }
                }
            }
            Event::Text(t) if !field.is_empty() => {
                text.push_str(&t.xml10_content());
            }
            Event::GeneralRef(reference) if !field.is_empty() => {
                let entity = format!("&{};", &*reference);
                let decoded = quick_xml::escape::unescape(&entity).map_err(|_| INVALID)?;
                text.push_str(&decoded);
            }
            Event::End(tag) => {
                let name = tag.name();
                if name.as_ref() == "entry" {
                    if let Some((id, title, published, names, venue, link)) = entry.take() {
                        let id = id.rsplit("/abs/").next().unwrap_or("").to_string();
                        if !id.is_empty() && id.len() <= 40 && works.len() < 50 {
                            works.push(Work {
                                id: format!("arXiv:{id}"),
                                title: clean(&title, 300),
                                authors: author_line(&names),
                                venue: clean(&venue, 160),
                                date: published.chars().take(10).collect(),
                                url: Some(link).filter(|l| !l.is_empty()),
                                doi: None,
                                cites: Vec::new(),
                                source: "arXiv",
                            });
                        }
                    }
                } else if !field.is_empty() && name.as_ref() == field {
                    if let Some(e) = &mut entry {
                        match field.as_str() {
                            "id" => e.0 = text.trim().to_string(),
                            "title" => e.1 = text.clone(),
                            "published" => e.2 = text.trim().to_string(),
                            "name" if e.3.len() < 20 => e.3.push(clean(&text, 80)),
                            "arxiv:journal_ref" => e.4 = text.clone(),
                            _ => (),
                        }
                    }
                    field.clear();
                }
            }
            Event::DocType(_) => return Err(INVALID.into()),
            Event::Eof => break,
            _ => (),
        }
    }
    if !feed {
        return Err(INVALID.into());
    }
    Ok(works)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_ask_for_newest_matches_of_every_word() {
        let url = search_url("Minimum-wage spillovers!", 25).unwrap();
        assert_eq!(url.host_str(), Some(HOST));
        assert!(url
            .as_str()
            .contains("search_query=all%3Aminimum-wage+AND+all%3Aspillovers"));
        assert!(url.as_str().contains("sortBy=submittedDate"));
        assert!(search_url("!!!", 25).is_none());
    }

    #[test]
    fn atom_entries_keep_title_authors_date_and_page() {
        let xml = r#"<?xml version="1.0"?><feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
<entry><id>http://arxiv.org/abs/2612.01234v1</id><published>2026-12-03T18:00:00Z</published>
<title>Wages &amp; borders:
  new evidence</title><summary>PRIVATE ABSTRACT</summary>
<author><name>Ada Lovelace</name></author><author><name>Bo Li</name></author>
<link href="https://arxiv.org/abs/2612.01234v1" rel="alternate" type="text/html"/>
<link title="pdf" href="https://arxiv.org/pdf/2612.01234v1" rel="related"/>
<arxiv:journal_ref>J. Lab. Econ. 2026</arxiv:journal_ref></entry></feed>"#;
        let works = entries(xml).unwrap();
        assert_eq!(works.len(), 1);
        assert_eq!(works[0].id, "arXiv:2612.01234v1");
        assert_eq!(works[0].title, "Wages & borders: new evidence");
        assert_eq!(works[0].authors, "Ada Lovelace and Bo Li");
        assert_eq!(works[0].date, "2026-12-03");
        assert_eq!(works[0].venue, "J. Lab. Econ. 2026");
        assert_eq!(
            works[0].url.as_deref(),
            Some("https://arxiv.org/abs/2612.01234v1")
        );
        assert!(!serde_json::to_string(&works).unwrap().contains("PRIVATE"));
        assert!(entries("<html><body>busy</body></html>").is_err());
    }

    #[test]
    fn atom_titles_read_entities_and_refuse_unknown_ones() {
        let feed = |title: &str| {
            format!(
                "<feed><entry><id>http://arxiv.org/abs/1</id><title>{title}</title></entry></feed>"
            )
        };
        let works = entries(&feed("Erd&#x151;s &lt;\r\n  &quot;größe&quot;")).unwrap();
        assert_eq!(works[0].title, "Erdős < \"größe\"");
        assert!(entries(&feed("&unknown;")).is_err());
    }
}
