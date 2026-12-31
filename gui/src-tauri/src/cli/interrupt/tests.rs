use super::*;
use tokio::sync::oneshot;

/// Work that goes on until it is told to stop, and then ends as `ends` says.
async fn told_to_stop(ends: Result<&'static str, String>) -> Result<&'static str, String> {
    let (stop, stopped) = oneshot::channel();
    let work = async {
        stopped.await.unwrap();
        ends
    };
    let stop = async { stop.send(()).unwrap() };
    stopping_at(std::future::ready(()), work, stop, "cancelled", "timed out").await
}

#[tokio::test(start_paused = true)]
async fn work_that_finishes_after_an_interrupt_keeps_its_result() {
    // The review is saved in history, so its report is still written.
    assert_eq!(told_to_stop(Ok("the report")).await, Ok("the report"));
    // No other review of a batch starts after it.
    assert!(interrupted());
    let stopped = told_to_stop(Err("Pipeline cancelled".into())).await;
    assert_eq!(stopped, Err("cancelled".into()));
    let never = std::future::pending::<Result<(), String>>();
    let signal = std::future::ready(());
    let late = stopping_at(signal, never, async {}, "cancelled", "timed out").await;
    assert_eq!(late, Err("timed out".into()));
}

#[tokio::test]
async fn work_that_is_not_interrupted_ends_by_itself() {
    let never = std::future::pending();
    let work = std::future::ready(Err::<(), _>("no such file".to_owned()));
    let stop = async { panic!("nothing asked it to stop") };
    let ended = stopping_at(never, work, stop, "cancelled", "timed out").await;
    assert_eq!(ended, Err("no such file".into()));
}

#[cfg(unix)]
#[test]
fn a_command_started_with_nohup_is_noticed() {
    // One this process has no other use for.
    let signal = libc::SIGUSR2;
    assert!(!ignores(signal));
    // SAFETY: only this test uses the signal, and nothing sends it.
    unsafe { libc::signal(signal, libc::SIG_IGN) };
    assert!(ignores(signal));
    // SAFETY: as above.
    unsafe { libc::signal(signal, libc::SIG_DFL) };
}
