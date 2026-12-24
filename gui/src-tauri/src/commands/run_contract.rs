//! Review-owned identities for orientation, expanded steps and captured inputs.
//! Store digests, never expanded secret variables. A missing or unknown record
//! makes an old run readable and rerunnable, but supplies no proof of reuse.
//! A key covers what a result was made from. The usage-limit backup is not in
//! it: each result already records who answered. Nor is the app version, so an
//! update doesn't repeat finished work. A Pipeline check's key has the code
//! that runs it, because the checks after it read its result with today's code.
use super::{rerun::files::read_run_file_in, stable_content_fingerprint};
use crate::pipeline::orient;
use crate::pipeline_config::{
    ArtifactSelector, NamedInputArtifactPart, Phase, PipelineConfig, PrimaryArtifactPart,
};
use crate::{
    runs::{ArtifactEntry, RunWriter},
    settings::Settings,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::Path,
};

const PATH: &str = "context/execution-contract.json";
const VERSION: u8 = 2;
/// Raise this only when a change to how Pipeline builds prompts or reads
/// responses makes results saved under the old number unusable. Every
/// unfinished review then runs its steps again. Workflow prompts, schemas,
/// reviewer instructions and the code of Pipeline's checks are in the keys
/// already.
const REVISION: u32 = 1;
/// Version 1 records had the app version and the backup in every key. These are
/// the releases that made them, so the list is history: a new release doesn't
/// change it. Empty it when raising `REVISION`.
const VERSION_1_RELEASES: [&str; 5] = ["1.8.4", "1.8.3", "1.8.2", "1.8.1", "1.8.0"];
pub(super) const BASE_BUNDLE: &str = "context/document_base.json";

pub(super) fn save_base_bundle(
    writer: &mut RunWriter,
    bundle: &crate::document_bundle::DocumentBundle,
) -> Result<(), String> {
    save_base_bundle_json(writer, &bundle.to_json_pretty()?)
}

/// [`save_base_bundle`] for a bundle the caller already serialized.
pub(super) fn save_base_bundle_json(writer: &mut RunWriter, json: &str) -> Result<(), String> {
    writer.add_text(BASE_BUNDLE, "Document before orientation", "document", json)
}

fn digest<T: Serialize>(value: &T) -> Result<String, String> {
    stable_content_fingerprint(value).map_err(|e| format!("Could not identify Review inputs: {e}"))
}

fn provider(
    settings: &Settings,
    id: &str,
    selection: Option<crate::settings::ModelSelection>,
    effort: String,
) -> serde_json::Value {
    serde_json::json!({"provider":id,"transport":settings.model_transport(id),"model":selection.unwrap_or_else(|| settings.model_selection(id)),"effort":effort,
        "endpoint_digest":(id == "local").then(||format!("{:x}",Sha256::digest(settings.local_base_url.as_bytes())))})
}
fn fallback(settings: &Settings) -> Option<serde_json::Value> {
    settings.usage_limit_fallback_agent().map(|id| {
        provider(
            settings,
            id,
            settings.usage_limit_fallback_model_selection(id),
            settings.usage_limit_fallback_effort(id),
        )
    })
}

/// What the orientation or one step was made from, apart from the revision.
type Identity = Vec<serde_json::Value>;

fn key_of(identity: &[serde_json::Value]) -> Result<String, String> {
    let mut parts = vec![serde_json::json!(REVISION)];
    parts.extend_from_slice(identity);
    digest(&parts)
}

fn json<T: Serialize>(value: &T) -> Result<serde_json::Value, String> {
    serde_json::to_value(value).map_err(|e| format!("Could not identify Review inputs: {e}"))
}

pub(super) struct OrientationRecipe {
    pub template: String,
    pub schema: Option<serde_json::Value>,
    key: String,
    plan: serde_json::Value,
    /// The plan, note and quality notes as version 1 records identified them,
    /// without the backup. None when such a record can't prove a match.
    version_1: Option<Identity>,
}

impl OrientationRecipe {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        config: &PipelineConfig,
        settings: &Settings,
        mode: &str,
        text: &str,
        source_record: Option<&str>,
        note: Option<&str>,
        quality_notes: &[String],
        supporting: &[orient::SupportingInput],
    ) -> Result<Self, String> {
        // No overview: the key says so, and doesn't follow the planning model.
        // Adding a model step later changes it, which makes the overview then.
        if !config.makes_overview() {
            let plan = serde_json::json!({ "overview": false });
            return Ok(Self {
                template: String::new(),
                schema: None,
                key: digest(&plan)?,
                plan,
                version_1: None,
            });
        }
        let template = match orient::resolve_survey_template(&config.orientation_prompt, mode) {
            Some(template) => template,
            None => crate::prompts::load_prompt("orientation").map_err(|e| e.to_string())?,
        };
        let schema = orient::resolve_survey_schema(
            &config.orientation_prompt,
            config.orientation_schema.as_ref(),
            mode,
        );
        let resolved = schema
            .as_ref()
            .map(crate::auto_review::resolve_schema_catalogs)
            .transpose()?;
        let automatic = crate::auto_review::uses_auto_review_contract(config);
        let expanded = if automatic {
            crate::auto_review::expand_orientation_prompt(&template)
        } else {
            template.clone()
        };
        let agent = settings.orientation_agent();
        let mut plan = serde_json::json!({
            "template": expanded,
            "schema": resolved,
            "model": provider(settings, agent, settings.orientation_model_selection(agent), settings.orientation_effort(agent)),
            "mode": mode,
            "document_digest": format!("{:x}",Sha256::digest(text.as_bytes())),
            "source_record_digest": source_record.map(|r|format!("{:x}",Sha256::digest(r.as_bytes()))),
        });
        // Only indexed planning reads supporting texts. Even an empty list
        // must differ from an older record that did not identify its inputs.
        if orient::uses_manuscript_index(schema.as_ref()) {
            plan["supporting_inputs"] = orient::SupportingInput::identities(supporting);
        }
        let note = json(&note)?;
        let quality_notes = json(&quality_notes)?;
        // A template that lists the reviewers carries the descriptions the
        // planner chose from. Another needs them named here, and an earlier
        // record can't say which it had.
        let lists_reviewers = ["{subject_catalog}", "{method_catalog}"]
            .iter()
            .all(|catalog| template.contains(catalog));
        let version_1 = (!automatic || lists_reviewers)
            .then(|| vec![plan.clone(), note.clone(), quality_notes.clone()]);
        if automatic {
            plan["reviewers"] = digest(&crate::auto_review::registry::cards())?.into();
        }
        Ok(Self {
            template,
            schema,
            key: key_of(&[plan.clone(), note, quality_notes])?,
            plan,
            version_1,
        })
    }

    fn matches(&self, saved: &ExecutionContract) -> Result<bool, String> {
        if saved.version == VERSION || saved.orientation == self.key {
            return Ok(saved.orientation == self.key);
        }
        let Some([plan, note, notes]) = self.version_1.as_deref() else {
            return Ok(false);
        };
        // The record kept the backup it was made with.
        let mut plan = plan.clone();
        plan["backup"] = saved.plan["orientation"]["backup"].clone();
        for release in VERSION_1_RELEASES {
            if digest(&(release, &plan, note, notes))? == saved.orientation {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Why the plan saved with an earlier run can't be used again.
    pub fn changed_since(&self, saved: &ExecutionContract) -> &'static str {
        if saved.plan["orientation"]["model"] != self.plan["model"] {
            "the planning model or its settings"
        } else {
            "the planning instructions"
        }
    }
}

#[derive(Serialize, Deserialize)]
pub(super) struct ExecutionContract {
    version: u8,
    orientation: String,
    orientation_response: String,
    pub orientation_notes: Vec<String>,
    steps: BTreeMap<String, Option<String>>,
    // The resolved materialization is for inspection. Resume compares signatures
    // and executes a freshly validated plan, never executable rules read here.
    #[serde(default)]
    plan: serde_json::Value,
    reused_from: BTreeMap<String, String>,
    /// What each keyed step was made from, for comparison with earlier records.
    #[serde(skip)]
    identities: BTreeMap<String, Identity>,
    /// The usage-limit backup now, which version 1 keys included.
    #[serde(skip)]
    backup: serde_json::Value,
}

impl ExecutionContract {
    pub fn load(dir: &Path) -> Option<Self> {
        serde_json::from_str::<Self>(&read_run_file_in(dir, PATH).ok()?)
            .ok()
            .filter(|c| (1..=VERSION).contains(&c.version))
    }
    pub fn matches_orientation(
        &self,
        recipe: &OrientationRecipe,
        value: &serde_json::Value,
    ) -> Result<bool, String> {
        Ok(self.orientation_response == digest(value)? && recipe.matches(self)?)
    }
    /// Steps whose saved results in `parent` can't be used again. A key that
    /// can't be compared counts as changed.
    pub fn changed_steps(&self, parent: Option<&Self>) -> HashSet<String> {
        self.steps
            .iter()
            .filter(|(id, key)| {
                let (Some(key), Some(parent)) = (key.as_ref(), parent) else {
                    return true;
                };
                let Some(saved) = parent.steps.get(*id).and_then(Option::as_ref) else {
                    return true;
                };
                key != saved && !self.matches_version_1(parent, id, saved)
            })
            .map(|(id, _)| id.clone())
            .collect()
    }
    fn matches_version_1(&self, parent: &Self, id: &str, saved: &str) -> bool {
        let (1, Some([effective, parallel, bindings, note, cache])) =
            (parent.version, self.identities.get(id).map(Vec::as_slice))
        else {
            return false;
        };
        // The backup in the record's plan, which every step shared. A run
        // that made no overview kept none, so try the two likely ones.
        let backups = match parent.plan["orientation"].get("backup") {
            Some(backup) => vec![backup],
            None => vec![&serde_json::Value::Null, &self.backup],
        };
        VERSION_1_RELEASES.iter().any(|release| {
            backups.iter().any(|backup| {
                digest(&(release, effective, parallel, bindings, note, backup, cache)).as_deref()
                    == Ok(saved)
            })
        })
    }
    pub fn save(
        &mut self,
        writer: &mut RunWriter,
        reused: impl Iterator<Item = (String, String)>,
    ) -> Result<(), String> {
        self.reused_from.extend(reused);
        writer.add_text(
            PATH,
            "Effective workflow and reused steps",
            "context",
            &serde_json::to_string_pretty(self).map_err(|e| e.to_string())?,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build(
        config: &PipelineConfig,
        settings: &Settings,
        orientation: &OrientationRecipe,
        response: &serde_json::Value,
        orientation_notes: Vec<String>,
        note: Option<&str>,
        variables: &HashMap<String, String>,
        named: &HashMap<String, String>,
        artifacts: &[ArtifactEntry],
    ) -> Result<Self, String> {
        let artifact_digest = |rel: &str| {
            artifacts
                .iter()
                .find(|entry| entry.rel_path == rel)
                .map(|entry| entry.sha256.as_str())
        };
        let mut identities = BTreeMap::new();
        let mut steps = BTreeMap::new();
        let mut effective_steps = Vec::new();
        let response_key = digest(response)?;
        let source_record = artifact_digest("context/source-snapshot.json");
        let document = artifact_digest(crate::runs::DOCUMENT_TEXT_PATH);
        let bundle = artifact_digest("context/document_bundle.json");
        for step in config.steps.iter().filter(|s| s.enabled) {
            let mut inputs = Vec::new();
            for selector in &step.context.include {
                match selector {
                    ArtifactSelector::Primary { parts } => {
                        for part in parts {
                            match part {
                                PrimaryArtifactPart::Source => inputs.push(source_record),
                                PrimaryArtifactPart::Text => {
                                    inputs.push(document);
                                    inputs.push(bundle);
                                }
                                PrimaryArtifactPart::Structure | PrimaryArtifactPart::Visuals => {
                                    inputs.push(bundle)
                                }
                            }
                        }
                    }
                    ArtifactSelector::NamedInput { key, parts } => {
                        if parts.contains(&NamedInputArtifactPart::Text) {
                            inputs.push(named.get(key).and_then(|path| artifact_digest(path)));
                        }
                        if parts.contains(&NamedInputArtifactPart::Source) {
                            inputs.push(artifact_digest(&format!(
                                "named-sources/{}/context/source-snapshot.json",
                                crate::pipeline::executor::step_slug(key)
                            )));
                        }
                    }
                    ArtifactSelector::Survey => inputs.push(Some(&response_key)),
                    ArtifactSelector::Step { .. } => {} // changed producers invalidate their transitive consumers
                }
            }
            if step.kind == crate::pipeline_config::StepKind::Analyzer
                || step.for_each.as_ref().is_some_and(|f| f.artifact.is_none())
            {
                inputs.extend([document, bundle, source_record]);
            }
            let model = step.kind.is_model();
            let parallel = (model && step.phase == Phase::Parallel)
                .then_some(&config.parallel_context_template);
            let mut bindings = BTreeMap::new();
            let mut has_secret = false;
            for var in &config.variables {
                let consumes = |text: &str| {
                    text.split("{var:").skip(1).any(|tail| {
                        tail.split_once('}')
                            .is_some_and(|(key, _)| key.trim() == var.key)
                    })
                };
                if consumes(&step.prompt)
                    || consumes(&step.system_prompt)
                    || parallel.is_some_and(|t| consumes(t))
                {
                    if var.secret {
                        has_secret = true;
                    } else {
                        bindings.insert(&var.key, variables.get(&var.key));
                    }
                }
            }
            let agents: Vec<_> = step
                .agents
                .iter()
                .map(|id| {
                    provider(
                        settings,
                        id,
                        step.model_selection_for(settings, id),
                        step.effort_for(settings, id),
                    )
                })
                .collect();
            let merge = (step.agents.len() > 1 && config.merge.enabled).then(|| {
                let (agent, selection, effort) = config.merge.call_policy(settings);
                (
                    &config.merge,
                    provider(settings, &agent, Some(selection), effort),
                )
            });
            let schema = step
                .output_schema
                .as_ref()
                .map(crate::pipeline::structured::resolve_schema_reference)
                .transpose()?;
            let mut effective = serde_json::json!({"step": step,"resolved_schema":schema.as_ref().filter(|schema|Some(*schema)!=step.output_schema.as_ref()),
                "agents":agents,"merge":merge,"selected_input_digests":inputs,"uses_reentered_secret":has_secret});
            // A check lists as many items as the step that fans out over it runs.
            if let Some(limit) = (!model)
                .then(|| crate::pipeline::executor::fan_out_limit(step, &config.steps))
                .flatten()
            {
                effective["fan_out_limit"] = serde_json::json!(limit);
            }
            // Version 1 records had no such part, so they never match a check.
            if let Some(check) = &step.analyzer {
                effective["code"] = crate::pipeline::analyzers::registry::code(&check.id).into();
            }
            let key = if has_secret {
                None
            } else {
                let identity = vec![
                    effective.clone(),
                    json(&parallel)?,
                    json(&bindings)?,
                    json(&model.then_some(note))?,
                    json(&(model && config.context_cache.enabled))?,
                ];
                let key = key_of(&identity)?;
                identities.insert(step.id.clone(), identity);
                Some(key)
            };
            effective_steps.push(effective);
            steps.insert(step.id.clone(), key);
        }
        Ok(Self {
            version: VERSION,
            orientation: orientation.key.clone(),
            orientation_response: response_key,
            orientation_notes,
            steps,
            plan: serde_json::json!({
                "orientation":orientation.plan,
                "parallel_context_template":config.parallel_context_template,
                "steps":effective_steps
            }),
            reused_from: BTreeMap::new(),
            identities,
            backup: json(&fallback(settings))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline_config::{AnalyzerSpec, StepConfig, StepKind};

    #[test]
    fn automatic_planning_tracks_the_order_and_contents_of_selected_inputs() {
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.orientation_schema = Some(crate::auto_review::orientation_schema());
        let settings = Settings::default();
        let key = |supporting: &[orient::SupportingInput]| {
            let recipe = OrientationRecipe::new(
                &config,
                &settings,
                "document",
                "draft",
                None,
                None,
                &[],
                supporting,
            )
            .unwrap();
            assert!(!recipe.plan.to_string().contains("appendix text"));
            recipe.key
        };
        let mut inputs = [
            orient::SupportingInput {
                key: "appendix".into(),
                text: "appendix text".into(),
            },
            orient::SupportingInput {
                key: "code".into(),
                text: "scripts".into(),
            },
        ];
        let original = key(&inputs);
        assert_eq!(original, key(&inputs));
        assert_ne!(original, key(&inputs[1..]));
        assert_ne!(original, key(&[]));
        inputs.swap(0, 1);
        assert_ne!(original, key(&inputs));
        inputs.swap(0, 1);
        inputs[0].text.push('!');
        assert_ne!(original, key(&inputs));
    }

    #[test]
    fn changed_instructions_invalidate_only_their_consumers() {
        let root = tempfile::tempdir().unwrap();
        let mut writer = RunWriter::create_in(root.path(), "original").unwrap();
        let settings = Settings::default();
        let mut workflow = crate::pipeline_config::workflow_template().unwrap().config;
        workflow.orientation_prompt = "Identify the central claims: {input_text}".into();
        workflow.steps = vec![
            StepConfig {
                id: "check".into(),
                kind: StepKind::Analyzer,
                enabled: true,
                analyzer: Some(AnalyzerSpec {
                    id: "reference_audit".into(),
                    version: 1,
                    options: serde_json::json!({"network":false}),
                }),
                ..Default::default()
            },
            StepConfig {
                id: "summary".into(),
                enabled: true,
                after: vec!["check".into()],
                ..Default::default()
            },
            StepConfig {
                id: "separate".into(),
                enabled: true,
                prompt: "Assess figures".into(),
                ..Default::default()
            },
        ];
        let recipe = |config: &PipelineConfig| {
            OrientationRecipe::new(config, &settings, "document", "draft", None, None, &[], &[])
                .unwrap()
        };
        let response = serde_json::json!({"topic":"trade"});
        let inputs = HashMap::new();
        let build = |cfg: &PipelineConfig, w: &RunWriter| {
            ExecutionContract::build(
                cfg,
                &settings,
                &recipe(cfg),
                &response,
                vec![],
                None,
                &inputs,
                &inputs,
                w.artifacts(),
            )
            .unwrap()
        };
        let mut old = build(&workflow, &writer);
        old.save(&mut writer, std::iter::empty()).unwrap();
        let parent = ExecutionContract::load(writer.dir()).unwrap();
        assert!(parent
            .matches_orientation(&recipe(&workflow), &response)
            .unwrap());
        workflow.steps[0].analyzer.as_mut().unwrap().options = serde_json::json!({"network":true});
        let new = build(&workflow, &writer);
        let changed = new.changed_steps(Some(&parent));
        assert_eq!(changed, HashSet::from(["check".to_string()]));
        assert_eq!(
            crate::pipeline::executor::dependents_of(&workflow, &changed),
            HashSet::from(["summary".to_string()])
        );
        assert_eq!(new.changed_steps(None).len(), 3); // older run
        workflow.orientation_prompt = "Prioritize identification: {input_text}".into();
        assert!(!parent
            .matches_orientation(&recipe(&workflow), &response)
            .unwrap());
        workflow.orientation_prompt = "Identify the central claims: {input_text}".into();
        assert!(!parent
            .matches_orientation(&recipe(&workflow), &serde_json::json!({}))
            .unwrap());
    }

    #[test]
    fn a_new_fan_out_limit_repeats_the_check_that_lists_the_items() {
        let root = tempfile::tempdir().unwrap();
        let writer = RunWriter::create_in(root.path(), "limit").unwrap();
        let settings = Settings::default();
        let mut workflow = crate::pipeline_config::workflow_template().unwrap().config;
        let mut compare = StepConfig {
            id: "compare".into(),
            enabled: true,
            phase: Phase::Parallel,
            prompt: "Compare {item}".into(),
            ..Default::default()
        };
        compare.for_each = Some(crate::pipeline_config::ForEach {
            glob: String::new(),
            max: 20,
            artifact: Some(crate::pipeline_config::ForEachArtifact {
                step: "plan".into(),
                pointer: "/items".into(),
            }),
        });
        workflow.steps = vec![
            StepConfig {
                id: "plan".into(),
                kind: StepKind::Analyzer,
                enabled: true,
                analyzer: Some(AnalyzerSpec {
                    id: "paper_code_plan".into(),
                    version: 1,
                    options: serde_json::Value::Null,
                }),
                ..Default::default()
            },
            compare,
        ];
        let recipe = OrientationRecipe::new(
            &workflow,
            &settings,
            "document",
            "draft",
            None,
            None,
            &[],
            &[],
        )
        .unwrap();
        let response = serde_json::json!({});
        let inputs = HashMap::new();
        let build = |cfg: &PipelineConfig| {
            ExecutionContract::build(
                cfg,
                &settings,
                &recipe,
                &response,
                vec![],
                None,
                &inputs,
                &inputs,
                writer.artifacts(),
            )
            .unwrap()
        };
        let parent = build(&workflow);
        workflow.steps[1].for_each.as_mut().unwrap().max = 40;
        let changed = build(&workflow).changed_steps(Some(&parent));
        assert_eq!(
            changed,
            HashSet::from(["plan".to_string(), "compare".to_string()])
        );
    }

    #[test]
    fn a_reentered_secret_never_proves_reuse() {
        let root = tempfile::tempdir().unwrap();
        let writer = RunWriter::create_in(root.path(), "secret").unwrap();
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.variables = vec![serde_json::from_value(
            serde_json::json!({"key":"key","label":"Key","kind":"text","secret":true}),
        )
        .unwrap()];
        config.steps[0].prompt = "Use {var: key }".into();
        let s = Settings::default();
        let recipe =
            OrientationRecipe::new(&config, &s, "document", "draft", None, None, &[], &[]).unwrap();
        let secret = HashMap::from([("key".into(), "secret-value".into())]);
        let c = ExecutionContract::build(
            &config,
            &s,
            &recipe,
            &serde_json::json!({}),
            vec![],
            None,
            &secret,
            &HashMap::new(),
            writer.artifacts(),
        )
        .unwrap();
        assert!(c.changed_steps(Some(&c)).contains(&config.steps[0].id));
        assert!(!serde_json::to_string(&c).unwrap().contains("secret-value"));
    }
    /// A workflow with a check, a reviewer and planning, as `settings` runs it.
    fn recorded(settings: &Settings, prompt: &str) -> (OrientationRecipe, ExecutionContract) {
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.orientation_prompt = "Identify the central claims: {input_text}".into();
        config.steps = vec![
            StepConfig {
                id: "check".into(),
                kind: StepKind::Analyzer,
                enabled: true,
                analyzer: Some(AnalyzerSpec {
                    id: "reference_audit".into(),
                    version: 1,
                    options: serde_json::json!({"network":false}),
                }),
                ..Default::default()
            },
            StepConfig {
                id: "claims".into(),
                enabled: true,
                phase: Phase::Parallel,
                prompt: prompt.into(),
                ..Default::default()
            },
        ];
        crate::pipeline_config::apply_agent_defaults(&mut config, settings);
        let recipe = OrientationRecipe::new(
            &config,
            settings,
            "document",
            "draft",
            None,
            Some("Look at the tables"),
            &["Two pages were scanned".into()],
            &[],
        )
        .unwrap();
        let contract = ExecutionContract::build(
            &config,
            settings,
            &recipe,
            &serde_json::json!({"topic":"trade"}),
            vec!["Two pages were scanned".into()],
            Some("Look at the tables"),
            &HashMap::new(),
            &HashMap::new(),
            &[],
        )
        .unwrap();
        (recipe, contract)
    }

    fn with_backup(backup: &str) -> Settings {
        Settings {
            preferred_provider: "codex".into(),
            usage_limit_fallback_agent: backup.into(),
            ..Default::default()
        }
    }

    /// The record an earlier release saved for the same work. It didn't say
    /// which code ran a check.
    fn version_1(settings: &Settings, prompt: &str, release: &str) -> ExecutionContract {
        let (recipe, mut contract) = recorded(settings, prompt);
        let backup = json(&fallback(settings)).unwrap();
        let [plan, note, notes] = recipe.version_1.as_deref().unwrap() else {
            panic!("the plan, note and quality notes");
        };
        let mut plan = plan.clone();
        plan["backup"] = backup.clone();
        contract.version = 1;
        contract.orientation = digest(&(release, &plan, note, notes)).unwrap();
        contract.plan["orientation"] = plan;
        for (id, identity) in &contract.identities {
            let [effective, parallel, bindings, note, cache] = identity.as_slice() else {
                panic!("five parts");
            };
            let mut effective = effective.clone();
            effective.as_object_mut().unwrap().remove("code");
            let backup = if id == "check" {
                &serde_json::Value::Null
            } else {
                &backup
            };
            let key = digest(&(release, &effective, parallel, bindings, note, backup, cache));
            contract.steps.insert(id.clone(), Some(key.unwrap()));
        }
        serde_json::from_str(&serde_json::to_string(&contract).unwrap()).unwrap()
    }

    #[test]
    fn a_new_usage_limit_backup_keeps_finished_work() {
        let response = serde_json::json!({"topic":"trade"});
        let (_, before) = recorded(&with_backup(""), "Check {input_text}");
        let (recipe, after) = recorded(&with_backup("claude"), "Check {input_text}");
        assert!(with_backup("claude").usage_limit_fallback_agent().is_some());
        assert!(before.matches_orientation(&recipe, &response).unwrap());
        assert!(after.changed_steps(Some(&before)).is_empty());
    }

    #[test]
    fn a_check_runs_again_when_its_code_changed() {
        let settings = with_backup("");
        let (_, now) = recorded(&settings, "Check {input_text}");
        let (_, mut before) = recorded(&settings, "Check {input_text}");
        assert!(now.changed_steps(Some(&before)).is_empty());
        let mut identity = before.identities["check"].clone();
        assert!(identity[0]["code"].is_string());
        assert!(before.identities["claims"][0].get("code").is_none());
        identity[0]["code"] = "the code of an earlier release".into();
        before
            .steps
            .insert("check".into(), Some(key_of(&identity).unwrap()));
        assert_eq!(
            now.changed_steps(Some(&before)),
            HashSet::from(["check".to_string()])
        );
    }

    #[test]
    fn records_from_earlier_releases_still_prove_reuse() {
        let response = serde_json::json!({"topic":"trade"});
        for (saved, now) in [
            ("", ""),
            ("", "claude"),
            ("claude", ""),
            ("claude", "claude"),
        ] {
            let old = version_1(&with_backup(saved), "Check {input_text}", "1.8.3");
            let (recipe, new) = recorded(&with_backup(now), "Check {input_text}");
            assert!(old.matches_orientation(&recipe, &response).unwrap());
            // An earlier release may have run the check with other code.
            assert_eq!(
                new.changed_steps(Some(&old)),
                HashSet::from(["check".to_string()]),
                "{saved} {now}"
            );

            // Different instructions or another model are still different work.
            let (_, edited) = recorded(&with_backup(now), "Check the proofs in {input_text}");
            assert_eq!(edited.changed_steps(Some(&old)).len(), 2);
            let other = Settings {
                preferred_provider: "claude".into(),
                ..with_backup("")
            };
            let (recipe, other) = recorded(&other, "Check {input_text}");
            assert!(!old.matches_orientation(&recipe, &response).unwrap());
            assert_eq!(
                recipe.changed_since(&old),
                "the planning model or its settings"
            );
            assert_eq!(other.changed_steps(Some(&old)).len(), 2);
        }
        // A release whose results were never comparable proves nothing.
        let unknown = version_1(&with_backup(""), "Check {input_text}", "1.7.0");
        let (recipe, new) = recorded(&with_backup(""), "Check {input_text}");
        assert!(!unknown.matches_orientation(&recipe, &response).unwrap());
        assert_eq!(new.changed_steps(Some(&unknown)).len(), 2);
    }

    #[test]
    fn a_plan_made_without_the_catalog_in_its_template_names_the_reviewers() {
        let mut config = crate::pipeline_config::workflow_template().unwrap().config;
        config.orientation_schema = Some(crate::auto_review::orientation_schema());
        let recipe = |config: &PipelineConfig| {
            OrientationRecipe::new(
                config,
                &Settings::default(),
                "document",
                "draft",
                None,
                None,
                &[],
                &[],
            )
            .unwrap()
        };
        config.orientation_prompt = crate::auto_review::orientation_prompt();
        let listed = recipe(&config);
        assert!(listed.plan["reviewers"].is_string());
        assert!(listed.version_1.is_some());
        config.orientation_prompt = "Choose reviewers for {input_text}".into();
        let unlisted = recipe(&config);
        assert!(unlisted.plan["reviewers"].is_string());
        assert!(unlisted.version_1.is_none());
    }
}
