//! Where the home folder is. Everything asks here: Windows finds the folder
//! without looking at the environment, so tests there would share the real one.

use std::path::PathBuf;

#[allow(clippy::disallowed_methods)]
pub(crate) fn dir() -> Option<PathBuf> {
    // Set by `test_home.rs` before the first test, as on the other systems.
    if cfg!(all(test, windows)) {
        return std::env::var_os("HOME").map(PathBuf::from);
    }
    dirs::home_dir()
}
