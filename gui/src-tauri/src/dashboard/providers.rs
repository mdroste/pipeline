//! Read-only account discovery and Dashboard data. The provider, never a
//! pasted link, selects the host that receives an account's credential.
//! Task services and OpenAlex live in their own files.
mod scholar;
mod tasks;
use super::auth::{Grant, Provider};
use super::Credential;
use chrono::{Duration, Utc};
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

fn events_url(calendar: &str, busy: bool) -> Result<Url, String> {
    if calendar.is_empty() || matches!(calendar, "." | "..") {
        return Err(INVALID.into());
    }
    let mut url = Url::parse("https://www.googleapis.com/calendar/v3/calendars").unwrap();
    url.path_segments_mut()
        .map_err(|_| INVALID)?
        .push(calendar)
        .push("events");
    let now = Utc::now();
    url.query_pairs_mut()
        .append_pair("timeMin", &now.to_rfc3339())
        .append_pair("timeMax", &(now + Duration::days(60)).to_rfc3339())
        .append_pair("singleEvents", "true")
        .append_pair("orderBy", "startTime")
        .append_pair("maxResults", "500")
        .append_pair(
            "fields",
            if busy {
                "items(id,recurringEventId,start,end,status)"
            } else {
                "items(id,recurringEventId,start,end,status,summary)"
            },
        );
    Ok(url)
}

pub(super) async fn feed(grant: &Grant, address: &str, busy: bool) -> Result<String, String> {
    let rows: Vec<Value> = match grant.provider {
        Provider::Todoist => tasks::todoist_feed(grant, address).await?,
        Provider::Trello => tasks::trello_feed(grant, address).await?,
        Provider::OpenAlex => scholar::citations(grant, address).await?,
        Provider::Google => {
            let response = get(grant, events_url(address, busy)?).await?;
            let events = response["items"].as_array().ok_or(INVALID)?;
            events
                .iter()
                .take(500)
                .map(|row| {
                    serde_json::json!({
                        "id": row["id"],
                        "recurringEventId": row["recurringEventId"],
                        "start": row["start"],
                        "end": row["end"],
                        "status": row["status"],
                        "summary": if busy {Value::Null} else {row["summary"].clone()}
                    })
                })
                .collect()
        }
        Provider::Github => {
            let url = super::target(address).ok_or(INVALID)?;
            let response = get(grant, url).await?;
            let issues = response.as_array().ok_or(INVALID)?;
            issues
                .iter()
                .filter(|i| i.get("pull_request").is_none())
                .map(|i| {
                    serde_json::json!({
                        "title": i["title"],
                        "number": i["number"],
                        "html_url": i["html_url"]
                    })
                })
                .collect()
        }
    };
    serde_json::to_string(&rows).map_err(|_| INVALID.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_calendar_fields_and_encode_ids() {
        let url = events_url("group/a?other=1", true).unwrap();
        assert!(url.path().ends_with("/group%2Fa%3Fother=1/events"));
        assert!(!url.as_str().contains("summary"));
        assert!(events_url("a", false).unwrap().as_str().contains("summary"));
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
