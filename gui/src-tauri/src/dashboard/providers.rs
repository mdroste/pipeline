//! Read-only account discovery and Dashboard data. The provider, never a
//! pasted link, selects the host that receives an account's credential.
//! Task services and OpenAlex live in their own files.
mod scholar;
mod tasks;
use super::auth::{Grant, Provider};
use super::Credential;
use chrono::{DateTime, Duration, Utc};
use reqwest::Url;
use serde::Serialize;
use serde_json::Value;

pub(super) const INVALID: &str = "Invalid account response. Check access and try again.";

#[derive(Clone, Serialize)]
pub(crate) struct Resource {
    #[serde(skip)]
    pub(super) address: String,
    pub(super) name: String,
    pub(super) private: bool,
}

/// What a source holds that Dashboard shows.
#[derive(Default, Serialize)]
pub(super) struct Listed {
    rows: Vec<Value>,
    /// The service had more than Pipeline reads.
    more: bool,
}

pub(super) fn text(value: &Value, field: &str) -> Result<String, String> {
    value[field]
        .as_str()
        .filter(|s| !s.is_empty() && s.len() <= 1024)
        .map(str::to_owned)
        .ok_or_else(|| INVALID.into())
}

pub(super) async fn get(grant: &Grant, url: Url) -> Result<Value, String> {
    let host = match grant.provider {
        Provider::Github => "api.github.com",
        Provider::Google => "www.googleapis.com",
        Provider::Todoist => "api.todoist.com",
        Provider::Trello => "api.trello.com",
        Provider::OpenAlex => crate::scholarly::openalex::HOST,
    };
    if url.host_str() != Some(host) {
        return Err(INVALID.into());
    }
    let (url, credential) = match grant.provider {
        Provider::Trello => (
            url,
            Some(Credential::Trello {
                key: grant.key(),
                token: &grant.access,
            }),
        ),
        Provider::OpenAlex => (
            crate::scholarly::openalex::with_key(url, &grant.access),
            None,
        ),
        _ => (url, Some(Credential::Bearer(&grant.access))),
    };
    let body = super::request(url, credential, None).await?;
    serde_json::from_str(&body).map_err(|_| INVALID.into())
}

fn github_repo(row: &Value) -> Option<Resource> {
    if row["has_issues"] == false || row["archived"] == true {
        return None;
    }
    let name = text(row, "full_name").ok()?;
    let address = format!("https://github.com/{name}");
    super::target(&address)?;
    Some(Resource {
        address,
        name,
        private: row["private"] == true,
    })
}

pub(super) async fn discover(grant: &Grant, hint: &str) -> Result<(String, Vec<Resource>), String> {
    let mut resources = Vec::new();
    let mut account = None;
    match grant.provider {
        Provider::Todoist => return tasks::todoist_discover(grant).await,
        Provider::Trello => return tasks::trello_discover(grant).await,
        Provider::OpenAlex => return scholar::discover(grant, hint).await,
        Provider::Github => {
            let user = get(grant, Url::parse("https://api.github.com/user").unwrap()).await?;
            account = Some(format!("@{}", text(&user, "login")?));
            for page in 1..=5 {
                let url = Url::parse(&format!(
                    "https://api.github.com/user/repos?per_page=100&sort=updated&page={page}"
                ))
                .unwrap();
                let response = get(grant, url).await?;
                let rows = response.as_array().ok_or(INVALID)?;
                resources.extend(rows.iter().filter_map(github_repo));
                if rows.len() < 100 {
                    break;
                }
            }
            if resources.is_empty() {
                return Err("No repositories with issues found. Check the app installation or token’s repository access.".into());
            }
        }
        Provider::Google => {
            let mut next = String::new();
            for _ in 0..5 {
                let mut url =
                    Url::parse("https://www.googleapis.com/calendar/v3/users/me/calendarList")
                        .unwrap();
                url.query_pairs_mut()
                    .append_pair("minAccessRole", "reader")
                    .append_pair("maxResults", "100")
                    .append_pair("fields", "nextPageToken,items(id,summary,primary)");
                if !next.is_empty() {
                    url.query_pairs_mut().append_pair("pageToken", &next);
                }
                let response = get(grant, url).await?;
                for item in response["items"].as_array().ok_or(INVALID)? {
                    let address = text(item, "id")?;
                    if item["primary"] == true {
                        account = Some(address.clone());
                    }
                    resources.push(Resource {
                        name: text(item, "summary").unwrap_or_else(|_| address.clone()),
                        address,
                        private: false,
                    });
                }
                let Ok(token) = text(&response, "nextPageToken") else {
                    break;
                };
                next = token;
            }
            if resources.is_empty() {
                return Err("No readable calendars found.".into());
            }
        }
    }
    Ok((account.unwrap_or_else(|| "Google".into()), resources))
}

/// Past events are read only to find a series' previous meeting.
const LOOKBACK_DAYS: i64 = 90;
const MAX_EVENTS: usize = 500;

fn events_url(calendar: &str, busy: bool, now: DateTime<Utc>) -> Result<Url, String> {
    if calendar.is_empty() || matches!(calendar, "." | "..") {
        return Err(INVALID.into());
    }
    let mut url = Url::parse("https://www.googleapis.com/calendar/v3/calendars").unwrap();
    url.path_segments_mut()
        .map_err(|_| INVALID)?
        .push(calendar)
        .push("events");
    url.query_pairs_mut()
        .append_pair(
            "timeMin",
            &(now - Duration::days(LOOKBACK_DAYS)).to_rfc3339(),
        )
        .append_pair("timeMax", &(now + Duration::days(60)).to_rfc3339())
        .append_pair("singleEvents", "true")
        .append_pair("orderBy", "startTime")
        .append_pair("maxResults", "2500")
        .append_pair(
            "fields",
            if busy {
                "nextPageToken,items(id,recurringEventId,start,end,status)"
            } else {
                "nextPageToken,items(id,recurringEventId,start,end,status,summary)"
            },
        );
    Ok(url)
}

/// Whether an event is over. An all-day event names the day after its last.
fn ended(event: &Value, now: DateTime<Utc>) -> bool {
    let end = &event["end"];
    match (end["dateTime"].as_str(), end["date"].as_str()) {
        (Some(at), _) => DateTime::parse_from_rfc3339(at).is_ok_and(|at| at < now),
        (None, Some(day)) => {
            *day <= *now
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d")
                .to_string()
        }
        _ => false,
    }
}

/// The events that aren't over, in time order, each series' first with the
/// start of the meeting before it.
fn upcoming(events: &[Value], busy: bool, now: DateTime<Utc>) -> Vec<Value> {
    let mut previous = std::collections::HashMap::new();
    let mut rows = Vec::new();
    for event in events {
        let series = event["recurringEventId"].as_str();
        if ended(event, now) {
            if let Some(series) = series.filter(|_| event["status"] != "cancelled") {
                previous.insert(series, &event["start"]);
            }
            continue;
        }
        rows.push(serde_json::json!({
            "id": event["id"],
            "recurringEventId": event["recurringEventId"],
            "start": event["start"],
            "end": event["end"],
            "status": event["status"],
            "summary": if busy { Value::Null } else { event["summary"].clone() },
            "previous": series.and_then(|series| previous.remove(series)),
        }));
    }
    rows
}

async fn google_events(grant: &Grant, calendar: &str, busy: bool) -> Result<Listed, String> {
    let now = Utc::now();
    let mut events = Vec::new();
    let mut next = String::new();
    let mut more = true;
    for _ in 0..4 {
        let mut url = events_url(calendar, busy, now)?;
        if !next.is_empty() {
            url.query_pairs_mut().append_pair("pageToken", &next);
        }
        let mut response = get(grant, url).await?;
        match response.get_mut("items").map(Value::take) {
            Some(Value::Array(items)) => events.extend(items),
            _ => return Err(INVALID.into()),
        }
        let Ok(token) = text(&response, "nextPageToken") else {
            more = false;
            break;
        };
        next = token;
    }
    let mut rows = upcoming(&events, busy, now);
    more |= rows.len() > MAX_EVENTS;
    rows.truncate(MAX_EVENTS);
    Ok(Listed { rows, more })
}

const ISSUE_PAGES: usize = 4;

/// A repository's open issues, latest change first. GitHub lists pull requests
/// among them, so one page can hold few issues or none.
async fn github_issues(grant: Option<&Grant>, address: &str) -> Result<Listed, String> {
    let mut listed = Listed::default();
    for page in 1..=ISSUE_PAGES {
        let mut url = super::target(address).ok_or(INVALID)?;
        url.query_pairs_mut().append_pair("page", &page.to_string());
        let response = match grant {
            Some(grant) => get(grant, url).await?,
            None => serde_json::from_str(&super::request(url, None, None).await?)
                .map_err(|_| INVALID)?,
        };
        let items = response.as_array().ok_or(INVALID)?;
        listed.rows.extend(
            items
                .iter()
                .filter(|i| i.get("pull_request").is_none())
                .map(|i| {
                    serde_json::json!({
                        "title": i["title"],
                        "number": i["number"],
                        "html_url": i["html_url"]
                    })
                }),
        );
        if items.len() < super::ISSUE_PAGE {
            return Ok(listed);
        }
        if listed.rows.len() >= super::ISSUE_PAGE {
            break;
        }
    }
    listed.more = true;
    Ok(listed)
}

fn encoded(listed: &Listed) -> Result<String, String> {
    serde_json::to_string(listed).map_err(|_| INVALID.into())
}

/// The issues of a public repository someone pasted a link to.
pub(super) async fn public_issues(address: &str) -> Result<String, String> {
    encoded(&github_issues(None, address).await?)
}

pub(super) async fn feed(grant: &Grant, address: &str, busy: bool) -> Result<String, String> {
    encoded(&match grant.provider {
        Provider::Todoist => tasks::todoist_feed(grant, address).await?,
        Provider::Trello => tasks::trello_feed(grant, address).await?,
        Provider::OpenAlex => scholar::citations(grant, address).await?,
        Provider::Google => google_events(grant, address, busy).await?,
        Provider::Github => github_issues(Some(grant), address).await?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_calendar_fields_and_encode_ids() {
        let now = Utc::now();
        let url = events_url("group/a?other=1", true, now).unwrap();
        assert!(url.path().ends_with("/group%2Fa%3Fother=1/events"));
        assert!(!url.as_str().contains("summary"));
        assert!(events_url("a", false, now)
            .unwrap()
            .as_str()
            .contains("summary"));
    }

    #[test]
    fn the_next_meeting_names_the_last_one_of_its_series() {
        let at = |day: &str| serde_json::json!({"dateTime": format!("{day}T15:00:00Z")});
        let event = |id: &str, series: &str, day: &str| {
            serde_json::json!({"id":id,"recurringEventId":series,"start":at(day),"end":at(day),
                "status":"confirmed","summary":"Seminar"})
        };
        let now = DateTime::parse_from_rfc3339("2026-12-23T12:00:00Z")
            .unwrap()
            .to_utc();
        let mut called_off = event("c", "s1", "2026-12-16");
        called_off["status"] = "cancelled".into();
        let rows = upcoming(
            &[
                event("a", "s1", "2026-10-21"),
                event("b", "s1", "2026-11-18"),
                called_off,
                event("d", "s1", "2027-01-13"),
                event("e", "s1", "2027-02-10"),
                serde_json::json!({"id":"f","start":{"date":"2026-12-01"},"end":{"date":"2026-12-02"}}),
                serde_json::json!({"id":"g","start":{"date":"2027-01-01"},"end":{"date":"2027-01-02"}}),
            ],
            true,
            now,
        );
        let ids: Vec<_> = rows.iter().map(|row| row["id"].as_str().unwrap()).collect();
        assert_eq!(ids, ["d", "e", "g"]);
        assert_eq!(rows[0]["previous"], at("2026-11-18"));
        assert!(rows[1]["previous"].is_null() && rows[0]["summary"].is_null());
    }
    #[test]
    fn private_repo_choices_contain_no_credential_or_url() {
        let item = serde_json::json!({"full_name":"org/private","private":true,"token":"ignore"});
        let repo = github_repo(&item).unwrap();
        assert_eq!(
            serde_json::to_value(repo).unwrap(),
            serde_json::json!({"name":"org/private","private":true})
        );
    }
}
