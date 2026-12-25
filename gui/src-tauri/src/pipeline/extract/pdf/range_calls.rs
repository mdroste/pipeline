//! A phase shares one deadline across queued ranges and reserves provider cleanup.
use super::llm::LLM_EXTRACTION_CONCURRENCY;
use std::{collections::BTreeMap, future::Future, time::Duration};
use tokio::time::Instant;

#[derive(Clone, Copy)]
pub(super) struct RangeBudget {
    deadline: Instant,
}
impl RangeBudget {
    pub(super) fn initial(document_deadline: Instant) -> Self {
        let now = Instant::now();
        Self {
            deadline: now + document_deadline.saturating_duration_since(now) / 2,
        }
    }
    pub(super) fn remaining(document_deadline: Instant) -> Self {
        // Leave a small window for completeness verification and returning the result.
        Self {
            deadline: document_deadline
                .checked_sub(Duration::from_secs(1))
                .unwrap_or(document_deadline),
        }
    }
    fn timeout_secs(self, queued: usize) -> Result<u64, String> {
        let waves = queued.div_ceil(LLM_EXTRACTION_CONCURRENCY).max(1) as u32;
        // call::execute_provider_once can take up to five seconds to reap a CLI.
        let remaining = self.deadline.saturating_duration_since(Instant::now());
        let available = remaining.saturating_sub(Duration::from_secs(5)).as_secs();
        let minimum = crate::pipeline::api_common::MIN_REMAINING_SECS;
        if available < minimum {
            return Err("LLM extraction range phase exhausted its time budget".into());
        }
        // A fair share below the provider's minimum would reject a call before
        // sending it, wasting its reservation. Give one useful call a chance,
        // while always keeping its cleanup inside this phase's deadline.
        let seconds = (remaining / waves)
            .saturating_sub(Duration::from_secs(5))
            .as_secs()
            .max(minimum)
            .min(available);
        Ok(seconds)
    }
}

pub(super) async fn run_ranges<F, Fut>(
    app: &crate::emit::EventBus,
    ranges: &[(u32, u32)],
    budget: RangeBudget,
    mut call: F,
) -> Result<(BTreeMap<u32, String>, Vec<String>), String>
where
    F: FnMut(u32, u32, u64) -> Fut,
    Fut: Future<Output = Result<BTreeMap<u32, String>, String>> + Send + 'static,
{
    let mut tasks = tokio::task::JoinSet::new();
    let mut next = 0;
    let mut sections = BTreeMap::new();
    let mut errors = Vec::new();
    let mut budget_stop = None;
    loop {
        if crate::cancellation::is_cancelled() {
            tasks.abort_all();
            return Err("Pipeline cancelled".into());
        }
        while budget_stop.is_none()
            && next < ranges.len()
            && tasks.len() < LLM_EXTRACTION_CONCURRENCY
        {
            if let Err(error) = crate::pipeline::budget::review::check() {
                budget_stop = Some(error);
                break;
            }
            let timeout = match budget.timeout_secs(ranges.len() - next) {
                Ok(seconds) => seconds,
                Err(error) => {
                    errors.push(error);
                    next = ranges.len();
                    break;
                }
            };
            let (start, end) = ranges[next];
            crate::run_scope::spawn_in(&mut tasks, call(start, end, timeout));
            next += 1;
        }
        let Some(result) = tasks.join_next().await else {
            break;
        };
        match result {
            Ok(Ok(found)) => sections.extend(found),
            Ok(Err(error)) if crate::pipeline::budget::review::stopped(&error) => {
                budget_stop = Some(error)
            }
            Ok(Err(error))
                if crate::pipeline::provider_error::Failure::from_legacy(&error)
                    .stops_retries() =>
            {
                tasks.abort_all();
                return Err(error);
            }
            other => {
                let error = match other {
                    Ok(Err(error)) => error,
                    Err(error) => format!("LLM extraction task failed: {error}"),
                    Ok(Ok(_)) => unreachable!(),
                };
                super::super::extraction_log(
                    app,
                    format!("WARNING: extraction range failed: {error}"),
                );
                errors.push(error);
            }
        }
    }
    if let Some(error) = budget_stop {
        return Err(error);
    }
    Ok((sections, errors))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };

    #[tokio::test(start_paused = true)]
    async fn short_budgets_allow_a_useful_request_but_never_exceed_the_phase() {
        let budget = RangeBudget::remaining(Instant::now() + Duration::from_secs(20));
        assert_eq!(budget.timeout_secs(100).unwrap(), 10);
        assert_eq!(budget.timeout_secs(1).unwrap(), 14);
        tokio::time::advance(Duration::from_secs(5)).await;
        assert!(budget.timeout_secs(1).is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_hung_range_leaves_time_to_retry_and_keeps_completed_pages() {
        let scope = crate::run_scope::ActiveScope::begin("range-deadline-regression");
        crate::run_scope::scoped(scope.scope().clone(), async {
            let app: crate::emit::EventBus = Arc::new(crate::emit::NullEvents);
            let deadline = Instant::now() + Duration::from_secs(120);
            // Staging and baseline time are already spent from the same deadline.
            tokio::time::advance(Duration::from_secs(20)).await;
            let (mut pages, failures) = run_ranges(
                &app,
                &[(1, 1), (2, 2)],
                RangeBudget::initial(deadline),
                |page, _, timeout| async move {
                    if page == 1 {
                        tokio::time::timeout(
                            Duration::from_secs(timeout),
                            std::future::pending::<()>(),
                        )
                        .await
                        .map_err(|_| "range timed out".to_string())?;
                    }
                    Ok(BTreeMap::from([(page, format!("page {page}"))]))
                },
            )
            .await
            .unwrap();
            assert_eq!(pages.keys().copied().collect::<Vec<_>>(), [2]);
            assert_eq!(failures.len(), 1);
            assert!(Instant::now() < deadline);
            let (retry, _) = run_ranges(
                &app,
                &[(1, 1)],
                RangeBudget::remaining(deadline),
                |page, _, _| async move {
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    Ok(BTreeMap::from([(page, "recovered".into())]))
                },
            )
            .await
            .unwrap();
            pages.extend(retry);
            assert_eq!(pages.len(), 2);
            assert!(Instant::now() < deadline);
            tokio::time::advance(deadline.saturating_duration_since(Instant::now())).await;
            let calls = AtomicUsize::new(0);
            let (none, errors) = run_ranges(
                &app,
                &[(3, 3)],
                RangeBudget::remaining(deadline),
                |_, _, _| {
                    calls.fetch_add(1, Ordering::SeqCst);
                    async { Ok(BTreeMap::new()) }
                },
            )
            .await
            .unwrap();
            assert!(none.is_empty());
            assert!(!errors.is_empty());
            assert_eq!(calls.load(Ordering::SeqCst), 0);
        })
        .await;
    }
}
