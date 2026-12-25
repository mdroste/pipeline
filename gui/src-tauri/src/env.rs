//! PATH resolution for GUI apps.
//!
//! macOS/Linux apps launched from a desktop environment may inherit a
//! minimal PATH that excludes Homebrew, nvm, cargo, and other
//! user-installed tool directories. We fix this by asking the user's
//! login shell for its PATH.
//!
//! Explicit dependency checks refresh Windows user/system PATH additions too.
//!
//! We also bundle `pdftoppm` and `pdftotext` (from poppler) inside the app.
//! At startup, `set_bundled_poppler_dir` is called with the resolved
//! resource path; that directory is prepended to PATH so subprocesses
//! (notably `claude -p`, which uses pdftoppm to render PDFs) can find them
//! without the user installing poppler separately.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant};
mod command;
#[cfg(test)]
mod resource_tests;
mod silent_command;
#[cfg(windows)]
mod windows_path;
#[cfg(all(test, unix))]
pub(crate) use command::resolve_command_in;
pub(crate) use command::{
    configure_probe_command, find_on_path, find_working_git, probe_resolved, resolve_command,
    resolve_command_at, ResolvedCommand, PROBE_OUTPUT_LIMIT, PROBE_TIMEOUT,
};
pub use silent_command::{build_silent_command, configure_silent_command};

/// Successful base-PATH resolution, cached for the app session. A failed
/// probe is retried, but only after `PROBE_RETRY_INTERVAL`: each probe costs
/// up to 5 s on a runtime worker, and provider spawns call `full_path()`
/// several times, so an unretried failure would stall every step spawn for
/// the whole session when the user's shell startup hangs or prints garbage.
static FULL_PATH: RwLock<Option<String>> = RwLock::new(None);
/// Timestamp of the most recent failed login-shell probe. The mutex also
/// single-flights the probe itself: it is held across `resolve_base_path`.
static PROBE_FAILED_AT: Mutex<Option<Instant>> = Mutex::new(None);
const PROBE_RETRY_INTERVAL: Duration = Duration::from_secs(300);
/// The last successful login-shell probe: when it finished, the shell, and
/// the PATH it printed. A setup recheck shortly after one reuses it, because
/// each probe starts an interactive login shell that can take seconds, and
/// the startup warm-up and the first readiness check would otherwise run two
/// back to back. The check that waited for the warm-up sees its result here.
#[cfg(not(windows))]
static LAST_SHELL_PROBE: Mutex<Option<(Instant, String, String)>> = Mutex::new(None);
#[cfg(not(windows))]
const SHELL_PROBE_REUSE: Duration = Duration::from_secs(30);
static BUNDLED_POPPLER_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Record the directory where bundled poppler binaries live for this build.
/// Called once at startup by both GUI and CLI. Subsequent calls are no-ops.
pub fn set_bundled_poppler_dir(dir: Option<PathBuf>) {
    let _ = BUNDLED_POPPLER_DIR.set(dir);
}

/// Locate resources without requiring a Tauri window or the caller's cwd.
/// The GUI supplies Tauri's resource directory; the CLI uses its executable.
pub fn initialize_resources(resource_dir: Option<PathBuf>) {
    let executable = std::env::current_exe()
        .ok()
        .map(|path| path.canonicalize().unwrap_or(path));
    let bases = resource_bases(executable.as_deref(), std::env::consts::OS);
    set_bundled_poppler_dir(find_poppler(
        resource_dir.into_iter().chain(bases),
        cfg!(windows),
    ));
}

fn resource_bases(executable: Option<&Path>, platform: &str) -> Vec<PathBuf> {
    let Some(directory) = executable.and_then(Path::parent) else {
        return Vec::new();
    };
    let mut bases = Vec::new();
    match platform {
        "macos" => bases.push(directory.join("../Resources")),
        // Tauri uses productName (not the Rust crate name) under usr/lib.
        // current_exe is inside the mounted AppDir even when launched elsewhere.
        "linux" => {
            let config: serde_json::Value =
                serde_json::from_str(include_str!("../tauri.conf.json"))
                    .expect("the compiled Tauri configuration is valid JSON");
            let product = config["productName"]
                .as_str()
                .unwrap_or(env!("CARGO_PKG_NAME"));
            for library in [directory.join("../lib"), PathBuf::from("/usr/lib")] {
                bases.push(library.join(product));
                if product != env!("CARGO_PKG_NAME") {
                    bases.push(library.join(env!("CARGO_PKG_NAME")));
                }
            }
        }
        _ => {}
    }
    // Windows installers and Tauri development builds copy resources here.
    bases.push(directory.to_owned());
    bases
}

fn find_poppler(bases: impl IntoIterator<Item = PathBuf>, windows: bool) -> Option<PathBuf> {
    let bin = if windows { "pdftoppm.exe" } else { "pdftoppm" };
    bases
        .into_iter()
        .flat_map(|base| [base.join("resources/poppler"), base.join("poppler"), base])
        // Windows Poppler resolves ../../share/poppler from Library/bin.
        // Preserve the upstream layout, with legacy flat bundles supported.
        .flat_map(|base| [base.join("Library/bin"), base.join("bin"), base])
        .find(|dir| dir.join(bin).is_file())
        .and_then(|dir| dir.canonicalize().ok())
}

/// Return the bundled poppler directory if one was registered and `pdftoppm`
/// is actually present in it.  Used by deps detection to distinguish bundled
/// vs system installs.
pub fn bundled_poppler_dir() -> Option<&'static Path> {
    BUNDLED_POPPLER_DIR
        .get()
        .and_then(|opt| opt.as_deref())
        .filter(|dir| {
            let bin = if cfg!(windows) {
                "pdftoppm.exe"
            } else {
                "pdftoppm"
            };
            dir.join(bin).is_file()
        })
}

/// Compatibility with older Windows installers that bundled the signed server.
pub fn bundled_gpu_server() -> Option<PathBuf> {
    let poppler = bundled_poppler_dir()?;
    let poppler = if poppler.ends_with("Library/bin") {
        poppler.parent()?.parent()?
    } else if poppler.file_name().is_some_and(|name| name == "bin") {
        poppler.parent()?
    } else {
        poppler
    };
    poppler
        .parent()
        .map(|resources| resources.join("llama-vulkan").join("llama-server.exe"))
        .filter(|server| server.is_file())
}

/// Return the user's full PATH, with the bundled poppler dir prepended.
///
/// The base PATH is resolved from the login shell on macOS/Linux when the
/// inherited PATH carries no user-owned tool directories.
pub fn full_path() -> String {
    let base = cached_base_path();
    match bundled_poppler_dir() {
        Some(dir) => {
            let sep = if cfg!(windows) { ";" } else { ":" };
            format!("{}{sep}{base}", dir.display())
        }
        None => base,
    }
}

/// Re-read the user's environment for an explicit dependency check. Ordinary
/// provider launches continue to use the cache rather than probing a shell.
/// A login-shell probe that finished within `SHELL_PROBE_REUSE` is reused.
pub fn refresh_path() {
    let mut failed_at = PROBE_FAILED_AT.lock().unwrap_or_else(|e| e.into_inner());
    let inherited = std::env::var("PATH").unwrap_or_default();
    #[cfg(windows)]
    let refreshed = Some(windows_path::refresh(&inherited));
    #[cfg(not(windows))]
    let refreshed = {
        let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
        let recent = LAST_SHELL_PROBE
            .lock()
            .ok()
            .and_then(|last| reusable_probe(last.as_ref(), &shell, Instant::now()));
        recent
            .or_else(|| probe_login_shell_path(&shell))
            .map(|path| merge_paths(&path, &inherited))
    };
    let mut cache = FULL_PATH.write().unwrap_or_else(|e| e.into_inner());
    apply_refresh(&mut cache, &mut failed_at, refreshed);
}

/// A failed probe (a slow shell under load, say) keeps the last good PATH;
/// only a fresh result replaces it.
fn apply_refresh(
    cache: &mut Option<String>,
    failed_at: &mut Option<Instant>,
    refreshed: Option<String>,
) {
    match refreshed {
        Some(path) => {
            *cache = Some(path);
            *failed_at = None;
        }
        None if cache.is_none() => *failed_at = Some(Instant::now()),
        None => {}
    }
}

fn cached_base_path() -> String {
    if let Some(cached) = FULL_PATH.read().ok().and_then(|guard| guard.clone()) {
        return cached;
    }
    // Single-flight: concurrent callers must wait for the first probe. This
    // matters at startup because dependency checks run in parallel: returning
    // the inherited Finder PATH to lock losers would make every probe except
    // the winner miss user-installed CLIs. The wait is bounded by the probe's
    // 5 s timeout, and a recorded failure makes subsequent callers return
    // immediately until the retry interval elapses.
    let Ok(mut failed_at) = PROBE_FAILED_AT.lock() else {
        return std::env::var("PATH").unwrap_or_default();
    };
    // The probe that held the lock may have just succeeded.
    if let Some(cached) = FULL_PATH.read().ok().and_then(|guard| guard.clone()) {
        return cached;
    }
    if failed_at.is_some_and(|at| at.elapsed() < PROBE_RETRY_INTERVAL) {
        return std::env::var("PATH").unwrap_or_default();
    }
    match resolve_base_path() {
        Some(resolved) => {
            *failed_at = None;
            if let Ok(mut guard) = FULL_PATH.write() {
                guard.get_or_insert_with(|| resolved.clone());
            }
            resolved
        }
        // Probe failed: use the inherited PATH until the retry interval
        // elapses, then retry once per interval.
        None => {
            *failed_at = Some(Instant::now());
            std::env::var("PATH").unwrap_or_default()
        }
    }
}

fn resolve_base_path() -> Option<String> {
    let current = std::env::var("PATH").unwrap_or_default();

    // Windows: GUI apps already have the full PATH.
    if cfg!(windows) {
        return Some(current);
    }

    // A PATH that already carries user-owned tool directories came from a
    // terminal or login environment; keep it. Only home-directory entries and
    // Homebrew's own prefix count: system-provided /opt/... entries (e.g.
    // /etc/profile.d additions on Linux desktops) say nothing about where the
    // user's toolchain lives.
    if path_is_user_configured(&current) {
        return Some(current);
    }

    // Ask the user's login shell for its PATH, then keep any inherited
    // entries it does not know about.
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".to_string());
    let probed = probe_login_shell_path(&shell)?;
    Some(merge_paths(&probed, &current))
}

fn path_is_user_configured(path: &str) -> bool {
    let home = crate::home::dir();
    path.split(':').any(|entry| {
        entry.starts_with("/opt/homebrew")
            || home
                .as_ref()
                .is_some_and(|home| Path::new(entry).starts_with(home))
    })
}

fn probe_login_shell_path(shell: &str) -> Option<String> {
    let shell_name = Path::new(shell)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("sh");
    // `printenv PATH` prints the colon-separated variable under every shell;
    // fish would join `echo $PATH` with spaces. Interactive rc files may
    // print banners first, so only the last non-empty stdout line is taken
    // as the PATH (see parse_probe_stdout).
    let mut command = std::process::Command::new(shell);
    match shell_name {
        // tcsh/csh honor -l only as the sole flag; grouped or extra flags
        // make them exit with a usage error.
        "csh" | "tcsh" => command.args(["-i", "-c", "printenv PATH"]),
        // nushell has no -i; -l loads the login environment.
        "nu" | "nushell" => command.args(["-l", "-c", "printenv PATH"]),
        _ => command.args(["-i", "-l", "-c", "printenv PATH"]),
    };
    // Independent, so cancelling a Review cannot kill the probe it started.
    let output = crate::process::run_bounded_independent(
        &mut command,
        std::time::Duration::from_secs(5),
        64 * 1024,
    )
    .ok()?;
    if !output.status.success() || output.stdout_truncated || output.stderr_truncated {
        return None;
    }
    let path = parse_probe_stdout(&String::from_utf8_lossy(&output.stdout))?;
    #[cfg(not(windows))]
    if let Ok(mut last) = LAST_SHELL_PROBE.lock() {
        *last = Some((Instant::now(), shell.to_string(), path.clone()));
    }
    Some(path)
}

/// The PATH from a probe of the same shell that finished recently enough to
/// reuse, if any.
#[cfg(not(windows))]
fn reusable_probe(
    last: Option<&(Instant, String, String)>,
    shell: &str,
    now: Instant,
) -> Option<String> {
    let (at, probed_shell, path) = last?;
    (probed_shell == shell && now.saturating_duration_since(*at) < SHELL_PROBE_REUSE)
        .then(|| path.clone())
}

/// Extract the PATH from login-shell probe output. Interactive rc files may
/// print greetings or tool notices before the probe command runs, so the
/// PATH is the last non-empty line — and it must contain at least one
/// absolute entry, which a stray banner line does not.
fn parse_probe_stdout(stdout: &str) -> Option<String> {
    let path = stdout
        .lines()
        .rev()
        .map(str::trim)
        .find(|line| !line.is_empty())?
        .to_string();
    if !path.split(':').any(|entry| entry.starts_with('/')) {
        return None;
    }
    Some(path)
}

/// Primary entries first, then any fallback entries not already present.
fn merge_paths(primary: &str, fallback: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut merged = Vec::new();
    for entry in primary.split(':').chain(fallback.split(':')) {
        if entry.is_empty() {
            continue;
        }
        if seen.insert(entry.to_string()) {
            merged.push(entry.to_string());
        }
    }
    merged.join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn a_recent_probe_of_the_same_shell_is_reused() {
        let start = Instant::now();
        let last = (
            start,
            "/bin/zsh".to_string(),
            "/opt/homebrew/bin:/usr/bin".to_string(),
        );
        let soon = start + Duration::from_secs(5);
        assert_eq!(
            reusable_probe(Some(&last), "/bin/zsh", soon).as_deref(),
            Some("/opt/homebrew/bin:/usr/bin")
        );
        assert_eq!(reusable_probe(Some(&last), "/bin/bash", soon), None);
        assert_eq!(
            reusable_probe(Some(&last), "/bin/zsh", start + SHELL_PROBE_REUSE),
            None
        );
        assert_eq!(reusable_probe(None, "/bin/zsh", soon), None);
    }

    #[test]
    fn a_failed_refresh_keeps_the_cached_path() {
        let mut cache = Some("/good/path".to_string());
        let mut failed_at = None;
        apply_refresh(&mut cache, &mut failed_at, None);
        assert_eq!(cache.as_deref(), Some("/good/path"));
        assert!(failed_at.is_none());

        apply_refresh(&mut cache, &mut failed_at, Some("/new/path".into()));
        assert_eq!(cache.as_deref(), Some("/new/path"));

        let mut empty = None;
        apply_refresh(&mut empty, &mut failed_at, None);
        assert!(empty.is_none());
        assert!(failed_at.is_some());
        apply_refresh(&mut empty, &mut failed_at, Some("/later".into()));
        assert!(failed_at.is_none());
    }

    #[cfg(windows)]
    #[test]
    fn explicit_refresh_replaces_an_already_cached_path() {
        const CHILD: &str = "PIPELINE_PATH_REFRESH_CHILD";
        const NEW_TOOL: &str = r"C:\pipeline-path-refresh-fixture";
        if std::env::var_os(CHILD).is_some() {
            // Only this isolated process touches the session-wide cache.
            *FULL_PATH.write().unwrap() = Some(r"C:\obsolete-path-cache".into());
            assert!(!full_path().contains(NEW_TOOL));
            refresh_path();
            assert!(full_path().contains(NEW_TOOL));
            assert!(!full_path().contains("obsolete-path-cache"));
            return;
        }
        let inherited = std::env::var("PATH").unwrap_or_default();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "explicit_refresh_replaces_an_already_cached_path",
                ),
            ])
            .env(CHILD, "1")
            .env("PATH", format!("{inherited};{NEW_TOOL}"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }

    #[test]
    fn probe_output_takes_last_non_empty_line() {
        assert_eq!(
            parse_probe_stdout("Welcome to my shell!\n/opt/homebrew/bin:/usr/bin:/bin\n"),
            Some("/opt/homebrew/bin:/usr/bin:/bin".to_string())
        );
        assert_eq!(
            parse_probe_stdout(
                "nvm: using node v22\n\n/Users/x/.nvm/versions/node/v22/bin:/usr/bin\n\n"
            ),
            Some("/Users/x/.nvm/versions/node/v22/bin:/usr/bin".to_string())
        );
    }

    #[test]
    fn probe_output_rejects_banner_only_output() {
        assert_eq!(parse_probe_stdout("Welcome!\n"), None);
        assert_eq!(parse_probe_stdout(""), None);
        assert_eq!(parse_probe_stdout("Logged in from tty1\n"), None);
    }

    #[test]
    fn merge_keeps_primary_order_and_appends_unknown_fallback_entries() {
        assert_eq!(merge_paths("/a:/b", "/b:/c:"), "/a:/b:/c".to_string());
    }

    #[cfg(unix)] // Unix tools or journalled project writes
    #[test]
    fn system_opt_entries_do_not_count_as_user_configured() {
        // Linux desktops commonly add /opt/<vendor> via /etc/profile.d while
        // the user's toolchain lives under $HOME and is added only by rc
        // files; such a PATH must still trigger the login-shell probe.
        assert!(!path_is_user_configured("/usr/bin:/bin:/opt/google/chrome"));
        assert!(path_is_user_configured("/usr/bin:/opt/homebrew/bin"));
        if let Some(home) = crate::home::dir() {
            let entry = home.join(".local/bin");
            assert!(path_is_user_configured(&format!(
                "/usr/bin:{}",
                entry.display()
            )));
        }
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_first_use_shares_login_shell_path() {
        const CHILD_MARKER: &str = "PIPELINE_PATH_RACE_CHILD";
        const PROBED_PATH: &str = "/pipeline-test/bin:/usr/bin:/bin";

        if std::env::var_os(CHILD_MARKER).is_some() {
            let callers = 8;
            let barrier = std::sync::Arc::new(std::sync::Barrier::new(callers));
            let handles: Vec<_> = (0..callers)
                .map(|_| {
                    let barrier = barrier.clone();
                    std::thread::spawn(move || {
                        barrier.wait();
                        full_path()
                    })
                })
                .collect();
            let results: Vec<String> = handles
                .into_iter()
                .map(|handle| handle.join().unwrap())
                .collect();

            assert!(results.iter().all(|path| path.starts_with(PROBED_PATH)));
            return;
        }

        use std::os::unix::fs::PermissionsExt as _;

        let fixture = tempfile::tempdir().unwrap();
        let shell = fixture.path().join("path-probe-shell");
        std::fs::write(
            &shell,
            format!("#!/bin/sh\n/bin/sleep 0.2\n/bin/echo '{PROBED_PATH}'\n"),
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&shell).unwrap().permissions();
        permissions.set_mode(0o700);
        std::fs::set_permissions(&shell, permissions).unwrap();

        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                &crate::test_home::test_name(
                    module_path!(),
                    "concurrent_first_use_shares_login_shell_path",
                ),
                "--nocapture",
            ])
            .env(CHILD_MARKER, "1")
            .env("PATH", "/usr/bin:/bin")
            .env("SHELL", &shell)
            .output()
            .unwrap();

        assert!(
            output.status.success(),
            "child test failed\nstdout:\n{}\nstderr:\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
