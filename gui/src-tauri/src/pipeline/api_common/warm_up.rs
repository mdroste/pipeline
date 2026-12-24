//! The warm-up that the direct OpenAI, Claude and Google connections make
//! once for a shared context, so that every step reading the same paper finds
//! its prefix already cached. The connections differ in what identifies a
//! prefix, in which settings the short request must keep, and in what is left
//! without it. Each one passes those in.

use std::future::Future;
use std::time::Duration;

use super::{log, StepClock, Usage};
use crate::pipeline::context_cache::PreparedContext;

/// Longest a warm-up may run. A failed one only falls back to the provider's
/// own prefix caching, so it must not use up the step's time.
const WARM_UP_MAX: Duration = Duration::from_secs(120);

/// The task that takes the place of the step's own in a warm-up request.
pub(crate) const WARM_UP_PROMPT: &str =
    "Acknowledge this shared context by replying only: Context prepared. Do not call tools.";

/// The reply does not matter, so it may stop at this many tokens.
pub(crate) const WARM_UP_OUTPUT_TOKENS: u32 = 32;

pub(crate) struct WarmUp<'a> {
    pub(crate) app: &'a crate::emit::EventBus,
    pub(crate) label: &'a str,
    pub(crate) clock: StepClock,
    /// The provider and what a step relies on without the warm-up, for the log.
    pub(crate) provider: &'static str,
    pub(crate) fallback: &'static str,
}

pub(crate) struct Warmed {
    /// What this step's own warm-up spent, if it made one.
    pub(crate) usage: Usage,
    /// The provider would not take the warm-up, from this step or another.
    pub(crate) refused: bool,
}

impl WarmUp<'_> {
    /// Warms `context` unless a step with the same `cache_key` already did.
    /// `build` makes the request, and `send` sends it under the deadline and
    /// label it is given.
    pub(crate) async fn run<Request, Sent>(
        self,
        context: &PreparedContext,
        cache_key: String,
        build: impl FnOnce() -> Result<Request, String>,
        send: impl FnOnce(Request, StepClock, String) -> Sent,
    ) -> Result<Warmed, String>
    where
        Sent: Future<Output = Result<(String, Usage), String>>,
    {
        let Self {
            app,
            label,
            clock,
            provider,
            fallback,
        } = self;
        let mut usage = Usage::default();
        let slot = context.slot(cache_key).await;
        let Some(mut state) = clock.lock_slot(&slot).await else {
            log(
                app,
                format!(
                    "{label}: another step is still preparing the shared context; continuing without waiting for it"
                ),
            );
            return Ok(Warmed {
                usage,
                refused: false,
            });
        };
        if state.is_none() {
            let warm_label = format!("{label} · cache warm-up");
            match send(build()?, clock.capped(WARM_UP_MAX), warm_label).await {
                Ok((_text, spent)) => {
                    usage = spent;
                    *state = Some("ready".to_string());
                    log(app, format!("{label}: {provider} shared context warmed"));
                }
                Err(error) => {
                    *state = Some("implicit".to_string());
                    log(
                        app,
                        format!(
                            "WARNING: {label}: {provider} cache warm-up was unavailable ({error}); continuing with {fallback}"
                        ),
                    );
                }
            }
        }
        Ok(Warmed {
            usage,
            refused: state.as_deref() == Some("implicit"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    async fn warm(
        context: &PreparedContext,
        key: &str,
        clock: StepClock,
        reply: Result<(String, Usage), String>,
    ) -> (Warmed, Option<(String, u64)>) {
        let app: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
        let mut sent = None;
        let warmed = WarmUp {
            app: &app,
            label: "Referee",
            clock,
            provider: "Fixture",
            fallback: "nothing",
        }
        .run(
            context,
            key.to_string(),
            || Ok(()),
            |(), clock, label| {
                sent = Some((label, clock.remaining().as_secs()));
                async { reply }
            },
        )
        .await
        .unwrap();
        (warmed, sent)
    }

    fn spent() -> Result<(String, Usage), String> {
        let usage = Usage {
            input_tokens: 900,
            ..Default::default()
        };
        Ok(("Context prepared.".into(), usage))
    }

    #[tokio::test]
    async fn a_context_is_warmed_once_for_each_key() {
        let context = PreparedContext::new("Paper text", &serde_json::Value::Null).unwrap();
        let clock = StepClock::starting_now(600);

        let (first, sent) = warm(&context, "a", clock, spent()).await;
        let (label, seconds) = sent.unwrap();
        assert_eq!(label, "Referee · cache warm-up");
        assert!(seconds <= WARM_UP_MAX.as_secs());
        assert_eq!(first.usage.input_tokens, 900);
        assert!(!first.refused);

        // Only the step that warmed it pays for it.
        let (second, sent) = warm(&context, "a", clock, spent()).await;
        assert!(sent.is_none());
        assert_eq!(second.usage.input_tokens, 0);
        assert!(!second.refused);

        assert!(warm(&context, "b", clock, spent()).await.1.is_some());
    }

    #[tokio::test]
    async fn a_refused_warm_up_is_not_tried_again() {
        let context = PreparedContext::new("Paper text", &serde_json::Value::Null).unwrap();
        let clock = StepClock::starting_now(600);
        let (first, _) = warm(&context, "a", clock, Err("no".into())).await;
        assert!(first.refused);
        let (second, sent) = warm(&context, "a", clock, spent()).await;
        assert!(sent.is_none());
        assert!(second.refused);
    }

    #[tokio::test]
    async fn a_step_short_of_time_does_not_wait_for_another_warm_up() {
        let context = PreparedContext::new("Paper text", &serde_json::Value::Null).unwrap();
        let slot = context.slot("a".to_string()).await;
        let _held = slot.lock().await;
        let clock = StepClock::starting_now(super::super::MIN_REMAINING_SECS);
        let (warmed, sent) = warm(&context, "a", clock, spent()).await;
        assert!(sent.is_none());
        assert!(!warmed.refused);
    }
}
