//! Every model a review will call, worked out with the executor's own rules.
//!
//! The New review screen shows this list so a researcher can see, before the
//! run, which calls follow their review model and which do not (a Settings
//! stage exception, a workflow-pinned step, the usage-limit backup). The
//! frontend renders it; it never re-derives provider or model inheritance.
//! A backup that Claude subscription calls may not switch to is left out, or
//! noted when only some calls could use it.

use crate::auto_review::{adaptive_agent_count_range, specialist_policy};
use crate::commands::RunModelOverrides;
use crate::pipeline_config::{Phase, PipelineConfig, StepConfig};
use crate::settings::{ModelSelection, Settings};

/// One group of calls that share a provider, model, and thinking level.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct RosterEntry {
    /// `extraction`, `orientation`, `parallel`, `adaptive`, `merge`, `sequential`,
    /// `reconcile`, or `fallback`.
    pub stage: &'static str,
    pub label: String,
    pub step_ids: Vec<String>,
    pub step_labels: Vec<String>,
    pub provider: String,
    pub transport: String,
    /// The selection the call resolves. `automatic` means the CLI (or, on an
    /// API connection, Pipeline's recommended model) picks.
    pub model: ModelSelection,
    /// Empty when the provider's default thinking level applies.
    pub effort: String,
    /// `review` (follows this review's model), `default` (follows the
    /// default model in Settings), `settings` (a Settings stage exception),
    /// or `workflow` (pinned by the workflow).
    pub source: &'static str,
    /// Extra context about when and how often the call runs.
    pub note: Option<String>,
}

/// What a call resolves before the dispatcher applies the shared default.
fn effective(
    settings: &Settings,
    provider: &str,
    selection: Option<ModelSelection>,
) -> ModelSelection {
    selection.unwrap_or_else(|| settings.model_selection(provider))
}

struct Baseline {
    provider: String,
    model: ModelSelection,
    effort: String,
    source: &'static str,
    /// Every difference from the baseline was chosen for this review.
    review_only: bool,
}

impl Baseline {
    fn source(
        &self,
        provider: &str,
        model: &ModelSelection,
        effort: &str,
        pinned: bool,
    ) -> &'static str {
        if provider == self.provider && *model == self.model && effort == self.effort {
            self.source
        } else if self.review_only {
            "review"
        } else if pinned {
            "workflow"
        } else {
            "settings"
        }
    }
}

/// Build the roster for a run whose `overrides` were already applied to
/// `settings` and `config`. `raw_config` is the workflow before any
/// override or Settings default, so its step agents are workflow pins.
pub fn model_roster(
    settings: &Settings,
    config: &PipelineConfig,
    raw_config: &PipelineConfig,
    overrides: Option<&RunModelOverrides>,
    diff: bool,
) -> Vec<RosterEntry> {
    model_roster_for_inputs(settings, config, raw_config, overrides, diff, None)
}

pub(super) fn model_roster_for_inputs(
    settings: &Settings,
    config: &PipelineConfig,
    raw_config: &PipelineConfig,
    overrides: Option<&RunModelOverrides>,
    diff: bool,
    extra_inputs: Option<&std::collections::HashMap<String, String>>,
) -> Vec<RosterEntry> {
    let review_chosen = overrides.is_some_and(|overrides| overrides.review.is_some());
    let parallel_chosen = overrides.is_some_and(|overrides| !overrides.agents.is_empty());
    // With Settings and workflow choices set aside, only this review is left
    // to have chosen a model that differs from its own.
    let review_only = overrides.is_some_and(|overrides| {
        overrides.review.is_some()
            && overrides.clear_settings_exceptions
            && overrides.override_workflow_pins
    });
    let preferred = settings.preferred_provider.as_str();
    let baseline = Baseline {
        provider: preferred.to_string(),
        model: settings.model_selection(preferred),
        effort: settings.model_effort(preferred).to_string(),
        source: if review_chosen { "review" } else { "default" },
        review_only,
    };
    let mut entries: Vec<RosterEntry> = Vec::new();
    let mut push = |entry: RosterEntry| {
        // Neighbouring steps on the same model read as one line.
        if let Some(last) = entries.last_mut() {
            if last.stage == entry.stage
                && last.provider == entry.provider
                && last.model == entry.model
                && last.effort == entry.effort
                && last.source == entry.source
                && last.note == entry.note
                && !entry.step_ids.is_empty()
            {
                last.step_ids.extend(entry.step_ids);
                last.step_labels.extend(entry.step_labels);
                return;
            }
        }
        entries.push(entry);
    };
    let transport = |provider: &str| settings.model_transport(provider).to_string();

    // The first plan also represents mixed batches. Leave the primary format
    // open, but check named inputs and optional documents shared by the batch.
    if crate::deps::uses_model_extraction(settings, config, None, extra_inputs) {
        let model = settings.model_selection(preferred);
        let effort = settings.model_effort(preferred).to_string();
        push(RosterEntry {
            stage: "extraction",
            label: "Input processing".into(),
            step_ids: Vec::new(),
            step_labels: Vec::new(),
            provider: preferred.to_string(),
            transport: transport(preferred),
            source: baseline.source(preferred, &model, &effort, false),
            model,
            effort,
            note: Some("Only for PDF input".into()),
        });
    }

    if config.makes_overview() {
        let orientation = settings.orientation_agent().to_string();
        let model = effective(
            settings,
            &orientation,
            settings.orientation_model_selection(&orientation),
        );
        let inherited_effort = settings.orientation_effort(&orientation);
        let effort =
            if crate::pipeline::orient::uses_manuscript_index(config.orientation_schema.as_ref()) {
                settings.paper_orientation_effort(&orientation)
            } else {
                inherited_effort.clone()
            };
        let faster_orientation = effort != inherited_effort;
        push(RosterEntry {
            stage: "orientation",
            label: "Document bundle preparation".into(),
            step_ids: Vec::new(),
            step_labels: Vec::new(),
            transport: transport(&orientation),
            source: baseline.source(&orientation, &model, &inherited_effort, false),
            provider: orientation,
            model,
            effort,
            note: faster_orientation.then(|| {
                "Paper Review uses Medium thinking for document bundle preparation when supported."
                    .into()
            }),
        });
    }

    let step_entry = |step: &StepConfig, provider: &str| {
        let parallel = step.phase == Phase::Parallel;
        let pinned = raw_config
            .steps
            .iter()
            .find(|raw| raw.id == step.id)
            .is_some_and(|raw| !raw.agents.is_empty());
        let model = effective(
            settings,
            provider,
            step.model_selection_for(settings, provider),
        );
        let effort = step.effort_for(settings, provider);
        let mut source = baseline.source(provider, &model, &effort, pinned);
        if source == "settings" && parallel_chosen && parallel && !pinned {
            source = "review";
        }
        RosterEntry {
            stage: if parallel { "parallel" } else { "sequential" },
            label: if parallel {
                "Parallel steps".into()
            } else {
                "Sequential steps".into()
            },
            step_ids: vec![step.id.clone()],
            step_labels: vec![if step.label.trim().is_empty() {
                step.id.clone()
            } else {
                step.label.clone()
            }],
            transport: transport(provider),
            provider: provider.into(),
            model,
            effort,
            source,
            note: None,
        }
    };
    let adaptive = specialist_policy(config, settings).zip(adaptive_agent_count_range(config));
    let merges_adaptive = adaptive
        .as_ref()
        .is_some_and(|(donor, _)| donor.agents.len() > 1);
    let mut needs_merge = false;
    for phase in [Phase::Parallel, Phase::Sequential] {
        for step in config
            .steps
            .iter()
            .filter(|step| step.enabled && step.kind.is_model() && step.phase == phase)
        {
            needs_merge |= phase == Phase::Parallel && step.agents.len() > 1;
            for provider in &step.agents {
                push(step_entry(step, provider));
            }
        }
        if phase == Phase::Parallel {
            if let Some((donor, (low, high))) = &adaptive {
                let count = if low == high {
                    low.to_string()
                } else {
                    format!("{low}–{high}")
                };
                let note = format!("{count} calls per document. Selected during preparation.");
                for provider in &donor.agents {
                    push(RosterEntry {
                        stage: "adaptive",
                        label: "Subject and method specialists".into(),
                        step_ids: Vec::new(),
                        step_labels: Vec::new(),
                        note: Some(note.clone()),
                        ..step_entry(donor, provider)
                    });
                }
            }
            needs_merge |= merges_adaptive;
        }
        if phase == Phase::Parallel && config.merge.enabled && needs_merge {
            let (provider, model, effort) = config.merge.call_policy(settings);
            push(RosterEntry {
                stage: "merge",
                label: "Combine results".into(),
                step_ids: Vec::new(),
                step_labels: Vec::new(),
                transport: transport(&provider),
                source: baseline.source(
                    &provider,
                    &model,
                    &effort,
                    !config.merge.agents.is_empty(),
                ),
                provider,
                model,
                effort,
                note: merges_adaptive.then(|| "Also combines the specialists’ feedback".into()),
            });
        }
    }

    if diff || (settings.auto_revision_reconciliation && config.calls_model()) {
        let model = settings.model_selection(preferred);
        let effort = settings.model_effort(preferred).to_string();
        push(RosterEntry {
            stage: "reconcile",
            label: "Revision comparison".into(),
            step_ids: Vec::new(),
            step_labels: Vec::new(),
            provider: preferred.to_string(),
            transport: transport(preferred),
            source: baseline.source(preferred, &model, &effort, false),
            model,
            effort,
            note: (!diff).then(|| "Only when a previous report exists".into()),
        });
    }

    if let Some(fallback) = settings.usage_limit_fallback_agent() {
        if let Some(note) = usage_limit_backup_note(settings, fallback, &entries) {
            let model = effective(
                settings,
                fallback,
                settings.usage_limit_fallback_model_selection(fallback),
            );
            // A backup line has no steps, so it never joins a neighbour.
            entries.push(RosterEntry {
                stage: "fallback",
                label: "Usage-limit backup".into(),
                step_ids: Vec::new(),
                step_labels: Vec::new(),
                provider: fallback.to_string(),
                transport: transport(fallback),
                model,
                effort: settings.usage_limit_fallback_effort(fallback),
                source: "settings",
                note: Some(note.into()),
            });
        }
    }
    entries
}

/// When the usage-limit backup can take over, with the executor's own rule:
/// a Claude subscription call never switches to an API-billed backup. `None`
/// when no call in this review could use it, so the list never shows a backup
/// that would not run.
fn usage_limit_backup_note(
    settings: &Settings,
    fallback: &str,
    entries: &[RosterEntry],
) -> Option<&'static str> {
    use crate::connections::ConnectionId;
    let backup = ConnectionId::for_review(fallback, settings).ok();
    let blocked = |provider: &str| {
        matches!(
            (ConnectionId::for_review(provider, settings), backup),
            (Ok(primary), Some(backup)) if !primary.permits_usage_fallback(backup)
        )
    };
    let blocked_calls = entries
        .iter()
        .filter(|entry| blocked(&entry.provider))
        .count();
    if blocked_calls == 0 {
        Some("Only after a usage limit")
    } else if blocked_calls < entries.len() {
        Some("Only after a usage limit, and never for Claude subscription calls")
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
