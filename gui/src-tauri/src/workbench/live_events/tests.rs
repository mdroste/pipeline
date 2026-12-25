use super::*;
use serde_json::{json, Value};

/// The window's side: each event it was sent, and when.
#[derive(Clone, Default)]
struct Sent(Arc<Mutex<Vec<(Instant, Value)>>>);

impl Window for Sent {
    fn send(&self, event: &(impl Serialize + Clone)) -> Result<(), String> {
        let event = serde_json::to_value(event).map_err(|error| error.to_string())?;
        self.0.lock().unwrap().push((Instant::now(), event));
        Ok(())
    }
}

impl Sent {
    fn events(&self) -> Vec<(Instant, Value)> {
        self.0.lock().unwrap().clone()
    }

    /// Each event in a word or two: the text of a piece, or what else it was.
    fn seen(&self) -> Vec<String> {
        self.events()
            .iter()
            .map(|(_, event)| match event["delta"].as_str() {
                Some(delta) => format!("{}: {delta}", event["itemId"].as_str().unwrap()),
                None => event["kind"].as_str().unwrap().to_owned(),
            })
            .collect()
    }
}

fn piece(thread: &str, item: &str, delta: &str) -> NormalizedEvent {
    NormalizedEvent::AgentMessageDelta {
        epoch: 1,
        thread_id: thread.into(),
        turn_id: "turn".into(),
        item_id: item.into(),
        delta: delta.into(),
    }
}

fn completed(thread: &str, status: &str) -> NormalizedEvent {
    NormalizedEvent::TurnCompleted {
        epoch: 1,
        thread_id: thread.into(),
        turn_id: "turn".into(),
        status: status.into(),
        turn: json!({}),
    }
}

async fn after(milliseconds: u64) {
    tokio::time::sleep(Duration::from_millis(milliseconds)).await;
}

/// A fast reply: 250 pieces a second for two seconds.
const PIECES: usize = 500;
const APART: u64 = 4;

/// Events a second, and the longest and mean wait from a piece's arrival to
/// the event that shows its text.
fn measure(arrived: &[Instant], sent: &[(Instant, Value)]) -> (f64, Duration, Duration) {
    let mut waits = Vec::new();
    let mut arrivals = arrived.iter();
    for (at, event) in sent {
        // Every piece of the test is one character.
        for _ in event["delta"].as_str().unwrap().chars() {
            waits.push(*at - *arrivals.next().unwrap());
        }
    }
    assert_eq!(waits.len(), arrived.len());
    let seconds = (sent.last().unwrap().0 - sent[0].0).as_secs_f64();
    (
        (sent.len() - 1) as f64 / seconds,
        *waits.iter().max().unwrap(),
        waits.iter().sum::<Duration>() / waits.len() as u32,
    )
}

#[tokio::test(start_paused = true)]
async fn a_fast_reply_reaches_the_window_in_far_fewer_events_and_33_ms_at_most() {
    let (single, grouped) = (Sent::default(), Sent::default());
    let live = LiveEvents::new(grouped.clone());
    let mut arrived = Vec::new();
    let mut text = String::new();
    for at in 0..PIECES {
        let letter = char::from(b'a' + (at % 26) as u8);
        text.push(letter);
        let event = piece("thread", "item", &letter.to_string());
        arrived.push(Instant::now());
        // As each piece used to go: an event of its own.
        single.send(&event).unwrap();
        live.publish(&event).unwrap();
        after(APART).await;
    }
    live.publish(&completed("thread", "completed")).unwrap();
    let mut events = grouped.events();
    assert_eq!(events.pop().unwrap().1["kind"], "turnCompleted");
    let whole = |sent: &[(Instant, Value)]| -> String {
        sent.iter()
            .map(|(_, e)| e["delta"].as_str().unwrap())
            .collect()
    };
    assert_eq!(whole(&events), text);
    let before = measure(&arrived, &single.events());
    let now = measure(&arrived, &events);
    println!("before: {before:?}\nnow: {now:?}");
    assert!(before.0 > 249.0 && before.1.is_zero(), "{before:?}");
    // Tokio's timer rounds up to a whole millisecond.
    assert!(now.0 < 31.0, "{now:?}");
    assert!(now.1 <= GROUP + Duration::from_millis(1), "{now:?}");
}

#[tokio::test(start_paused = true)]
async fn a_piece_after_a_pause_goes_at_once() {
    let sent = Sent::default();
    let live = LiveEvents::new(sent.clone());
    let start = Instant::now();
    for _ in 0..3 {
        live.publish(&piece("thread", "item", "word ")).unwrap();
        after(50).await;
    }
    let waits: Vec<_> = sent
        .events()
        .iter()
        .map(|(at, _)| (*at - start).as_millis())
        .collect();
    assert_eq!(waits, [0, 50, 100]);
}

/// Everything that can end or interrupt a reply reaches the window as another
/// event, whichever part of the app sends it.
#[tokio::test(start_paused = true)]
async fn waiting_text_goes_before_any_other_event_and_never_after_it() {
    let closed = NormalizedEvent::ConnectionClosed {
        epoch: 1,
        reason: "App Server stopped".into(),
        retryable: true,
    };
    let warning = NormalizedEvent::ProtocolWarning {
        epoch: 1,
        message: "The working copy could not be captured".into(),
    };
    let item = NormalizedEvent::ItemCompleted {
        epoch: 1,
        thread_id: "thread".into(),
        turn_id: "turn".into(),
        item_id: "item".into(),
        item_kind: "agentMessage".into(),
        item: json!({"text":"One two"}),
    };
    let request = NormalizedEvent::ServerRequest {
        epoch: 1,
        request_id: json!("request"),
        method: "item/commandExecution/requestApproval".into(),
        params: json!({"threadId":"thread"}),
    };
    for (event, kind) in [
        (completed("thread", "completed"), "turnCompleted"),
        (completed("thread", "failed"), "turnCompleted"),
        (completed("thread", "interrupted"), "turnCompleted"),
        (closed, "connectionClosed"),
        (warning, "protocolWarning"),
        (item, "itemCompleted"),
        (request, "serverRequest"),
    ] {
        let sent = Sent::default();
        let live = LiveEvents::new(sent.clone());
        live.publish(&piece("thread", "item", "One")).unwrap();
        live.publish(&piece("thread", "item", " two")).unwrap();
        live.publish(&event).unwrap();
        // Its timer still fires, and must find nothing.
        after(100).await;
        assert_eq!(sent.seen(), ["item: One", "item:  two", kind]);
        assert!(live.replies().is_empty(), "{kind}");
    }
    // The events that are not a turn's own go the same way.
    let sent = Sent::default();
    let live = LiveEvents::new(sent.clone());
    live.publish(&piece("thread", "item", "One")).unwrap();
    live.publish(&piece("thread", "item", " two")).unwrap();
    live.send(&json!({"kind":"activeTurnChanged"})).unwrap();
    live.publish(&piece("thread", "item", " three")).unwrap();
    assert_eq!(
        sent.seen(),
        [
            "item: One",
            "item:  two",
            "activeTurnChanged",
            "item:  three"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn items_stay_apart_and_conversations_do_not_wait_for_each_other() {
    let sent = Sent::default();
    let live = LiveEvents::new(sent.clone());
    live.publish(&piece("one", "plan", "I will")).unwrap();
    live.publish(&piece("one", "plan", " look.")).unwrap();
    live.publish(&piece("two", "other", "Yes")).unwrap();
    live.publish(&piece("two", "other", ", it is.")).unwrap();
    // The same conversation goes on to its answer before its plan was sent.
    live.publish(&piece("one", "answer", "It")).unwrap();
    live.publish(&piece("one", "answer", " holds.")).unwrap();
    assert_eq!(
        sent.seen(),
        ["plan: I will", "other: Yes", "plan:  look.", "answer: It"]
    );
    after(40).await;
    let mut rest = sent.seen().split_off(4);
    rest.sort();
    assert_eq!(rest, ["answer:  holds.", "other: , it is."]);
}
