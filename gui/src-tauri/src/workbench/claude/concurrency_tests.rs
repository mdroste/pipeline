//! Claude turns in different conversations run side by side.

use super::*;

#[tokio::test]
async fn two_conversations_run_claude_turns_at_once_and_each_stops_alone() {
    let (first, first_stop) = watch::channel(false);
    let (second, second_stop) = watch::channel(false);
    let process = tests::fake_cli("read stop");
    for (thread, turn, cancel) in [
        ("claude-thread-first", "claude-turn-first", first),
        ("claude-thread-second", "claude-turn-second", second),
    ] {
        running().lock().unwrap().push(Running {
            thread: thread.into(),
            turn: turn.into(),
            cancel,
            input: process.input.clone(),
            owner: tests::recorded_turn(turn),
        });
    }
    // A turn is stopped by its own thread and turn, never another's.
    assert!(interrupt("claude-thread-first", "claude-turn-second").is_err());
    interrupt("claude-thread-first", "claude-turn-first").unwrap();
    assert!(*first_stop.borrow());
    assert!(
        !*second_stop.borrow(),
        "the other conversation keeps running"
    );
    interrupt("claude-thread-second", "claude-turn-second").unwrap();
    assert!(*second_stop.borrow());
    running()
        .lock()
        .unwrap()
        .retain(|r| r.thread != "claude-thread-first" && r.thread != "claude-thread-second");
}
