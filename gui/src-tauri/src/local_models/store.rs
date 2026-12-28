//! The model files Pipeline's own engine can run: the ones LM Studio and
//! Hugging Face tools downloaded, and Pipeline's own downloads, which go in the
//! same shared folder.
//!
//! A model is known by its publisher, folder and file, so it keeps its name
//! whichever app's folder it is in. Files are looked at again before they are
//! loaded, because another app may have changed or removed them.

use super::discover::{self, Found};
use crate::local_models::app_routes::LocalApp;
use crate::local_models::facts::Facts;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub struct Stored {
    /// `publisher/model/file`, without the file's ending.
    pub id: String,
    pub name: String,
    pub facts: Facts,
    pub file: PathBuf,
    pub eyes: Option<PathBuf>,
    /// The app whose folder it is in.
    pub from: &'static str,
}

/// Every model the engine can open, each once, in name order.
pub fn all() -> Vec<Stored> {
    // Tests never see the developer's own.
    #[cfg(test)]
    return super::engine::tests::bench().models;
    #[cfg(not(test))]
    on_this_computer()
}

#[cfg_attr(test, allow(dead_code))]
fn on_this_computer() -> Vec<Stored> {
    let studio = discover::app(LocalApp::LmStudio);
    let preferred = discover::shared_folder()
        .map(|folder| super::library::installed_paths(&folder))
        .unwrap_or_default();
    let shared = discover::shared_models(&studio, &preferred);
    selected_models(studio, shared, &preferred)
}

fn selected_models(
    studio: Vec<Found>,
    shared: Vec<Found>,
    preferred: &HashSet<PathBuf>,
) -> Vec<Stored> {
    let mut models: Vec<Stored> = [("LM Studio", studio), ("Hugging Face folder", shared)]
        .into_iter()
        .flat_map(|(from, found)| found.into_iter().filter_map(move |one| stored(one, from)))
        .collect();
    models.sort_by_key(|model| !preferred.contains(&model.file));
    let mut seen = HashSet::new();
    models.retain(|model| seen.insert(model.id.clone()));
    models.sort_by_key(|model| model.name.to_lowercase());
    models
}

/// The same, for async callers. Reading a new file's description takes time.
pub async fn listed() -> Vec<Stored> {
    crate::run_scope::blocking(all).await
}

pub fn find(id: &str) -> Option<Stored> {
    all().into_iter().find(|model| model.id == id)
}

fn stored(found: Found, from: &'static str) -> Option<Stored> {
    let file = found.file?;
    Some(Stored {
        id: id(&file)?,
        name: found.name,
        facts: found.facts,
        eyes: found.eyes,
        file,
        from,
    })
}

/// The name of a file by where it is. LM Studio keeps `publisher/model/file`,
/// and the shared folder `models--publisher--model/snapshots/version/file`.
fn id(file: &Path) -> Option<String> {
    let steps: Vec<String> = file
        .iter()
        .map(|step| step.to_string_lossy().into_owned())
        .collect();
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    let shared = steps.iter().position(|step| step.starts_with("models--"));
    let (publisher, model) = match shared {
        Some(at) => {
            let mut parts = steps[at].split("--").skip(1);
            (
                parts.next()?.to_owned(),
                parts.collect::<Vec<_>>().join("--"),
            )
        }
        None => {
            let folder = steps.len().checked_sub(3)?;
            (steps[folder].clone(), steps[folder + 1].clone())
        }
    };
    let id = format!("{publisher}/{model}/{stem}");
    // As long as a saved model name may be, with room for its prefix.
    (id.len() <= 180 && !id.contains("::") && !id.chars().any(char::is_control)).then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installed_revision_wins_when_older_copies_keep_the_same_id() {
        let found = |file: &str| Found {
            file: Some(file.into()),
            ..Default::default()
        };
        let old = found("/hub/models--pub--toy/snapshots/a/toy.gguf");
        let new = found("/hub/models--pub--toy/snapshots/b/toy.gguf");
        let preferred = new.file.clone().unwrap();
        let models = selected_models(
            vec![found("/lm/pub/toy/toy.gguf")],
            vec![old, new],
            &HashSet::from([preferred.clone()]),
        );
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].file, preferred);
    }

    #[test]
    fn a_model_has_one_name_in_either_folder() {
        let studio = "/Users/a/.lmstudio/models/Qwen/Toy-GGUF/Toy-Q8_0.gguf";
        let shared =
            "/Users/a/.cache/huggingface/hub/models--Qwen--Toy-GGUF/snapshots/1f/Toy-Q8_0.gguf";
        for path in [studio, shared] {
            assert_eq!(id(Path::new(path)).unwrap(), "Qwen/Toy-GGUF/Toy-Q8_0");
        }
        assert_eq!(id(Path::new("Toy.gguf")), None);
        let long = format!("/a/b/{}/c.gguf", "x".repeat(200));
        assert_eq!(id(Path::new(&long)), None);
    }
}
