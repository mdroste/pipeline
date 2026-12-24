//! Opt-in, read-only Dashboard sources. Calendar links can include a secret.
//! Only the connections store handles saved links. Never forward a link to a
//! redirect or include one in an error or a list response.
pub(crate) mod auth;
pub(crate) mod connections;
pub(crate) mod papers;
mod providers;
#[cfg(test)]
mod sign_in_tests;
use reqwest::Url;
use std::time::Duration;

const LIMIT: usize = 5 * 1024 * 1024;
/// Issues and pull requests on one page of a GitHub list.
const ISSUE_PAGE: usize = 50;

fn target(address: &str) -> Option<Url> {
    if address.len() > 4096 {
        return None;
    }
    let url = Url::parse(address).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return None;
    }
    let path = url.path();
    match url.host_str()? {
        "calendar.google.com" | "www.google.com"
            if path.starts_with("/calendar/ical/") && path.ends_with(".ics") =>
        {
            Some(url)
        }
        "trello.com" if path.starts_with("/calendar/") && path.ends_with(".ics") => Some(url),
        "github.com" if url.query().is_none() => {
            let mut parts = path.trim_matches('/').split('/');
            let owner = parts.next()?;
            let repo = parts.next()?;
            if parts.next().is_some()
                || [owner, repo].iter().any(|s| {
                    s.is_empty()
                        || !s
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
                })
            {
                return None;
            }
            Url::parse(&format!("https://api.github.com/repos/{owner}/{repo}/issues?state=open&sort=updated&per_page={ISSUE_PAGE}")).ok()
        }
        _ => None,
    }
}

/// The identity in the research data folder, which moves and is copied with it.
/// What the Dashboard keeps on this computer is saved under it.
fn library() -> Result<String, String> {
    crate::workbench::store::Store::open_default()
        .and_then(|store| crate::workbench::release::instance_id(&store))
        .map_err(|error| error.message)
}
#[tauri::command]
pub async fn dashboard_library() -> Result<String, String> {
    tokio::task::spawn_blocking(library)
        .await
        .map_err(|error| error.to_string())?
}
#[tauri::command]
pub async fn dashboard_feed(id: String) -> Result<String, String> {
    let source = connections::resolve(&id)?;
    if source.grant.is_some() {
        let grant = connections::authorized(&id).await?;
        if source.grant.as_ref().map(|g| &g.id) != Some(&grant.id) {
            return Err("Connection changed. Refresh again.".into());
        }
        return providers::feed(&grant, &source.address, source.busy()).await;
    }
    let url = target(&source.address).ok_or("Invalid source link.")?;
    if url.host_str() == Some("api.github.com") {
        return providers::public_issues(&source.address).await;
    }
    request(url, None, None).await
}

/// How a request proves the account: a bearer token, or Trello's key and
/// token in its OAuth header. Each goes only to its provider's own host.
#[derive(Clone, Copy)]
pub(super) enum Credential<'a> {
    Bearer(&'a str),
    Trello { key: &'a str, token: &'a str },
}
impl Credential<'_> {
    fn host_allowed(&self, host: &str) -> bool {
        match self {
            Credential::Bearer(_) => {
                matches!(
                    host,
                    "api.github.com" | "www.googleapis.com" | "api.todoist.com"
                )
            }
            Credential::Trello { .. } => host == "api.trello.com",
        }
    }
}

// Use a fixed provider origin for every credential-bearing request. All
// callers, including OAuth exchanges, use pinned DNS and bounded responses.
async fn request(
    url: Url,
    credential: Option<Credential<'_>>,
    form: Option<&[(&str, &str)]>,
) -> Result<String, String> {
    #[cfg(test)]
    {
        let bearer = credential.map(|c| match c {
            Credential::Bearer(token) | Credential::Trello { token, .. } => token,
        });
        if let Ok(body) = sign_in_tests::SERVICE.try_with(|service| service(&url, bearer, form)) {
            return Ok(body.to_string());
        }
    }
    tokio::time::timeout(Duration::from_secs(25), download(url, credential, form))
        .await
        .map_err(|_| "The service did not respond in time.")?
}

async fn download(
    url: Url,
    credential: Option<Credential<'_>>,
    form: Option<&[(&str, &str)]>,
) -> Result<String, String> {
    let host = url.host_str().ok_or("Missing source host.")?;
    if url.scheme() != "https"
        || credential.is_some_and(|c| !c.host_allowed(host))
        || (form.is_some() && !matches!(host, "github.com" | "oauth2.googleapis.com"))
    {
        return Err("Unsupported provider.".into());
    }
    let addresses = tokio::net::lookup_host((host, 443))
        .await
        .map_err(|_| "Could not find this source.")?
        .collect::<Vec<_>>();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|a| !crate::public_web::public_ip(a.ip()))
    {
        return Err("The source address is unavailable.".into());
    }
    let client = crate::http_client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .resolve_to_addrs(host, &addresses)
        .user_agent("Pipeline-Dashboard")
        .build()
        .map_err(|_| "Could not open a connection.")?;
    let mut req = if let Some(fields) = form {
        let mut body = Url::parse("https://localhost/").map_err(|_| "Invalid request.")?;
        body.query_pairs_mut().extend_pairs(fields.iter().copied());
        client
            .post(url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .header("Accept", "application/json")
            .body(body.query().unwrap_or_default().to_owned())
    } else {
        client.get(url)
    };
    match credential {
        Some(Credential::Bearer(key)) => req = req.bearer_auth(key),
        Some(Credential::Trello { key, token }) => {
            req = req.header(
                "Authorization",
                format!("OAuth oauth_consumer_key=\"{key}\", oauth_token=\"{token}\""),
            );
        }
        None => (),
    }
    let mut response = req
        .send()
        .await
        .map_err(|_| "Could not reach this source.")?;
    if credential.is_some() && matches!(response.status().as_u16(), 401 | 403 | 404) {
        return Err(
            "Access denied or unavailable. Check permissions or reconnect in Manage.".into(),
        );
    }
    if form.is_some() && !response.status().is_success() {
        return Err("Authorization failed. Check your app credentials or sign in again.".into());
    }
    if !response.status().is_success() {
        return Err(format!(
            "The source returned HTTP {}. Check the link and access.",
            response.status().as_u16()
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Download interrupted.")?
    {
        if bytes.len() + chunk.len() > LIMIT {
            return Err("This source exceeds 5 MB.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).map_err(|_| "The source is not UTF-8 text.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_supported_sources_are_reachable() {
        for address in [
            "https://calendar.google.com/calendar/ical/a/private-token/basic.ics",
            "https://trello.com/calendar/board/key.ics",
            "https://github.com/some-lab/project",
        ] {
            assert!(target(address).is_some());
        }
        for address in [
            "http://trello.com/calendar/b.ics",
            "https://trello.com.other.test/calendar/a.ics",
            "https://trello.com:8080/calendar/b.ics",
            "https://user@calendar.google.com/calendar/ical/a.ics",
            "https://github.com/user/repo/extra",
            "https://github.com/org/name?token=abc",
            "https://www.google.com/search?q=a.ics",
        ] {
            assert!(target(address).is_none());
        }
    }
}
