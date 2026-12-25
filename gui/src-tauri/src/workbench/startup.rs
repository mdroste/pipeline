//! What Workspace puts right once when Pipeline opens, and the queue that starts
//! local jobs for as long as it stays open.
use super::{project, research, runtime as host};

static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();

pub fn start() {
    if STARTED.set(()).is_err() {
        return;
    }
    tauri::async_runtime::spawn(async move {
        // Jobs an ended launch left behind must not read as running in Activity,
        // or hold up cleanup, until someone opens Local jobs. Those of another
        // open Pipeline are left alone.
        if let Err(e) = host::run_store(|s| research::jobs::reconcile_abandoned(&s)).await {
            eprintln!("Interrupted jobs could not be marked: {}", e.message);
        }
        // Abandoned theory approaches reach the assistant as notes now that
        // theory records have no view. Idempotent, so every launch may run it.
        let _ = host::run_store(|s| {
            project::earlier_records::convert_all_abandoned_approaches(&s);
            Ok(())
        })
        .await;
        // Edits an earlier version closed after some of their files were
        // accepted. Idempotent: a reopened edit is no longer in that state.
        if let Err(e) = host::run_store(|s| project::reopen_partly_accepted(&s)).await {
            eprintln!("Partly accepted edits could not be checked: {}", e.message);
        }
        // Old journal rows keep a receipt rather than a whole edit's record.
        if let Err(e) = host::run_store(|s| project::compact_operations(&s)).await {
            eprintln!("The project journal could not be compacted: {}", e.message);
        }
        research::jobs::launch_when_queued().await;
    });
}
