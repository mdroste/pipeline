//! API turns in different conversations run side by side.

use super::*;

#[test]
fn two_conversations_run_api_turns_at_once_and_each_stops_alone() {
    let (first, first_stop) = watch::channel(false);
    let (second, second_stop) = watch::channel(false);
    for (thread, turn, cancel) in [
        ("api-thread-first", "api-turn-first", first),
        ("api-thread-second", "api-turn-second", second),
    ] {
        running().lock().unwrap().push(Running {
            thread: thread.into(),
            turn: turn.into(),
            cancel,
            owner: super::tests::turn(thread),
        });
    }
    // A turn is stopped by its own thread and turn, never another's.
    assert!(interrupt("api-thread-first", "api-turn-second").is_err());
    interrupt("api-thread-first", "api-turn-first").unwrap();
    assert!(*first_stop.borrow());
    assert!(
        !*second_stop.borrow(),
        "the other conversation keeps running"
    );
    interrupt("api-thread-second", "api-turn-second").unwrap();
    assert!(*second_stop.borrow());
    running()
        .lock()
        .unwrap()
        .retain(|r| r.thread != "api-thread-first" && r.thread != "api-thread-second");
}
