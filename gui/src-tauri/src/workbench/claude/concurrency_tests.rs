//! Claude turns in different conversations run side by side.

use super::*;

#[tokio::test]
async fn two_conversations_run_claude_turns_at_once_and_each_stops_alone() {
    let process = tests::fake_cli("read stop");
    let first = tests::turn("claude-thread-first", "claude-turn-first", "");
    let second = tests::turn("claude-thread-second", "claude-turn-second", "");
    let first_stop = TURNS.own(first.clone(), process.input.clone());
    let second_stop = TURNS.own(second.clone(), process.input.clone());
    // A turn is stopped by its own thread and turn, never another's.
    assert!(interrupt(&first.thread, &second.id).is_err());
    interrupt(&first.thread, &first.id).unwrap();
    assert!(*first_stop.borrow());
    assert!(
        !*second_stop.borrow(),
        "the other conversation keeps running"
    );
    interrupt(&second.thread, &second.id).unwrap();
    assert!(*second_stop.borrow());
    TURNS.release(&first);
    TURNS.release(&second);
}
