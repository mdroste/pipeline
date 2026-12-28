//! The saved workflow document: its strict shape, its fingerprint and the schema
//! that describes it.

use super::{
    apply_agent_defaults, validate_enabled_sequential_step, validation, wire_implicit_context,
    ArtifactSelector, ContextCacheConfig, ExportEnvelope, ExtractionConfig, MergeConfig,
    OutputConfig, Phase, PipelineConfig, PrimaryArtifactPart, ProfileData, StepArtifactPart,
    StepConfig, StepContext, CURRENT_SCHEMA_VERSION,
};
use serde::Serialize;
use std::sync::LazyLock;

/// A validated, normalized, portable workflow. The canonical JSON is the
/// immutable representation embedded in run artifacts and hashed for
/// provenance; it never includes user settings or credentials.
#[derive(Debug, Clone)]
pub struct WorkflowDocument {
    pub schema_version: u32,
    pub name: String,
    pub config: PipelineConfig,
    pub canonical_json: String,
    pub fingerprint: String,
}

impl WorkflowDocument {
    pub fn from_profile_data(profile: ProfileData) -> Result<Self, String> {
        validation::validate_profile_data(&profile)?;
        validate_enabled_sequential_step(&profile.steps)?;
        let name = profile.name.clone();
        let config: PipelineConfig = profile.clone().into();
        let envelope = ExportEnvelope::Profile {
            schema_version: CURRENT_SCHEMA_VERSION,
            name: profile.name,
            steps: profile.steps,
            merge: profile.merge,
            outputs: profile.outputs,
            context_cache: profile.context_cache,
            use_orientation: true,
            orientation_prompt: profile.orientation_prompt,
            orientation_schema: profile.orientation_schema,
            extraction: profile.extraction,
            parallel_context_template: profile.parallel_context_template,
            variables: profile.variables,
        };
        let canonical_json = canonical_pretty_json(&envelope)?;
        let fingerprint = workflow_fingerprint(canonical_json.as_bytes());
        Ok(Self {
            schema_version: CURRENT_SCHEMA_VERSION,
            name,
            config,
            canonical_json,
            fingerprint,
        })
    }
}

fn workflow_fingerprint(bytes: &[u8]) -> String {
    format!("sha256:{}", crate::sha256::hex(bytes))
}

fn sort_json(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(object) => {
            let mut entries = std::mem::take(object).into_iter().collect::<Vec<_>>();
            entries.sort_by(|(left, _), (right, _)| left.cmp(right));
            for (key, mut child) in entries {
                sort_json(&mut child);
                object.insert(key, child);
            }
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(sort_json),
        _ => {}
    }
}

fn canonical_pretty_json<T: Serialize>(value: &T) -> Result<String, String> {
    let mut value = serde_json::to_value(value)
        .map_err(|error| format!("Could not normalize workflow: {error}"))?;
    sort_json(&mut value);
    let mut encoded = serde_json::to_string_pretty(&value)
        .map_err(|error| format!("Could not encode workflow: {error}"))?;
    encoded.push('\n');
    Ok(encoded)
}

fn object<'a>(
    value: &'a serde_json::Value,
    path: &str,
) -> Result<&'a serde_json::Map<String, serde_json::Value>, String> {
    value
        .as_object()
        .ok_or_else(|| format!("{path} must be a JSON object"))
}

fn reject_unknown(value: &serde_json::Value, path: &str, allowed: &[&str]) -> Result<(), String> {
    for key in object(value, path)?.keys() {
        if !allowed.contains(&key.as_str()) {
            return Err(format!("Unknown workflow field '{path}.{key}'"));
        }
    }
    Ok(())
}

fn each_array<F>(
    parent: &serde_json::Value,
    key: &str,
    path: &str,
    mut validate: F,
) -> Result<(), String>
where
    F: FnMut(&serde_json::Value, &str) -> Result<(), String>,
{
    let Some(value) = parent.get(key) else {
        return Ok(());
    };
    let items = value
        .as_array()
        .ok_or_else(|| format!("{path}.{key} must be an array"))?;
    for (index, item) in items.iter().enumerate() {
        validate(item, &format!("{path}.{key}[{index}]"))?;
    }
    Ok(())
}

fn validate_model_selection(value: &serde_json::Value, path: &str) -> Result<(), String> {
    reject_unknown(value, path, &["mode", "role", "model"])?;
    let fields = object(value, path)?.len();
    match value.get("mode").and_then(serde_json::Value::as_str) {
        Some("automatic") if fields == 1 => Ok(()),
        Some("role")
            if fields == 2
                && value
                    .get("role")
                    .and_then(serde_json::Value::as_str)
                    .is_some() =>
        {
            Ok(())
        }
        Some("pinned")
            if fields == 2
                && value
                    .get("model")
                    .and_then(serde_json::Value::as_str)
                    .is_some() =>
        {
            Ok(())
        }
        _ => Err(format!(
            "{path} must be an automatic, role, or pinned model selection"
        )),
    }
}

fn validate_model_map(value: &serde_json::Value, path: &str) -> Result<(), String> {
    for (key, selection) in object(value, path)? {
        validate_model_selection(selection, &format!("{path}.{key}"))?;
    }
    Ok(())
}

fn validate_selector(value: &serde_json::Value, path: &str) -> Result<(), String> {
    match value.get("kind").and_then(serde_json::Value::as_str) {
        Some("primary") => reject_unknown(value, path, &["kind", "parts"]),
        Some("survey") => reject_unknown(value, path, &["kind"]),
        Some("named_input") => reject_unknown(value, path, &["kind", "key", "parts"]),
        Some("step") => reject_unknown(value, path, &["kind", "step", "parts", "glob"]),
        Some(kind) => Err(format!("{path}.kind has unsupported selector '{kind}'")),
        None => Err(format!("{path}.kind is required")),
    }
}

fn validate_condition(value: &serde_json::Value, path: &str) -> Result<(), String> {
    match value.get("kind").and_then(serde_json::Value::as_str) {
        Some("output_matches") => {
            reject_unknown(value, path, &["kind", "step", "pattern", "negate"])
        }
        Some("survey_path") => reject_unknown(
            value,
            path,
            &["kind", "pointer", "equals", "exists", "contains"],
        ),
        Some(kind) => Err(format!("{path}.kind has unsupported condition '{kind}'")),
        None => Err(format!("{path}.kind is required")),
    }
}

fn validate_step(value: &serde_json::Value, path: &str) -> Result<(), String> {
    reject_unknown(
        value,
        path,
        &[
            "id",
            "label",
            "kind",
            "analyzer",
            "prompt",
            "system_prompt",
            "enabled",
            "phase",
            "tools",
            "agents",
            "model",
            "model_overrides",
            "effort",
            "effort_overrides",
            "after",
            "dependency_policy",
            "context",
            "run_if",
            "output_schema",
            "for_each",
        ],
    )?;
    if let Some(overrides) = value.get("model_overrides") {
        validate_model_map(overrides, &format!("{path}.model_overrides"))?;
    }
    if let Some(analyzer) = value.get("analyzer") {
        reject_unknown(
            analyzer,
            &format!("{path}.analyzer"),
            &["id", "version", "options"],
        )?;
    }
    if let Some(policy) = value.get("dependency_policy") {
        reject_unknown(
            policy,
            &format!("{path}.dependency_policy"),
            &["required", "quorum", "minimum_successes"],
        )?;
    }
    if let Some(context) = value.get("context") {
        let context_path = format!("{path}.context");
        reject_unknown(context, &context_path, &["include", "attachments"])?;
        if context.get("attachments").is_some_and(|v| !v.is_boolean()) {
            return Err(format!("{context_path}.attachments must be true or false"));
        }
        each_array(context, "include", &context_path, validate_selector)?;
    }
    if let Some(condition) = value.get("run_if") {
        validate_condition(condition, &format!("{path}.run_if"))?;
    }
    if let Some(fan_out) = value.get("for_each") {
        let fan_out_path = format!("{path}.for_each");
        reject_unknown(fan_out, &fan_out_path, &["glob", "max", "artifact"])?;
        if let Some(artifact) = fan_out.get("artifact") {
            reject_unknown(
                artifact,
                &format!("{fan_out_path}.artifact"),
                &["step", "pointer"],
            )?;
        }
    }
    Ok(())
}

fn validate_strict_shape(value: &serde_json::Value) -> Result<(), String> {
    reject_unknown(
        value,
        "$",
        &[
            "type",
            "schema_version",
            "name",
            "steps",
            "merge",
            "outputs",
            "context_cache",
            "use_orientation",
            "orientation_prompt",
            "orientation_schema",
            "extraction",
            "parallel_context_template",
            "variables",
        ],
    )?;
    if value.get("type").and_then(serde_json::Value::as_str) != Some("profile") {
        return Err("Workflow JSON must have top-level type 'profile'".to_string());
    }
    each_array(value, "steps", "$", validate_step)?;
    if let Some(merge) = value.get("merge") {
        reject_unknown(merge, "$.merge", &["enabled", "prompt", "agents"])?;
    }
    if let Some(outputs) = value.get("outputs") {
        reject_unknown(
            outputs,
            "$.outputs",
            &["primary_step", "findings_step", "named"],
        )?;
        each_array(outputs, "named", "$.outputs", |product, path| {
            reject_unknown(
                product,
                path,
                &[
                    "key",
                    "step",
                    "required",
                    "media_type",
                    "viewer",
                    "export_policy",
                    "sensitivity",
                    "schema",
                ],
            )
        })?;
    }
    if let Some(cache) = value.get("context_cache") {
        reject_unknown(cache, "$.context_cache", &["enabled"])?;
    }
    if let Some(extraction) = value.get("extraction") {
        reject_unknown(
            extraction,
            "$.extraction",
            &["method", "input_mode", "extra_inputs"],
        )?;
        each_array(extraction, "extra_inputs", "$.extraction", |slot, path| {
            reject_unknown(
                slot,
                path,
                &[
                    "key",
                    "label",
                    "mode",
                    "required",
                    "extensions",
                    "mime_types",
                    "max_bytes",
                    "sensitivity",
                ],
            )
        })?;
    }
    each_array(value, "variables", "$", |variable, path| {
        reject_unknown(
            variable,
            path,
            &[
                "key",
                "label",
                "kind",
                "default",
                "choices",
                "required",
                "secret",
                "validation",
            ],
        )
        .and_then(|()| {
            if let Some(validation) = variable.get("validation") {
                reject_unknown(
                    validation,
                    &format!("{path}.validation"),
                    &["min_length", "max_length", "pattern"],
                )?;
            }
            Ok(())
        })
    })?;
    Ok(())
}

/// Parse the portable profile envelope used as a workflow document by agents
/// and the CLI. Unlike the GUI's historical import path, this entry point is
/// intentionally strict so misspelled generated fields cannot be ignored.
pub fn parse_workflow_document_strict(json: &str) -> Result<WorkflowDocument, String> {
    let document = parse_saved_workflow_document(json)?;
    crate::findings::validate_declaration(
        &document.config.steps,
        document.config.outputs.findings_step.trim(),
    )?;
    Ok(document)
}

pub(crate) fn parse_saved_workflow_document(json: &str) -> Result<WorkflowDocument, String> {
    let json = json.strip_prefix('\u{feff}').unwrap_or(json);
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|error| format!("Invalid workflow JSON: {error}"))?;
    validate_strict_shape(&value)?;
    let raw_steps = value.get("steps").cloned().unwrap_or_default();
    let envelope: ExportEnvelope = serde_json::from_value(value)
        .map_err(|error| format!("Invalid workflow document: {error}"))?;
    let ExportEnvelope::Profile {
        schema_version,
        name,
        steps,
        merge,
        outputs,
        context_cache,
        use_orientation,
        orientation_prompt,
        orientation_schema,
        extraction,
        parallel_context_template,
        variables,
    } = envelope
    else {
        return Err("Workflow JSON must contain a profile export".to_string());
    };
    if schema_version == 0 || schema_version > CURRENT_SCHEMA_VERSION {
        return Err(format!(
            "Unsupported workflow schema v{schema_version}; this Pipeline supports v1–v{CURRENT_SCHEMA_VERSION}"
        ));
    }
    // The same file must mean the same workflow here as in a desktop import.
    let steps = wire_implicit_context(&raw_steps, steps, &extraction.input_mode)?;
    let profile = ProfileData {
        name,
        steps,
        merge,
        outputs,
        context_cache,
        use_orientation,
        orientation_prompt,
        orientation_schema,
        extraction,
        parallel_context_template,
        variables,
    };
    let document = WorkflowDocument::from_profile_data(profile)?;
    // Catch obviously excessive generated workflows during standalone
    // validation. The run/check path repeats this with the user's exact
    // retry, fallback, and inherited-agent settings.
    let mut budget_config = document.config.clone();
    let default_settings = crate::settings::Settings::default();
    apply_agent_defaults(&mut budget_config, &default_settings);
    crate::pipeline_config::run_limits::validate_run_budget(&budget_config, &default_settings)?;
    Ok(document)
}

/// Warnings for enabled model steps that read nothing from the run. An explicit
/// empty context is valid, so a workflow with one still loads and runs.
pub fn steps_without_inputs(config: &PipelineConfig) -> Vec<String> {
    if config.extraction.input_mode == "none" {
        return Vec::new();
    }
    config
        .steps
        .iter()
        .filter(|step| {
            step.enabled
                && step.kind.is_model()
                && step.for_each.is_none()
                && step.context.include.is_empty()
                && !step.reads_attachments()
        })
        .map(|step| {
            format!(
                "Step '{}' reads nothing from the run, so it will not see the document. List what it reads under context.include.",
                step.label
            )
        })
        .collect()
}

/// A small, valid workflow agents can modify rather than inventing the wire
/// format. Host defaults remain explicit in the normalized output.
pub fn workflow_template() -> Result<WorkflowDocument, String> {
    let analysis = StepConfig {
        id: "analysis".into(),
        label: "Independent analysis".into(),
        prompt: "Analyze the document for the requested question. State concrete findings, cite the relevant passages, and distinguish errors from judgment calls.".into(),
        enabled: true,
        phase: Phase::Parallel,
        agents: vec!["claude".into(), "codex".into()],
        context: StepContext {
            include: vec![ArtifactSelector::Primary {
                parts: vec![PrimaryArtifactPart::Text, PrimaryArtifactPart::Visuals],
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    let synthesis = StepConfig {
        id: "synthesis".into(),
        label: "Synthesis".into(),
        prompt: "Synthesize the independent analyses into a single prioritized report. Resolve disagreements explicitly and preserve supporting evidence.\n\n{prior_outputs}".into(),
        enabled: true,
        phase: Phase::Sequential,
        agents: vec!["claude".into()],
        context: StepContext {
            include: vec![ArtifactSelector::Step {
                step: "analysis".into(),
                parts: vec![StepArtifactPart::Report],
                glob: String::new(),
            }],
            ..Default::default()
        },
        ..Default::default()
    };
    WorkflowDocument::from_profile_data(ProfileData {
        name: "Generated workflow".into(),
        steps: vec![analysis, synthesis],
        merge: MergeConfig {
            enabled: true,
            prompt: "Merge the independent analyses of {topic} into one evidence-based report. Reconcile contradictions, combine duplicate findings, preserve well-supported minority findings, and do not discuss the merge process.\n\n{agent_reports}".into(),
            agents: Vec::new(),
        },
        outputs: OutputConfig {
            primary_step: "synthesis".into(),
            findings_step: String::new(),
            named: Vec::new(),
        },
        context_cache: ContextCacheConfig::default(),
        use_orientation: true,
        orientation_prompt: crate::prompts::compiled_default("orientation_generic")
            .unwrap_or_default()
            .to_string(),
        orientation_schema: Some(crate::orientation_contract::generic_schema()),
        extraction: ExtractionConfig {
            input_mode: "document".into(),
            ..Default::default()
        },
        parallel_context_template: crate::prompts::compiled_default("parallel_context_generic")
            .unwrap_or_default()
            .to_string(),
        variables: Vec::new(),
    })
}

/// Draft 2020-12 schema for agent tooling and editor integrations. Semantic
/// graph and safety checks remain authoritative in `workflow validate`.
pub fn workflow_json_schema() -> serde_json::Value {
    static SCHEMA: LazyLock<serde_json::Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("workflow.schema.json"))
            .expect("the published workflow schema is JSON")
    });
    SCHEMA.clone()
}

#[cfg(test)]
mod tests {
    use super::super::auto_review_profile;
    use super::*;
    use crate::pipeline_config::{
        ALLOWED_AGENTS, ALLOWED_TOOLS, MAX_EXTRA_INPUTS, MAX_FAN_OUT_ITEMS, MAX_PROFILE_NAME_CHARS,
        MAX_PROFILE_STEPS, MAX_VARIABLES,
    };

    #[test]
    fn template_round_trips_through_strict_parser() {
        let template = workflow_template().unwrap();
        let reparsed = parse_workflow_document_strict(&template.canonical_json).unwrap();
        assert_eq!(template.fingerprint, reparsed.fingerprint);
        assert_eq!(reparsed.config.outputs.primary_step, "synthesis");
    }

    #[test]
    fn optional_documents_follow_primary_access_and_round_trip_overrides() {
        let template = workflow_template().unwrap();
        assert!(!template.canonical_json.contains("\"attachments\""));
        assert!(template.config.steps[0].reads_attachments());
        assert!(!template.config.steps[1].reads_attachments());

        let mut file: serde_json::Value = serde_json::from_str(&template.canonical_json).unwrap();
        file["steps"][0]["context"]["attachments"] = false.into();
        file["steps"][1]["context"]["attachments"] = true.into();
        let validator = jsonschema::draft202012::options()
            .build(&workflow_json_schema())
            .unwrap();
        validator.validate(&file).unwrap();
        let parsed = parse_workflow_document_strict(&file.to_string()).unwrap();
        let saved = parse_workflow_document_strict(&parsed.canonical_json).unwrap();
        assert_ne!(saved.fingerprint, template.fingerprint);
        assert_eq!(saved.fingerprint, parsed.fingerprint);
        assert!(!saved.config.steps[0].reads_attachments());
        assert!(saved.config.steps[1].reads_attachments());

        file["steps"][1]["context"]["attachments"] = "false".into();
        assert!(validator.validate(&file).is_err());
        let error = parse_workflow_document_strict(&file.to_string()).unwrap_err();
        assert!(error.contains(".context.attachments"), "{error}");
    }

    #[test]
    fn a_step_can_select_only_optional_documents() {
        let parsed = parse_workflow_document_strict(&portable_workflow(serde_json::json!([
            {"id": "read", "label": "Read", "prompt": "Review it.", "enabled": true, "phase": "parallel",
             "context": {"include": [], "attachments": true}},
            {"id": "write", "label": "Write", "prompt": "Summarize.", "enabled": true, "phase": "sequential",
             "context": {"include": [{"kind": "survey"}]}},
        ])))
        .unwrap();
        assert!(parsed.config.steps[0].reads_attachments());
        assert!(!parsed.config.steps[1].reads_attachments());
        assert!(steps_without_inputs(&parsed.config).is_empty());
    }

    fn portable_workflow(steps: serde_json::Value) -> String {
        serde_json::json!({
            "type": "profile",
            "schema_version": 1,
            "name": "Portable review",
            "extraction": {"input_mode": "document"},
            "steps": steps,
        })
        .to_string()
    }

    #[test]
    fn grouped_review_round_trips_with_custom_selectors() {
        let source = portable_workflow(serde_json::json!([
            {"id":"reader","label":"Reader","enabled":true,"phase":"parallel","prompt":"Read the paper.",
                "context":{"include":[{"kind":"primary","parts":["text"]}]},
                "output_schema":{"type":"object","x-pipeline-schema":"review-comments"}},
            {"id":"check","label":"Check","enabled":true,"phase":"sequential","prompt":"Check {prior_outputs}",
                "context":{"include":[{"kind":"step","step":"reader","parts":["report"]}]},
                "output_schema":{"type":"object","x-pipeline-schema":"checked-findings","x-pipeline-group-size":6}},
            {"id":"choose","label":"Choose","enabled":true,"phase":"sequential","prompt":"Choose {prior_outputs}",
                "context":{"include":[{"kind":"step","step":"check","parts":["report"]}]},
                "output_schema":{"type":"object","x-pipeline-schema":"ranked-findings"}}
        ]));
        let parsed = parse_workflow_document_strict(&source).unwrap();
        let saved = parse_workflow_document_strict(&parsed.canonical_json).unwrap();
        assert_eq!(saved.fingerprint, parsed.fingerprint);
        assert_eq!(
            saved.config.steps[1].output_schema.as_ref().unwrap()["x-pipeline-group-size"],
            6
        );
        assert_eq!(
            crate::findings::review::reports(&saved.config.steps[2]).collect::<Vec<_>>(),
            ["check"]
        );
    }

    #[test]
    fn a_file_that_leaves_out_context_means_the_same_workflow_as_a_desktop_import() {
        let json = portable_workflow(serde_json::json!([
            {"id": "read", "label": "Read", "prompt": "Review it.", "enabled": true, "phase": "parallel"},
            {"id": "write", "label": "Write", "prompt": "Summarize.", "enabled": true, "phase": "sequential"},
        ]));
        let parsed = parse_workflow_document_strict(&json).unwrap();
        let ExportEnvelope::Profile { steps, .. } =
            crate::pipeline_config::import_envelope(&json).unwrap()
        else {
            panic!("a profile export");
        };
        assert!(!parsed.config.steps[0].context.include.is_empty());
        assert!(parsed.config.steps[1]
            .context
            .include
            .iter()
            .any(|selector| matches!(
                selector,
                crate::pipeline_config::ArtifactSelector::Step { step, .. } if step == "read"
            )));
        assert_eq!(
            serde_json::to_value(&parsed.config.steps).unwrap(),
            serde_json::to_value(&steps).unwrap()
        );
        assert!(steps_without_inputs(&parsed.config).is_empty());

        // What is saved keeps the flow, and reading that back changes nothing.
        let saved = parse_workflow_document_strict(&parsed.canonical_json).unwrap();
        assert_eq!(saved.fingerprint, parsed.fingerprint);
    }

    #[test]
    fn a_file_where_only_some_steps_say_what_they_read_is_refused() {
        let error = parse_workflow_document_strict(&portable_workflow(serde_json::json!([
            {"id": "read", "label": "Read", "prompt": "Review it.", "enabled": true, "phase": "parallel",
             "context": {"include": [{"kind": "survey"}]}},
            {"id": "write", "label": "Write", "prompt": "Summarize.", "enabled": true, "phase": "sequential"},
        ])))
        .unwrap_err();
        assert!(error.contains("say what they read"), "{error}");
    }

    #[test]
    fn an_explicitly_isolated_step_loads_and_is_warned_about() {
        let parsed = parse_workflow_document_strict(&portable_workflow(serde_json::json!([
            {"id": "read", "label": "Read", "prompt": "Review it.", "enabled": true, "phase": "parallel",
             "context": {"include": []}},
            {"id": "write", "label": "Write", "prompt": "Summarize.", "enabled": true, "phase": "sequential",
             "context": {"include": [{"kind": "survey"}]}},
        ])))
        .unwrap();
        assert!(parsed.config.steps[0].context.include.is_empty());
        let warnings = steps_without_inputs(&parsed.config);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].starts_with("Step 'Read' reads nothing"));
    }

    #[test]
    fn strict_parser_rejects_unknown_generated_fields() {
        let mut value: serde_json::Value =
            serde_json::from_str(&workflow_template().unwrap().canonical_json).unwrap();
        value["steps"][0]["agnet"] = serde_json::json!(["claude"]);
        let error = parse_workflow_document_strict(&value.to_string()).unwrap_err();
        assert!(error.contains("agnet"), "{error}");
    }

    #[test]
    fn reviewer_instructions_are_portable_literal_and_fingerprinted() {
        let template = workflow_template().unwrap();
        let mut value: serde_json::Value = serde_json::from_str(&template.canonical_json).unwrap();
        value["steps"][0]["system_prompt"] =
            serde_json::json!("Review evidence. Literal {notation} is allowed.");
        let parsed = parse_workflow_document_strict(&value.to_string()).unwrap();
        assert_ne!(parsed.fingerprint, template.fingerprint);
        let normalized: serde_json::Value = serde_json::from_str(&parsed.canonical_json).unwrap();
        assert_eq!(
            normalized["steps"][0]["system_prompt"],
            value["steps"][0]["system_prompt"]
        );
        let schema = workflow_json_schema();
        assert_eq!(
            schema["$defs"]["step"]["properties"]["system_prompt"]["type"],
            "string"
        );
    }

    #[test]
    fn canonical_hash_ignores_json_object_key_order() {
        let template = workflow_template().unwrap();
        let compact: serde_json::Value = serde_json::from_str(&template.canonical_json).unwrap();
        let reparsed = parse_workflow_document_strict(&compact.to_string()).unwrap();
        assert_eq!(template.fingerprint, reparsed.fingerprint);
    }

    #[test]
    fn strict_parser_rejects_nonportable_artifact_schemas() {
        let mut value: serde_json::Value =
            serde_json::from_str(&workflow_template().unwrap().canonical_json).unwrap();
        value["steps"][0]["output_schema"] = serde_json::json!({
            "type": "object",
            "additionalProperties": false
        });
        let error = parse_workflow_document_strict(&value.to_string()).unwrap_err();
        assert!(error.contains("unsupported keyword"), "{error}");

        value["steps"][0]["output_schema"] = serde_json::json!({
            "type": "array",
            "items": {"type": "string"}
        });
        let error = parse_workflow_document_strict(&value.to_string()).unwrap_err();
        assert!(
            error.contains("root must explicitly be 'object'"),
            "{error}"
        );
    }

    #[test]
    fn published_workflow_schema_states_the_limits_the_code_applies() {
        let schema = workflow_json_schema();
        let contract = serde_json::json!(crate::auto_review::AUTO_REVIEW_CONTRACT);
        for (place, value) in [
            (
                "/properties/schema_version/const",
                serde_json::json!(CURRENT_SCHEMA_VERSION),
            ),
            (
                "/properties/name/maxLength",
                serde_json::json!(MAX_PROFILE_NAME_CHARS),
            ),
            (
                "/properties/steps/maxItems",
                serde_json::json!(MAX_PROFILE_STEPS),
            ),
            (
                "/properties/variables/maxItems",
                serde_json::json!(MAX_VARIABLES),
            ),
            (
                "/$defs/schemaNode/allOf/0/then/properties/x-pipeline-contract/const",
                contract.clone(),
            ),
            (
                "/$defs/schemaNode/properties/x-pipeline-contract/const",
                contract,
            ),
            (
                "/$defs/schemaNode/allOf/2/if/required",
                serde_json::json!([crate::pipeline::structured::SCHEMA_REFERENCE_KEY]),
            ),
            ("/$defs/agent/enum", serde_json::json!(ALLOWED_AGENTS)),
            (
                "/$defs/step/properties/tools/items/enum",
                serde_json::json!(ALLOWED_TOOLS),
            ),
            (
                "/$defs/step/properties/for_each/properties/max/maximum",
                serde_json::json!(MAX_FAN_OUT_ITEMS),
            ),
            (
                "/$defs/extraction/properties/extra_inputs/maxItems",
                serde_json::json!(MAX_EXTRA_INPUTS),
            ),
        ] {
            assert_eq!(schema.pointer(place), Some(&value), "{place}");
        }
    }

    #[test]
    fn published_workflow_schema_references_the_portable_artifact_dialect() {
        let schema = workflow_json_schema();
        assert_eq!(
            schema.pointer("/properties/orientation_schema/oneOf/0/$ref"),
            Some(&serde_json::json!("#/$defs/artifactSchema"))
        );
        assert_eq!(
            schema.pointer("/$defs/step/properties/output_schema/oneOf/0/$ref"),
            Some(&serde_json::json!("#/$defs/stepArtifactSchema"))
        );
        assert_eq!(
            schema.pointer("/$defs/artifactSchema/allOf/1/properties/type/const"),
            Some(&serde_json::json!("object"))
        );
        assert_eq!(
            schema.pointer("/$defs/schemaNode/additionalProperties"),
            Some(&serde_json::json!(false))
        );
        assert_eq!(
            schema.pointer("/$defs/schemaNode/properties/minLength/type"),
            Some(&serde_json::json!("integer"))
        );
        assert_eq!(
            schema.pointer("/$defs/schemaNode/properties/x-pipeline-schema/enum"),
            Some(&serde_json::json!([
                "findings-v1",
                "findings-v2",
                "findings-v2-validation",
                "review-comments",
                "checked-findings",
                "ranked-findings"
            ]))
        );

        let validator = jsonschema::draft202012::options().build(&schema).unwrap();
        let mut workflow: serde_json::Value =
            serde_json::from_str(&workflow_template().unwrap().canonical_json).unwrap();
        validator.validate(&workflow).unwrap();

        workflow["steps"][0]["output_schema"] = serde_json::json!({
            "type": "object",
            "additionalProperties": false
        });
        assert!(validator.validate(&workflow).is_err());
        workflow["steps"][0]["output_schema"] = serde_json::json!({
            "type": "array",
            "items": {"type": "string"}
        });
        assert!(validator.validate(&workflow).is_err());

        let auto_review = WorkflowDocument::from_profile_data(auto_review_profile()).unwrap();
        let auto_review: serde_json::Value =
            serde_json::from_str(&auto_review.canonical_json).unwrap();
        validator.validate(&auto_review).unwrap();
    }
}
