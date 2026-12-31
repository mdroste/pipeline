//! Shared timing, partial text, and event projection for API and Claude turns.

use crate::agent_runtime::events::NormalizedEvent;
use crate::workbench::store::run_store;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::task::Poll;
use std::time::Duration;
use tokio::time::Instant;

/// Host time allowed for one turn: two research runs at the longest profile
/// timeout (7,200 seconds), or one that first waits behind another job.
pub(crate) const HOST_TIME_LIMIT: Duration = Duration::from_secs(4 * 60 * 60);

/// A turn deadline that stands still during host work, which has its own
/// allowance for the turn. Neither runs while the turn waits for the
/// researcher to answer a request.
pub(crate) struct ModelClock {
    deadline: Instant,
    host_left: Duration,
}

impl ModelClock {
    pub(crate) fn new(model_limit: Duration, host_limit: Duration) -> Self {
        Self {
            deadline: Instant::now() + model_limit,
            host_left: host_limit,
        }
    }

    /// Waits for model output or input; `None` once the model time is used up.
    pub(crate) async fn model<T>(&self, work: impl Future<Output = T>) -> Option<T> {
        tokio::time::timeout_at(self.deadline, work).await.ok()
    }

    /// Runs work that has a limit of its own, and counts it against neither
    /// allowance.
    pub(crate) async fn apart<T>(&mut self, work: impl Future<Output = T>) -> T {
        let started = Instant::now();
        let result = work.await;
        self.deadline += started.elapsed();
        result
    }

    /// Runs host work and moves the deadline by the time it took; `None`
    /// once the turn's host time is used up.
    pub(crate) async fn host<T>(&mut self, work: impl Future<Output = T>) -> Option<T> {
        let started = Instant::now();
        let end = started + self.host_left;
        let asking = Arc::new(Mutex::new(Asking::default()));
        let work = ASKING.scope(asking.clone(), work);
        let timer = tokio::time::sleep_until(end);
        tokio::pin!(work, timer);
        // A request is raised and answered while the work is polled, so its
        // state is current right after.
        let result = std::future::poll_fn(|task| {
            if let Poll::Ready(result) = work.as_mut().poll(task) {
                return Poll::Ready(Some(result));
            }
            let Some(waited) = asked(&asking).over() else {
                return Poll::Pending;
            };
            if timer.deadline() != end + waited {
                timer.as_mut().reset(end + waited);
            }
            timer.as_mut().poll(task).map(|()| None)
        })
        .await;
        let elapsed = started.elapsed();
        self.deadline += elapsed;
        let worked = elapsed.saturating_sub(asked(&asking).waited());
        self.host_left = self.host_left.saturating_sub(worked);
        result
    }
}

tokio::task_local! {
    /// The requests to the researcher that the host work of this task raised.
    static ASKING: Arc<Mutex<Asking>>;
}

/// How long some host work has waited for the researcher.
#[derive(Default)]
struct Asking {
    open: usize,
    since: Option<Instant>,
    waited: Duration,
}

fn asked(asking: &Mutex<Asking>) -> std::sync::MutexGuard<'_, Asking> {
    asking.lock().unwrap_or_else(|error| error.into_inner())
}

impl Asking {
    /// The time waited so far.
    fn waited(&self) -> Duration {
        self.waited + self.since.map_or(Duration::ZERO, |since| since.elapsed())
    }

    /// The same, or `None` while a request is open.
    fn over(&self) -> Option<Duration> {
        (self.open == 0).then_some(self.waited)
    }
}

/// Stops the turn's clock until this is dropped, because the researcher is
/// being asked. Outside a turn's host work it does nothing.
pub(crate) struct AskingResearcher(Option<Arc<Mutex<Asking>>>);

impl AskingResearcher {
    pub(crate) fn begin() -> Self {
        let asking = ASKING.try_with(Arc::clone).ok();
        if let Some(asking) = &asking {
            let mut asking = asked(asking);
            asking.open += 1;
            asking.since.get_or_insert_with(Instant::now);
        }
        Self(asking)
    }
}

impl Drop for AskingResearcher {
    fn drop(&mut self) {
        let Some(asking) = &self.0 else { return };
        let mut asking = asked(asking);
        asking.open -= 1;
        if asking.open == 0 {
            asking.waited = asking.waited();
            asking.since = None;
        }
    }
}

/// Reply text a turn has streamed and not saved, by item. Deltas reach the
/// screen and no store, so a turn that ends early saves what is here.
#[derive(Clone, Default)]
pub(crate) struct UnsavedText(Arc<Mutex<Vec<(String, String)>>>);

/// Well inside what one transcript item may hold once encoded.
const MAX_UNSAVED_TEXT: usize = 4 * 1024 * 1024;

impl UnsavedText {
    fn items(&self) -> std::sync::MutexGuard<'_, Vec<(String, String)>> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }

    pub(crate) fn append(&self, item: &str, delta: &str) {
        let mut items = self.items();
        match items.iter_mut().find(|(id, _)| id == item) {
            Some((_, text)) if text.len() + delta.len() <= MAX_UNSAVED_TEXT => text.push_str(delta),
            Some(_) => {}
            None => items.push((item.into(), delta.into())),
        }
    }

    /// The item's whole text so far, which replaces its deltas.
    pub(crate) fn set(&self, item: &str, text: &str) {
        self.saved(item);
        self.items().push((item.into(), text.into()));
    }

    /// The item's text reached the store by its normal route.
    pub(crate) fn saved(&self, item: &str) {
        self.items().retain(|(id, _)| id != item);
    }

    pub(crate) fn take(&self) -> Vec<(String, String)> {
        std::mem::take(&mut *self.items())
    }

    pub(crate) fn ids(&self) -> Vec<String> {
        self.items().iter().map(|(id, _)| id.clone()).collect()
    }
}

/// Where a turn's live events go once they are saved.
pub(crate) trait TurnEvents: Send + Sync {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String>;

    fn publish_request(&self, event: NormalizedEvent) -> Result<(), String> {
        self.publish(&event)
    }

    /// Tells a provider that would otherwise move its turn on that the turn
    /// waits for the researcher, until the returned value is dropped.
    fn hold_for_person(&self, _thread: &str) -> Option<tokio::sync::oneshot::Sender<()>> {
        None
    }
}

/// Persist the event before exposing it to the live transcript.
pub(crate) async fn persist_and_publish(
    binding: &str,
    sink: &impl TurnEvents,
    event: NormalizedEvent,
) -> Result<(), String> {
    let binding = binding.to_owned();
    let persisted = event.clone();
    run_store(move |store| store.project_event(&binding, &persisted))
        .await
        .map_err(|error| error.message)?;
    sink.publish(&event)
}

/// Keeps a test's events, and can stand in for a slow step of the turn.
#[cfg(test)]
#[derive(Default)]
pub(crate) struct RecordedEvents {
    pub(crate) events: std::sync::Mutex<Vec<NormalizedEvent>>,
    /// How long publishing a started tool takes. It happens inside the tool
    /// step, so it plays the part of a long-running tool.
    pub(crate) tool_delay: Duration,
}

#[cfg(test)]
impl TurnEvents for RecordedEvents {
    fn publish(&self, event: &NormalizedEvent) -> Result<(), String> {
        if matches!(event, NormalizedEvent::ItemStarted { .. }) {
            std::thread::sleep(self.tool_delay);
        }
        self.events.lock().unwrap().push(event.clone());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent_runtime::events::COMMAND_APPROVAL;
    use crate::workbench::host_requests::{ask, resolve, Answer, Request};
    use serde_json::json;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    fn request(epoch: u64) -> NormalizedEvent {
        let request = Request {
            epoch,
            thread: "clock-thread",
            turn: "clock-turn",
            prefix: "clock",
            method: COMMAND_APPROVAL,
            params: json!({"command": "stata -b do table1.do"}),
        };
        request.event().unwrap()
    }

    /// Accepts the request once `wait` has passed.
    async fn accept_after(wait: Duration, event: NormalizedEvent) {
        let NormalizedEvent::ServerRequest {
            epoch, request_id, ..
        } = event
        else {
            unreachable!()
        };
        tokio::time::sleep(wait).await;
        let accept = json!({"decision": "accept"});
        resolve(epoch, COMMAND_APPROVAL, &request_id, Some(&accept)).unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn a_turn_waits_for_an_answer_longer_than_its_host_time() {
        let mut clock = ModelClock::new(HOUR, 4 * HOUR);
        let events = RecordedEvents::default();
        let event = request(71_001);
        tokio::spawn(accept_after(5 * HOUR, event.clone()));
        let answer = clock.host(async {
            tokio::time::sleep(HOUR).await;
            let answer = ask(&events, event, 1).await.unwrap();
            tokio::time::sleep(HOUR).await;
            answer
        });
        assert_eq!(answer.await, Some(Answer::Accepted));
        // The two hours of work count, the four of waiting don't.
        assert!(clock.model(async {}).await.is_some());
        let rest = clock.host(tokio::time::sleep(HOUR + HOUR / 2)).await;
        assert!(rest.is_some());
        assert!(clock.host(tokio::time::sleep(HOUR)).await.is_none());
        // Neither came out of the model's hour.
        let model = clock.model(tokio::time::sleep(HOUR - Duration::from_secs(1)));
        assert!(model.await.is_some());
        assert!(clock.model(tokio::time::sleep(HOUR)).await.is_none());
    }

    #[tokio::test(start_paused = true)]
    async fn work_beside_an_open_request_gets_its_whole_time_after_the_answer() {
        let mut clock = ModelClock::new(HOUR, HOUR);
        let events = RecordedEvents::default();
        let event = request(71_002);
        tokio::spawn(accept_after(3 * HOUR, event.clone()));
        let started = Instant::now();
        let stuck = clock.host(async {
            ask(&events, event, 1).await.unwrap();
            std::future::pending::<()>().await;
        });
        assert!(stuck.await.is_none());
        let elapsed = started.elapsed();
        assert!(elapsed >= 4 * HOUR && elapsed < 4 * HOUR + Duration::from_secs(1));
    }

    #[tokio::test(start_paused = true)]
    async fn work_with_its_own_limit_uses_neither_allowance() {
        let mut clock = ModelClock::new(HOUR, HOUR);
        clock.apart(tokio::time::sleep(2 * HOUR)).await;
        let most = HOUR - Duration::from_secs(1);
        assert!(clock.model(tokio::time::sleep(most)).await.is_some());
        assert!(clock.host(tokio::time::sleep(most)).await.is_some());
    }
}
