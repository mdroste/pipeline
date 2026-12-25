//! The local models to choose from: the typed-in server's own, then those of
//! the other apps on this computer.
//!
//! Only model lists use this. A call resolves its model with the one server
//! that runs it (`resolution::resolve`), so an app that is closed or slow never
//! holds up work on another.

use super::types::ModelCatalog;
use crate::connections::models::ModelCatalogEntry;
use crate::connections::ConnectionId;
use crate::local_models::app_routes::{same_server, split, LocalApp, Status};
use crate::local_models::facts;
use crate::settings::Settings;

mod describe;
pub(super) use describe::{describe, entry};

pub async fn choices(
    connection: ConnectionId,
    settings: &Settings,
    refresh: bool,
) -> Result<ModelCatalog, String> {
    let own = super::discover_connection(connection, settings, refresh);
    if connection != ConnectionId::Local {
        return own.await;
    }
    let (own, ollama, studio, engine) = tokio::join!(
        own,
        LocalApp::Ollama.status(),
        LocalApp::LmStudio.status(),
        LocalApp::Pipeline.status()
    );
    let mut catalog = own?;
    let mut others = Vec::new();
    let mut typed_in = None;
    for (app, status) in [
        (LocalApp::Pipeline, engine),
        (LocalApp::Ollama, ollama),
        (LocalApp::LmStudio, studio),
    ] {
        let (address, open) = match status {
            Status::Running(address) => (address, true),
            Status::NeedsKey(address) => (address, false),
            Status::Stopped => continue,
        };
        if same_server(&address, &settings.local_base_url) {
            typed_in = Some(app);
            continue;
        }
        if !open {
            continue;
        }
        let models = facts::installed(app, &address, "").await;
        others.extend(
            models.into_iter().map(|(name, shown, facts)| {
                entry(app.qualified(&name), sourced(&shown, app), facts)
            }),
        );
    }
    add(&mut catalog, others, typed_in, settings);
    Ok(catalog)
}

fn sourced(shown: &str, app: LocalApp) -> String {
    format!("{shown} ({})", app.label())
}

fn add(
    catalog: &mut ModelCatalog,
    others: Vec<ModelCatalogEntry>,
    typed_in: Option<LocalApp>,
    settings: &Settings,
) {
    if others.is_empty() {
        return;
    }
    // With two places to choose from, each name says which it is.
    if let Some(app) = typed_in {
        for model in &mut catalog.models {
            model.display_name = sourced(&model.display_name, app);
        }
    }
    // Nobody is using the typed-in server, so its silence isn't a problem.
    let model = settings.local_model.trim();
    if catalog.models.is_empty() && (model.is_empty() || split(model).0.is_some()) {
        catalog.stale = false;
        catalog.warning = None;
    }
    catalog.models.extend(others);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_models::app_routes::tests::{serve_studio, ADDRESSES};
    use crate::local_models::engine::tests::Bench;
    use crate::local_models::server::tests::serve;
    use crate::model_catalog::resolve;
    use crate::settings::ModelSelection;
    use serde_json::json;
    use std::collections::HashMap;

    fn ollama() -> String {
        serve(|path, _| match path {
            "/v1/models" => (
                200,
                "application/json",
                json!({"data":[{"id":"qwen3.6:latest"}]}).to_string(),
            ),
            "/api/tags" => (
                200,
                "application/json",
                json!({"models":[{"name":"qwen3.6:latest"}]}).to_string(),
            ),
            "/api/version" => (
                200,
                "application/json",
                json!({"version":"0.31.1"}).to_string(),
            ),
            "/api/show" => (
                200,
                "application/json",
                json!({"capabilities":["completion","tools"]}).to_string(),
            ),
            _ => (404, "text/plain", String::new()),
        })
        .0
    }

    fn settings(url: &str, model: &str) -> Settings {
        Settings {
            local_base_url: url.into(),
            local_model: model.into(),
            ..Default::default()
        }
    }

    fn listed(catalog: &ModelCatalog) -> Vec<(&str, &str)> {
        let models = catalog.models.iter();
        models
            .map(|model| (model.id.as_str(), model.display_name.as_str()))
            .collect()
    }

    #[tokio::test]
    async fn every_running_app_is_listed_and_each_model_reaches_its_own() {
        let _bench = Bench::set(None, Vec::new(), None).await;
        let (ollama, studio) = (ollama(), serve_studio());
        let apps = HashMap::from([
            (LocalApp::Ollama, ollama.clone()),
            (LocalApp::LmStudio, studio.clone()),
        ]);
        ADDRESSES
            .scope(apps, async {
                let typed_in = settings(&ollama, "");
                let catalog = choices(ConnectionId::Local, &typed_in, true).await.unwrap();
                assert_eq!(
                    listed(&catalog),
                    [
                        ("qwen3.6:latest", "qwen3.6:latest (Ollama)"),
                        (
                            "lmstudio::google/gemma-4-26b-a4b",
                            "Gemma 4 26B A4B (LM Studio)"
                        )
                    ]
                );
                assert!(catalog.models[1]
                    .description
                    .starts_with("Uses tools and reads"));
                let pinned = |model: &str| ModelSelection::Pinned {
                    model: model.into(),
                };
                // Each resolves to the name that was saved, whichever server is typed in.
                for (url, model, resolved) in [
                    (&ollama, "qwen3.6", "qwen3.6:latest"),
                    (
                        &ollama,
                        "lmstudio::google/gemma-4-26b-a4b",
                        "lmstudio::google/gemma-4-26b-a4b",
                    ),
                    (&studio, "ollama::qwen3.6", "ollama::qwen3.6:latest"),
                ] {
                    let found = resolve("local", &settings(url, ""), Some(&pinned(model))).await;
                    assert_eq!(found.unwrap().resolved_model, resolved);
                }
                let gone = pinned("lmstudio::removed");
                let gone = resolve("local", &typed_in, Some(&gone)).await.unwrap_err();
                assert!(gone.contains("'removed' is not available"), "{gone}");
            })
            .await;
    }

    #[tokio::test]
    async fn a_typed_in_server_nobody_uses_does_not_look_broken() {
        let _bench = Bench::set(None, Vec::new(), None).await;
        let studio = serve_studio();
        let apps = HashMap::from([(LocalApp::LmStudio, studio)]);
        ADDRESSES
            .scope(apps, async {
                let silent = "http://127.0.0.1:9/v1";
                for (model, stale) in [("", false), ("lmstudio::m", false), ("qwen3.6", true)] {
                    let settings = settings(silent, model);
                    let catalog = choices(ConnectionId::Local, &settings, true).await.unwrap();
                    assert_eq!((catalog.stale, catalog.warning.is_some()), (stale, stale));
                    assert_eq!(catalog.models.len(), 1);
                }
            })
            .await;
        // With nothing else here, the reason is still given.
        let settings = settings("http://127.0.0.1:9/v1", "");
        let catalog = choices(ConnectionId::Local, &settings, true).await.unwrap();
        assert!(catalog.stale && catalog.warning.is_some());
    }

    #[tokio::test]
    async fn a_closed_app_is_named_and_nothing_is_sent_to_another() {
        let (ollama, requests) = serve(|_, _| (200, "application/json", "{\"data\":[]}".into()));
        let pinned = ModelSelection::Pinned {
            model: "lmstudio::google/gemma".into(),
        };
        let stopped = resolve("local", &settings(&ollama, ""), Some(&pinned)).await;
        assert!(stopped.unwrap_err().starts_with("LM Studio isn’t running."));
        assert!(requests.lock().unwrap().is_empty());
    }
}
