//! Gives every test process an empty home folder of its own before its first
//! test, so no test can reach the researcher's projects, settings or keys.
//!
//! Many places find the home folder for themselves, and which test runs first
//! depends on filters and on how the suite is divided, so a helper that tests
//! have to call would miss some. A failure here ends the process: tests must
//! never run against the real folder.

use std::path::PathBuf;
use std::sync::OnceLock;

/// Set for everything a test starts. A test that runs this program again picks
/// a home folder for it, and that choice stands.
const CHOSEN: &str = "PIPELINE_TEST_HOME_CHOSEN";
const PREFIX: &str = "pipeline-test-home-";
static HOME: OnceLock<PathBuf> = OnceLock::new();

/// The system calls this while the program loads, before `main` and before any
/// other thread, which is also when changing the environment is safe.
#[used]
#[cfg_attr(target_os = "macos", link_section = "__DATA,__mod_init_func")]
#[cfg_attr(target_os = "linux", link_section = ".init_array")]
#[cfg_attr(windows, link_section = ".CRT$XCU")]
static PREPARE: extern "C" fn() = prepare;

extern "C" fn prepare() {
    if std::env::var_os(CHOSEN).is_some() {
        return;
    }
    let home = tempfile::Builder::new()
        .prefix(PREFIX)
        .tempdir()
        .expect("a home folder for the tests")
        .keep();
    std::env::set_var(CHOSEN, "1");
    std::env::set_var("HOME", &home);
    let _ = HOME.set(home);
    #[cfg(unix)]
    // SAFETY: registers a function without arguments that lives as long as the program.
    unsafe {
        libc::atexit(remove);
    }
}

#[cfg(unix)]
extern "C" fn remove() {
    if let Some(home) = HOME.get() {
        let _ = std::fs::remove_dir_all(home);
    }
}

/// The name this program knows a test by: its module path without the crate's
/// name. A test that runs itself again asks for it here, so the test can move.
pub(crate) fn test_name(module: &str, function: &str) -> String {
    let module = module.split_once("::").map_or("", |(_, rest)| rest);
    format!("{module}::{function}")
}

#[test]
fn tests_never_see_the_real_home_folder() {
    let home = HOME.get().expect("prepared before the first test");
    assert!(home
        .file_name()
        .is_some_and(|name| name.to_string_lossy().starts_with(PREFIX)));
    assert_eq!(crate::home::dir().as_ref(), Some(home));
    assert!(crate::storage::local_root().unwrap().starts_with(home));
    assert!(crate::storage::data_root().unwrap().starts_with(home));
}

/// Alone in a new process, as when one test is run by name.
#[cfg(unix)]
#[test]
fn a_store_opened_without_any_preparation_is_disposable() {
    const ALONE: &str = "PIPELINE_TEST_STORE_ALONE";
    if std::env::var_os(ALONE).is_some() {
        let store = crate::workbench::store::Store::open_default().unwrap();
        assert!(store
            .database_path()
            .starts_with(HOME.get().expect("prepared")));
        return;
    }
    let real = tempfile::tempdir().unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            &crate::test_home::test_name(
                module_path!(),
                "a_store_opened_without_any_preparation_is_disposable",
            ),
        ])
        .env("HOME", real.path())
        .env_remove(CHOSEN)
        .env_remove("PIPELINE_WORKBENCH_DEV_ROOT")
        .env(ALONE, "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(std::fs::read_dir(real.path()).unwrap().count(), 0);
}
