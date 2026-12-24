//! The models already on this computer: what LM Studio, Ollama and Hugging
//! Face tools have downloaded, and what Pipeline can do with each.
//!
//! Other apps' files are read, never changed. A running app is asked for its
//! list; a stopped one's folder is read instead ([`discover`]). Names and
//! routing belong to `connections/local_apps.rs`, and each runtime makes its
//! own calls. [`lm_studio`] loads a model there with the chosen context size.

pub mod advice;
pub mod apps;
pub mod discover;
pub mod gguf;
pub mod keep_awake;
pub mod lm_studio;
pub mod speed;

use crate::connections::local_apps::{same_server, LocalApp, Status};
use crate::connections::local_models::{installed, Facts};
use discover::Found;
use serde::Serialize;

/// One place models come from.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: &'static str,
    pub name: &'static str,
    pub state: State,
    /// Pipeline can open the app when asked.
    pub can_start: bool,
    pub models: Vec<Model>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    Running,
    Stopped,
    NeedsKey,
    /// Its models are here, but the app that runs them isn't.
    NotInstalled,
    /// A shared folder. Pipeline can't run its files without another app yet.
    Folder,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Model {
    /// The name to save when it is chosen. Empty while nothing can run it.
    pub id: String,
    pub name: String,
    pub parameters: Option<String>,
    pub bytes: Option<u64>,
    pub tools: Option<bool>,
    pub images: Option<bool>,
    /// Tokens it reads at once: now if it is loaded, otherwise at most.
    pub window: Option<u64>,
    pub longest: Option<u64>,
    /// Another computer its app sends the text to.
    pub elsewhere: Option<String>,
}

impl Model {
    fn new(id: String, name: String, facts: Facts) -> Self {
        Self {
            id,
            name,
            parameters: facts.parameters,
            bytes: facts.bytes,
            tools: facts.tools,
            images: facts.images,
            window: facts.window,
            longest: facts.longest,
            elsewhere: facts.elsewhere,
        }
    }
}

/// Every place with models, and every app that could have some. `server_url`
/// is the typed-in server, whose models are saved by their plain names, and
/// `key` the one saved for it.
pub async fn list(server_url: &str, key: &str) -> Vec<Source> {
    let folders = crate::run_scope::blocking(|| {
        let apps = LocalApp::ALL.map(discover::app);
        let shared = discover::hugging_face(&apps.concat());
        let installed = LocalApp::ALL.map(|app| (apps::installed(app), apps::can_start(app)));
        (apps, shared, installed)
    });
    let ((apps, shared, on_computer), (ollama, studio)) = tokio::join!(folders, async {
        tokio::join!(
            running(LocalApp::Ollama, server_url, key),
            running(LocalApp::LmStudio, server_url, key)
        )
    });
    let mut sources = Vec::new();
    let answers = [ollama, studio].into_iter().zip(apps).zip(on_computer);
    for (app, ((answer, found), (installed, can_start))) in LocalApp::ALL.into_iter().zip(answers) {
        sources.extend(source(app, server_url, answer, found, installed, can_start));
    }
    if !shared.is_empty() {
        sources.push(Source {
            id: "huggingface",
            name: "Hugging Face folder",
            state: State::Folder,
            can_start: false,
            models: shared
                .into_iter()
                .map(|found| Model::new(String::new(), found.name, found.facts))
                .collect(),
        });
    }
    sources
}

type Answer = (Status, Vec<(String, String, Facts)>);

async fn running(app: LocalApp, server_url: &str, key: &str) -> Answer {
    match app.status().await {
        Status::Running(address) => {
            let models = installed(app, &address, "").await;
            (Status::Running(address), models)
        }
        // The app is also the typed-in server, and its saved key opens it.
        Status::NeedsKey(address) if !key.is_empty() && same_server(&address, server_url) => {
            let models = installed(app, &address, key).await;
            let status = if models.is_empty() {
                Status::NeedsKey(address)
            } else {
                Status::Running(address)
            };
            (status, models)
        }
        status => (status, Vec::new()),
    }
}

fn source(
    app: LocalApp,
    server_url: &str,
    (status, listed): Answer,
    found: Vec<Found>,
    installed: bool,
    can_start: bool,
) -> Option<Source> {
    let (state, address) = match status {
        Status::Running(address) => (State::Running, address),
        Status::NeedsKey(address) => (State::NeedsKey, address),
        Status::Stopped if installed => (State::Stopped, app.usual_address()),
        Status::Stopped if found.is_empty() => return None,
        Status::Stopped => (State::NotInstalled, app.usual_address()),
    };
    let saved = |name: &str| {
        if same_server(&address, server_url) {
            name.to_owned()
        } else {
            app.qualified(name)
        }
    };
    let models = if state == State::Running {
        listed
            .into_iter()
            .map(|(name, shown, facts)| Model::new(saved(&name), shown, facts))
            .collect()
    } else {
        // Ollama's folder has the names its server uses. LM Studio's doesn't,
        // so its models can be chosen once it is running.
        let id = |name: &str| match app {
            LocalApp::Ollama => saved(name),
            LocalApp::LmStudio => String::new(),
        };
        found
            .into_iter()
            .map(|found| Model::new(id(&found.name), found.name, found.facts))
            .collect()
    };
    Some(Source {
        id: app.id(),
        name: app.label(),
        state,
        can_start: can_start && state == State::Stopped,
        models,
    })
}

#[tauri::command]
pub async fn local_models_list(server_url: String) -> Vec<Source> {
    let saved = crate::run_scope::blocking(crate::settings::load_persisted).await;
    let own = same_server(&saved.local_base_url, &server_url);
    let key = if own { saved.local_api_key.trim() } else { "" };
    list(&server_url, key).await
}

/// Opens Ollama, or LM Studio's server, because the researcher asked.
#[tauri::command]
pub async fn local_models_start(app: String) -> Result<(), String> {
    let app = LocalApp::from_id(&app).ok_or("Unknown app")?;
    apps::start(app).await
}

#[cfg(test)]
mod call_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::local_apps::tests::{serve_studio, ADDRESSES};
    use std::collections::HashMap;

    fn on_disk(name: &str) -> Vec<Found> {
        vec![Found {
            name: name.into(),
            facts: Facts {
                bytes: Some(7),
                ..Facts::default()
            },
            ..Found::default()
        }]
    }

    #[tokio::test]
    async fn a_running_app_lists_its_own_models() {
        let address = serve_studio();
        let apps = HashMap::from([(LocalApp::LmStudio, address.clone())]);
        let answer = ADDRESSES
            .scope(apps, running(LocalApp::LmStudio, "", ""))
            .await;
        let listed = |server: &str| {
            let answer = answer.clone();
            source(
                LocalApp::LmStudio,
                server,
                answer,
                on_disk("Gemma"),
                true,
                true,
            )
            .unwrap()
        };
        let studio = listed("http://localhost:11434/v1");
        assert_eq!((studio.state, studio.can_start), (State::Running, false));
        // The one that makes embeddings can't chat.
        assert_eq!(studio.models.len(), 1);
        let gemma = &studio.models[0];
        assert_eq!(gemma.id, "lmstudio::google/gemma-4-26b-a4b");
        assert_eq!(gemma.name, "Gemma 4 26B A4B");
        assert_eq!(
            (gemma.tools, gemma.bytes),
            (Some(true), Some(17_990_911_801))
        );
        // The typed-in server's models keep their plain names.
        assert_eq!(listed(&address).models[0].id, "google/gemma-4-26b-a4b");
    }

    #[tokio::test]
    async fn a_locked_app_opens_with_the_key_saved_for_it() {
        // Like LM Studio with authentication on, but for any key.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/v1", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            use std::io::{Read as _, Write as _};
            for mut stream in listener.incoming().map_while(Result::ok) {
                let mut asked = [0; 2048];
                let length = stream.read(&mut asked).unwrap_or(0);
                let asked = String::from_utf8_lossy(&asked[..length]).to_ascii_lowercase();
                let (status, body) = if asked.contains("authorization: bearer secret") {
                    (
                        "200 OK",
                        crate::connections::local_apps::tests::studio().to_string(),
                    )
                } else {
                    ("401 Unauthorized", "{}".to_owned())
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        let apps = HashMap::from([(LocalApp::LmStudio, address.clone())]);
        let ask = |url: String, key: &'static str| {
            let apps = apps.clone();
            async move {
                let asked = running(LocalApp::LmStudio, &url, key);
                ADDRESSES.scope(apps, asked).await
            }
        };
        let (status, models) = ask(address.clone(), "secret").await;
        assert_eq!(
            (status, models.len()),
            (Status::Running(address.clone()), 1)
        );
        // No key, or one that belongs to another server, which must not be sent.
        for (url, key) in [
            (address.clone(), ""),
            ("http://localhost:9/v1".into(), "secret"),
        ] {
            assert_eq!(
                ask(url, key).await,
                (Status::NeedsKey(address.clone()), vec![])
            );
        }
    }

    #[test]
    fn a_stopped_app_is_shown_from_its_folder() {
        let show = |app, found: Vec<Found>, installed, can_start| {
            let answer = (Status::Stopped, Vec::new());
            source(
                app,
                "http://localhost:9/v1",
                answer,
                found,
                installed,
                can_start,
            )
        };
        let ollama = show(LocalApp::Ollama, on_disk("qwen3.6:latest"), true, true).unwrap();
        assert_eq!((ollama.state, ollama.can_start), (State::Stopped, true));
        assert_eq!(ollama.models[0].id, "ollama::qwen3.6:latest");
        let studio = show(LocalApp::LmStudio, on_disk("Muse"), true, true).unwrap();
        assert_eq!(studio.models[0].id, "");
        // The app is gone but its models are still here.
        let left = show(LocalApp::LmStudio, on_disk("Muse"), false, false).unwrap();
        assert_eq!(left.state, State::NotInstalled);
        // An app without models yet is offered; one that isn't here is not.
        assert!(show(LocalApp::Ollama, Vec::new(), true, true).is_some());
        assert!(show(LocalApp::Ollama, Vec::new(), false, false).is_none());
    }
}
