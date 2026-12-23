//! Store-free ownership of one native App Server connection.

use super::compatibility::{detected_version, DetectedCodexVersion, MINIMUM_CODEX_VERSION};
use super::process::{capture_stderr, prepare_isolated_command, OwnedProcess};
use super::{AppServerClient, InitializeResult};
use crate::deps::ResolvedCommand;
use std::ffi::OsString;
use std::path::Path;
use std::time::{Duration, SystemTime};
use tokio::sync::Mutex;

/// Supported version reports, keyed by the identity of the files a launch
/// runs. Each App Server launch used to start `codex --version` first, about a
/// quarter second of waiting for every new or idle-restarted connection. An
/// edited, replaced or retargeted binary gets a new key, and only supported
/// versions are kept, so an old or failing binary is still probed every time.
static VERSIONS: std::sync::Mutex<Vec<(Vec<FileKey>, DetectedCodexVersion)>> =
    std::sync::Mutex::new(Vec::new());
const VERSION_CACHE_LIMIT: usize = 8;

#[derive(Clone, PartialEq, Eq)]
struct FileKey {
    path: OsString,
    stamp: Option<FileStamp>,
}

#[derive(Clone, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    #[cfg(unix)]
    unix: (u64, u64, i64, i64),
    #[cfg(not(unix))]
    created: Option<SystemTime>,
}

fn file_stamp(path: &Path) -> Option<FileStamp> {
    let metadata = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    #[cfg(unix)]
    let unix = {
        use std::os::unix::fs::MetadataExt;
        (
            metadata.dev(),
            metadata.ino(),
            metadata.ctime(),
            metadata.ctime_nsec(),
        )
    };
    Some(FileStamp {
        len: metadata.len(),
        modified: metadata.modified().ok(),
        #[cfg(unix)]
        unix,
        #[cfg(not(unix))]
        created: metadata.created().ok(),
    })
}

/// The executable, the program the OS runs (`node` for an npm shim) and any
/// script arguments. `None` when the executable or program cannot be stated.
fn version_key(resolved: &ResolvedCommand) -> Option<Vec<FileKey>> {
    let mut key = Vec::new();
    for path in [resolved.discovered_path(), resolved.program()] {
        key.push(FileKey {
            path: path.as_os_str().to_owned(),
            stamp: Some(file_stamp(path)?),
        });
    }
    for argument in resolved.prefix_args() {
        key.push(FileKey {
            path: argument.clone(),
            stamp: file_stamp(Path::new(argument)),
        });
    }
    Some(key)
}

/// The installed Codex version, probed with `--version` unless the same files
/// reported a supported version earlier in this process.
async fn codex_version(resolved: &ResolvedCommand) -> Result<DetectedCodexVersion, String> {
    let mut version_command = resolved.command(["--version"]);
    version_command.current_dir(std::env::temp_dir());
    let resolved = resolved.clone();
    tokio::task::spawn_blocking(move || {
        let key = version_key(&resolved);
        if let Some(key) = &key {
            let cached = VERSIONS.lock().ok().and_then(|versions| {
                versions
                    .iter()
                    .find(|(known, _)| known == key)
                    .map(|(_, version)| version.clone())
            });
            if let Some(version) = cached {
                return Ok(version);
            }
        }
        let output =
            crate::process::run_bounded(&mut version_command, Duration::from_secs(15), 64 * 1024)?;
        if !output.status.success() || output.stdout_truncated {
            return Err("Cannot identify installed Codex version".to_string());
        }
        let version = detected_version(&String::from_utf8_lossy(&output.stdout))?;
        // Stat again after the probe, so a binary replaced while it ran is not
        // remembered under the old identity.
        if let (true, Some(key)) = (version.meets_minimum, key) {
            if version_key(&resolved).as_ref() == Some(&key) {
                if let Ok(mut versions) = VERSIONS.lock() {
                    versions.retain(|(known, _)| known != &key);
                    if versions.len() >= VERSION_CACHE_LIMIT {
                        versions.remove(0);
                    }
                    versions.push((key, version.clone()));
                }
            }
        }
        Ok(version)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The installed Codex version, or what to do when it can't be used. Pages ask
/// often, so a working answer stands for a while.
pub(crate) async fn installed_version() -> Result<String, String> {
    static KNOWN: std::sync::Mutex<Option<(std::time::Instant, String)>> =
        std::sync::Mutex::new(None);
    let known = || KNOWN.lock().unwrap_or_else(|error| error.into_inner());
    if let Some((_, version)) = known()
        .as_ref()
        .filter(|(read, _)| read.elapsed() < Duration::from_secs(60))
    {
        return Ok(version.clone());
    }
    let resolved = tokio::task::spawn_blocking(|| crate::deps::resolve_command("codex"))
        .await
        .map_err(|error| error.to_string())?
        .ok_or("Install the Codex command-line tool to use ChatGPT.")?;
    let found = codex_version(&resolved).await?;
    if !found.meets_minimum {
        return Err(too_old(&found.version));
    }
    *known() = Some((std::time::Instant::now(), found.version.clone()));
    Ok(found.version)
}

fn too_old(version: &str) -> String {
    format!("Codex {version} is too old; install {MINIMUM_CODEX_VERSION} or newer")
}

pub(crate) struct NativeSession {
    pub client: AppServerClient,
    pub version: String,
    pub initialize: InitializeResult,
    pub executable: Option<String>,
    process: Option<OwnedProcess>,
    stderr: Mutex<Option<tokio::task::JoinHandle<Vec<String>>>>,
}

impl NativeSession {
    /// Configuration remains with the caller; launch the same resolved binary
    /// used to prepare its permission profile.
    pub async fn launch_resolved(
        resolved: &crate::deps::ResolvedCommand,
        home: &Path,
        cwd: &Path,
        epoch: u64,
        name: &str,
        title: &str,
        quiet: &[&str],
    ) -> Result<Self, String> {
        let version = codex_version(resolved).await?;
        if !version.meets_minimum {
            return Err(too_old(&version.version));
        }
        let command = prepare_isolated_command(resolved, home, cwd)?;
        let (process, pipes) = OwnedProcess::spawn(command)?;
        let client = AppServerClient::from_io(epoch, pipes.stdout, pipes.stdin);
        let stderr = tokio::spawn(capture_stderr(pipes.stderr));
        let initialize = match client.initialize_as(name, title, quiet).await {
            Ok(value) => value,
            Err(error) => {
                process.terminate().await;
                let mut stderr = stderr;
                let diagnostics =
                    match tokio::time::timeout(Duration::from_secs(1), &mut stderr).await {
                        Ok(Ok(lines)) => lines.join("\n").chars().take(4000).collect::<String>(),
                        _ => {
                            stderr.abort();
                            String::new()
                        }
                    };
                return Err(if diagnostics.is_empty() {
                    error.to_string()
                } else {
                    format!("{error}: {diagnostics}")
                });
            }
        };
        if !same_existing_path(Path::new(&initialize.codex_home), home) {
            process.terminate().await;
            stderr.abort();
            return Err("Codex did not use the requested private credential namespace".into());
        }
        Ok(Self {
            client,
            version: version.version,
            initialize,
            executable: Some(resolved.discovered_path().display().to_string()),
            process: Some(process),
            stderr: Mutex::new(Some(stderr)),
        })
    }

    #[cfg(test)]
    pub(crate) fn simulated(client: AppServerClient) -> Self {
        Self {
            client,
            version: "simulated".into(),
            initialize: InitializeResult {
                user_agent: "simulated".into(),
                platform_family: "simulated".into(),
                platform_os: "simulated".into(),
                codex_home: "simulated".into(),
            },
            executable: None,
            process: None,
            stderr: Mutex::new(None),
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.process.as_ref().map(OwnedProcess::pid)
    }

    pub async fn shutdown(&self) {
        let _ = self.client.close_writer().await;
        if let Some(process) = &self.process {
            match tokio::time::timeout(Duration::from_secs(3), process.wait()).await {
                Ok(Ok(status)) if status.success() => {}
                Ok(Ok(status)) => self.client.fail(
                    format!("Codex App Server exited with status {status}"),
                    true,
                ),
                Ok(Err(error)) => self.client.fail(error, true),
                Err(_) => {
                    process.terminate().await;
                    self.client.fail(
                        "Codex App Server required forced process-tree cleanup",
                        true,
                    );
                }
            }
        }
        self.client.fail("App Server stopped", false);
        if let Some(mut task) = self.stderr.lock().await.take() {
            if tokio::time::timeout(Duration::from_secs(1), &mut task)
                .await
                .is_err()
            {
                task.abort();
            }
        }
    }

    pub async fn terminate(&self) {
        if let Some(process) = &self.process {
            process.terminate().await;
        }
        self.client.fail(
            "App Server required forced cleanup; unfinished outcomes must be reconciled",
            false,
        );
    }
}

pub(crate) fn private_directory(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| e.to_string())?;
    if std::fs::symlink_metadata(path)
        .map_err(|e| e.to_string())?
        .file_type()
        .is_symlink()
    {
        return Err("Native runtime directory must not be a symlink".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(crate) fn private_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let parent = path.parent().ok_or("Missing runtime file parent")?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    file.write_all(bytes).map_err(|e| e.to_string())?;
    crate::safety::sync_file(file.as_file()).map_err(|e| e.to_string())?;
    crate::safety::persist_file(file, path).map_err(|e| e.to_string())?;
    Ok(())
}

/// Failure to resolve either path is never evidence that two namespaces match.
pub(crate) fn same_existing_path(left: &Path, right: &Path) -> bool {
    match (left.canonicalize(), right.canonicalize()) {
        (Ok(left), Ok(right)) => left == right,
        _ => false,
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[tokio::test]
    async fn rejects_old_codex_before_starting_app_server() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("codex");
        std::fs::write(
            &executable,
            "#!/bin/sh\nif [ \"$1\" = --version ]; then\n  echo 'codex-cli 0.147.0'\n  exit 0\nfi\ntouch app-server-started\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        let resolved = crate::deps::ResolvedCommand::direct(executable);
        let result = NativeSession::launch_resolved(
            &resolved,
            root.path(),
            root.path(),
            1,
            "pipeline_test",
            "Pipeline Test",
            &[],
        )
        .await;
        let error = match result {
            Ok(session) => {
                session.shutdown().await;
                panic!("An unsupported Codex version was admitted");
            }
            Err(error) => error,
        };
        assert_eq!(error, "Codex 0.147.0 is too old; install 0.165.0 or newer");
        assert!(!root.path().join("app-server-started").exists());
    }

    fn version_stub(root: &Path, reported: &str) -> crate::deps::ResolvedCommand {
        let executable = root.join("codex");
        let probes = root.join("probes");
        std::fs::write(
            &executable,
            format!(
                "#!/bin/sh\necho probe >> '{}'\necho '{reported}'\n",
                probes.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o700)).unwrap();
        crate::deps::ResolvedCommand::direct(executable)
    }

    fn probe_count(root: &Path) -> usize {
        std::fs::read_to_string(root.join("probes"))
            .map(|text| text.lines().count())
            .unwrap_or(0)
    }

    #[tokio::test]
    async fn a_supported_version_is_probed_once_per_binary() {
        let root = tempfile::tempdir().unwrap();
        let resolved = version_stub(root.path(), "codex-cli 0.177.4");
        assert_eq!(codex_version(&resolved).await.unwrap().version, "0.177.4");
        assert_eq!(codex_version(&resolved).await.unwrap().version, "0.177.4");
        assert_eq!(probe_count(root.path()), 1);

        // A replaced binary is a different file and is probed again.
        std::fs::remove_file(root.path().join("codex")).unwrap();
        let replaced = version_stub(root.path(), "codex-cli 0.178.10");
        assert_eq!(codex_version(&replaced).await.unwrap().version, "0.178.10");
        assert_eq!(probe_count(root.path()), 2);
    }

    #[tokio::test]
    async fn an_unsupported_version_is_probed_every_time() {
        let root = tempfile::tempdir().unwrap();
        let resolved = version_stub(root.path(), "codex-cli 0.147.0");
        for _ in 0..2 {
            assert!(!codex_version(&resolved).await.unwrap().meets_minimum);
        }
        assert_eq!(probe_count(root.path()), 2);
    }
}
