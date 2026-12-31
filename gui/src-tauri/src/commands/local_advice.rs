//! What a researcher should know before a local model starts a review: that the
//! document won't fit, or that it will take hours.

use crate::auto_review::specialist_policy;
use crate::local_models::app_routes;
use crate::local_models::server::LocalServer;
use crate::pipeline::executor::estimate::UsageEstimate;
use crate::pipeline_config::{Phase, PipelineConfig, StepConfig};
use crate::settings::{ModelSelection, Settings};
use std::collections::BTreeSet;

/// Instructions, tool descriptions, what tools return, and the answer.
const BESIDE_THE_DOCUMENT: u64 = 10_000;
/// Reviews that may take longer than this are worth a second thought.
const LONG: u64 = 2 * 60 * 60;

pub async fn notices(
    settings: &Settings,
    config: &PipelineConfig,
    estimate: &UsageEstimate,
) -> Vec<String> {
    if estimate.local_calls_high == 0 {
        return Vec::new();
    }
    let mut said = Vec::new();
    for model in models(settings, config) {
        // A server that isn't running is reported by the readiness check.
        let Ok((server, name)) = app_routes::route(settings, &model).await else {
            continue;
        };
        let window = LocalServer::inspect(&server, name).await.window;
        said.extend(too_small(&model, window, estimate.document_tokens));
    }
    said.extend(estimate.local_seconds_high.and_then(too_long));
    said
}

/// The local models the steps use, by their saved names.
fn models(settings: &Settings, config: &PipelineConfig) -> BTreeSet<String> {
    let mut used = BTreeSet::new();
    let mut add = |selection: Option<ModelSelection>| {
        used.insert(match selection {
            Some(ModelSelection::Pinned { model }) => model,
            _ => settings.local_model.trim().to_owned(),
        });
    };
    if config.makes_overview() && settings.orientation_agent() == "local" {
        add(settings.orientation_model_selection("local"));
    }
    for step in config
        .steps
        .iter()
        .filter(|step| step.enabled && step.kind.is_model())
    {
        let agents: Vec<&str> = match step.agents.as_slice() {
            [] => vec![settings.preferred_provider.as_str()],
            [first, ..] if step.phase == Phase::Sequential => vec![first.as_str()],
            all => all.iter().map(String::as_str).collect(),
        };
        if agents.contains(&"local") {
            add(step.model_selection_for(settings, "local"));
        }
    }
    // Several models' reports on one step are combined by a call that is given
    // the document too, and may be on a local model none of the steps use.
    let several = |step: &StepConfig| step.agents.len() > 1;
    let combines = config.merge.enabled
        && (config.steps.iter().any(|step| {
            step.enabled && step.kind.is_model() && step.phase == Phase::Parallel && several(step)
        }) || specialist_policy(config, settings).is_some_and(|donor| several(&donor)));
    if combines {
        let (agent, selection, _) = config.merge.call_policy(settings);
        if agent == "local" {
            add(Some(selection));
        }
    }
    used.remove("");
    used
}

fn too_small(model: &str, window: Option<u64>, document: u64) -> Option<String> {
    let window = window?;
    // A page of numbers takes more tokens than the page count suggests.
    let needed = document + document / 5 + BESIDE_THE_DOCUMENT;
    (document > 0 && needed > window).then(|| {
        format!(
            "{} reads about {} tokens at once, and this document needs about {}. Steps that are given all of it will stop. Raise Context size in Settings → Models, or choose a model that reads more.",
            app_routes::display(model),
            rounded(window),
            rounded(needed)
        )
    })
}

fn rounded(tokens: u64) -> String {
    format!("{},000", tokens.div_ceil(1_000))
}

fn too_long(seconds: u64) -> Option<String> {
    (seconds > LONG).then(|| {
        format!(
            "This review may take up to {} hours on this computer. A workflow with fewer steps takes less.",
            seconds.div_ceil(3_600)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_too_small_for_the_document_is_said_beforehand() {
        let said = too_small("ollama::qwen3.6:latest", Some(32_768), 40_000).unwrap();
        assert!(said.starts_with("qwen3.6:latest (Ollama) reads about 33,000 tokens at once"));
        assert!(said.contains("needs about 58,000"), "{said}");
        assert_eq!(too_small("m", Some(131_072), 40_000), None);
        assert_eq!(too_small("m", None, 40_000), None);
        assert_eq!(too_small("m", Some(4_096), 0), None);
    }

    #[test]
    fn only_a_long_review_gets_a_warning() {
        assert_eq!(too_long(LONG), None);
        assert!(too_long(LONG + 1).unwrap().contains("up to 3 hours"));
    }

    #[test]
    fn each_local_model_a_workflow_names_is_checked() {
        let config = |agents: serde_json::Value| -> PipelineConfig {
            let step = serde_json::json!({"id":"a","label":"A","prompt":"Read.","enabled":true,"phase":"parallel","agents":agents});
            serde_json::from_value(serde_json::json!({ "steps": [step] })).unwrap()
        };
        let mut settings = Settings {
            preferred_provider: "local".into(),
            local_model: "typed-in".into(),
            ..Default::default()
        };
        let used = models(&settings, &config(serde_json::json!([])));
        assert_eq!(used.into_iter().collect::<Vec<_>>(), ["typed-in"]);
        settings.default_orientation_agent = "claude".into();
        assert!(models(&settings, &config(serde_json::json!(["claude"]))).is_empty());
        // Two models' reports are combined on a local model no step uses.
        settings.default_merge_agent = "local".into();
        settings.default_merge_model_overrides.insert(
            "local".into(),
            ModelSelection::Pinned {
                model: "combiner".into(),
            },
        );
        let mut both = config(serde_json::json!(["claude", "codex"]));
        both.merge.enabled = true;
        let used = models(&settings, &both);
        assert_eq!(used.into_iter().collect::<Vec<_>>(), ["combiner"]);
        both.merge.enabled = false;
        assert!(models(&settings, &both).is_empty());
    }
}
