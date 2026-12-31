use super::*;
use crate::process_tree::SIGNALLED_OWNED;

fn shell(script: &str) -> std::process::Command {
    let mut command = std::process::Command::new("/bin/sh");
    command.args(["-c", script]);
    command
}

#[test]
fn what_git_leaves_running_is_stopped_before_git_is_reaped() {
    let root = tempfile::tempdir().unwrap();
    SIGNALLED_OWNED.take();
    let ended = capture_git_exit(
        shell("sleep 30 & printf output; printf problem >&2; exit 3"),
        root.path(),
        GitLimits::default(),
    )
    .unwrap();
    assert_eq!(ended.code, Some(3));
    assert_eq!(ended.stdout, b"output");
    assert_eq!(ended.stderr, "problem");
    assert_eq!(SIGNALLED_OWNED.take(), [true]);
}

#[test]
fn a_git_command_past_its_time_is_stopped() {
    let root = tempfile::tempdir().unwrap();
    SIGNALLED_OWNED.take();
    let limits = GitLimits {
        timeout: Duration::from_millis(100),
        ..GitLimits::default()
    };
    let started = Instant::now();
    let error = capture_git_exit(shell("sleep 30"), root.path(), limits)
        .err()
        .unwrap();
    assert!(error.message.contains("timed out"));
    assert!(started.elapsed() < Duration::from_secs(10));
    assert_eq!(SIGNALLED_OWNED.take(), [true]);
}
