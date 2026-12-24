//! One time budget for a whole direct-API call.

use std::time::{Duration, Instant};

use super::MIN_REMAINING_SECS;

/// Longest a shared-context cache warm-up may run. A failed warm-up only
/// falls back to the provider's implicit prefix caching, so it must not use
/// up the step's time.
pub(crate) const WARM_UP_MAX: Duration = Duration::from_secs(120);

/// The configured step timeout counted from the start of the call, so the
/// shared-context slot wait, the warm-up, the tool loop and any fallback
/// share one deadline. `timeout_secs` stays as configured for error text.
#[derive(Clone, Copy, Debug)]
pub struct StepClock {
    deadline: Instant,
    timeout_secs: u64,
}

impl StepClock {
    pub fn new(start: Instant, timeout_secs: u64) -> Self {
        Self {
            deadline: start + Duration::from_secs(timeout_secs),
            timeout_secs,
        }
    }

    #[cfg(test)]
    pub fn starting_now(timeout_secs: u64) -> Self {
        Self::new(Instant::now(), timeout_secs)
    }

    /// The configured step timeout, for messages.
    pub fn timeout_secs(&self) -> u64 {
        self.timeout_secs
    }

    pub fn deadline(&self) -> Instant {
        self.deadline
    }

    pub fn remaining(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }

    /// Whether another request still has [`MIN_REMAINING_SECS`] to run.
    /// Elapsed time counts in whole seconds, as the step timeout always has,
    /// so a step whose timeout is exactly the minimum still sends its first
    /// request.
    pub fn has_time_for_request(&self) -> bool {
        self.remaining() > Duration::from_secs(MIN_REMAINING_SECS - 1)
    }

    /// This deadline, or `cap` from now if that comes first. The message
    /// still names the step timeout.
    pub fn capped(&self, cap: Duration) -> Self {
        Self {
            deadline: self.deadline.min(Instant::now() + cap),
            timeout_secs: self.timeout_secs,
        }
    }

    /// Wait for a shared-context slot only while the main request would still
    /// have time after it. `None` means skip the warm-up and rely on the
    /// provider's implicit prefix caching.
    pub(crate) async fn lock_slot<'a, T>(
        &self,
        slot: &'a tokio::sync::Mutex<T>,
    ) -> Option<tokio::sync::MutexGuard<'a, T>> {
        let wait = self
            .remaining()
            .saturating_sub(Duration::from_secs(MIN_REMAINING_SECS));
        tokio::time::timeout(wait, slot.lock()).await.ok()
    }
}

/// Logged when another step is still warming the shared context and waiting
/// for it would leave this step too little time.
pub(crate) fn log_slot_wait_skipped(app: &crate::emit::EventBus, label: &str) {
    super::log(
        app,
        format!(
            "{label}: another step is still preparing the shared context; continuing without waiting for it"
        ),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_start_leaves_less_time_and_caps_shorten_it_further() {
        let start = Instant::now() - Duration::from_secs(50);
        let clock = StepClock::new(start, 60);
        assert!(clock.remaining() <= Duration::from_secs(10));
        assert_eq!(clock.timeout_secs(), 60);
        // A timeout of exactly the minimum still allows its first request.
        assert!(StepClock::starting_now(MIN_REMAINING_SECS).has_time_for_request());
        let fresh = StepClock::starting_now(600);
        assert!(fresh.has_time_for_request());
        let capped = fresh.capped(Duration::from_secs(5));
        assert!(capped.remaining() <= Duration::from_secs(5));
        assert!(!capped.has_time_for_request());
        assert_eq!(capped.timeout_secs(), 600);
        // A cap later than the deadline changes nothing.
        assert_eq!(clock.capped(WARM_UP_MAX).deadline(), clock.deadline());
    }

    #[tokio::test]
    async fn a_held_slot_is_skipped_once_waiting_would_starve_the_main_request() {
        let slot = tokio::sync::Mutex::new(None::<String>);
        let held = slot.lock().await;
        let short = StepClock::starting_now(MIN_REMAINING_SECS);
        assert!(short.lock_slot(&slot).await.is_none());
        drop(held);
        assert!(short.lock_slot(&slot).await.is_some());
    }
}
