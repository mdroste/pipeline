//! Published API list prices, from the policy bundled with the build.
//!
//! No provider publishes prices through its API, so a model released after the
//! build takes its family's newest known price: `claude-opus-{version}` covers
//! an Opus that has no entry of its own. Prices feed estimates and cost limits,
//! never billing. A model outside every known family has no price, and a run
//! with a cost limit then stops rather than guess.
use super::policy::bundled_policy;
use super::tiers;
use serde::Deserialize;
use std::sync::LazyLock;

/// US dollars per million tokens.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ListPrice {
    pub input: f64,
    pub output: f64,
    pub cached_input: f64,
    pub cache_write: f64,
}

#[derive(Debug, Clone, Copy, Deserialize)]
struct Rates {
    input: f64,
    output: f64,
    /// Unlisted cache rates are charged as ordinary input, so an estimate
    /// never treats reported cache use as free.
    cached_input: Option<f64>,
    cache_write: Option<f64>,
}

impl From<Rates> for ListPrice {
    fn from(rates: Rates) -> Self {
        Self {
            input: rates.input,
            output: rates.output,
            cached_input: rates.cached_input.unwrap_or(rates.input),
            cache_write: rates.cache_write.unwrap_or(rates.input),
        }
    }
}

/// The rates of a whole request whose prompt is over `over` tokens.
#[derive(Debug, Clone, Copy, Deserialize)]
struct LongPrompt {
    over: u64,
    #[serde(flatten)]
    rates: Rates,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct PriceEntry {
    /// A model ID, a `{version}` family pattern, or a word in the name.
    pub(super) model: String,
    #[serde(flatten)]
    rates: Rates,
    #[serde(default)]
    long: Option<LongPrompt>,
}

static PRICES: LazyLock<Vec<PriceEntry>> = LazyLock::new(|| bundled_policy().prices);

/// The ID without a snapshot date or a context-window suffix such as `[1m]`.
fn base_id(model: &str) -> String {
    let model = model.trim().to_ascii_lowercase();
    let model = model.split('[').next().unwrap_or_default();
    crate::regex_cache::regex(r"-(?:\d{8}|\d{4}-\d{2}-\d{2})$")
        .replace(model, "")
        .into_owned()
}

/// An exact ID first, then a family pattern, then the longest entry named
/// inside the ID, which covers aliases such as `opus`.
fn entry(model: &str) -> Option<&'static PriceEntry> {
    let id = base_id(model);
    PRICES
        .iter()
        .find(|entry| entry.model == id)
        .or_else(|| {
            PRICES
                .iter()
                .find(|entry| tiers::recency(&entry.model, &id).is_some())
        })
        .or_else(|| {
            PRICES
                .iter()
                .filter(|entry| id.contains(&entry.model))
                .max_by_key(|entry| entry.model.len())
        })
}

/// The list price of a request with a prompt of `prompt_tokens`, cached input
/// included. Zero gives the ordinary price.
pub(crate) fn list_price(model: &str, prompt_tokens: u64) -> Option<ListPrice> {
    let entry = entry(model)?;
    let rates = match entry.long {
        Some(long) if prompt_tokens > long.over => long.rates,
        _ => entry.rates,
    };
    Some(rates.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn price(model: &str) -> Option<(f64, f64)> {
        list_price(model, 0).map(|price| (price.input, price.output))
    }

    #[test]
    fn known_models_keep_their_own_price() {
        for (model, expected) in [
            ("claude-opus-5-6", (4.0, 20.0)),
            ("claude-opus-5", (5.0, 25.0)),
            ("claude-opus-4-8[1m]", (5.0, 25.0)),
            ("claude-opus-4-20250514", (15.0, 75.0)),
            ("claude-opus-4-5-20251101", (5.0, 25.0)),
            ("claude-sonnet-4-6", (3.0, 15.0)),
            ("claude-haiku-4-5-20251001", (1.0, 5.0)),
            ("claude-fable-5-2", (8.0, 40.0)),
            ("gpt-5.6-terra", (2.0, 12.0)),
            ("gpt-6.2-sol", (2.0, 10.0)),
            ("gpt-6.3-astra", (8.0, 40.0)),
            ("gpt-5.2-pro-2025-12-11", (21.0, 168.0)),
            ("gpt-4.1-mini", (0.4, 1.6)),
            ("gemini-3.1-pro-preview", (2.0, 12.0)),
            ("gemini-2.5-flash", (0.3, 2.5)),
        ] {
            assert_eq!(price(model), Some(expected), "{model}");
        }
    }

    #[test]
    fn a_later_release_takes_its_familys_newest_price() {
        assert_eq!(price("claude-opus-7-1"), price("claude-opus-5-6"));
        assert_eq!(price("gpt-7-sol"), price("gpt-6.2-sol"));
        assert_eq!(price("gemini-4.2-flash"), price("gemini-3.8-flash"));
        assert_eq!(price("opus"), price("claude-opus-5-6"));
        assert_eq!(price("sonnet[1m]"), price("claude-sonnet-5-6"));
        for unknown in ["some-unknown-model", "", "gemini-4-neon", "gpt-7"] {
            assert_eq!(price(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn cache_rates_follow_the_model_and_default_to_ordinary_input() {
        let opus = list_price("claude-opus-5-6", 0).unwrap();
        assert_eq!((opus.cached_input, opus.cache_write), (0.2, 5.0));
        let older = list_price("claude-opus-4-8", 0).unwrap();
        assert_eq!((older.cached_input, older.cache_write), (0.5, 6.25));
        let unlisted = list_price("o3", 0).unwrap();
        assert_eq!((unlisted.cached_input, unlisted.cache_write), (2.0, 2.0));
    }

    #[test]
    fn a_long_prompt_is_charged_at_the_long_rates() {
        let input = |tokens| list_price("claude-haiku-5-5", tokens).unwrap().input;
        assert_eq!(input(100_000), 0.1);
        assert_eq!(input(100_001), 0.5);
        assert_eq!(list_price("gpt-5.6-sol", 300_000).unwrap().output, 45.0);
        // Current Claude Opus models have one price at every length.
        assert_eq!(list_price("claude-opus-5-6", 900_000).unwrap().input, 4.0);
    }

    /// A tier can move to any later model, and a cost limit refuses a model
    /// with no price, so every automatic model needs one.
    #[test]
    fn every_bundled_and_automatic_model_has_a_price() {
        for transport in bundled_policy().transports.values() {
            for model in &transport.models {
                assert!(price(&model.id).is_some(), "{}", model.id);
            }
            for pattern in transport.newest.values() {
                let future = pattern.replace("{version}", "99");
                assert!(price(&future).is_some(), "{future}");
            }
        }
    }
}
