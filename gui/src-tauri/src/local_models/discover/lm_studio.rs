//! LM Studio's folder: publisher, then model, then its files. The layout is in
//! LM Studio's guide to importing models. GGUF files and Apple's MLX folders.

use super::{file_name, folders_with_files, gguf_models, json, Found};
use crate::connections::local_models::Facts;
use serde_json::Value;
use std::path::{Path, PathBuf};

pub fn folder() -> Option<PathBuf> {
    let folder = dirs::home_dir()?.join(".lmstudio").join("models");
    folder.is_dir().then_some(folder)
}

pub fn scan(root: &Path) -> Vec<Found> {
    let mut found = Vec::new();
    for (folder, files) in folders_with_files(root) {
        let name = file_name(&folder);
        found.extend(gguf_models(&name, &files));
        found.extend(mlx(&folder, &name, &files));
    }
    found
}

/// A folder of weights with its settings beside them. One without a chat
/// template is a base model or a helper, such as a draft model.
fn mlx(folder: &Path, name: &str, files: &[PathBuf]) -> Option<Found> {
    let weights = files.iter().filter(|path| {
        path.extension()
            .is_some_and(|kind| kind.eq_ignore_ascii_case("safetensors"))
    });
    let bytes: u64 = weights
        .filter_map(|path| std::fs::metadata(path).ok())
        .map(|about| about.len())
        .sum();
    if bytes == 0 {
        return None;
    }
    let about = json(&folder.join("config.json"))?;
    let template = template(folder)?;
    let longest = [&about, &about["text_config"]]
        .into_iter()
        .find_map(|part| part["max_position_embeddings"].as_u64());
    Some(Found {
        name: name.to_owned(),
        facts: Facts {
            chats: Some(true),
            tools: Some(template.contains("tools")),
            images: Some(about["vision_config"].is_object()),
            longest,
            bytes: Some(bytes),
            ..Facts::default()
        },
        fingerprints: Vec::new(),
    })
}

/// Newer models keep the template in a file of its own.
fn template(folder: &Path) -> Option<String> {
    let own = crate::safety::open_regular_file(&folder.join("chat_template.jinja")).ok();
    if let Some(file) = own {
        use std::io::Read as _;
        let mut text = String::new();
        file.take(1024 * 1024).read_to_string(&mut text).ok()?;
        return Some(text).filter(|text| !text.trim().is_empty());
    }
    let settings = json(&folder.join("tokenizer_config.json"))?;
    match &settings["chat_template"] {
        Value::String(text) if !text.trim().is_empty() => Some(text.clone()),
        // Several templates, one of which is often only for tools.
        Value::Array(all) if !all.is_empty() => Some(settings["chat_template"].to_string()),
        _ => None,
    }
}
