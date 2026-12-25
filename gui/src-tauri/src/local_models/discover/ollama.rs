//! Ollama's folder: a small file for each model name, which lists numbered
//! files with the weights, the template and the settings.

use super::{file_name, folders_with_files, from_env, header, json, Found};
use crate::connections::local_models::Facts;
use serde_json::Value;
use std::io::Read as _;
use std::path::{Path, PathBuf};

pub fn folder() -> Option<PathBuf> {
    let folder = from_env("OLLAMA_MODELS").or_else(|| {
        let home = crate::home::dir()?.join(".ollama").join("models");
        // The Linux installer runs Ollama as its own user.
        let service = PathBuf::from("/usr/share/ollama/.ollama/models");
        Some(if cfg!(target_os = "linux") && !home.is_dir() {
            service
        } else {
            home
        })
    })?;
    folder.is_dir().then_some(folder)
}

pub fn scan(root: &Path) -> Vec<Found> {
    let names = root.join("manifests");
    let mut found = Vec::new();
    for (folder, files) in folders_with_files(&names) {
        for file in files {
            let Some(name) = name(&names, &folder, &file) else {
                continue;
            };
            if let Some(model) = json(&file).and_then(|list| model(root, name, &list)) {
                found.push(model);
            }
        }
    }
    found
}

/// The name Ollama lists: the server and publisher are left out when they are
/// Ollama's own.
fn name(names: &Path, folder: &Path, file: &Path) -> Option<String> {
    let inside = folder.strip_prefix(names).ok()?;
    let steps: Vec<String> = inside
        .components()
        .map(|step| step.as_os_str().to_string_lossy().into_owned())
        .collect();
    let [host, publisher, model] = steps.as_slice() else {
        return None;
    };
    let tag = file_name(file);
    Some(match (host.as_str(), publisher.as_str()) {
        ("registry.ollama.ai", "library") => format!("{model}:{tag}"),
        ("registry.ollama.ai", _) => format!("{publisher}/{model}:{tag}"),
        _ => format!("{host}/{publisher}/{model}:{tag}"),
    })
}

fn model(root: &Path, name: String, list: &Value) -> Option<Found> {
    let layers = list["layers"].as_array()?;
    let layer = |kind: &str| {
        let wanted = format!("application/vnd.ollama.image.{kind}");
        layers.iter().find(|layer| layer["mediaType"] == wanted)
    };
    let about = blob(root, &list["config"]).and_then(|path| json(&path));
    let about = about.unwrap_or_default();
    let text = |value: &Value| {
        value
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    if let Some(host) = text(&about["remote_host"]) {
        return Some(Found {
            name,
            facts: Facts {
                elsewhere: Some(host),
                ..Facts::default()
            },
            ..Found::default()
        });
    }
    let sizes = layers.iter().chain([&list["config"]]);
    let bytes: u64 = sizes.filter_map(|layer| layer["size"].as_u64()).sum();
    let weights = layer("model").and_then(|layer| blob(root, layer));
    let header = weights
        .as_deref()
        .and_then(header)
        .map(|(header, _)| header);
    if header.as_ref().is_some_and(|header| header.helper) {
        return None; // Makes embeddings.
    }
    // Ollama's own template or reader can add tools the file doesn't mention.
    let own = layer("template")
        .and_then(|layer| blob(root, layer))
        .and_then(|path| crate::safety::open_regular_file(&path).ok())
        .and_then(|file| {
            let mut text = String::new();
            file.take(1024 * 1024).read_to_string(&mut text).ok()?;
            Some(text)
        });
    let tools = own.is_some_and(|text| text.contains(".Tools"))
        || text(&about["parser"]).is_some()
        || header.as_ref().is_some_and(|header| header.tools);
    let images = layer("projector").is_some() || header.as_ref().is_some_and(|h| h.vision);
    Some(Found {
        name,
        facts: Facts {
            chats: Some(true),
            // Only its running server knows for sure what a model can't do.
            tools: tools.then_some(true),
            images: images.then_some(true),
            longest: header.as_ref().and_then(|header| header.context_length),
            parameters: text(&about["model_type"]),
            bytes: Some(bytes).filter(|bytes| *bytes > 0),
            ..Facts::default()
        },
        fingerprints: header.iter().map(|header| header.fingerprint).collect(),
        // Ollama changes some files in ways only its own engine reads.
        ..Found::default()
    })
}

/// A numbered file, if its number is one. A name from the list never reaches
/// outside the folder.
fn blob(root: &Path, layer: &Value) -> Option<PathBuf> {
    let number = layer["digest"].as_str()?.strip_prefix("sha256:")?;
    let valid = number.len() == 64 && number.bytes().all(|b| b.is_ascii_hexdigit());
    valid.then(|| root.join("blobs").join(format!("sha256-{number}")))
}
