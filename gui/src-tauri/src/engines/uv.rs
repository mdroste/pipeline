//! The managed uv: its download, the receipt that lets a later start reuse it, and
//! the environment its programs run in.
use super::{
    download_verified, exe, log, paddle_parser_root, probe_exit_error, probe_start_error,
    rename_when_free, unpack_uv_archive, uv_artifact, uv_download_urls, MAX_UV_ARCHIVE_BYTES,
    MAX_UV_EXTRACTED_BYTES, UV_VERSION,
};
use std::io::Read;
use std::path::{Path, PathBuf};

pub(super) fn uv_binary_path() -> Result<PathBuf, String> {
    Ok(paddle_parser_root()?.join("runtime").join(exe("uv")))
}

pub(super) fn sha256_regular_file(path: &Path, max_bytes: u64) -> Result<String, String> {
    let mut input = crate::safety::open_regular_file(path)
        .map_err(|error| format!("Failed to open {}: {error}", path.display()))?;
    let length = input
        .metadata()
        .map_err(|error| format!("Failed to inspect {}: {error}", path.display()))?
        .len();
    if length > max_bytes {
        return Err(format!("{} exceeds its verification limit", path.display()));
    }
    let mut hasher = crate::sha256::Hasher::new();
    let mut bytes = 0u64;
    let mut chunk = [0u8; 64 * 1024];
    loop {
        let count = input
            .read(&mut chunk)
            .map_err(|error| format!("Failed to verify {}: {error}", path.display()))?;
        if count == 0 {
            break;
        }
        bytes = bytes
            .checked_add(count as u64)
            .ok_or_else(|| format!("{} size overflow", path.display()))?;
        if bytes > max_bytes {
            return Err(format!("{} exceeds its verification limit", path.display()));
        }
        hasher.update(&chunk[..count]);
    }
    Ok(hasher.hex())
}

pub(super) fn managed_path() -> std::ffi::OsString {
    let mut paths = Vec::new();
    if let Some(poppler) = crate::env::bundled_poppler_dir() {
        paths.push(poppler.to_path_buf());
    }
    #[cfg(windows)]
    if let Some(system_root) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        paths.push(system_root.join("System32"));
        paths.push(system_root);
    }
    #[cfg(not(windows))]
    paths.extend(
        ["/usr/bin", "/bin", "/usr/sbin", "/sbin"]
            .into_iter()
            .map(PathBuf::from),
    );
    std::env::join_paths(paths).unwrap_or_default()
}

/// Clear ambient package-manager and Python configuration before starting an
/// app-owned runtime. Only OS identity, locale, temporary-directory, proxy,
/// and certificate variables are deliberately carried across.
pub(crate) fn apply_managed_environment(
    command: &mut std::process::Command,
    environment: &[(String, String)],
) {
    const PASSTHROUGH: &[&str] = &[
        "HOME",
        "USER",
        "LOGNAME",
        "TMPDIR",
        "TMP",
        "TEMP",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
        "REQUESTS_CA_BUNDLE",
        "CURL_CA_BUNDLE",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
        "NO_PROXY",
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "no_proxy",
        "SystemRoot",
        "WINDIR",
        "COMSPEC",
        "PATHEXT",
        "NUMBER_OF_PROCESSORS",
    ];
    command.env_clear();
    for key in PASSTHROUGH {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    command.env("PATH", managed_path());
    for (key, value) in environment {
        command.env(key, value);
    }
}

pub(super) fn uv_env() -> Result<Vec<(String, String)>, String> {
    let root = paddle_parser_root()?;
    let value = |path: PathBuf| path.to_string_lossy().to_string();
    Ok(vec![
        ("UV_CACHE_DIR".to_string(), value(root.join("uv-cache"))),
        ("UV_SYSTEM_CERTS".to_string(), "1".to_string()),
        ("UV_PYTHON_DOWNLOADS".to_string(), "never".to_string()),
        ("UV_NO_CONFIG".to_string(), "1".to_string()),
        ("UV_NO_PROJECT".to_string(), "1".to_string()),
        ("UV_NO_SOURCES".to_string(), "1".to_string()),
        ("UV_NO_PROGRESS".to_string(), "1".to_string()),
        (
            "UV_DEFAULT_INDEX".to_string(),
            "https://pypi.org/simple".to_string(),
        ),
        ("UV_INDEX_STRATEGY".to_string(), "first-index".to_string()),
        ("UV_KEYRING_PROVIDER".to_string(), "disabled".to_string()),
        (
            "PADDLE_PDX_CACHE_HOME".to_string(),
            value(root.join("models")),
        ),
        ("PYTHONNOUSERSITE".to_string(), "1".to_string()),
    ])
}

/// Receipt beside the managed uv binary. The published checksum covers the
/// release archive, not the extracted binary, so an install records both:
/// the archive it came from and the digest of the binary it produced.
fn uv_receipt_path(uv_path: &Path) -> PathBuf {
    uv_path.with_file_name("uv.sha256")
}

fn uv_receipt(archive_sha256: &str, binary_sha256: &str) -> String {
    format!("archive {archive_sha256}\nbinary {binary_sha256}\n")
}

/// Whether an installed uv binary with `binary_sha256` is the one extracted
/// from the archive with `archive_sha256`, according to its receipt.
fn uv_receipt_matches(receipt: &str, archive_sha256: &str, binary_sha256: &str) -> bool {
    receipt == uv_receipt(archive_sha256, binary_sha256)
}

pub(super) async fn ensure_uv(app: &crate::emit::EventBus) -> Result<PathBuf, String> {
    let uv_path = uv_binary_path()?;
    let artifact = uv_artifact()?;
    let receipt_path = uv_receipt_path(&uv_path);
    if uv_path.is_file() {
        let receipt = std::fs::read_to_string(&receipt_path).unwrap_or_default();
        let verified = sha256_regular_file(&uv_path, MAX_UV_EXTRACTED_BYTES)
            .is_ok_and(|digest| uv_receipt_matches(&receipt, artifact.sha256, &digest));
        if verified {
            let mut probe = std::process::Command::new(&uv_path);
            probe.arg("--version");
            apply_managed_environment(&mut probe, &[]);
            if let Ok(output) = crate::process::run_bounded(
                &mut probe,
                std::time::Duration::from_secs(15),
                256 * 1024,
            ) {
                if output.status.success()
                    && String::from_utf8_lossy(&output.stdout).contains(UV_VERSION)
                {
                    return Ok(uv_path);
                }
            }
        } else {
            log(app, "Replacing managed uv after a checksum mismatch");
        }
        if verified {
            log(
                app,
                format!("Replacing managed uv (version {UV_VERSION} required)"),
            );
        }
    }

    let runtime_dir = uv_path.parent().ok_or("Managed uv path has no parent")?;
    std::fs::create_dir_all(runtime_dir)
        .map_err(|error| format!("Failed to create parser runtime directory: {error}"))?;
    let staging = tempfile::Builder::new()
        .prefix(".uv-staging-")
        .tempdir_in(runtime_dir)
        .map_err(|error| format!("Failed to create uv staging directory: {error}"))?;
    let zip_archive = artifact.os == "windows";
    let archive = staging
        .path()
        .join(if zip_archive { "uv.zip" } else { "uv.tar.gz" });
    download_verified(
        app,
        &uv_download_urls(artifact),
        &archive,
        artifact.sha256,
        MAX_UV_ARCHIVE_BYTES,
        "Python installer",
    )
    .await?;
    let staged_uv = staging.path().join(exe("uv"));
    let archive_for_task = archive.clone();
    let staged_for_task = staged_uv.clone();
    tokio::task::spawn_blocking(move || {
        unpack_uv_archive(&archive_for_task, &staged_for_task, zip_archive)
    })
    .await
    .map_err(|error| format!("uv extraction task failed: {error}"))??;

    let mut probe = std::process::Command::new(&staged_uv);
    probe.arg("--version");
    apply_managed_environment(&mut probe, &[]);
    let output =
        crate::process::run_bounded(&mut probe, std::time::Duration::from_secs(15), 256 * 1024)
            .map_err(|error| probe_start_error("managed uv", &error))?;
    if !output.status.success() || !String::from_utf8_lossy(&output.stdout).contains(UV_VERSION) {
        return Err(probe_exit_error(
            "The downloaded uv binary",
            output.status.code(),
        ));
    }
    let binary_sha256 = sha256_regular_file(&staged_uv, MAX_UV_EXTRACTED_BYTES)?;
    // A receipt never outlives the binary it describes.
    match std::fs::remove_file(&receipt_path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("Failed to remove the old uv receipt: {error}")),
    }
    let backup = runtime_dir.join(format!(".{}-backup", exe("uv")));
    if backup.exists() {
        std::fs::remove_file(&backup)
            .map_err(|error| format!("Failed to remove old uv backup: {error}"))?;
    }
    if uv_path.exists() {
        rename_when_free(&uv_path, &backup)
            .await
            .map_err(|error| format!("Failed to stage the previous uv runtime: {error}"))?;
    }
    if let Err(error) = rename_when_free(&staged_uv, &uv_path).await {
        if backup.exists() {
            let _ = rename_when_free(&backup, &uv_path).await;
        }
        return Err(format!("Failed to activate managed uv: {error}"));
    }
    if backup.exists() {
        let _ = std::fs::remove_file(backup);
    }
    // Without a receipt the next install downloads uv again; nothing breaks.
    if let Err(error) = std::fs::write(&receipt_path, uv_receipt(artifact.sha256, &binary_sha256)) {
        log(
            app,
            format!("Could not record the managed uv checksum: {error}"),
        );
    }
    log(app, format!("Installed managed uv {UV_VERSION}"));
    Ok(uv_path)
}

#[cfg(test)]
mod tests;
