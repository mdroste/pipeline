//! Curated reviewer-role catalog for the built-in Paper Review (Auto) profile.
//!
//! The orientation model may select only stable IDs from this catalog. It
//! never creates executable steps, prompts, tools, providers, or model policy;
//! the host materializes only the selected `StepConfig`s from these static
//! entries and the existing executor handles the run.

mod assets;
mod catalog;
mod materialize;
mod presentation;
mod prompts;
pub(crate) mod registry;
mod schema_contract;
mod schemas;
mod selection;

#[cfg(test)]
pub use catalog::RESEARCH_ARTICLE_GENRE;
pub use catalog::{
    catalog, catalog_revision, label_for, AutoReviewCatalog, MethodLevel, SubjectLevel, GENRES,
    METHODS, SLIDE_DECK_GENRE, SUBJECTS,
};
pub(crate) use materialize::{
    apply_specialist_models, specialist_donor, specialist_policy, uses_auto_review_contract,
};
pub use materialize::{
    copyable_specialist_step, materialize_config, paper_steps, quick_steps, steps,
    validate_auto_review_preflight,
};
pub(crate) use materialize::{grouped_paper_steps, legacy_paper_steps};
pub use presentation::specialist_context_text;
#[cfg(test)]
pub use presentation::specialist_report_markdown;
pub use prompts::{
    apply_agent_count_instruction, expand_orientation_prompt, orientation_prompt,
    slide_orientation_prompt,
};
pub use schemas::{
    is_specialist_schema, orientation_schema, quick_orientation_schema, resolve_schema_catalogs,
    slide_orientation_schema, specialist_schema,
};
pub(crate) use selection::adaptive_agent_count_range;
#[cfg(test)]
pub use selection::AdaptiveAgentBounds;
pub use selection::{
    adaptive_agent_bounds, validate_contract_for_schema, validate_profile_contract_identity,
    validate_schema_settings,
};

/// v2: specialist and core reviewer steps return the structured specialist
/// findings schema, the consolidated findings contract carries `sources` and
/// typed category/priority enums, and `review_plan` drops its unconsumed
/// free-text `methods` array. This pre-release contract intentionally has no
/// migration path; stale built-in profiles are archived and recreated.
pub const AUTO_REVIEW_CONTRACT: &str = "auto-review-v2";
pub const ADAPTIVE_AGENT_COUNT_KEY: &str = "x-pipeline-adaptive-agent-count";
pub const CATALOG_REFERENCE_KEY: &str = "x-pipeline-catalog";
pub const CATALOG_POLICY_KEY: &str = "x-pipeline-catalog-policy";
pub const SUBJECT_CATALOG: &str = "auto-review.subjects";
pub const METHOD_CATALOG: &str = "auto-review.methods";
pub const GENRE_CATALOG: &str = "auto-review.genres";
pub const MIN_ADAPTIVE_AGENTS: usize = 2;
pub const MAX_ADAPTIVE_AGENTS: usize = 6;

#[cfg(test)]
mod tests;
