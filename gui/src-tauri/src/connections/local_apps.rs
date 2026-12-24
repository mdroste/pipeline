//! The model apps Pipeline finds on this computer by itself, beside the server
//! the researcher typed in.
//!
//! A model one of them runs is saved as `ollama::name` or `lmstudio::name`. A
//! name without a prefix belongs to the typed-in server, as it always has, so
//! saved settings and workflows keep their meaning. [`route`] turns a saved
//! name into the settings that reach it, for Reviews and Conversations alike.
//! The key saved for the typed-in server goes to that server only.
//!
//! LM Studio is used only through what it publishes: its REST API and the
//! `lms` command.

use super::local_server::{root, Server};
use crate::local_models::engine;
use crate::settings::Settings;
use serde_json::Value;
use std::borrow::Cow;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LocalApp {
    Ollama,
    LmStudio,
    /// Pipeline's own engine, which runs a model file without another app.
    Pipeline,
}

/// Whether an app's server can be used now, with its `/v1` address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    Running(String),
    /// It answers, but asks for a key Pipeline hasn't been given.
    NeedsKey(String),
    Stopped,
}

impl LocalApp {
    /// The other apps, which have a server and a folder of their own.
    pub const ALL: [Self; 2] = [Self::Ollama, Self::LmStudio];

    pub fn id(self) -> &'static str {
        match self {
            Self::Ollama => "ollama",
            Self::LmStudio => "lmstudio",
            Self::Pipeline => "pipeline",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Ollama => "Ollama",
            Self::LmStudio => "LM Studio",
            Self::Pipeline => "Pipeline",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        let mut all = Self::ALL.into_iter().chain([Self::Pipeline]);
        all.find(|app| app.id() == id)
    }

    /// The name to save for a model of this app.
    pub fn qualified(self, name: &str) -> String {
        format!("{}::{name}", self.id())
    }

    /// Where the app's server is when nobody moved it.
    pub fn usual_address(self) -> String {
        match self {
            Self::Ollama => ollama_address(std::env::var("OLLAMA_HOST").ok().as_deref()),
            Self::LmStudio => "http://127.0.0.1:1234/v1".into(),
            Self::Pipeline => engine::ADDRESS.into(),
        }
    }

    #[cfg(not(test))]
    pub async fn status(self) -> Status {
        if self == Self::Pipeline {
            return engine_status();
        }
        let found = self.at(&self.usual_address()).await;
        if found != Status::Stopped || self != Self::LmStudio {
            return found;
        }
        // Bionic, LM Studio's other app, has the same models and server.
        const BIONIC: u16 = 1235;
        let here = |port: u16| format!("http://127.0.0.1:{port}/v1");
        let found = self.at(&here(BIONIC)).await;
        if found != Status::Stopped {
            return found;
        }
        // Either port can be changed, and their own command knows the new one.
        let port = tokio::task::spawn_blocking(crate::local_models::apps::lm_studio_port);
        match port.await.ok().flatten() {
            Some(port) => self.at(&here(port)).await,
            None => found,
        }
    }

    /// Tests never look for the apps of the computer they run on.
    #[cfg(test)]
    pub async fn status(self) -> Status {
        if self == Self::Pipeline {
            return engine_status();
        }
        match tests::ADDRESSES.try_with(|all| all.get(&self).cloned()) {
            Ok(Some(address)) => self.at(&address).await,
            _ => Status::Stopped,
        }
    }

    /// Whether this app, and not some other program, answers at an address.
    async fn at(self, base: &str) -> Status {
        let path = match self {
            Self::Ollama => "/api/version",
            Self::LmStudio => "/api/v1/models",
            Self::Pipeline => return Status::Stopped,
        };
        match Server::at(base, "").status(path).await {
            Some((200, Some(answer))) if self.recognizes(&answer) => Status::Running(base.into()),
            Some((401 | 403, _)) if self == Self::LmStudio => Status::NeedsKey(base.into()),
            _ => Status::Stopped,
        }
    }

    fn recognizes(self, answer: &Value) -> bool {
        match self {
            Self::Ollama => answer["version"].is_string(),
            Self::LmStudio => answer["models"].is_array(),
            Self::Pipeline => false,
        }
    }
}

/// Pipeline's engine counts as running once it is set up: it loads a model
/// just before the first request.
fn engine_status() -> Status {
    if engine::install::installed().is_some() {
        Status::Running(engine::ADDRESS.into())
    } else {
        Status::Stopped
    }
}

/// The app a saved name belongs to, and the name that app knows.
pub fn split(model: &str) -> (Option<LocalApp>, &str) {
    match model.split_once("::") {
        Some((id, name)) if !name.is_empty() => match LocalApp::from_id(id) {
            Some(app) => (Some(app), name),
            None => (None, model),
        },
        _ => (None, model),
    }
}

/// A saved name as a person would say it.
pub fn display(model: &str) -> String {
    match split(model) {
        (Some(app), name) => format!("{name} ({})", app.label()),
        (None, name) => name.to_owned(),
    }
}

/// The settings that reach `model`, and the name its server knows. An app that
/// isn't running is an error that says so, never a request sent elsewhere.
pub async fn route<'s, 'm>(
    settings: &'s Settings,
    model: &'m str,
) -> Result<(Cow<'s, Settings>, &'m str), String> {
    let (Some(app), name) = split(model) else {
        return Ok((Cow::Borrowed(settings), model));
    };
    let typed_in = &settings.local_base_url;
    match app.status().await {
        Status::Running(address) | Status::NeedsKey(address)
            if same_server(&address, typed_in) =>
        {
            Ok((Cow::Borrowed(settings), name))
        }
        Status::Running(address) => {
            let mut own = settings.clone();
            own.local_base_url = address;
            own.local_api_key.clear();
            Ok((Cow::Owned(own), name))
        }
        Status::NeedsKey(address) => Err(format!(
            "{} asks for a key. In Settings → Models, enter {address} as the Server URL and add the key.",
            app.label()
        )),
        Status::Stopped if app == LocalApp::Pipeline => Err(
            "Pipeline’s engine isn’t set up. Set it up in Settings → Models, then try again.".into(),
        ),
        Status::Stopped => Err(format!(
            "{} isn’t running. Start it in Settings → Models, then try again.",
            app.label()
        )),
    }
}

/// The name a model's measured speed is kept under: its saved name, with the
/// typed-in server's address when it belongs to that one.
pub fn measured_as(settings: &Settings, model: &str) -> String {
    match split(model) {
        (Some(_), _) => model.to_owned(),
        (None, name) => {
            let name = name.strip_suffix(":latest").unwrap_or(name);
            format!("{}::{name}", root(&settings.local_base_url))
        }
    }
}

/// Where requests for `model` go, to show in a record. Contacts no server for
/// a model of the typed-in one.
pub async fn endpoint(settings: &Settings, model: &str) -> String {
    match route(settings, model).await {
        Ok((settings, _)) => settings.local_base_url.clone(),
        Err(_) => split(model).0.map_or("", LocalApp::label).to_owned(),
    }
}

/// Whether two addresses reach one server. `localhost`, `127.0.0.1` and `::1`
/// are this computer.
pub fn same_server(one: &str, other: &str) -> bool {
    fn parts(address: &str) -> Option<(String, String, u16, String)> {
        let url = reqwest::Url::parse(root(address)).ok()?;
        let host = url.host_str()?.trim_matches(['[', ']']);
        let here = host.eq_ignore_ascii_case("localhost")
            || host
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        Some((
            url.scheme().to_owned(),
            if here {
                String::new()
            } else {
                host.to_ascii_lowercase()
            },
            url.port_or_known_default()?,
            url.path().trim_end_matches('/').to_owned(),
        ))
    }
    matches!((parts(one), parts(other)), (Some(one), Some(other)) if one == other)
}

/// Ollama's address, which `OLLAMA_HOST` can change. Another computer's isn't
/// an app on this one, so it leaves the usual address.
fn ollama_address(host: Option<&str>) -> String {
    const USUAL: &str = "http://127.0.0.1:11434/v1";
    let Some(host) = host.map(str::trim).filter(|host| !host.is_empty()) else {
        return USUAL.into();
    };
    let (scheme, rest) = host.split_once("://").unwrap_or(("", host));
    let usual_port = match scheme {
        "http" => 80,
        "https" => return USUAL.into(),
        _ => 11434,
    };
    let rest = rest.split('/').next().unwrap_or_default();
    // Not a URL yet: `:11500`, `0.0.0.0`, `[::1]:11500` and `localhost` all count.
    let (name, port) = match rest.rsplit_once(':') {
        Some((name, port)) if !name.contains(':') || name.ends_with(']') => {
            (name, port.parse().unwrap_or(usual_port))
        }
        _ => (rest, usual_port),
    };
    let name = name.trim_matches(['[', ']']);
    let here = name.is_empty()
        || name.eq_ignore_ascii_case("localhost")
        || name
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback() || ip.is_unspecified());
    let v6_only = name == "::1";
    match (here, v6_only) {
        (false, _) => USUAL.into(),
        (true, true) => format!("http://[::1]:{port}/v1"),
        (true, false) => format!("http://127.0.0.1:{port}/v1"),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::super::local_server::tests::serve;
    use super::*;
    use serde_json::json;
    use std::collections::HashMap;

    tokio::task_local! {
        /// Where a test's stand-in apps answer.
        pub(crate) static ADDRESSES: HashMap<LocalApp, String>;
    }

    /// A stand-in LM Studio with one chat model and one that can't chat.
    pub(crate) fn studio() -> Value {
        json!({"models":[
            {"type":"llm","publisher":"google","key":"google/gemma-4-26b-a4b","display_name":"Gemma 4 26B A4B",
             "params_string":"26B-A4B","size_bytes":17990911801u64,"max_context_length":262144,"loaded_instances":[],
             "capabilities":{"vision":true,"trained_for_tool_use":true}},
            {"type":"embedding","key":"nomic-embed","display_name":"Nomic Embed","size_bytes":84106624u64,"loaded_instances":[]}
        ]})
    }

    pub(crate) fn serve_studio() -> String {
        serve(|path, _| match path {
            "/api/v1/models" => (200, "application/json", studio().to_string()),
            _ => (
                200,
                "application/json",
                json!({"error":"Unexpected endpoint"}).to_string(),
            ),
        })
        .0
    }

    #[test]
    fn a_saved_name_says_which_app_runs_it() {
        assert_eq!(
            split("lmstudio::google/gemma-4"),
            (Some(LocalApp::LmStudio), "google/gemma-4")
        );
        for plain in ["qwen3.6:latest", "ollama/qwen", "other::name", "ollama::"] {
            assert_eq!(split(plain), (None, plain));
        }
        assert_eq!(display("ollama::qwen3.6:latest"), "qwen3.6:latest (Ollama)");
        assert_eq!(display("qwen3.6"), "qwen3.6");
        assert_eq!(LocalApp::Ollama.qualified("m"), "ollama::m");
    }

    #[test]
    fn one_server_is_known_by_all_its_names() {
        assert!(same_server(
            "http://localhost:11434/v1/",
            "http://127.0.0.1:11434"
        ));
        assert!(same_server(
            "http://[::1]:1234/v1",
            "http://LOCALHOST:1234/v1"
        ));
        assert!(!same_server(
            "http://localhost:1234/v1",
            "http://localhost:11434/v1"
        ));
        assert!(!same_server(
            "https://lab.example/v1",
            "https://other.example/v1"
        ));
        assert!(!same_server("not a url", "not a url"));
    }

    #[test]
    fn ollama_moves_only_within_this_computer() {
        let usual = "http://127.0.0.1:11434/v1";
        for (host, address) in [
            (None, usual),
            (Some(" "), usual),
            (Some("0.0.0.0"), usual),
            (Some("lab.example:9000"), usual),
            (Some("https://127.0.0.1"), usual),
            (Some(":11500"), "http://127.0.0.1:11500/v1"),
            (Some("localhost:11500"), "http://127.0.0.1:11500/v1"),
            (Some("http://127.0.0.1"), "http://127.0.0.1:80/v1"),
            (Some("[::1]:11500"), "http://[::1]:11500/v1"),
            (Some("::1"), "http://[::1]:11434/v1"),
        ] {
            assert_eq!(ollama_address(host), address, "{host:?}");
        }
    }

    fn typed_in(url: &str) -> Settings {
        Settings {
            local_base_url: url.into(),
            local_api_key: "secret".into(),
            ..Default::default()
        }
    }

    #[tokio::test]
    async fn an_app_gets_its_own_address_and_never_another_servers_key() {
        let studio = serve_studio();
        let apps = HashMap::from([(LocalApp::LmStudio, studio.clone())]);
        ADDRESSES
            .scope(apps, async {
                let settings = typed_in("https://lab.example/v1");
                let (own, name) = route(&settings, "lmstudio::google/gemma-4-26b-a4b")
                    .await
                    .unwrap();
                assert_eq!(name, "google/gemma-4-26b-a4b");
                assert_eq!(own.local_base_url, studio);
                assert_eq!(own.local_api_key, "");
                // A plain name still means the typed-in server, key and all.
                let (own, name) = route(&settings, "gemma").await.unwrap();
                assert_eq!((name, own.local_api_key.as_str()), ("gemma", "secret"));
                assert_eq!(own.local_base_url, "https://lab.example/v1");
                // Typed in or found, it is one server, so its key applies.
                let same = studio.replace("127.0.0.1", "localhost");
                let settings = typed_in(&same);
                let (own, _) = route(&settings, "lmstudio::m").await.unwrap();
                assert_eq!(own.local_api_key, "secret");
                let stopped = route(&settings, "ollama::qwen3.6").await.unwrap_err();
                assert!(stopped.starts_with("Ollama isn’t running."), "{stopped}");
                assert_eq!(endpoint(&settings, "ollama::qwen3.6").await, "Ollama");
            })
            .await;
    }

    #[tokio::test]
    async fn a_locked_lm_studio_asks_for_its_key_and_another_program_is_not_it() {
        let (locked, _) = serve(|_, _| (401, "application/json", "{}".into()));
        let (other, _) = serve(|_, _| (200, "application/json", "{\"data\":[]}".into()));
        for (address, says) in [(locked, "asks for a key"), (other, "isn’t running")] {
            let apps = HashMap::from([(LocalApp::LmStudio, address)]);
            let said = ADDRESSES
                .scope(apps, async {
                    let settings = typed_in("http://localhost:11434/v1");
                    route(&settings, "lmstudio::m").await.unwrap_err()
                })
                .await;
            assert!(said.contains(says), "{said}");
        }
    }
}
