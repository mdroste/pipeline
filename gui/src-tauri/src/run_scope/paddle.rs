//! A queued review can pause its current Paddle parse. The marker lives beside
//! the private input, never in the published cache. Only the host changes it.
//! An accepted pause also gates the handoff to the rest of the review, even
//! if the parser finishes (or finds a cache hit) before observing the marker.
//! A review paused before its parse starts never holds the exclusive engine
//! gate, so other documents and Settings repairs need not wait for it.

use super::{lock, RunScope};
use crate::emit::EventBus;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
struct State {
    marker: Option<PathBuf>,
    since: Option<Instant>,
    paused: Duration,
}

#[derive(Default)]
pub(crate) struct PaddlePause(Mutex<State>);

impl PaddlePause {
    pub(crate) fn status(&self) -> Option<bool> {
        let state = lock(&self.0);
        state.marker.as_ref().map(|_| state.since.is_some())
    }

    pub(crate) fn marker(&self) -> Option<PathBuf> {
        lock(&self.0).marker.clone()
    }

    pub(crate) fn paused_time(&self) -> Duration {
        let state = lock(&self.0);
        state.paused + state.since.map_or(Duration::ZERO, |start| start.elapsed())
    }

    fn set(&self, paused: bool) -> Result<(), String> {
        let mut state = lock(&self.0);
        let path = state
            .marker
            .as_ref()
            .ok_or("PaddleOCR is no longer reading this document.")?;
        match (paused, state.since) {
            (true, None) => {
                std::fs::File::create_new(path)
                    .map_err(|e| format!("Could not pause PaddleOCR: {e}"))?;
                state.since = Some(Instant::now());
            }
            (false, Some(start)) => {
                std::fs::remove_file(path)
                    .map_err(|e| format!("Could not resume PaddleOCR: {e}"))?;
                state.paused += start.elapsed();
                state.since = None;
            }
            _ => {}
        }
        Ok(())
    }
}

impl RunScope {
    pub(crate) fn set_paddle_paused(&self, paused: bool) -> Result<(), String> {
        if self.is_cancelled() {
            return Err("This review has stopped.".into());
        }
        self.paddle.set(paused)?;
        self.signal();
        Ok(())
    }

    pub(crate) fn paddle_session<'a>(&'a self, app: &'a EventBus, path: PathBuf) -> Session<'a> {
        let session = Session { scope: self, app };
        if !self.is_fallback() {
            lock(&self.paddle.0).marker = Some(path);
            session.changed();
        }
        session
    }
}

pub(crate) struct Session<'a> {
    scope: &'a RunScope,
    app: &'a EventBus,
}

impl Session<'_> {
    fn changed(&self) {
        let _ = self
            .app
            .emit_event("pipeline:parser", serde_json::json!({}));
    }

    pub(crate) async fn checkpoint(&self) -> Result<(), String> {
        self.wait(false).await
    }

    fn paused(&self) -> bool {
        lock(&self.scope.paddle.0).since.is_some()
    }

    /// Acquire through `acquire` (such as the exclusive engine gate) without
    /// holding what it returns while paused. A pause that lands while
    /// `acquire` waits drops the result and waits for resume before trying
    /// again, so a paused review never blocks other documents or Settings.
    pub(crate) async fn acquire_unpaused<T, F, Fut>(&self, mut acquire: F) -> Result<T, String>
    where
        F: FnMut() -> Fut,
        Fut: std::future::Future<Output = Result<T, String>>,
    {
        loop {
            self.checkpoint().await?;
            let value = acquire().await?;
            if !self.paused() {
                return Ok(value);
            }
            drop(value);
        }
    }

    pub(crate) async fn finish<T>(&self, result: Result<T, String>) -> Result<T, String> {
        if self.scope.is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        let value = result?;
        self.wait(true).await?;
        Ok(value)
    }

    async fn wait(&self, closing: bool) -> Result<(), String> {
        let mut changes = self.scope.subscribe();
        loop {
            if self.scope.is_cancelled() {
                return Err("Pipeline cancelled".into());
            }
            {
                let mut state = lock(&self.scope.paddle.0);
                if state.since.is_none() {
                    // Close admission under the same lock as the last check.
                    if closing {
                        state.marker = None;
                    }
                    return Ok(());
                }
            }
            changes.changed().await.map_err(|_| "Pipeline cancelled")?;
        }
    }
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        if !self.scope.is_fallback() {
            let mut state = lock(&self.scope.paddle.0);
            state.marker = None;
            if let Some(start) = state.since.take() {
                state.paused += start.elapsed();
            }
            drop(state);
            self.changed();
        }
    }
}

/// Elapsed time for a limit that can span one or more pauses. Each timer
/// discounts only pauses since it began, including a pause still in progress.
pub(crate) struct Clock {
    started: Instant,
    previous: Duration,
}

impl Clock {
    pub(crate) fn start() -> Self {
        Self::from_start(Instant::now())
    }

    pub(crate) fn from_start(started: Instant) -> Self {
        Self::of(started, &super::current())
    }

    /// The clock of `scope`, for a caller that may run outside it.
    pub(crate) fn of(started: Instant, scope: &RunScope) -> Self {
        Self {
            started,
            previous: scope.paddle.paused_time(),
        }
    }

    pub(crate) fn adjusted_start(&self) -> Instant {
        self.started
            + super::current()
                .paddle
                .paused_time()
                .saturating_sub(self.previous)
    }

    pub(crate) fn elapsed(&self) -> Duration {
        self.adjusted_start().elapsed()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_scope::{scoped, ActiveScope};
    use std::sync::Arc;

    #[tokio::test]
    async fn pause_holds_completed_parse_until_resume_or_cancel() {
        for cancel in [false, true] {
            let run = ActiveScope::begin(format!("pause-completion-{cancel}"));
            let other = ActiveScope::begin(format!("other-parse-{cancel}"));
            let bus: EventBus = Arc::new(crate::emit::NullEvents);
            let input = tempfile::tempdir().unwrap();
            let marker = input.path().join(".pause");
            let scope = run.scope();
            assert!(scope.set_paddle_paused(true).is_err());
            let session = scope.paddle_session(&bus, marker.clone());
            assert_eq!(scope.paddle.status(), Some(false));
            scope.set_paddle_paused(true).unwrap();
            scope.set_paddle_paused(true).unwrap();
            assert!(marker.is_file());
            assert_eq!(scope.paddle.status(), Some(true));
            assert_eq!(other.scope().paddle.status(), None);
            let mut result = std::pin::pin!(session.finish(Ok("parsed")));
            assert!(tokio::time::timeout(Duration::from_millis(20), &mut result)
                .await
                .is_err());
            if cancel {
                scope.cancel();
                assert!(scope.set_paddle_paused(false).is_err());
                assert_eq!(result.await.unwrap_err(), "Pipeline cancelled");
            } else {
                scope.set_paddle_paused(false).unwrap();
                assert!(!marker.exists());
                assert_eq!(result.await.unwrap(), "parsed");
                assert!(scope.set_paddle_paused(true).is_err());
            }
            assert!(!other.scope().is_cancelled());
        }
    }

    #[tokio::test]
    async fn a_pause_during_the_gate_wait_releases_the_gate_until_resume() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Lease(Arc<AtomicUsize>);
        impl Drop for Lease {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::SeqCst);
            }
        }
        let run = ActiveScope::begin("pause-during-gate-wait");
        let scope = run.scope();
        let bus: EventBus = Arc::new(crate::emit::NullEvents);
        let input = tempfile::tempdir().unwrap();
        let session = scope.paddle_session(&bus, input.path().join(".pause"));
        let held = Arc::new(AtomicUsize::new(0));
        let attempts = Arc::new(AtomicUsize::new(0));
        let (waiting, mut waited) = tokio::sync::mpsc::unbounded_channel::<()>();
        let gate = Arc::new(tokio::sync::Notify::new());
        let acquire = {
            let (held, attempts, gate) = (held.clone(), attempts.clone(), gate.clone());
            move || {
                let (held, attempts, gate, waiting) = (
                    held.clone(),
                    attempts.clone(),
                    gate.clone(),
                    waiting.clone(),
                );
                async move {
                    attempts.fetch_add(1, Ordering::SeqCst);
                    let _ = waiting.send(());
                    gate.notified().await;
                    held.fetch_add(1, Ordering::SeqCst);
                    Ok::<_, String>(Lease(held))
                }
            }
        };
        let mut acquired = std::pin::pin!(session.acquire_unpaused(acquire));
        // The review waits for another document's parse, and is paused.
        tokio::select! {
            _ = &mut acquired => panic!("the gate is still busy"),
            _ = waited.recv() => {}
        }
        scope.set_paddle_paused(true).unwrap();
        gate.notify_one();
        // It takes the gate, sees the pause, and gives it back.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), &mut acquired)
                .await
                .is_err()
        );
        assert_eq!(attempts.load(Ordering::SeqCst), 1);
        assert_eq!(held.load(Ordering::SeqCst), 0);
        // Resuming tries again and keeps the gate.
        scope.set_paddle_paused(false).unwrap();
        tokio::select! {
            _ = &mut acquired => panic!("the gate is busy again"),
            _ = waited.recv() => {}
        }
        gate.notify_one();
        let lease = acquired.await.unwrap();
        assert_eq!(attempts.load(Ordering::SeqCst), 2);
        assert_eq!(held.load(Ordering::SeqCst), 1);
        drop(lease);
        session.finish(Ok(())).await.unwrap();
    }

    #[tokio::test]
    async fn paused_time_does_not_consume_parser_or_review_limits() {
        let run = ActiveScope::begin("paused-time");
        scoped(run.scope().clone(), async {
            let scope = run.scope();
            let bus: EventBus = Arc::new(crate::emit::NullEvents);
            let input = tempfile::tempdir().unwrap();
            let settings = crate::settings::Settings {
                review_max_minutes: 1,
                ..Default::default()
            };
            let started = Instant::now() - Duration::from_secs(70);
            let _budget = crate::pipeline::review_budget::begin(&settings, started);
            scope.freeze_settings(settings.clone());
            lock(&scope.dispatch_budget).started = Some(Clock::from_start(started));
            let first_call =
                || crate::pipeline::executor::budget_dispatch::reserve(None, true).map(|_| ());
            let clock = Clock::from_start(started);
            let session = scope.paddle_session(&bus, input.path().join(".pause"));
            scope.set_paddle_paused(true).unwrap();
            lock(&scope.paddle.0).since = Some(started + Duration::from_secs(5));
            assert!(clock.elapsed() < Duration::from_secs(10));
            crate::pipeline::review_budget::check().unwrap();
            scope.set_paddle_paused(false).unwrap();
            session.finish(Ok(())).await.unwrap();
            assert!(clock.elapsed() < Duration::from_secs(10));
            crate::pipeline::review_budget::check().unwrap();
            first_call().unwrap();
            // Time that was not paused still counts.
            lock(&scope.dispatch_budget).started =
                Some(Clock::from_start(started - Duration::from_secs(60)));
            assert!(first_call().unwrap_err().contains("time limit"));
            assert!(Clock::start().adjusted_start() <= Instant::now());
        })
        .await;
    }
}
