//! What the screen and the command line ask for. Each answer is worked out
//! here from Pipeline's own records, so a caller can name a model but never a
//! file or an address to fetch.

use super::{apps, check, engine, hub, library, list, memory, store, Source};
use crate::local_models::app_routes::{same_server, LocalApp};
use serde::Serialize;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Overview {
    pub sources: Vec<Source>,
    pub engine: EngineInfo,
    pub downloads: Vec<library::Shown>,
    /// The researcher saved a Hugging Face token.
    pub token: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineInfo {
    /// Pipeline can run models itself on this computer.
    pub supported: bool,
    pub installed: bool,
    pub download_bytes: u64,
    /// Bytes received while it is being set up.
    pub received: Option<u64>,
    /// The model in memory now.
    pub loaded: Option<String>,
    /// A model that was loaded when the computer went down.
    pub interrupted: Option<String>,
    /// What a model could use now, after leaving room for other programs, and
    /// the most it could with nothing else open.
    pub room: u64,
    pub most: u64,
}

pub fn engine_info() -> EngineInfo {
    let memory = memory::now();
    EngineInfo {
        supported: engine::install::supported(),
        installed: engine::install::installed().is_some(),
        download_bytes: engine::install::download_bytes(),
        received: engine::install::progress(),
        loaded: engine::loaded().map(|(id, _)| store::find(&id).map_or(id, |model| model.name)),
        interrupted: engine::interrupted().map(|last| last.model),
        room: memory.room(),
        most: memory.total.saturating_sub(memory::reserve(memory.total)),
    }
}

#[tauri::command]
pub async fn local_models_overview(server_url: String) -> Overview {
    let saved = crate::run_scope::blocking(crate::settings::load_persisted).await;
    let own = same_server(&saved.local_base_url, &server_url);
    let key = if own { saved.local_api_key.trim() } else { "" };
    let rest =
        crate::run_scope::blocking(|| (engine_info(), library::list(), library::token().is_some()));
    let (sources, (engine, downloads, token)) = tokio::join!(list(&server_url, key), rest);
    Overview {
        sources,
        engine,
        downloads,
        token,
    }
}

/// The parts that change while something is downloading.
#[tauri::command]
pub async fn local_models_progress() -> (EngineInfo, Vec<library::Shown>) {
    crate::run_scope::blocking(|| (engine_info(), library::list())).await
}

/// Opens Ollama, or LM Studio's server, because the researcher asked.
#[tauri::command]
pub async fn local_models_start(app: String) -> Result<(), String> {
    let app = LocalApp::from_id(&app).ok_or("Unknown app")?;
    apps::start(app).await
}

#[tauri::command]
pub async fn local_engine_install() -> Result<(), String> {
    engine::install::install().await
}

/// Removes the engine and keeps every model.
#[tauri::command]
pub async fn local_engine_remove() -> Result<(), String> {
    crate::run_scope::blocking(|| {
        engine::stop();
        engine::install::remove();
    })
    .await;
    Ok(())
}

#[tauri::command]
pub async fn local_engine_unload() {
    crate::run_scope::blocking(engine::stop).await;
}

/// The researcher read that the computer went down with a model loaded.
#[tauri::command]
pub async fn local_engine_allow_again() {
    engine::allow_again();
}

#[tauri::command]
pub async fn local_hub_search(
    words: String,
    everything: bool,
) -> Result<Vec<hub::Listing>, String> {
    let words: String = words.chars().take(200).collect();
    hub::search(&words, everything, &library::token().unwrap_or_default()).await
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HubPage {
    #[serde(flatten)]
    pub page: hub::Page,
    /// The version to suggest for this computer, by its place in the list.
    pub suggested: Option<usize>,
}

#[tauri::command]
pub async fn local_hub_page(model: String) -> Result<HubPage, String> {
    let page = hub::page(&model, &library::token().unwrap_or_default()).await?;
    let memory = memory::now();
    let most = memory.total.saturating_sub(memory::reserve(memory.total));
    // A model needs a little more than its file: its window, and the server.
    let fits = |bytes: u64| bytes + bytes / 10 + 2_000_000_000 <= most;
    Ok(HubPage {
        suggested: hub::versions::suggested(&page.versions, fits),
        page,
    })
}

/// Downloads one version. The files are looked up again here.
#[tauri::command]
pub async fn local_model_download(model: String, label: String) -> Result<(), String> {
    let page = hub::page(&model, &library::token().unwrap_or_default()).await?;
    let version = page.versions.iter().find(|version| version.label == label);
    let version = version.ok_or("The publisher no longer offers this version.")?;
    if page.listing.gated && library::token().is_none() {
        return Err("Accept this model’s terms on huggingface.co, then add a read token.".into());
    }
    library::add(&page.listing.id, &page.revision, version);
    Ok(())
}

#[tauri::command]
pub async fn local_model_pause(model: String, label: String) {
    library::pause(&model, &label);
}

#[tauri::command]
pub async fn local_model_resume(model: String, label: String) {
    library::resume(&model, &label);
}

#[tauri::command]
pub async fn local_model_remove(model: String, label: String) -> Result<(), String> {
    crate::run_scope::blocking(move || {
        engine::make_room();
        library::remove(&model, &label)
    })
    .await
}

#[tauri::command]
pub async fn local_model_updates() -> Result<(), String> {
    library::look_for_updates().await
}

#[tauri::command]
pub async fn local_hub_token(token: String) -> Result<(), String> {
    crate::run_scope::blocking(move || library::save_token(&token)).await
}

#[tauri::command]
pub async fn local_model_check(model: String) -> Result<check::Checked, String> {
    let settings = crate::settings::load_persisted_required()?;
    check::run(&settings, &model).await
}
