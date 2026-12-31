//! CLI signal handling, owned cancellation waits, and interruption status.

use crate::emit::EventBus;
use crate::{commands, engines};
use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How long work that was told to stop may take to do so.
const STOPPING: Duration = Duration::from_secs(15);
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

/// Resolves when the person presses Ctrl+C, another program asks this one to
/// end, or the terminal it runs in closes.
#[cfg(unix)]
async fn shutdown_signal() {
    use tokio::signal::unix::{signal, SignalKind};
    async fn next(kind: SignalKind) {
        match signal(kind) {
            Ok(mut signals) => {
                signals.recv().await;
            }
            Err(_) => std::future::pending().await,
        }
    }
    let terminal = Terminal::now();
    let closed = async {
        // `nohup` has a command go on after its terminal closes, and listening
        // would undo that.
        if ignores(libc::SIGHUP) {
            std::future::pending::<()>().await;
        }
        next(SignalKind::hangup()).await;
        terminal.leave();
    };
    tokio::select! {
        () = next(SignalKind::interrupt()) => (),
        () = next(SignalKind::terminate()) => (),
        () = closed => (),
    }
}

#[cfg(unix)]
fn ignores(signal: libc::c_int) -> bool {
    // SAFETY: with no new action, the call only fills in the present one.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &mut action) == 0
            && action.sa_sigaction == libc::SIG_IGN
    }
}

/// The output streams that go to a terminal. Which ones do can't be asked once
/// it has closed.
#[cfg(unix)]
struct Terminal(Vec<libc::c_int>);

#[cfg(unix)]
impl Terminal {
    fn now() -> Self {
        let streams = [libc::STDOUT_FILENO, libc::STDERR_FILENO];
        // SAFETY: only asks about streams this process has.
        let terminal = |stream: &libc::c_int| unsafe { libc::isatty(*stream) == 1 };
        Self(streams.into_iter().filter(terminal).collect())
    }

    /// Writing to a closed terminal fails, and `eprintln!` ends the program
    /// when it does, before what it started has been stopped.
    fn leave(&self) {
        use std::os::fd::AsRawFd as _;
        let Ok(nowhere) = std::fs::OpenOptions::new().write(true).open("/dev/null") else {
            return;
        };
        for stream in &self.0 {
            // SAFETY: both are open, and the stream keeps its number.
            unsafe { libc::dup2(nowhere.as_raw_fd(), *stream) };
        }
    }
}

#[cfg(not(unix))]
async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Whether this command was told to stop. Work that was already finishing may
/// still have ended well, but nothing new should start.
pub(super) fn interrupted() -> bool {
    INTERRUPTED.load(Ordering::Relaxed)
}

/// The work's result, or `None` when `signal` came first.
async fn unless<T>(
    signal: impl Future<Output = ()>,
    work: std::pin::Pin<&mut impl Future<Output = T>>,
) -> Option<T> {
    tokio::select! {
        biased;
        result = work => Some(result),
        () = signal => {
            INTERRUPTED.store(true, Ordering::Relaxed);
            None
        }
    }
}

/// Has the work stop itself at `signal`, and waits for it. Work that finishes
/// all the same is not called cancelled: its result is complete and saved.
async fn stopping_at<T>(
    signal: impl Future<Output = ()>,
    work: impl Future<Output = Result<T, String>>,
    stop: impl Future<Output = ()>,
    cancelled: &str,
    timed_out: &str,
) -> Result<T, String> {
    let mut work = std::pin::pin!(work);
    if let Some(result) = unless(signal, work.as_mut()).await {
        return result;
    }
    stop.await;
    match tokio::time::timeout(STOPPING, work).await {
        Ok(Ok(result)) => Ok(result),
        Ok(Err(_)) => Err(cancelled.to_owned()),
        Err(_) => Err(timed_out.to_owned()),
    }
}

pub(super) async fn run_with_interrupt(
    bus: EventBus,
    options: commands::HeadlessRunOptions,
    batch: Option<&commands::HeadlessBatchSnapshot>,
) -> Result<serde_json::Value, String> {
    stopping_at(
        shutdown_signal(),
        commands::run_headless_batch_item(bus, options, batch),
        async {
            eprintln!("Interrupt received; cancelling the active run…");
            let _ = commands::cancel_pipeline(None).await;
        },
        "Pipeline cancelled by interrupt",
        "Pipeline cancellation timed out; child processes were terminated",
    )
    .await
}

pub(super) fn is_interruption(error: &str) -> bool {
    crate::cancellation::is_pipeline_cancellation_error(error)
        || matches!(
            error,
            "Pipeline cancelled by interrupt"
                | "Pipeline cancellation timed out; child processes were terminated"
                | "Engine installation cancelled by interrupt"
                | "Engine installation cancellation timed out; child processes were terminated"
                | "Model check cancelled by interrupt"
                | "Install cancelled"
                | "Installation cancelled"
        )
}

pub(super) fn report_run_error(error: &str) -> i32 {
    eprintln!("Error: {error}");
    if is_interruption(error) {
        130
    } else {
        1
    }
}

pub(super) async fn install_engine_with_interrupt(bus: EventBus, id: &str) -> Result<(), String> {
    stopping_at(
        shutdown_signal(),
        engines::install_engine(&bus, id),
        async {
            eprintln!("Interrupt received; cancelling the engine installation…");
            engines::cancel_install();
        },
        "Engine installation cancelled by interrupt",
        "Engine installation cancellation timed out; child processes were terminated",
    )
    .await
}

/// A model check has nothing to save, so it is dropped where it stands. The
/// engine it loaded is ended when the command shuts its runtimes down, which a
/// signal nobody waited for would have skipped.
pub(super) async fn check_with_interrupt<T>(
    check: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    match unless(shutdown_signal(), std::pin::pin!(check)).await {
        Some(result) => result,
        None => {
            eprintln!("Interrupt received; unloading the model…");
            Err("Model check cancelled by interrupt".to_owned())
        }
    }
}

#[cfg(test)]
mod tests;
