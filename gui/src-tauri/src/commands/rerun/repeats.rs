//! Which finished steps a resumed review runs again, worked out before it is
//! queued so the researcher can decline. It compares the same keys as the
//! re-run itself, from the parent's saved files, and changes nothing.

use super::super::run_contract::{ExecutionContract, OrientationRecipe};
use super::files::{load_run_report_in, read_captured_text, read_run_file_in};
use super::{reuse, RerunPlan};
use crate::pipeline::{orient::SupportingInput, style_examples};
use std::collections::HashMap;
use std::path::Path;

/// What to tell the researcher, or None when every finished step is kept.
pub(super) fn notice(
    dir: &Path,
    parent: &crate::runs::RunManifest,
    plan: &RerunPlan,
) -> Result<Option<String>, String> {
    let Some(saved) = ExecutionContract::load(dir) else {
        return Ok(Some("Pipeline has no record of what this review's finished steps were made from, so every step will run again. It uses the saved copy of the document.".into()));
    };
    let settings = &plan.settings;
    let mut config = plan.workflow.document.config.clone();
    crate::pipeline_config::apply_agent_defaults(&mut config, settings);
    let report = load_run_report_in(dir)?;
    let note = crate::pipeline::author_note::normalize(parent.author_note.as_deref())?;
    let text = read_captured_text(
        dir,
        parent,
        crate::runs::captured_document_rel_path(dir, parent)?,
    )?;
    let supporting = config
        .extraction
        .extra_inputs
        .iter()
        .filter_map(|slot| Some((slot, parent.extra_inputs.get(&slot.key)?)))
        .map(|(slot, rel)| {
            Ok(SupportingInput {
                key: slot.key.clone(),
                text: read_captured_text(dir, parent, rel)?,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let recipe = OrientationRecipe::new(
        &config,
        settings,
        &parent.input_mode,
        &text,
        read_run_file_in(dir, "context/source-snapshot.json")
            .ok()
            .as_deref(),
        note.as_deref(),
        &saved.orientation_notes,
        &supporting,
    )?;
    let overview = config.makes_overview();
    let orientation = if overview {
        report.orientation.clone()
    } else {
        serde_json::json!({})
    };
    if overview {
        let usable =
            reuse::orientation_contract_error(&config, &orientation, &parent.input_mode).is_ok();
        if !usable || !saved.matches_orientation(&recipe, &orientation)? {
            let finished = report.step_outputs.iter().any(|output| !output.skipped);
            return Ok(finished.then(|| {
                format!(
                    "Every step will run again, including the finished ones, because {} changed since this review ran.",
                    recipe.changed_since(&saved)
                )
            }));
        }
    }
    let mut steps = crate::auto_review::materialize_config(&config, &orientation)?;
    crate::auto_review::apply_specialist_models(&mut steps, &config, settings);
    crate::pipeline_config::apply_agent_defaults(&mut steps, settings);
    style_examples::apply(&mut steps, style_examples::load(dir).as_deref());
    // A secret's value is not saved, so its steps have no key and always repeat.
    let variables: HashMap<_, _> = parent.variables.clone();
    let current = ExecutionContract::build(
        &steps,
        settings,
        &recipe,
        &orientation,
        saved.orientation_notes.clone(),
        note.as_deref(),
        &variables,
        &parent.extra_inputs,
        &parent.artifacts,
    )?;
    let kept_when = |changed: &std::collections::HashSet<String>| {
        let quiet: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        reuse::select_reusable_outputs(
            &quiet,
            &parent.run_id,
            dir,
            &steps,
            &report,
            false,
            changed,
            None,
            true,
        )
    };
    let expected = kept_when(&Default::default());
    let kept = kept_when(&current.changed_steps(Some(&saved)));
    let repeated: Vec<&str> = steps
        .steps
        .iter()
        .filter(|step| expected.contains_key(&step.id) && !kept.contains_key(&step.id))
        .filter(|step| !crate::pipeline::executor::bookkeeping(step))
        .map(|step| step.label.as_str())
        .collect();
    Ok(match repeated.as_slice() {
        [] => None,
        [one] => Some(format!("One finished step will run again, because its model, instructions or inputs, or a Pipeline check, changed or were not saved: {one}.")),
        many => Some(format!(
            "{} finished steps will run again, because their model, instructions or inputs, or a Pipeline check, changed or were not saved: {}.",
            many.len(),
            named(many)
        )),
    })
}

/// "A, B and C", or the first three and how many more.
fn named(labels: &[&str]) -> String {
    let (shown, last) = if labels.len() > 4 {
        (&labels[..3], format!("{} more", labels.len() - 3))
    } else {
        let (last, shown) = labels.split_last().expect("at least two labels");
        (shown, (*last).to_string())
    };
    format!("{} and {last}", shown.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline_config::StepConfig;

    fn step(id: &str, after: &[&str]) -> StepConfig {
        StepConfig {
            id: id.into(),
            label: format!("Label {id}"),
            enabled: true,
            prompt: format!("Assess {id}"),
            after: after.iter().map(|id| id.to_string()).collect(),
            ..Default::default()
        }
    }

    /// A partial run of three steps, the last unfinished, and its Resume.
    fn partial(root: &Path) -> (std::path::PathBuf, crate::runs::RunManifest, RerunPlan) {
        let mut plan = RerunPlan::fixture();
        plan.settings.preferred_provider = "codex".into();
        plan.workflow.document.config.orientation_prompt = "Name the topic: {input_text}".into();
        plan.workflow.document.config.orientation_schema = None;
        plan.workflow.document.config.steps =
            vec![step("a", &[]), step("b", &["a"]), step("c", &["b"])];
        let mut config = plan.workflow.document.config.clone();
        crate::pipeline_config::apply_agent_defaults(&mut config, &plan.settings);
        let orientation = serde_json::json!({"topic":"trade"});
        let mut writer = crate::runs::RunWriter::create_in(root, "parent").unwrap();
        writer
            .add_text(
                crate::runs::DOCUMENT_TEXT_PATH,
                "Document",
                "document",
                "draft",
            )
            .unwrap();
        let recipe = OrientationRecipe::new(
            &config,
            &plan.settings,
            "document",
            "draft",
            None,
            None,
            &[],
            &[],
        )
        .unwrap();
        let none = HashMap::new();
        ExecutionContract::build(
            &config,
            &plan.settings,
            &recipe,
            &orientation,
            vec![],
            None,
            &none,
            &none,
            writer.artifacts(),
        )
        .unwrap()
        .save(&mut writer, std::iter::empty())
        .unwrap();
        let output = |id: &str| crate::models::StepOutput {
            step_id: id.into(),
            step_label: format!("Label {id}"),
            raw_text: format!("Result {id}"),
            ..Default::default()
        };
        let report = crate::models::PipelineReport {
            orientation,
            step_outputs: vec![output("a"), output("b")],
            stage_usage: Vec::new(),
            failed_steps: Vec::new(),
            products: Default::default(),
            quality: Default::default(),
            referee_reports: Vec::new(),
            editor: None,
            report_date: chrono::Local::now().date_naive(),
            paper_hash: "test".into(),
        };
        let report = serde_json::to_string(&report).unwrap();
        writer
            .add_text("report.json", "Report", "report", &report)
            .unwrap();
        let dir = writer.dir().to_owned();
        let manifest = writer
            .finish(crate::runs::RunFinishMeta {
                input_mode: "document".into(),
                status: "partial".into(),
                ..Default::default()
            })
            .unwrap();
        (dir, manifest, plan)
    }

    #[test]
    fn resume_says_which_finished_steps_repeat_and_why() {
        let root = tempfile::tempdir().unwrap();
        let (dir, manifest, mut plan) = partial(root.path());
        let said = |plan: &RerunPlan| notice(&dir, &manifest, plan).unwrap();
        assert_eq!(said(&plan), None);

        // The backup changes who answers only when the plan is used up.
        plan.settings.usage_limit_fallback_agent = "claude".into();
        assert_eq!(said(&plan), None);

        // The unfinished step runs anyway, so it isn't counted.
        plan.workflow.document.config.steps[1].prompt = "Assess the proofs".into();
        assert_eq!(
            said(&plan).as_deref(),
            Some("One finished step will run again, because its model, instructions or inputs, or a Pipeline check, changed or were not saved: Label b.")
        );
        plan.workflow.document.config.steps[0].prompt = "Assess the data".into();
        let both = said(&plan).unwrap();
        assert!(
            both.starts_with("2 finished steps will run again"),
            "{both}"
        );
        assert!(both.ends_with("Label a and Label b."), "{both}");

        plan.settings.preferred_provider = "claude".into();
        let all = said(&plan).unwrap();
        assert!(all.starts_with("Every step will run again"), "{all}");
        assert!(all.contains("the planning model"), "{all}");

        std::fs::remove_file(dir.join("context/execution-contract.json")).unwrap();
        assert!(said(&plan).unwrap().contains("no record"));
    }

    #[test]
    fn a_long_list_of_steps_is_shortened() {
        assert_eq!(named(&["A", "B", "C", "D"]), "A, B, C and D");
        assert_eq!(named(&["A", "B", "C", "D", "E"]), "A, B, C and 2 more");
    }
}
