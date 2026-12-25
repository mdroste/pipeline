//! API turns in different conversations run side by side.

use super::*;

#[test]
fn two_conversations_run_api_turns_at_once_and_each_stops_alone() {
    let first = super::tests::turn("api-thread-first");
    let second = super::tests::turn("api-thread-second");
    let first_stop = TURNS.own(first.local.clone(), first.inbox.clone());
    let second_stop = TURNS.own(second.local.clone(), second.inbox.clone());
    // A message joins the turn it names, and is refused by one that has ended.
    let added = add_message(&first.thread, &first.id, "And Table 3").unwrap();
    assert_eq!(first.inbox.take(), ["And Table 3"]);
    assert_eq!(added.turn.thread, first.thread);
    assert!(add_message(&first.thread, &second.id, "Too late").is_err());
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
