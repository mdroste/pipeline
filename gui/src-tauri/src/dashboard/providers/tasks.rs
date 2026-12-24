//! Todoist tasks and Trello cards: open items the researcher assigned to
//! a project. Read only; each row carries a title, a due date, the list it
//! sits in, and a link back to the service, never a token.
use super::{get, text, Listed, Resource, INVALID};
use crate::dashboard::auth::Grant;
use reqwest::Url;
use serde_json::{json, Value};

/// An ID the services issue: letters, digits, hyphens and underscores.
fn service_id(value: &str) -> Option<&str> {
    (!value.is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b)))
    .then_some(value)
}
fn row(id: &Value, title: &Value, due: Option<&str>, url: String, list: &str) -> Option<Value> {
    let title: String = title
        .as_str()?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some(json!({
        "id": id.as_str().map(str::to_owned).or_else(|| id.as_u64().map(|n| n.to_string()))?,
        "title": title.chars().take(300).collect::<String>(),
        "due": due.map(|d| d.chars().take(32).collect::<String>()),
        "url": url,
        "list": list.chars().take(120).collect::<String>(),
    }))
}

/// Open items read from one source. Services order them their own way, so a
/// short list could leave out something due today.
const MAX_ITEMS: usize = 1000;
const TODOIST_PAGE: usize = 200;
const TODOIST: &str = "https://api.todoist.com/api/v1";

pub(super) async fn todoist_discover(grant: &Grant) -> Result<(String, Vec<Resource>), String> {
    let page = get(
        grant,
        Url::parse(&format!("{TODOIST}/projects?limit=200")).unwrap(),
    )
    .await?;
    let mut resources = vec![Resource {
        address: "all".into(),
        name: "All tasks".into(),
        private: false,
    }];
    for project in page["results"].as_array().ok_or(INVALID)? {
        let id = text(project, "id")?;
        if service_id(&id).is_some() {
            resources.push(Resource {
                address: id,
                name: text(project, "name").unwrap_or_else(|_| "Project".into()),
                private: false,
            });
        }
    }
    Ok(("Todoist".into(), resources))
}

pub(super) async fn todoist_feed(grant: &Grant, address: &str) -> Result<Listed, String> {
    let mut listed = Listed::default();
    let mut cursor = String::new();
    for _ in 0..MAX_ITEMS / TODOIST_PAGE {
        let mut url = Url::parse(&format!("{TODOIST}/tasks")).unwrap();
        url.query_pairs_mut()
            .append_pair("limit", &TODOIST_PAGE.to_string());
        if address != "all" {
            url.query_pairs_mut()
                .append_pair("project_id", service_id(address).ok_or(INVALID)?);
        }
        if !cursor.is_empty() {
            url.query_pairs_mut().append_pair("cursor", &cursor);
        }
        let page = get(grant, url).await?;
        listed.rows.extend(
            page["results"]
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .filter(|task| task["checked"] != true)
                .filter_map(todoist_row),
        );
        let Ok(next) = text(&page, "next_cursor") else {
            return Ok(listed);
        };
        cursor = next;
    }
    listed.more = true;
    Ok(listed)
}

fn todoist_row(task: &Value) -> Option<Value> {
    let id = task["id"].as_str().and_then(service_id)?;
    let due = task["due"]["datetime"]
        .as_str()
        .or(task["due"]["date"].as_str());
    row(
        &task["id"],
        &task["content"],
        due,
        format!("https://app.todoist.com/app/task/{id}"),
        "",
    )
}

const TRELLO: &str = "https://api.trello.com/1";

pub(super) async fn trello_discover(grant: &Grant) -> Result<(String, Vec<Resource>), String> {
    let me = get(
        grant,
        Url::parse(&format!("{TRELLO}/members/me?fields=username")).unwrap(),
    )
    .await?;
    let boards = get(
        grant,
        Url::parse(&format!(
            "{TRELLO}/members/me/boards?filter=open&fields=name,prefs"
        ))
        .unwrap(),
    )
    .await?;
    let resources: Vec<Resource> = boards
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter_map(|board| {
            let id = text(board, "id").ok()?;
            service_id(&id)?;
            Some(Resource {
                name: text(board, "name").unwrap_or_else(|_| "Board".into()),
                private: board["prefs"]["permissionLevel"] != "public",
                address: id,
            })
        })
        .take(200)
        .collect();
    if resources.is_empty() {
        return Err("No open Trello boards found for this token.".into());
    }
    Ok((format!("@{}", text(&me, "username")?), resources))
}

pub(super) async fn trello_feed(grant: &Grant, address: &str) -> Result<Listed, String> {
    let board = service_id(address).ok_or(INVALID)?;
    let lists = get(
        grant,
        Url::parse(&format!("{TRELLO}/boards/{board}/lists?fields=name")).unwrap(),
    )
    .await?;
    let names: std::collections::HashMap<&str, &str> = lists
        .as_array()
        .ok_or(INVALID)?
        .iter()
        .filter_map(|l| Some((l["id"].as_str()?, l["name"].as_str()?)))
        .collect();
    let cards = get(
        grant,
        Url::parse(&format!(
            "{TRELLO}/boards/{board}/cards/open?fields=name,due,dueComplete,idList,shortUrl"
        ))
        .unwrap(),
    )
    .await?;
    let cards = cards.as_array().ok_or(INVALID)?;
    let mut rows: Vec<Value> = cards
        .iter()
        .filter(|card| card["dueComplete"] != true)
        .filter_map(|card| {
            let link = card["shortUrl"]
                .as_str()
                .filter(|u| u.starts_with("https://trello.com/c/"))?;
            let list = card["idList"]
                .as_str()
                .and_then(|id| names.get(id))
                .copied()
                .unwrap_or("");
            row(
                &card["id"],
                &card["name"],
                card["due"].as_str(),
                link.into(),
                list,
            )
        })
        .collect();
    // Trello itself stops at this many cards.
    let more = cards.len() >= MAX_ITEMS;
    rows.sort_by_key(|row| (row["due"].is_null(), row["due"].as_str().map(str::to_owned)));
    rows.truncate(MAX_ITEMS);
    Ok(Listed { rows, more })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_title_due_list_and_link_only() {
        let made = row(
            &json!("123"),
            &json!("  Email   the editor "),
            Some("2026-12-21"),
            "https://app.todoist.com/app/task/123".into(),
            "Revisions",
        )
        .unwrap();
        assert_eq!(
            made,
            json!({"id":"123","title":"Email the editor","due":"2026-12-21","url":"https://app.todoist.com/app/task/123","list":"Revisions"})
        );
        assert!(service_id("6542a1b2c3d4e5f6a7b8c9d0").is_some());
        assert!(service_id("../boards").is_none());
    }
}
