//! Per-run admission for provider submissions. A reservation holds estimated
//! list-price spend until usage arrives. An ambiguous request keeps its estimate.
//!
//! Spend is split in two. `settled` is what finished requests cost, plus the
//! estimates of requests whose outcome is unknown. `in_flight` holds the
//! estimates of requests still running. Only settled spend can refuse a
//! request outright; a request that fits once running ones settle waits.
use super::{RunBudget, BUDGET_STOP_PREFIX};
use crate::review_run::ReviewRun as _;
use crate::{output, run_scope};
use std::sync::Arc;
use std::time::Duration;

/// How often a waiting request re-checks the time limit and its admission.
const ADMISSION_RECHECK: Duration = Duration::from_secs(5);

#[derive(Default)]
pub(crate) struct DispatchBudget {
    limits: RunBudget,
    /// Leaves out time spent with PDF parsing paused.
    pub(crate) started: Option<run_scope::paddle::Clock>,
    attempts: u64,
    settled: f64,
    in_flight: f64,
    generation: u64,
    released: Arc<tokio::sync::Notify>,
}

/// The answer to one admission attempt.
#[derive(Debug, PartialEq)]
enum Admission {
    /// The estimate now held in flight, and whether the attempt was counted.
    Admitted { estimate: f64, counted: bool },
    /// Fits once requests still running report what they cost.
    Wait,
}

impl DispatchBudget {
    pub(crate) fn new(
        limits: RunBudget,
        generation: u64,
        started: run_scope::paddle::Clock,
    ) -> Self {
        Self {
            limits,
            generation,
            started: Some(started),
            ..Self::default()
        }
    }

    fn admit(&mut self, api: Option<(&str, u64, u64)>) -> Result<Admission, String> {
        // Standalone tooling and legacy callers without a frozen Review
        // retain their telemetry but share no per-run allowance.
        if self.started.is_none() {
            return Ok(Admission::Admitted {
                estimate: 0.0,
                counted: false,
            });
        }
        if let Some(max) = self.limits.max_calls {
            if self.attempts >= u64::from(max) {
                return Err(format!("{BUDGET_STOP_PREFIX} limit of {max} model calls."));
            }
        }
        if let (Some(max), Some(start)) = (self.limits.max_minutes, &self.started) {
            if start.elapsed().as_secs() >= u64::from(max) * 60 {
                return Err(format!("{BUDGET_STOP_PREFIX} time limit of {max} minutes."));
            }
        }
        let mut estimate = 0.0;
        if let (Some(max), Some((model, input, output))) = (self.limits.max_cost_usd, api) {
            estimate =
                output::estimate_request_cost(model, input, output, 0, 0).ok_or_else(|| {
                    format!(
                "{BUDGET_STOP_PREFIX} cost control: no API list price is available for '{model}'."
            )
                })?;
            if self.settled + estimate > max || self.settled >= max {
                return Err(format!("{BUDGET_STOP_PREFIX} cost limit of ${max:.2} (${:.4} spent, and this request could cost up to ${estimate:.4}).", self.settled));
            }
            if self.settled + self.in_flight + estimate > max {
                return Ok(Admission::Wait);
            }
        }
        self.attempts += 1;
        self.in_flight += estimate;
        Ok(Admission::Admitted {
            estimate,
            counted: true,
        })
    }

    /// Undoes an admission whose request was refused before it was sent.
    fn unadmit(&mut self, generation: u64, estimate: f64) {
        if self.generation == generation {
            self.attempts = self.attempts.saturating_sub(1);
            self.in_flight = (self.in_flight - estimate).max(0.0);
        }
    }

    /// Moves a finished reservation out of `in_flight`.
    fn release(&mut self, generation: u64, estimate: f64, actual: f64) {
        if self.generation == generation {
            self.in_flight = (self.in_flight - estimate).max(0.0);
            self.settled += actual;
        }
    }
}

pub(crate) struct Reservation {
    caller: Option<crate::usage_allowance::Hold>,
    scope: std::sync::Arc<run_scope::RunScope>,
    generation: u64,
    estimate: f64,
    /// Whether this reservation still holds its estimate in `in_flight`.
    open: bool,
    /// Whether admission counted this request as an attempt.
    counted: bool,
}

impl Reservation {
    pub(crate) fn settle(mut self, model: &str, input: u64, output: u64, cached: u64, write: u64) {
        if let Some(hold) = self.caller.take() {
            hold.settle(model, [input, output, cached, write]);
        }
        if self.estimate > 0.0 {
            // An unpriced result keeps the estimate, as an ambiguous request does.
            let actual = output::estimate_request_cost(model, input, output, cached, write)
                .unwrap_or(self.estimate);
            self.close(actual);
        }
        self.open = false;
    }

    /// Releases a request refused after admission and before it was sent: the
    /// caller's hold is settled at zero, and the attempt and its estimate are
    /// returned to the run.
    fn refuse(mut self, model: &str) {
        if let Some(hold) = self.caller.take() {
            hold.settle(model, [0; 4]);
        }
        // Uncounted admissions (no run budget) hold nothing to return.
        if !std::mem::take(&mut self.open) || !self.counted {
            return;
        }
        let released = {
            let mut budget = self
                .scope
                .review()
                .dispatch_budget
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            budget.unadmit(self.generation, self.estimate);
            budget.released.clone()
        };
        released.notify_waiters();
    }

    fn close(&mut self, actual: f64) {
        if !std::mem::take(&mut self.open) {
            return;
        }
        let released = {
            let mut budget = self
                .scope
                .review()
                .dispatch_budget
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            budget.release(self.generation, self.estimate, actual);
            budget.released.clone()
        };
        released.notify_waiters();
    }
}

impl Drop for Reservation {
    /// A request dropped without its usage is charged its estimate.
    fn drop(&mut self) {
        if self.estimate > 0.0 {
            let estimate = self.estimate;
            self.close(estimate);
        }
    }
}

pub(crate) fn admitted_attempts() -> u64 {
    run_scope::current()
        .review()
        .dispatch_budget
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .attempts
}

pub(crate) fn reserve(
    api: Option<(&str, u64, u64)>,
    logical_start: bool,
) -> Result<Reservation, String> {
    reserve_as(
        api,
        logical_start,
        if api.is_some() {
            crate::usage_allowance::Class::Api
        } else {
            crate::usage_allowance::Class::Subscription
        },
    )
}

pub(crate) fn reserve_as(
    api: Option<(&str, u64, u64)>,
    logical_start: bool,
    class: crate::usage_allowance::Class,
) -> Result<Reservation, String> {
    let scope = run_scope::current();
    let admitted = {
        let mut budget = scope
            .review()
            .dispatch_budget
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        match budget.admit(admission_api(api, class))? {
            Admission::Admitted { estimate, counted } => (estimate, counted, budget.generation),
            // A caller that cannot wait is refused, as before the split.
            Admission::Wait => {
                return Err(format!(
                    "{BUDGET_STOP_PREFIX} cost limit, counting requests that are still running."
                ))
            }
        }
    };
    finish_reservation(scope, admitted, api, logical_start, class)
}

/// Like `reserve_as`, but a request that fits once running requests settle
/// waits for them instead of failing.
pub(crate) async fn reserve_waiting(
    api: Option<(&str, u64, u64)>,
    logical_start: bool,
    class: crate::usage_allowance::Class,
    pass_key: Option<&str>,
) -> Result<Reservation, String> {
    let scope = run_scope::current();
    loop {
        let released = {
            let mut budget = scope
                .review()
                .dispatch_budget
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            match budget.admit(admission_api(api, class))? {
                Admission::Admitted { estimate, counted } => {
                    let admitted = (estimate, counted, budget.generation);
                    drop(budget);
                    return finish_reservation(scope, admitted, api, logical_start, class);
                }
                Admission::Wait => budget.released.clone(),
            }
        };
        let notified = released.notified();
        // The periodic re-check applies the time limit and covers a release
        // that landed between the admission check and this wait.
        crate::cancellation::await_or_cancel(
            tokio::time::timeout(ADMISSION_RECHECK, notified),
            pass_key,
        )
        .await?
        .ok();
    }
}

fn admission_api(
    api: Option<(&str, u64, u64)>,
    class: crate::usage_allowance::Class,
) -> Option<(&str, u64, u64)> {
    if class == crate::usage_allowance::Class::Local {
        None
    } else {
        api
    }
}

fn finish_reservation(
    scope: std::sync::Arc<run_scope::RunScope>,
    (estimate, counted, generation): (f64, bool, u64),
    api: Option<(&str, u64, u64)>,
    logical_start: bool,
    class: crate::usage_allowance::Class,
) -> Result<Reservation, String> {
    // A refusal from here on was never sent, so `refuse` returns what
    // admission took instead of charging the estimate as a drop would.
    let mut reservation = Reservation {
        caller: None,
        estimate,
        generation,
        scope,
        open: true,
        counted,
    };
    let (model, input, output) = api.unwrap_or(("", 0, 0));
    match crate::usage_allowance::Hold::reserve(
        reservation.scope.review().allowance.get(),
        class,
        model,
        input,
        output,
    ) {
        Ok(caller) => reservation.caller = caller,
        Err(error) => {
            reservation.refuse(model);
            return Err(format!("{BUDGET_STOP_PREFIX} {error}"));
        }
    }
    if logical_start {
        if let Err(error) = crate::pipeline::budget::review::record_provider_attempt() {
            reservation.refuse(model);
            return Err(error);
        }
    }
    Ok(reservation)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn parallel_dispatch_cannot_exceed_the_calls_left_after_orientation() {
        let active = run_scope::ActiveScope::begin("dispatch-admission");
        run_scope::scoped(active.scope().clone(), async {
            *run_scope::current()
                .review()
                .dispatch_budget
                .lock()
                .unwrap() = DispatchBudget::new(
                RunBudget {
                    max_calls: Some(2),
                    ..Default::default()
                },
                1,
                run_scope::paddle::Clock::start(),
            );
            reserve(None, true).unwrap(); // orientation
            let mut units = tokio::task::JoinSet::new();
            for _ in 0..10 {
                run_scope::spawn_in(&mut units, async { reserve(None, true).is_ok() });
            }
            let mut dispatched = 0;
            while let Some(unit) = units.join_next().await {
                dispatched += usize::from(unit.unwrap());
            }
            assert_eq!(dispatched, 1);
            assert_eq!(run_scope::current().usage().provider_attempts, 2);
            assert!(reserve(None, true).is_err()); // retry, backup or reconciliation
        })
        .await;
    }

    #[test]
    fn spend_is_reserved_before_admitting_another_request() {
        let limit = output::estimate_cost("claude-sonnet", 1000, 1000, 0, 0).unwrap();
        let mut budget = DispatchBudget::new(
            RunBudget {
                max_cost_usd: Some(limit),
                ..Default::default()
            },
            1,
            run_scope::paddle::Clock::start(),
        );
        assert!(budget.admit(Some(("unknown-price", 1, 1))).is_err());
        assert!(budget.admit(Some(("claude-sonnet", 1000, 1000))).is_ok());
        // The running request may still cost its estimate: wait for it.
        assert_eq!(
            budget.admit(Some(("claude-sonnet", 1, 1))),
            Ok(Admission::Wait)
        );
        // Once it settled at its full estimate, the limit is reached.
        budget.release(1, limit, limit);
        assert!(budget.admit(Some(("claude-sonnet", 1, 1))).is_err());
    }

    #[tokio::test]
    async fn a_request_waits_for_running_ones_and_is_admitted_when_they_cost_less() {
        let active = run_scope::ActiveScope::begin("dispatch-wait");
        run_scope::scoped(active.scope().clone(), async {
            let per_request = output::estimate_cost("claude-sonnet", 10_000, 4_000, 0, 0).unwrap();
            *run_scope::current()
                .review()
                .dispatch_budget
                .lock()
                .unwrap() = DispatchBudget::new(
                RunBudget {
                    max_cost_usd: Some(per_request * 2.5),
                    ..Default::default()
                },
                1,
                run_scope::paddle::Clock::start(),
            );
            let api = Some(("claude-sonnet", 10_000, 4_000));
            let class = crate::usage_allowance::Class::Api;
            let first = reserve_waiting(api, true, class, None).await.unwrap();
            let second = reserve_waiting(api, true, class, None).await.unwrap();
            let third = run_scope::spawn(async move {
                reserve_waiting(api, true, class, None).await.map(|_| ())
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            assert!(
                !third.is_finished(),
                "the third request must wait, not fail"
            );
            first.settle("claude-sonnet", 1_000, 400, 0, 0);
            second.settle("claude-sonnet", 1_000, 400, 0, 0);
            tokio::time::timeout(Duration::from_secs(2), third)
                .await
                .expect("admitted once the others settled")
                .unwrap()
                .unwrap();
        })
        .await;
    }

    /// A caller allowance that refuses API requests, or records how each
    /// request it admitted was settled.
    #[derive(Default)]
    struct Ledger {
        refuse: bool,
        settled: std::sync::Mutex<Vec<(i64, [u64; 4])>>,
        next: std::sync::atomic::AtomicI64,
    }

    impl crate::usage_allowance::Meter for Ledger {
        fn reserve(
            &self,
            _: crate::usage_allowance::Class,
            _: &str,
            _: u64,
            _: u64,
        ) -> Result<i64, String> {
            if self.refuse {
                return Err("the automation's cost cap would be exceeded".into());
            }
            Ok(self.next.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1)
        }

        fn settle(&self, id: i64, _: &str, tokens: [u64; 4]) -> Result<(), String> {
            self.settled.lock().unwrap().push((id, tokens));
            Ok(())
        }
    }

    fn limited_budget() -> DispatchBudget {
        DispatchBudget::new(
            RunBudget {
                max_calls: Some(5),
                max_cost_usd: Some(100.0),
                ..Default::default()
            },
            1,
            run_scope::paddle::Clock::start(),
        )
    }

    #[tokio::test]
    async fn a_request_the_caller_allowance_refuses_returns_its_admission() {
        let active = run_scope::ActiveScope::begin("dispatch-allowance-refusal");
        let ledger = Arc::new(Ledger {
            refuse: true,
            ..Default::default()
        });
        let _ = active.scope().review().allowance.set(ledger.clone());
        run_scope::scoped(active.scope().clone(), async {
            *run_scope::current()
                .review()
                .dispatch_budget
                .lock()
                .unwrap() = limited_budget();
            let error = reserve(Some(("claude-sonnet", 1_000, 1_000)), true)
                .err()
                .unwrap();
            assert!(error.contains("cost cap"), "{error}");
            assert_eq!(admitted_attempts(), 0);
            let scope = run_scope::current();
            let budget = scope.review().dispatch_budget.lock().unwrap();
            assert_eq!((budget.in_flight, budget.settled), (0.0, 0.0));
            drop(budget);
            assert_eq!(run_scope::current().usage().provider_attempts, 0);
        })
        .await;
    }

    #[tokio::test]
    async fn a_second_attempt_the_review_limit_refuses_releases_its_holds() {
        let active = run_scope::ActiveScope::begin("dispatch-review-refusal");
        let ledger = Arc::new(Ledger::default());
        let _ = active.scope().review().allowance.set(ledger.clone());
        run_scope::scoped(active.scope().clone(), async {
            *run_scope::current()
                .review()
                .dispatch_budget
                .lock()
                .unwrap() = limited_budget();
            let settings = crate::settings::Settings {
                review_max_calls: 1,
                ..Default::default()
            };
            let _review =
                crate::pipeline::budget::review::begin(&settings, std::time::Instant::now());
            let permit = crate::pipeline::budget::review::admit().unwrap();
            permit
                .scope(async {
                    let api = Some(("claude-sonnet", 1_000, 1_000));
                    let first = reserve(api, true).unwrap();
                    // A warm-up or fallback inside the same invocation.
                    assert!(reserve(api, true).is_err());
                    assert_eq!(admitted_attempts(), 1);
                    assert_eq!(*ledger.settled.lock().unwrap(), [(2, [0; 4])]);
                    let scope = run_scope::current();
                    let estimate = output::estimate_cost("claude-sonnet", 1_000, 1_000, 0, 0);
                    assert_eq!(
                        Some(scope.review().dispatch_budget.lock().unwrap().in_flight),
                        estimate
                    );
                    first.settle("claude-sonnet", 10, 10, 0, 0);
                })
                .await;
        })
        .await;
    }

    #[tokio::test]
    async fn a_dropped_reservation_keeps_its_estimate_and_wakes_waiters() {
        let active = run_scope::ActiveScope::begin("dispatch-drop");
        run_scope::scoped(active.scope().clone(), async {
            let per_request = output::estimate_cost("claude-sonnet", 1_000, 1_000, 0, 0).unwrap();
            *run_scope::current()
                .review()
                .dispatch_budget
                .lock()
                .unwrap() = DispatchBudget::new(
                RunBudget {
                    max_cost_usd: Some(per_request * 1.5),
                    ..Default::default()
                },
                1,
                run_scope::paddle::Clock::start(),
            );
            let api = Some(("claude-sonnet", 1_000, 1_000));
            let class = crate::usage_allowance::Class::Api;
            let first = reserve_waiting(api, true, class, None).await.unwrap();
            let waiting = run_scope::spawn(async move {
                reserve_waiting(api, true, class, None).await.map(|_| ())
            });
            tokio::time::sleep(Duration::from_millis(50)).await;
            drop(first);
            let error = tokio::time::timeout(Duration::from_secs(2), waiting)
                .await
                .expect("woken by the drop")
                .unwrap()
                .unwrap_err();
            assert!(error.contains("cost limit"), "{error}");
        })
        .await;
    }
}

#[cfg(test)]
#[test]
fn native_claude_api_cannot_bypass_a_dollar_budget() {
    let mut budget = DispatchBudget::new(
        RunBudget {
            max_cost_usd: Some(10.0),
            ..Default::default()
        },
        1,
        run_scope::paddle::Clock::start(),
    );
    let error = budget
        .admit(Some((
            crate::usage_allowance::CLAUDE_CODE_API_BILLING,
            0,
            0,
        )))
        .unwrap_err();
    assert!(error.contains("cost control"));
    assert_eq!(budget.attempts, 0);
    assert!(budget.admit(None).is_ok());
}
