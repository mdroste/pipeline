//! The llama.cpp build that runs models inside Pipeline.
//!
//! It is separate from the PDF parser's, which must not change with every new
//! kind of model. To raise the version, change `VERSION` and the archives. An
//! older copy is removed once the new one works.

use crate::local_models::download::{fetch, File, Handle};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub const VERSION: &str = "b13672";
const UNSUPPORTED: &str =
    "Pipeline can’t run models itself on this computer. Use LM Studio or Ollama.";

struct Archive {
    os: &'static str,
    arch: &'static str,
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

/// Checksums as published with the release. The Linux builds use any graphics
/// card through Vulkan and the processor without one. Windows isn't here: its
/// programs would need Pipeline's signature.
const ARCHIVES: &[Archive] = &[
    Archive {
        os: "macos",
        arch: "aarch64",
        name: "llama-b13672-bin-macos-arm64.tar.gz",
        bytes: 17_906_617,
        sha256: "12d10f66f24bdf499e1debd83312d6fd920d5d0b6cedbcf37928215218fb4bae",
    },
    Archive {
        os: "linux",
        arch: "x86_64",
        name: "llama-b13672-bin-ubuntu-vulkan-x64.tar.gz",
        bytes: 29_504_826,
        sha256: "0555c3665d14186b301325e0c02ac7d9a579300b8ad8f0c856287fbbe8acf825",
    },
    Archive {
        os: "linux",
        arch: "aarch64",
        name: "llama-b13672-bin-ubuntu-vulkan-arm64.tar.gz",
        bytes: 24_938_001,
        sha256: "84a7c5067f026aae1fdc935b8c9ead18067708829b4fb8361f8e905109aca443",
    },
];

fn archive() -> Option<&'static Archive> {
    ARCHIVES
        .iter()
        .find(|one| one.os == std::env::consts::OS && one.arch == std::env::consts::ARCH)
}

pub fn supported() -> bool {
    archive().is_some()
}

pub fn check_supported() -> Result<(), String> {
    supported()
        .then_some(())
        .ok_or_else(|| UNSUPPORTED.to_owned())
}

pub fn download_bytes() -> u64 {
    archive().map_or(0, |one| one.bytes)
}

/// The engine's own folder, outside the research data and Dropbox sync.
pub fn root() -> Option<PathBuf> {
    // Tests never see the developer's own.
    #[cfg(test)]
    return super::tests::bench().root;
    #[cfg(not(test))]
    Some(crate::storage::local_root().ok()?.join("local-engine"))
}

/// The programs of an installed engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Programs {
    pub server: PathBuf,
    pub measure: PathBuf,
}

pub fn installed() -> Option<Programs> {
    let folder = root()?.join(VERSION);
    // Written last, so an interrupted install doesn't count.
    folder.join("complete").is_file().then_some(())?;
    let server = find(&folder, "llama-server", 4)?;
    let measure = server.with_file_name("llama-fit-params");
    measure.is_file().then_some(Programs { server, measure })
}

fn find(folder: &Path, name: &str, depth: u32) -> Option<PathBuf> {
    let own = folder.join(name);
    if own.is_file() {
        return Some(own);
    }
    let entries = std::fs::read_dir(folder).ok()?.flatten();
    let folders = entries.filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    let mut deeper = folders.filter(|_| depth > 0);
    deeper.find_map(|entry| find(&entry.path(), name, depth - 1))
}

static RUNNING: Mutex<Option<Handle>> = Mutex::new(None);

/// Bytes received of the engine being downloaded now.
pub fn progress() -> Option<u64> {
    let running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
    running.as_ref().map(Handle::received)
}

/// Downloads, checks and unpacks the engine.
pub async fn install() -> Result<(), String> {
    if installed().is_some() {
        return Ok(());
    }
    let archive = archive().ok_or(UNSUPPORTED)?;
    let root = root().ok_or("Pipeline couldn’t find its data folder.")?;
    let _owner = super::record::acquire()?;
    let handle = Handle::default();
    {
        let mut running = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        if running.is_some() {
            return Err("The engine is already being set up.".into());
        }
        *running = Some(handle.clone());
    }
    let result = install_into(&root, archive, &handle).await;
    *RUNNING.lock().unwrap_or_else(|e| e.into_inner()) = None;
    result
}

async fn install_into(root: &Path, archive: &Archive, handle: &Handle) -> Result<(), String> {
    let url = format!(
        "https://github.com/ggml-org/llama.cpp/releases/download/{VERSION}/{}",
        archive.name
    );
    let packed = root.join(archive.name);
    let file = File {
        url: &url,
        token: "",
        bytes: archive.bytes,
        sha256: archive.sha256,
        to: &packed,
    };
    fetch(&file, handle).await?;
    let root = root.to_path_buf();
    crate::run_scope::blocking(move || unpack(&root, &packed)).await?;
    // It has to start here, not only be complete.
    let programs = installed().ok_or("The engine’s files are incomplete. Try again.")?;
    let mut command = std::process::Command::new(&programs.server);
    command.arg("--version");
    let limit = std::time::Duration::from_secs(30);
    let started = crate::run_scope::blocking(move || {
        crate::process::run_bounded_independent(&mut command, limit, 64 * 1024)
    })
    .await;
    match started {
        Ok(output) if output.status.success() => Ok(()),
        _ => {
            remove();
            Err("The engine doesn’t start on this computer. Use LM Studio or Ollama.".into())
        }
    }
}

fn unpack(root: &Path, packed: &Path) -> Result<(), String> {
    let staging = root.join(".unpacking");
    let gone = |path: &Path| match std::fs::remove_dir_all(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("Couldn’t clear {}: {error}", path.display()))
        }
        _ => Ok(()),
    };
    gone(&staging)?;
    crate::engines::unpack_llama_archive(packed, &staging, false)?;
    std::fs::write(staging.join("complete"), VERSION)
        .map_err(|error| format!("Couldn’t finish setting up the engine: {error}"))?;
    let place = root.join(VERSION);
    gone(&place)?;
    std::fs::rename(&staging, &place)
        .map_err(|error| format!("Couldn’t finish setting up the engine: {error}"))?;
    let _ = std::fs::remove_file(packed);
    // Earlier versions of the engine: folders named like a build, and only here.
    for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let build = name
            .strip_prefix('b')
            .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|byte| byte.is_ascii_digit()));
        if build && name != VERSION {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    Ok(())
}

/// Removes the engine. Models are left alone.
pub fn remove() {
    if let Some(root) = root() {
        let _ = std::fs::remove_dir_all(root.join(VERSION));
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::Bench;
    use super::*;

    fn fake(root: &Path, complete: bool) {
        let folder = root.join(VERSION).join("llama-b1");
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["llama-server", "llama-fit-params"] {
            std::fs::write(folder.join(name), "").unwrap();
        }
        if complete {
            std::fs::write(root.join(VERSION).join("complete"), VERSION).unwrap();
        }
    }

    #[tokio::test]
    async fn an_interrupted_install_is_not_an_engine() {
        let root = tempfile::tempdir().unwrap();
        let _bench = Bench::set(Some(root.path().into()), Vec::new(), None).await;
        assert_eq!(installed(), None);
        fake(root.path(), false);
        assert_eq!(installed(), None);
        fake(root.path(), true);
        let programs = installed().unwrap();
        assert!(programs.server.ends_with("llama-server"));
        remove();
        assert_eq!(installed(), None);
    }

    #[test]
    fn every_archive_names_this_version_and_a_full_checksum() {
        for one in ARCHIVES {
            assert!(one.name.contains(VERSION));
            assert_eq!(one.sha256.len(), 64);
        }
        assert_eq!(supported(), archive().is_some());
    }
}
