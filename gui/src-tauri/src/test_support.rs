//! Preparation that tests of more than one area share.

/// `run_store` always opens the default Workspace store, so tests that cross
/// that boundary share one disposable root for the life of the test process.
/// Only a debug build honors the override, and a release test run must stop
/// here rather than reach real data.
pub(crate) fn disposable_workspace() -> crate::workbench::store::Store {
    static ROOT: std::sync::OnceLock<tempfile::TempDir> = std::sync::OnceLock::new();
    if !cfg!(debug_assertions) {
        panic!("Only a debug build can redirect the Workspace store");
    }
    ROOT.get_or_init(|| {
        let root = tempfile::tempdir().unwrap();
        std::env::set_var("PIPELINE_WORKBENCH_DEV_ROOT", root.path());
        root
    });
    crate::workbench::store::Store::open_default().unwrap()
}

/// The turn permit and active turn state are process-wide, so tests that touch
/// them take turns.
pub(crate) async fn exclusive_turn_state() -> tokio::sync::MutexGuard<'static, ()> {
    static GATE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    GATE.lock().await
}
