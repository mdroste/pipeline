//! One limit on how many model calls Pipeline makes at once.
//!
//! It covers every review call and every Automation turn, whatever provider
//! they use. A message someone sends never waits and isn't counted, so reviews
//! and Automations can't hold up a conversation.
//!
//! Each runtime takes slots at its own boundary and holds them for the whole
//! call. This module knows nothing about providers, runs or conversations.
//! Waiting is first come, first served. Work that already holds a slot must
//! never wait for another one, or every holder could end up waiting: take all
//! the slots a piece of work needs together.

use std::sync::{Arc, LazyLock};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

/// The most model calls at once, across the whole app.
pub(crate) const LIMIT: u32 = 8;

/// Slots held for as long as their calls run. Dropping this frees them.
#[derive(Debug)]
pub(crate) struct Slots(#[allow(dead_code)] OwnedSemaphorePermit);

struct Pool(Arc<Semaphore>);

impl Pool {
    fn new(slots: usize) -> Self {
        Self(Arc::new(Semaphore::new(slots)))
    }

    async fn take(&self, count: u32) -> Slots {
        let permits = self.0.clone().acquire_many_owned(count.clamp(1, LIMIT));
        Slots(permits.await.expect("the slots are never closed"))
    }

    fn try_take(&self) -> Option<Slots> {
        self.0.clone().try_acquire_owned().ok().map(Slots)
    }
}

/// Unit tests share one process, and one test's calls must not make another
/// wait, so there the shared pool is effectively unlimited.
static POOL: LazyLock<Pool> = LazyLock::new(|| {
    Pool::new(if cfg!(test) {
        Semaphore::MAX_PERMITS
    } else {
        LIMIT as usize
    })
});

/// Waits for `count` slots together. More than `LIMIT` counts as `LIMIT`.
pub(crate) async fn take(count: u32) -> Slots {
    POOL.take(count).await
}

/// One slot, if there is one free and nothing is already waiting for it.
pub(crate) fn try_take() -> Option<Slots> {
    POOL.try_take()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    #[tokio::test(start_paused = true)]
    async fn no_more_than_the_limit_run_at_once() {
        let pool = Arc::new(Pool::new(LIMIT as usize));
        let (running, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let mut calls = tokio::task::JoinSet::new();
        for _ in 0..30 {
            let (pool, running, most) = (pool.clone(), running.clone(), most.clone());
            calls.spawn(async move {
                let _slot = pool.take(1).await;
                most.fetch_max(running.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                tokio::time::sleep(Duration::from_secs(1)).await;
                running.fetch_sub(1, Ordering::SeqCst);
            });
        }
        while let Some(call) = calls.join_next().await {
            call.unwrap();
        }
        assert_eq!(most.load(Ordering::SeqCst), LIMIT as usize);
    }

    #[tokio::test]
    async fn a_waiting_call_keeps_its_place_and_giving_up_frees_it() {
        let pool = Arc::new(Pool::new(LIMIT as usize));
        let held = pool.take(LIMIT).await;
        assert!(pool.try_take().is_none());
        let waiting = tokio::spawn({
            let pool = pool.clone();
            async move { pool.take(2).await }
        });
        tokio::task::yield_now().await;
        waiting.abort();
        assert!(waiting.await.unwrap_err().is_cancelled());
        drop(held);
        // The call that gave up kept nothing.
        assert!(
            tokio::time::timeout(Duration::from_secs(1), pool.take(LIMIT))
                .await
                .is_ok()
        );
    }

    #[tokio::test]
    async fn asking_for_more_than_the_limit_waits_for_all_of_it() {
        let pool = Pool::new(LIMIT as usize);
        let all = tokio::time::timeout(Duration::from_secs(1), pool.take(LIMIT + 5))
            .await
            .expect("a large request must not wait forever");
        assert!(pool.try_take().is_none());
        drop(all);
        assert!(pool.try_take().is_some());
    }
}
