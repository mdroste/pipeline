//! Preflight estimates include indexed reading and the effective reviewer and merge policies.
//!
//! A step that reads the source with tools or searches the web runs as an
//! agent turn. Every model round trip in that turn re-sends the shared
//! context, which carries the whole document, so its input grows with the
//! number of round trips rather than with the document alone. Rounds after
//! the first are counted as cached input and priced at the cached rate.
use crate::auto_review::{adaptive_agent_count_range, specialist_policy};
use crate::findings::review;
use crate::local_models::speed;
use crate::pipeline::budget::RunBudget;
use crate::pipeline_config::{ArtifactSelector, Phase, PipelineConfig, StepConfig};
use crate::settings::{ModelSelection, Settings};
use serde::Serialize;
/// How a step's calls are priced in the estimate.
#[derive(Debug, Clone)]
pub struct ProviderPricing {
    pub provider: String,
    pub api: bool,
    /// Input and output US dollars per million tokens.
    pub price: Option<(f64, f64)>,
    /// US dollars per million cached input tokens. None uses the input price.
    pub cached_input_price: Option<f64>,
    /// How fast a model on a local server works, once it has been used.
    pub local: Option<LocalPace>,
}

/// A local model's measured speed, and its usual small and large steps.
#[derive(Debug, Clone, Copy)]
pub struct LocalPace {
    pub speed: speed::Speed,
    pub usual: Option<(speed::Work, speed::Work)>,
}

/// What a review has a local model read and write. A server keeps the document
/// between steps, so it is counted once for the review and not for each call.
#[derive(Default)]
struct LocalTime {
    low: f64,
    high: f64,
    /// Local calls whose model hasn't been timed yet.
    unknown: bool,
    /// The slowest reading speed among the models used.
    read: Option<f64>,
}

impl LocalTime {
    fn add(&mut self, pace: Option<LocalPace>, calls: &Calls, document_tokens: u64) {
        let Some(pace) = pace else {
            self.unknown = true;
            return;
        };
        let slowest = self
            .read
            .map_or(pace.speed.read, |read| read.min(pace.speed.read));
        self.read = Some(slowest);
        let anew = |total: u64, repeated: u64, calls: u64| {
            total
                .saturating_sub(repeated)
                .saturating_sub(calls * document_tokens)
        };
        let times = |work: speed::Work, calls: u64| pace.speed.seconds(work) * calls as f64;
        if let Some((small, large)) = pace.usual {
            self.low += times(small, calls.low);
            self.high += times(large, calls.high);
            return;
        }
        self.low += pace.speed.seconds(speed::Work {
            read: anew(calls.input_low, calls.cached_low, calls.low),
            written: calls.output_low,
        });
        self.high += pace.speed.seconds(speed::Work {
            read: anew(calls.input_high, calls.cached_high, calls.high),
            written: calls.output_high,
        });
    }

    /// Seconds, fewest and most. `None` until every model has been timed.
    fn total(&self, document_tokens: u64) -> Option<(u64, u64)> {
        let read = self.read.filter(|_| !self.unknown)?;
        // Read once, or again for steps with other tools or other passages.
        let document = document_tokens as f64 / read.max(0.1);
        Some((
            (self.low + document) as u64,
            (self.high + 3.0 * document) as u64,
        ))
    }
}

/// A deliberately rough preflight range. Actual use depends on the document,
/// tool reads, retries, and which specialists orientation selects.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UsageEstimate {
    pub document_tokens: u64,
    pub calls_low: u64,
    pub calls_high: u64,
    /// Requests a call limit counts, at most. A connection without its own
    /// agent sends one for each round trip of a turn.
    pub requests_high: u64,
    pub input_tokens_low: u64,
    pub input_tokens_high: u64,
    /// The part of the input that repeats earlier round trips of an agent
    /// turn, which providers usually bill at a cached rate.
    pub cached_input_tokens_low: u64,
    pub cached_input_tokens_high: u64,
    pub output_tokens_low: u64,
    pub output_tokens_high: u64,
    /// API list-price range for direct-API calls; None when no step uses a
    /// direct API connection.
    pub api_cost_low: Option<f64>,
    pub api_cost_high: Option<f64>,
    /// Direct-API calls whose model has no known price.
    pub unpriced_calls: u64,
    /// Calls through subscriptions, which are not billed per token.
    pub subscription_calls_high: u64,
    pub local_calls_high: u64,
    /// Seconds a model on a local server needs, one call at a time. None until
    /// Pipeline has timed it.
    pub local_seconds_low: Option<u64>,
    pub local_seconds_high: Option<u64>,
    pub max_cost_usd: Option<f64>,
    pub max_calls: Option<u32>,
    pub max_minutes: Option<u32>,
    pub exceeds_cost_limit: bool,
    pub exceeds_call_limit: bool,
}

const PROMPT_TOKENS: u64 = 3_000;
const REPORT_TOKENS: u64 = 3_000;
const MAX_UPSTREAM_TOKENS: u64 = 40_000;
/// Model round trips in one call of a step that reads the source with tools.
/// Codex and Claude Code reviewers of long papers commonly take 9 to 25.
const READ_ROUNDS: (u64, u64) = (8, 24);
/// Model round trips in one call of a step that can also search the web.
/// Literature searches and finding checks commonly take 20 to 40.
const WEB_ROUNDS: (u64, u64) = (12, 40);
/// Agent instructions, tool definitions and tool results carried in each
/// round trip on top of the step's own input.
const ROUND_CONTEXT: (u64, u64) = (10_000, 40_000);
/// Reasoning and tool requests written in each round trip.
const ROUND_OUTPUT: (u64, u64) = (500, 2_000);

fn provider_pricing(provider: &str, settings: &Settings, model: String) -> ProviderPricing {
    use crate::connections::ConnectionId;
    let connection = ConnectionId::for_review(provider, settings).ok();
    // The native agent's internal calls cannot be bounded by our token estimate.
    let price = if connection == Some(ConnectionId::ClaudeCodeApi) {
        None
    } else {
        crate::output::model_price(&model)
    };
    let cached_input_price = price.and_then(|_| crate::output::cached_input_price(&model));
    let local = (provider == "local")
        .then(|| crate::local_models::app_routes::measured_as(settings, &model))
        .and_then(|model| {
            Some(LocalPace {
                speed: speed::of(&model)?,
                usual: speed::usual_steps(&model),
            })
        });
    ProviderPricing {
        local,
        provider: provider.into(),
        api: connection.is_some_and(ConnectionId::is_api_billed),
        price,
        cached_input_price,
    }
}

struct Calls {
    low: u64,
    high: u64,
    input_low: u64,
    input_high: u64,
    /// The part of the input that repeats an earlier round trip.
    cached_low: u64,
    cached_high: u64,
    output_low: u64,
    output_high: u64,
}

impl Calls {
    /// `low` copies of the low end of `low_call` and `high` copies of the
    /// high end of `high_call`.
    fn units(low: u64, high: u64, low_call: &Calls, high_call: &Calls) -> Calls {
        Calls {
            low: low * low_call.low,
            high: high * high_call.high,
            input_low: low * low_call.input_low,
            input_high: high * high_call.input_high,
            cached_low: low * low_call.cached_low,
            cached_high: high * high_call.cached_high,
            output_low: low * low_call.output_low,
            output_high: high * high_call.output_high,
        }
    }
}

impl Calls {
    /// Round trips of one call at the high end. Each sends the same input
    /// again, so the share that repeats says how many there are.
    fn rounds_high(&self) -> u64 {
        let once = self.input_high.saturating_sub(self.cached_high);
        self.input_high.checked_div(once).unwrap_or(1).max(1)
    }
}

/// Round trips for one call of a step that reads the source with tools or
/// searches the web. None means a single pass over the prompt.
fn agent_rounds(step: &StepConfig) -> Option<(u64, u64)> {
    if step.tools.iter().any(|tool| tool == "WebSearch") {
        Some(WEB_ROUNDS)
    } else if step.tools.iter().any(|tool| tool == "Read")
        || step
            .context
            .include
            .iter()
            .any(|selector| matches!(selector, ArtifactSelector::Primary { .. }))
    {
        Some(READ_ROUNDS)
    } else {
        None
    }
}

/// Tokens of the document one call of a Deslopify step gets, with room for the
/// paragraphs around each marked sentence.
const SHARE_TOKENS: (u64, u64) = (4_000, 9_000);

/// The calls a Deslopify step makes for a document this long, fewest and most,
/// and the tokens of the document each gets. A step reads a part or a batch of
/// marks, so past that length a longer document means more calls and not longer
/// ones. None for any other step.
fn document_shares(
    config: &PipelineConfig,
    step: &StepConfig,
    document_tokens: u64,
) -> Option<(u64, u64, u64)> {
    use crate::pipeline::editorial::v3;
    let each = step.for_each.as_ref()?;
    let producer = &each.artifact.as_ref()?.step;
    let analyzer = config
        .steps
        .iter()
        .find(|other| other.id == *producer)?
        .analyzer
        .as_ref()?;
    v3::divides(&analyzer.id).then(|| {
        let most = u64::from(each.max.max(1));
        let calls = |tokens: u64| document_tokens.div_ceil(tokens).clamp(1, most);
        if analyzer.id == v3::FIND {
            // A part is counted in words. Its tokens depend on how much of the
            // document is tables, which nobody reads.
            let words = v3::part_words(&analyzer.options) as u64;
            let high = calls(words * 8 / 5);
            // The reader test is one more call, about as long as a part.
            let test = u64::from(v3::tests_reader(&analyzer.options));
            return (
                calls(words * 18 / 5) + test,
                high + test,
                document_tokens.div_ceil(high),
            );
        }
        (
            calls(SHARE_TOKENS.1),
            calls(SHARE_TOKENS.0),
            document_tokens.min(SHARE_TOKENS.1),
        )
    })
}

/// One call over `input` tokens. A single pass reads its input once, with
/// retries in the high end. An agent turn re-sends its input, its own
/// instructions and its tool results on every round trip.
fn one_call(input: u64, output: (u64, u64), rounds: Option<(u64, u64)>) -> Calls {
    let Some((low, high)) = rounds else {
        return Calls {
            low: 1,
            high: 1,
            input_low: input,
            input_high: input * 3 / 2,
            cached_low: 0,
            cached_high: 0,
            output_low: output.0,
            output_high: output.1,
        };
    };
    let round_low = input + ROUND_CONTEXT.0;
    let round_high = input + ROUND_CONTEXT.1;
    Calls {
        low: 1,
        high: 1,
        input_low: round_low * low,
        input_high: round_high * high,
        cached_low: round_low * (low - 1),
        cached_high: round_high * (high - 1),
        output_low: output.0 + low * ROUND_OUTPUT.0,
        output_high: output.1 + high * ROUND_OUTPUT.1,
    }
}

fn add_cost(cost: &mut (f64, f64), pricing: &ProviderPricing, calls: &Calls) -> bool {
    let Some((input, output)) = pricing.price else {
        return false;
    };
    let cached = pricing.cached_input_price.unwrap_or(input);
    let price = |total: u64, repeated: u64, written: u64| {
        let repeated = repeated.min(total);
        ((total - repeated) as f64 * input + repeated as f64 * cached + written as f64 * output)
            / 1_000_000.0
    };
    cost.0 += price(calls.input_low, calls.cached_low, calls.output_low);
    cost.1 += price(calls.input_high, calls.cached_high, calls.output_high);
    true
}

// The same merge inheritance used by pipeline::merge and the model roster.
fn merge_selection(
    config: &PipelineConfig,
    settings: &Settings,
) -> (String, Option<ModelSelection>) {
    match config.merge.agents.first() {
        Some(provider) => (provider.clone(), None),
        None => {
            let provider = settings.merge_agent().to_string();
            let selection = settings.merge_model_selection(&provider);
            (provider, selection)
        }
    }
}

/// Estimates one run of `config` over a document of `document_tokens`.
/// `pricing` resolves each effective selection to its model and transport.
pub fn estimate_usage(
    config: &PipelineConfig,
    document_tokens: u64,
    settings: &Settings,
    pricing: &dyn Fn(&str, Option<&ModelSelection>) -> ProviderPricing,
    budget: RunBudget,
    author_note: Option<&str>,
) -> UsageEstimate {
    let mut estimate = UsageEstimate {
        document_tokens,
        max_cost_usd: budget.max_cost_usd,
        max_calls: budget.max_calls,
        max_minutes: budget.max_minutes,
        ..Default::default()
    };
    let mut cost = (0f64, 0f64);
    let mut any_api = false;
    let mut local_time = LocalTime::default();
    let note_tokens = crate::pipeline::author_note::prefix(author_note)
        .len()
        .div_ceil(4) as u64;
    let mut account = |provider: &str,
                       selection: Option<ModelSelection>,
                       mut calls: Calls,
                       estimate: &mut UsageEstimate| {
        // Counted before the note, which would change the repeated share.
        let direct = crate::connections::ConnectionId::for_review(provider, settings)
            .is_ok_and(|connection| connection.api().is_some());
        estimate.requests_high += calls.high * if direct { calls.rounds_high() } else { 1 };
        calls.input_low += note_tokens * calls.low;
        calls.input_high += note_tokens * calls.high;
        estimate.calls_low += calls.low;
        estimate.calls_high += calls.high;
        estimate.input_tokens_low += calls.input_low;
        estimate.input_tokens_high += calls.input_high;
        estimate.cached_input_tokens_low += calls.cached_low;
        estimate.cached_input_tokens_high += calls.cached_high;
        estimate.output_tokens_low += calls.output_low;
        estimate.output_tokens_high += calls.output_high;
        let resolved = pricing(provider, selection.as_ref());
        if resolved.api {
            any_api = true;
            if !add_cost(&mut cost, &resolved, &calls) {
                estimate.unpriced_calls += calls.high;
            }
        } else if resolved.provider == "local" {
            estimate.local_calls_high += calls.high;
            local_time.add(resolved.local, &calls, document_tokens);
        } else {
            estimate.subscription_calls_high += calls.high;
        }
    };

    // Paper Review can batch a second read of up to four locations.
    let indexed =
        crate::pipeline::orient::uses_manuscript_index(config.orientation_schema.as_ref());
    if config.makes_overview() {
        account(
            settings.orientation_agent(),
            settings.orientation_model_selection(settings.orientation_agent()),
            Calls {
                low: 1,
                high: 1 + u64::from(indexed),
                input_low: document_tokens + PROMPT_TOKENS,
                input_high: (document_tokens + PROMPT_TOKENS) * 3 / 2
                    + if indexed {
                        (crate::pipeline::orient::INDEX_PROMPT_BYTES
                            + crate::pipeline::orient::FOLLOW_UP_BYTES)
                            .div_ceil(4) as u64
                            + PROMPT_TOKENS
                            + 6_000
                    } else {
                        0
                    },
                cached_low: 0,
                cached_high: 0,
                output_low: 2_000,
                output_high: if indexed { 12_000 } else { 6_000 },
            },
            &mut estimate,
        );
    }

    // Analyzer steps run on this computer and make no model call.
    let enabled: Vec<_> = config
        .steps
        .iter()
        .filter(|step| step.enabled && step.kind.is_model())
        .collect();
    let parallel = enabled
        .iter()
        .filter(|step| step.phase == Phase::Parallel)
        .count() as u64;
    let adaptive = specialist_policy(config, settings).zip(adaptive_agent_count_range(config));
    let specialists_high = adaptive.as_ref().map_or(0, |(_, (_, high))| *high as u64);
    for step in &enabled {
        let providers: Vec<&str> = if step.agents.is_empty() {
            vec![settings.preferred_provider.as_str()]
        } else if step.phase == Phase::Sequential {
            vec![step.agents[0].as_str()]
        } else {
            step.agents.iter().map(String::as_str).collect()
        };
        let agents = providers.len() as u64;
        let stage = review::stage(step);
        // A review with no comments skips its checking and ranking calls, but
        // a real Paper Review always has comments, so the low end includes one
        // checking group and the ranking call like every other step.
        let shares = document_shares(config, step, document_tokens);
        let units_low = shares.map_or(1, |(low, ..)| low);
        // A fan-out runs once per matching item, up to its declared cap.
        let units_high = if let Some((_, high, _)) = shares {
            high
        } else if step.phase == Phase::Parallel {
            step.for_each
                .as_ref()
                .map_or(1, |fan_out| u64::from(fan_out.max.max(1)))
        } else if stage == Some(review::CHECK) {
            review::MAX_GROUPS as u64
        } else if super::validation::batches_enabled(step) {
            super::validation::MAX_BATCHES as u64
        } else {
            1
        };
        let merge = agents > 1 && config.merge.enabled && step.phase == Phase::Parallel;
        let (input, output_low, output_high) = if let Some((.., share)) = shares {
            (share + PROMPT_TOKENS, 3_000, 15_000)
        } else if step.phase == Phase::Parallel {
            (document_tokens + PROMPT_TOKENS, 3_000, 8_000)
        } else {
            let upstream = ((parallel + specialists_high) * REPORT_TOKENS).min(MAX_UPSTREAM_TOKENS);
            if stage == Some(review::RANK) {
                let source = if step
                    .context
                    .include
                    .iter()
                    .any(|s| matches!(s, ArtifactSelector::Primary { .. }))
                {
                    document_tokens
                } else {
                    0
                };
                (source + PROMPT_TOKENS + upstream, 0, 8_000)
            } else {
                (document_tokens + PROMPT_TOKENS + upstream, 6_000, 16_000)
            }
        };
        let rounds = agent_rounds(step);
        // Each group gets the document but only its own comments.
        let unit_input_high = if stage == Some(review::CHECK) {
            document_tokens
                + PROMPT_TOKENS
                + (input - document_tokens - PROMPT_TOKENS).div_ceil(units_high)
        } else {
            input
        };
        for provider in providers {
            account(
                provider,
                step.model_selection_for(settings, provider),
                Calls::units(
                    units_low,
                    units_high,
                    &one_call(input, (output_low, output_high), rounds),
                    &one_call(unit_input_high, (output_low, output_high), rounds),
                ),
                &mut estimate,
            );
        }
        if merge {
            let (provider, selection) = merge_selection(config, settings);
            account(
                &provider,
                selection,
                Calls {
                    low: 1,
                    high: units_high,
                    input_low: input + (agents * REPORT_TOKENS).min(MAX_UPSTREAM_TOKENS),
                    input_high: (input + (agents * REPORT_TOKENS).min(MAX_UPSTREAM_TOKENS))
                        * units_high
                        * 3
                        / 2,
                    cached_low: 0,
                    cached_high: 0,
                    output_low,
                    output_high: output_high * units_high,
                },
                &mut estimate,
            );
        }
    }
    if let Some((donor, (low, high))) = adaptive {
        let (low, high) = (low as u64, high as u64);
        let input = document_tokens + PROMPT_TOKENS;
        let rounds = agent_rounds(&donor);
        let calls = |rounds| {
            let call = one_call(input, (3_000, 8_000), rounds);
            Calls::units(low, high, &call, &call)
        };
        let providers = if donor.agents.is_empty() {
            std::slice::from_ref(&settings.preferred_provider)
        } else {
            donor.agents.as_slice()
        };
        for provider in providers {
            account(
                provider,
                donor.model_selection_for(settings, provider),
                calls(rounds),
                &mut estimate,
            );
        }
        if donor.agents.len() > 1 && config.merge.enabled {
            let (provider, selection) = merge_selection(config, settings);
            account(&provider, selection, calls(None), &mut estimate);
        }
    }
    if let Some((low, high)) = local_time.total(document_tokens) {
        estimate.local_seconds_low = Some(low);
        estimate.local_seconds_high = Some(high.max(low));
    }
    if any_api {
        estimate.api_cost_low = Some(cost.0);
        estimate.api_cost_high = Some(cost.1);
    }
    estimate.exceeds_cost_limit = matches!(
        (budget.max_cost_usd, estimate.api_cost_high),
        (Some(limit), Some(high)) if high > limit
    );
    estimate.exceeds_call_limit = budget
        .max_calls
        .is_some_and(|limit| estimate.requests_high > u64::from(limit));
    estimate
}

/// Rough token count of a run's primary input before extraction. PDFs use
/// their page count; a LaTeX project the files it includes; other text formats
/// their size; DOCX its compressed size.
pub fn document_token_estimate(path: &str, pdf_pages: Option<u32>) -> u64 {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".pdf") {
        if let Some(pages) = pdf_pages {
            return u64::from(pages) * 700;
        }
    }
    let bytes = crate::pipeline::extract::source_text_bytes(std::path::Path::new(path))
        .unwrap_or_else(|| std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0));
    if lower.ends_with(".docx") {
        bytes / 5
    } else if lower.ends_with(".pdf") {
        bytes / 20
    } else {
        bytes / 4
    }
}

/// Preflight estimate for the Review preview. Each provider's default model
/// is resolved once with a short timeout; an unresolved model is unpriced.
pub async fn preview_estimate(
    config: &PipelineConfig,
    settings: &Settings,
    paper_path: Option<&str>,
    author_note: Option<&str>,
) -> UsageEstimate {
    let document_tokens = match paper_path.filter(|path| !path.trim().is_empty()) {
        Some(path) => {
            let owned = path.to_string();
            tokio::task::spawn_blocking(move || {
                let pages = owned
                    .to_ascii_lowercase()
                    .ends_with(".pdf")
                    .then(|| crate::pipeline::extract::pdf_page_count(owned.as_ref()))
                    .flatten();
                document_token_estimate(&owned, pages)
            })
            .await
            .unwrap_or(0)
        }
        None => 0,
    };
    // Collect through the estimator itself, so every reviewer, stage override,
    // and merge is resolved with exactly the policy that will be priced.
    let selections = {
        let selections = std::cell::RefCell::new(Vec::<(String, Option<ModelSelection>)>::new());
        let unpriced = |provider: &str, selection: Option<&ModelSelection>| {
            let entry = (provider.to_string(), selection.cloned());
            if !selections.borrow().contains(&entry) {
                selections.borrow_mut().push(entry);
            }
            provider_pricing(provider, settings, String::new())
        };
        estimate_usage(
            config,
            document_tokens,
            settings,
            &unpriced,
            RunBudget::from_settings(settings),
            author_note,
        );
        selections.into_inner()
    };
    let mut resolved = Vec::new();
    for (provider, selection) in selections {
        // Subscription and local estimates count calls only. Resolving a
        // model for them can start a catalog refresh with no effect on cost.
        let named = match &selection {
            Some(ModelSelection::Pinned { model }) if provider == "local" => model.clone(),
            _ if provider == "local" => settings.local_model.trim().to_owned(),
            _ => String::new(),
        };
        let unpriced = provider_pricing(&provider, settings, named);
        if !unpriced.api
            || crate::connections::ConnectionId::for_review(&provider, settings).ok()
                == Some(crate::connections::ConnectionId::ClaudeCodeApi)
        {
            resolved.push((provider, selection, unpriced));
            continue;
        }
        let model = tokio::time::timeout(
            std::time::Duration::from_secs(3),
            crate::model_catalog::resolve(&provider, settings, selection.as_ref()),
        )
        .await
        .ok()
        .and_then(Result::ok)
        .map(|r| r.resolved_model)
        .unwrap_or_default();
        let pricing = provider_pricing(&provider, settings, model);
        resolved.push((provider, selection, pricing));
    }
    let pricing = |provider: &str, selection: Option<&ModelSelection>| {
        resolved
            .iter()
            .find(|(p, s, _)| p == provider && s.as_ref() == selection)
            .map(|(_, _, price)| price.clone())
            .expect("every estimated invocation was resolved")
    };
    estimate_usage(
        config,
        document_tokens,
        settings,
        &pricing,
        RunBudget::from_settings(settings),
        author_note,
    )
}

#[cfg(test)]
mod billing_tests {
    use super::*;
    #[test]
    fn native_api_pricing_never_uses_subscription_or_direct_api_estimates() {
        for (mode, api, priced) in [
            ("subscription", false, true),
            ("api", true, true),
            ("code_api", true, false),
        ] {
            let settings = Settings {
                claude_access_mode: mode.into(),
                ..Default::default()
            };
            let price = provider_pricing("claude", &settings, "claude-sonnet-4-6".into());
            assert_eq!(price.api, api, "{mode}");
            assert_eq!(price.price.is_some(), priced, "{mode}");
        }
    }
}

#[cfg(test)]
#[path = "estimate_tests.rs"]
mod tests;
