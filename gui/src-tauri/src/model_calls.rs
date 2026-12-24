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
//!
//! A model on this computer has a line of its own instead ([`line`]). It does
//! one thing at a time, so its waiting calls must not use up the slots that
//! calls elsewhere could run in.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, LazyLock, Mutex};
use tokio::sync::{oneshot, OwnedSemaphorePermit, Semaphore};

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

/// Calls of one kind served before the line lets another kind go first.
const IN_A_ROW: u32 = 12;

/// Held for as long as a call uses a model on this computer. Dropping it lets
/// the next one start.
#[derive(Debug)]
pub(crate) struct Turn(Option<Arc<Line>>);

#[derive(Debug, Default)]
struct Line(Mutex<Queue>);

#[derive(Debug, Default)]
struct Queue {
    running: u32,
    /// The kind served last, and how many of them in a row.
    last: String,
    in_a_row: u32,
    waiting: VecDeque<(String, oneshot::Sender<Turn>)>,
}

impl Queue {
    fn served(&mut self, kind: &str) {
        if self.last == kind {
            self.in_a_row += 1;
        } else {
            self.last = kind.to_owned();
            self.in_a_row = 1;
        }
    }
}

impl Line {
    fn queue(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Hands a finished turn to the next call in line: one of the same kind if
    /// there is one, because the server still has its beginning in memory.
    fn pass_on(line: Arc<Self>) {
        loop {
            let next = {
                let mut queue = line.queue();
                let same = queue
                    .waiting
                    .iter()
                    .position(|(kind, _)| *kind == queue.last)
                    .filter(|_| queue.in_a_row < IN_A_ROW);
                match queue.waiting.remove(same.unwrap_or(0)) {
                    Some((kind, next)) => {
                        queue.served(&kind);
                        next
                    }
                    None => {
                        queue.running -= 1;
                        return;
                    }
                }
            };
            match next.send(Turn(Some(line.clone()))) {
                Ok(()) => return,
                // That call gave up while it waited.
                Err(mut unused) => unused.0 = None,
            }
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        if let Some(line) = self.0.take() {
            Line::pass_on(line);
        }
    }
}

/// A place in the line for the server called `name`, which runs `at_once` calls
/// together. `kind` says what a call shares with others, so that calls that can
/// reuse each other's reading follow one another.
pub(crate) enum Place {
    Now(Turn),
    Waiting(oneshot::Receiver<Turn>),
}

pub(crate) fn line(name: &str, at_once: u32, kind: &str) -> Place {
    static LINES: LazyLock<Mutex<HashMap<String, Arc<Line>>>> = LazyLock::new(Default::default);
    let line = LINES
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(name.to_owned())
        .or_default()
        .clone();
    let mut queue = line.queue();
    if queue.running < at_once.max(1) {
        queue.running += 1;
        queue.served(kind);
        drop(queue);
        return Place::Now(Turn(Some(line)));
    }
    let (tell, told) = oneshot::channel();
    queue.waiting.push_back((kind.to_owned(), tell));
    Place::Waiting(told)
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

    fn now(place: Place) -> Turn {
        match place {
            Place::Now(turn) => turn,
            Place::Waiting(_) => panic!("expected a free turn"),
        }
    }

    fn later(place: Place) -> oneshot::Receiver<Turn> {
        match place {
            Place::Now(_) => panic!("expected to wait"),
            Place::Waiting(told) => told,
        }
    }

    #[tokio::test]
    async fn calls_that_share_a_document_follow_one_another() {
        let first = now(line("kinds", 1, "paper"));
        let other = later(line("kinds", 1, "web"));
        let same = later(line("kinds", 1, "paper"));
        drop(first);
        let second = same.await.unwrap();
        let mut other = other;
        assert!(other.try_recv().is_err());
        drop(second);
        drop(other.await.unwrap());
        // The line is free again, and another server never waits for it.
        let held = now(line("kinds", 1, "paper"));
        drop(now(line("another server", 1, "paper")));
        drop(held);
    }

    #[tokio::test]
    async fn a_call_that_gives_up_never_blocks_the_line() {
        let first = now(line("gives up", 1, "a"));
        let gone = later(line("gives up", 1, "a"));
        let next = later(line("gives up", 1, "b"));
        drop(gone);
        drop(first);
        let next = next.await.unwrap();
        // One that was handed its turn but never looked gives it back too.
        let handed = later(line("gives up", 1, "a"));
        let last = later(line("gives up", 1, "a"));
        drop(next);
        drop(handed);
        drop(last.await.unwrap());
        now(line("gives up", 1, "a"));
    }

    #[tokio::test]
    async fn no_kind_of_call_keeps_another_waiting_for_ever() {
        let mut turn = now(line("fair", 1, "many"));
        let few = later(line("fair", 1, "few"));
        let many: Vec<_> = (0..20).map(|_| later(line("fair", 1, "many"))).collect();
        let mut served = 1;
        let mut few = few;
        for next in many {
            drop(turn);
            if let Ok(turn) = few.try_recv() {
                assert_eq!(served, IN_A_ROW);
                drop(turn);
                return;
            }
            turn = next.await.unwrap();
            served += 1;
        }
        panic!("the other kind never got a turn");
    }

    #[test]
    fn a_server_built_for_several_calls_gets_several() {
        let _held: Vec<_> = (0..4).map(|_| now(line("several", 4, "a"))).collect();
        later(line("several", 4, "a"));
    }
}
