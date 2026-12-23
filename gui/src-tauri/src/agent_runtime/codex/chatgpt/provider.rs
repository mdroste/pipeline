//! How Codex reaches OpenAI on the person's ChatGPT plan.
//!
//! Both runtimes use the model provider OpenAI documents for this sign-in. The
//! page shows the token in an environment variable, which the commands a model
//! runs would inherit and which only a restart can change. Codex's credential
//! command avoids both: it runs this program again with [`ARGUMENT`], reads the
//! token from its output, and does so again every few minutes or when a request
//! is refused.

use super::store::read_access;
use std::path::Path;
use std::time::{Duration, Instant};

/// The model provider every Pipeline thread uses. Codex won't reopen a thread
/// under a different one.
pub(crate) const PROVIDER: &str = "openai_chatgpt_plan";
/// The name each Codex process reports, matching the one people approved.
pub(crate) const CLIENT_NAME: &str = "pipeline";
pub(crate) const CLIENT_TITLE: &str = super::oauth::APP_NAME;

const ARGUMENT: &str = "--pipeline-chatgpt-token";
/// A token this close to expiry isn't worth handing out.
const USABLE: i64 = 30;
/// How long the command waits for a renewal that is under way.
const WAIT: Duration = Duration::from_secs(20);

/// Codex settings that select the provider, for the top of `config.toml`.
pub(crate) fn selection() -> String {
    format!("model_provider = \"{PROVIDER}\"\n")
}

/// The provider's own tables, for anywhere after the top-level settings.
pub(crate) fn tables(api: &str, program: &Path, access: &Path) -> Result<String, String> {
    let quoted = |path: &Path| {
        let text = path.to_str().ok_or("Pipeline's path is not valid UTF-8")?;
        // JSON string escaping is also valid for these TOML basic strings.
        serde_json::to_string(text).map_err(|error| error.to_string())
    };
    let api = serde_json::to_string(api).map_err(|error| error.to_string())?;
    let (program, access) = (quoted(program)?, quoted(access)?);
    Ok(format!(
        r#"
[model_providers.{PROVIDER}]
name = "ChatGPT plan"
base_url = {api}
wire_api = "responses"
requires_openai_auth = false
supports_websockets = false
request_max_retries = 2
stream_max_retries = 4
[model_providers.{PROVIDER}.auth]
command = {program}
args = ["{ARGUMENT}", {access}]
timeout_ms = 30000
refresh_interval_ms = 300000
"#
    ))
}

/// Whether Codex started this process to read the token.
pub(super) fn token_requested() -> bool {
    std::env::args_os()
        .nth(1)
        .is_some_and(|first| first == ARGUMENT)
}

/// The credential command. Prints the access token and nothing else. Every
/// program that starts Codex calls this first.
pub(crate) fn print_token_if_requested() -> bool {
    if !token_requested() {
        return false;
    }
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let token = args
        .get(1)
        .filter(|_| args.len() == 2)
        .and_then(|path| wait_for_token(Path::new(path), WAIT));
    let Some(token) = token else {
        // Codex shows this line in the error it reports.
        eprintln!("Sign in to ChatGPT again in Pipeline's settings");
        std::process::exit(3);
    };
    use std::io::Write;
    let mut output = std::io::stdout();
    if writeln!(output, "{token}")
        .and_then(|()| output.flush())
        .is_err()
    {
        std::process::exit(1);
    }
    true
}

/// The saved token once it is good for a request. A computer waking from sleep
/// finds an expired one, so give the app a moment to renew it. No file means
/// nobody is signed in, and waiting wouldn't help.
fn wait_for_token(path: &Path, wait: Duration) -> Option<String> {
    let started = Instant::now();
    loop {
        let access = read_access(path)?;
        if access.expires_at > chrono::Utc::now().timestamp() + USABLE {
            return Some(access.token);
        }
        if started.elapsed() >= wait {
            return None;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn save(path: &Path, token: &str, lasts: i64) {
        let expires_at = chrono::Utc::now().timestamp() + lasts;
        std::fs::write(
            path,
            serde_json::json!({"token":token,"expires_at":expires_at}).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn the_command_waits_for_a_renewal_but_not_for_a_sign_in() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("access.json");
        assert_eq!(wait_for_token(&path, WAIT), None, "answers at once");
        save(&path, "current", 600);
        assert_eq!(wait_for_token(&path, WAIT).as_deref(), Some("current"));

        save(&path, "expired", 5);
        assert_eq!(wait_for_token(&path, Duration::from_millis(1)), None);
        let writer = path.clone();
        let renewal = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            save(&writer, "renewed", 600);
        });
        assert_eq!(wait_for_token(&path, WAIT).as_deref(), Some("renewed"));
        renewal.join().unwrap();
    }

    #[test]
    fn the_settings_name_a_command_and_never_a_token() {
        let text = tables(
            "https://api.openai.com/v1",
            Path::new("/Applications/Pipe \"line\".app/pipeline"),
            Path::new("/home/a/access.json"),
        )
        .unwrap();
        assert!(text.contains(r#"command = "/Applications/Pipe \"line\".app/pipeline""#));
        assert!(text.contains(r#"args = ["--pipeline-chatgpt-token", "/home/a/access.json"]"#));
        for absent in ["env_key", "bearer", "ACCESS_TOKEN"] {
            assert!(!text.contains(absent), "{absent}");
        }
    }
}
