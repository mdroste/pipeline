//! What a model list says about each local model. A fact its server doesn't give
//! is left out of the description.

use crate::local_models::facts::{llama_cpp, lm_studio, named, ollama_facts, text, Facts};
use crate::local_models::server::Server;
use crate::model_catalog::ModelCatalogEntry;
use crate::settings::Settings;

/// Adds what the server knows to the models it listed, and leaves out any that
/// can't chat.
pub async fn describe(settings: &Settings, models: &mut Vec<ModelCatalogEntry>) {
    let server = Server::of(settings);
    let mut described = Vec::with_capacity(models.len());
    if server.is_ollama().await {
        let tags = server.ask("/api/tags", None).await.unwrap_or_default();
        let ids: Vec<&str> = models.iter().map(|model| model.id.as_str()).collect();
        for (model, facts) in models.iter().zip(ollama_facts(&server, &tags, &ids).await) {
            described.push((model.clone(), None, facts));
        }
    } else {
        let (studio, props) = tokio::join!(
            server.ask("/api/v1/models", None),
            server.ask("/props", None)
        );
        let (studio, props) = (studio.unwrap_or_default(), props.unwrap_or_default());
        // llama.cpp describes the one model it runs.
        let only = models.len() == 1 && props["default_generation_settings"].is_object();
        for model in models.iter() {
            let (shown, facts) = match named(&studio["models"], "key", &model.id) {
                Some(entry) => (text(&entry["display_name"]), lm_studio(entry)),
                None if only => (None, llama_cpp(&props)),
                None => (None, Facts::default()),
            };
            described.push((model.clone(), shown, facts));
        }
        // LM Studio's common list can leave out what isn't loaded.
        let downloaded = studio["models"].as_array().into_iter().flatten();
        for entry in downloaded {
            let id = entry["key"].as_str().unwrap_or_default();
            if id.is_empty() || models.iter().any(|model| model.id == id) {
                continue;
            }
            let shown = text(&entry["display_name"]);
            let model = ModelCatalogEntry {
                id: id.to_owned(),
                display_name: id.to_owned(),
                ..Default::default()
            };
            described.push((model, shown, lm_studio(entry)));
        }
    }
    *models = described
        .into_iter()
        .filter(|(_, _, facts)| facts.chats != Some(false))
        .map(|(mut model, shown, facts)| {
            if let Some(shown) = shown.filter(|_| model.display_name == model.id) {
                model.display_name = shown;
            }
            apply(&mut model, facts);
            model
        })
        .collect();
}

/// An entry for a model list, described in one line.
pub fn entry(id: String, shown: String, facts: Facts) -> ModelCatalogEntry {
    let mut model = ModelCatalogEntry {
        id,
        display_name: shown,
        ..Default::default()
    };
    apply(&mut model, facts);
    model
}

fn apply(model: &mut ModelCatalogEntry, facts: Facts) {
    for (name, known) in [
        ("tools", facts.tools),
        ("vision", facts.images),
        ("thinking", facts.thinks),
    ] {
        match known {
            Some(true) => model.capabilities.push(name.to_string()),
            Some(false) => model.capabilities.push(format!("no_{name}")),
            None => (),
        }
    }
    if model.supported_efforts.is_empty() {
        model.supported_efforts.clone_from(&facts.levels);
    }
    if model.description.is_empty() {
        model.description = sentences(&facts);
    }
}

/// The line a model list shows for the highlighted model.
fn sentences(facts: &Facts) -> String {
    let mut said = Vec::new();
    if let Some(host) = &facts.elsewhere {
        said.push(format!(
            "Runs on {}, so your text leaves this computer.",
            host.trim_start_matches("https://").trim_end_matches('/')
        ));
    }
    said.extend(
        match (facts.tools, facts.images) {
            (Some(false), _) => {
                Some("Can’t use tools, so it can’t open files or run most review steps.")
            }
            (Some(true), Some(true)) => Some("Uses tools and reads images."),
            (Some(true), Some(false)) => Some("Uses tools. Can’t read images."),
            (Some(true), None) => Some("Uses tools."),
            (None, Some(true)) => Some("Reads images."),
            (None, _) => None,
        }
        .map(str::to_owned),
    );
    match (facts.window, facts.longest) {
        (Some(window), _) => said.push(format!("Reads {} tokens at once.", grouped(window))),
        (None, Some(longest)) => said.push(format!("Can read up to {} tokens.", grouped(longest))),
        (None, None) => (),
    }
    let size = facts
        .bytes
        .map(|bytes| format!("{:.1} GB", bytes as f64 / 1e9));
    match (&facts.parameters, size) {
        (Some(parameters), Some(size)) => said.push(format!("{parameters} parameters, {size}.")),
        (Some(one), None) => said.push(format!("{one} parameters.")),
        (None, Some(size)) => said.push(format!("{size}.")),
        (None, None) => (),
    }
    said.join(" ")
}

fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests;
