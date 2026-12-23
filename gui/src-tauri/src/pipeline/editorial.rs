//! Declaude's host-owned editorial contract. Models propose edits and judge
//! fidelity; the host binds quotations to one immutable readable-text snapshot,
//! checks lineage and edit interactions, and publishes the accepted records as a
//! structured edit list (`product`), which `render` also writes as Markdown.
//! An exact text match is not a claim that PDF extraction or meaning is correct.
//! Unmarked legacy workflows retain their original behavior.
//!
//! `v3` is the current workflow, whose steps are ordinary ones. The stages below
//! belong to the two before it, which copied workflows still run.

mod context;
pub mod product;
mod render;
pub(crate) mod schemas;
pub(crate) mod v2;
pub(crate) mod v3;
mod validate;

use context::Context;
pub(crate) use context::Inputs;
use serde::{Deserialize, Serialize};

pub const STAGE_KEY: &str = "x-pipeline-editorial-stage";
/// The first contract's stages, still run by workflows copied from it: up to
/// three editors by subject, a model that combines them, and a verifier.
pub const STAGES: [&str; 3] = ["candidates-v1", "consolidated-v1", "verified-v1"];
/// The current contract's: editors by part of the document, then a checker.
pub const EDITS_V2: &str = "edits-v2";
pub const VERIFIED_V2: &str = "verified-v2";
/// Marks a planner's notes that the host adds its text scan to.
pub const BRIEF_V2: &str = "brief-v2";

pub fn is_stage(stage: &str) -> bool {
    STAGES.contains(&stage) || [BRIEF_V2, EDITS_V2, VERIFIED_V2].contains(&stage)
}

/// Add the text scan to a planner's notes for editors by part. The scan is the
/// host's own, so it joins the notes after the model's answer is accepted.
pub(crate) fn attach_scan(
    schema: Option<&serde_json::Value>,
    text: &str,
    notes: &mut serde_json::Value,
) -> Result<(), String> {
    if schema.and_then(stage) != Some(BRIEF_V2) {
        return Ok(());
    }
    let scan = crate::pipeline::analyzers::prose::scan(text);
    notes[crate::pipeline::analyzers::prose::KEY] =
        serde_json::to_value(scan).map_err(|error| error.to_string())?;
    Ok(())
}

/// Whether a step is handed the passages it judges, so the whole document
/// doesn't belong in its prompt. It can still open the document's file.
pub(crate) fn reads_passages(step: &crate::pipeline_config::StepConfig) -> bool {
    step.output_schema.as_ref().and_then(stage) == Some(VERIFIED_V2)
}

/// What one editorial call is given and how its answer is accepted.
pub(crate) enum Contract {
    First(Box<Context>),
    Current(Box<v2::Context>),
}

impl Contract {
    pub(crate) async fn load(stage: &str, step_id: &str, inputs: Inputs) -> Result<Self, String> {
        let stage = stage.to_string();
        let step_id = step_id.to_string();
        crate::run_scope::spawn_blocking(move || {
            if STAGES.contains(&stage.as_str()) {
                Context::load_blocking(stage, step_id, inputs)
                    .map(|context| Self::First(Box::new(context)))
            } else {
                v2::Context::load_blocking(stage, step_id, inputs)
                    .map(|context| Self::Current(Box::new(context)))
            }
        })
        .await
        .map_err(|error| error.to_string())?
    }

    pub(crate) fn instruction(&self) -> String {
        match self {
            Self::First(context) => context.instruction(),
            Self::Current(context) => context.instruction(),
        }
    }

    /// Accept an answer, or say what to fix. The checker's gives the report.
    pub(crate) fn check(&self, canonical: &str) -> Result<Option<String>, String> {
        match self {
            Self::First(context) => context.check(canonical),
            Self::Current(context) => context.check(canonical),
        }
    }
}

pub fn stage(schema: &serde_json::Value) -> Option<&str> {
    schema.get(STAGE_KEY).and_then(serde_json::Value::as_str)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Coverage {
    reviewed: Vec<String>,
    limitations: Vec<String>,
    incomplete: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Anchor {
    original: String,
    prefix: String,
    suffix: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Meaning {
    source_claim: String,
    preserved_as: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edit {
    id: String,
    location: String,
    anchor: Anchor,
    replacement: String,
    operation: String,
    reason: String,
    priority: String,
    meaning: Vec<Meaning>,
    referee_ids: Vec<String>,
    source_ids: Vec<String>,
    requires: Vec<String>,
    deletion_basis: String,
    retained_at: Vec<Anchor>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Unresolved {
    location: String,
    original: String,
    issue: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Candidates {
    stage: String,
    source_hash: String,
    coverage: Coverage,
    edits: Vec<Edit>,
    unresolved: Vec<Unresolved>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Decision {
    candidate_id: String,
    decision: String,
    reason: String,
    meaning: Vec<Meaning>,
    interaction_check: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Verification {
    stage: String,
    source_hash: String,
    coverage: Coverage,
    decisions: Vec<Decision>,
    unresolved: Vec<Unresolved>,
}

#[cfg(test)]
mod tests;
