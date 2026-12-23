//! The models this account's plan offers, read from OpenAI with the account's
//! own token. The list arrives in the form Codex uses, thinking levels included.

use super::oauth::Service;
use crate::connections::models::{ModelCatalog, ReasoningEffortOption, WorkspaceModel};
use serde::Deserialize;
use std::time::Duration;

/// How long a list stands before it is read again.
pub(super) const FRESH: Duration = Duration::from_secs(300);
const MAX_REPLY: usize = 8 * 1024 * 1024;
const FAILED: &str = "Pipeline couldn't read the models your ChatGPT plan offers. Try again.";

#[derive(Deserialize)]
struct Listing {
    models: Vec<Listed>,
}

#[derive(Deserialize)]
struct Listed {
    slug: String,
    display_name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    visibility: String,
    #[serde(default)]
    priority: i64,
    #[serde(default)]
    default_reasoning_level: Option<String>,
    #[serde(default)]
    supported_reasoning_levels: Vec<Level>,
}

#[derive(Deserialize)]
struct Level {
    effort: String,
    #[serde(default)]
    description: String,
}

pub(super) async fn read(service: &Service, token: &str) -> Result<ModelCatalog, String> {
    let request = service
        .http()
        .get(format!("{}/models", service.api()))
        .bearer_auth(token);
    let body = tokio::time::timeout(Duration::from_secs(30), async {
        let mut reply = request.send().await.ok()?;
        if !reply.status().is_success() {
            return None;
        }
        let mut body = Vec::new();
        while let Some(chunk) = reply.chunk().await.ok()? {
            if body.len() + chunk.len() > MAX_REPLY {
                return None;
            }
            body.extend_from_slice(&chunk);
        }
        Some(body)
    })
    .await
    .ok()
    .flatten()
    .ok_or(FAILED)?;
    parse(&body).ok_or_else(|| FAILED.into())
}

fn parse(body: &[u8]) -> Option<ModelCatalog> {
    let mut listed: Vec<Listed> = serde_json::from_slice::<Listing>(body)
        .ok()?
        .models
        .into_iter()
        .filter(|model| model.visibility == "list")
        .collect();
    // Codex puts its first choice first, and so does OpenAI's own picker.
    listed.sort_by_key(|model| model.priority);
    let mut models: Vec<WorkspaceModel> = Vec::new();
    for model in listed {
        let usable = |text: &str| {
            !text.trim().is_empty() && text.len() <= 200 && !text.chars().any(char::is_control)
        };
        if !usable(&model.slug)
            || !usable(&model.display_name)
            || models.iter().any(|known| known.id == model.slug)
        {
            return None;
        }
        models.push(WorkspaceModel {
            id: model.slug.clone(),
            model: model.slug,
            display_name: model.display_name,
            description: model.description.unwrap_or_default(),
            is_default: models.is_empty(),
            default_reasoning_effort: model.default_reasoning_level.unwrap_or_default(),
            supported_reasoning_efforts: model
                .supported_reasoning_levels
                .into_iter()
                .map(|level| ReasoningEffortOption {
                    reasoning_effort: level.effort,
                    description: level.description,
                })
                .collect(),
        });
    }
    (!models.is_empty()).then_some(ModelCatalog { models })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_what_the_plan_shows_with_codexs_first_choice_first() {
        let catalog = parse(
            serde_json::json!({"models":[
                {"slug":"second","display_name":"Second","visibility":"list","priority":2,
                 "default_reasoning_level":"medium",
                 "supported_reasoning_levels":[{"effort":"low","description":"Quick"},{"effort":"medium"}]},
                {"slug":"hidden","display_name":"Hidden","visibility":"hide","priority":0},
                {"slug":"first","display_name":"First","visibility":"list","priority":1}
            ]})
            .to_string()
            .as_bytes(),
        )
        .unwrap();
        let names: Vec<_> = catalog
            .models
            .iter()
            .map(|model| (model.model.as_str(), model.is_default))
            .collect();
        assert_eq!(names, [("first", true), ("second", false)]);
        assert_eq!(
            catalog.models[1].supported_reasoning_efforts[0].reasoning_effort,
            "low"
        );
        assert_eq!(catalog.models[1].default_reasoning_effort, "medium");
        assert!(parse(b"{\"models\":[]}").is_none());
        assert!(parse(b"{\"data\":[]}").is_none());
    }
}
