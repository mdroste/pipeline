//! Immutable Review settings and their run-scoped guard lifetime.

use super::recovery::load_with_warnings;
use super::types::Settings;
use crate::review_run::ReviewRun as _;

/// Releases a run's frozen settings snapshot when the run ends.
pub struct RunSettingsGuard {
    scope: std::sync::Arc<crate::run_scope::RunScope>,
    token: u64,
}

impl Drop for RunSettingsGuard {
    fn drop(&mut self) {
        self.scope.release_settings(self.token);
    }
}

/// Freeze `settings` for the run executing on this task.
pub fn freeze_for_run(settings: Settings) -> RunSettingsGuard {
    let scope = crate::run_scope::current();
    let token = scope.freeze_settings(settings);
    RunSettingsGuard { scope, token }
}

/// Load settings, discarding any warnings. Inside a run this is the run's
/// immutable snapshot; other callers (where fallback to defaults is fine) read
/// the persisted file.
pub fn load() -> Settings {
    crate::run_scope::current()
        .frozen_settings()
        .unwrap_or_else(|| load_with_warnings().0)
}

/// `load().verbose_logging`, without copying a frozen snapshot. Verbose
/// logging asks once per log line.
pub fn verbose_logging() -> bool {
    crate::run_scope::current()
        .read_frozen_settings(|settings| settings.verbose_logging)
        .unwrap_or_else(|| load_with_warnings().0.verbose_logging)
}
