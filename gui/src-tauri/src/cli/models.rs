//! `models`: the local models on this computer, and Pipeline's own engine and
//! downloads. The app and the command line share both.

use super::args::ModelsArgs;
use super::io::emit_stdout;
use crate::local_models::{commands, engine, hub, library};
use crate::model_catalog::local_check;

pub(super) async fn cmd_models(args: ModelsArgs) -> i32 {
    let result = match args {
        ModelsArgs::List { json } => list(json).await,
        ModelsArgs::Setup => setup().await,
        ModelsArgs::Install { model, version } => install(&model, version.as_deref()).await,
        ModelsArgs::Remove { model, version } => {
            library::remove(&model, &version).map(|()| eprintln!("Removed {model} {version}."))
        }
        ModelsArgs::Check { model } => tried(&model).await,
    };
    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Error: {error}");
            1
        }
    }
}

async fn list(json: bool) -> Result<(), String> {
    let settings = crate::settings::load_persisted_required()?;
    let all = commands::local_models_overview(settings.local_base_url).await?;
    if json {
        let text = serde_json::to_string_pretty(&all).map_err(|error| error.to_string())?;
        emit_stdout(&text);
        return Ok(());
    }
    for source in &all.sources {
        emit_stdout(source.name);
        for model in &source.models {
            let size = model.bytes.unwrap_or(0) as f64 / 1e9;
            let id = if model.id.is_empty() {
                &model.name
            } else {
                &model.id
            };
            emit_stdout(&format!("  {id}  {size:.1} GB"));
        }
    }
    for item in all
        .downloads
        .iter()
        .filter(|one| one.item.state != library::State::Done)
    {
        emit_stdout(&format!(
            "Unfinished: {} {}, {:.1} of {:.1} GB",
            item.item.model,
            item.item.label,
            item.received as f64 / 1e9,
            item.bytes as f64 / 1e9
        ));
    }
    if all.engine.supported && !all.engine.installed {
        emit_stdout("Pipeline’s own engine isn’t set up. Run `pipeline-cli models setup`.");
    }
    Ok(())
}

async fn setup() -> Result<(), String> {
    engine::install::install().await?;
    eprintln!("Pipeline can run models itself now.");
    Ok(())
}

async fn install(model: &str, version: Option<&str>) -> Result<(), String> {
    let found = commands::local_hub_page(model.to_owned()).await?;
    let versions = &found.page.versions;
    let chosen = match version {
        Some(label) => versions
            .iter()
            .find(|one| one.label.eq_ignore_ascii_case(label)),
        None => found.suggested.and_then(|at| versions.get(at)),
    };
    let Some(chosen) = chosen else {
        let sizes =
            |one: &hub::Version| format!("  {}  {:.1} GB", one.label, one.bytes as f64 / 1e9);
        let list: Vec<String> = versions.iter().map(sizes).collect();
        if list.is_empty() {
            let copies = found
                .page
                .copies
                .iter()
                .take(5)
                .map(|one| format!("  {}", one.id));
            let copies = copies.collect::<Vec<_>>().join("\n");
            return Err(format!(
                "This model has no file Pipeline can run. Copies that do:\n{copies}"
            ));
        }
        return Err(format!("Name one of its versions:\n{}", list.join("\n")));
    };
    let id = found.page.listing.id.clone();
    let label = chosen.label.clone();
    eprintln!(
        "Downloading {id} {label}, {:.1} GB. License: {}.",
        chosen.bytes as f64 / 1e9,
        found
            .page
            .listing
            .license
            .as_deref()
            .unwrap_or("not stated")
    );
    commands::local_model_download(id.clone(), label.clone()).await?;
    let mut said = 0;
    loop {
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        let all = library::list()?;
        let own = all
            .iter()
            .rev()
            .find(|one| one.item.model == id && one.item.label == label);
        let own = own.ok_or("The download was removed.")?;
        match own.item.state {
            library::State::Done => {
                eprintln!("{id} {label} is ready.");
                return Ok(());
            }
            library::State::Failed | library::State::Paused => {
                let why = own.item.problem.clone();
                return Err(why.unwrap_or_else(|| "The download was paused.".into()));
            }
            _ => {
                let share = own.received * 100 / own.bytes.max(1);
                if share >= said + 10 {
                    said = share;
                    eprintln!("{share}%");
                }
            }
        }
    }
}

async fn tried(model: &str) -> Result<(), String> {
    let settings = crate::settings::load_persisted_required()?;
    let result = local_check::run(&settings, model).await?;
    let say = |ok: bool, what: &str| {
        emit_stdout(&format!("{}  {what}", if ok { "yes" } else { "no " }));
    };
    say(result.finds, "Finds a fact in a long text");
    say(result.uses_tools, "Uses a tool and its result");
    say(result.keeps_format, "Answers in a set format");
    Ok(())
}
