//! The key this computer keeps, and what is sealed with it: API keys and sign-ins.

use std::fs;
use std::path::Path;

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Key, Nonce,
};
use base64::{engine::general_purpose::STANDARD, Engine};

const NONCE_SIZE: usize = 12;
pub(crate) const KEY_SIZE: usize = 32;
pub(crate) const ENC_PREFIX: &str = "enc:";

/// Cached encryption key to prevent TOCTOU race conditions.
/// The Mutex ensures only one thread loads/creates the key at a time.
static CACHED_KEY: std::sync::Mutex<Option<[u8; KEY_SIZE]>> = std::sync::Mutex::new(None);

/// Load the encryption key from ~/.pipeline/keyfile, creating it on first use.
/// Uses an in-memory cache to prevent race conditions when multiple async
/// tasks call load() or save() concurrently.
pub(crate) fn load_or_create_key() -> Result<[u8; KEY_SIZE], String> {
    let mut cached = CACHED_KEY
        .lock()
        .map_err(|_| "Encryption key mutex poisoned".to_string())?;
    if let Some(key) = *cached {
        return Ok(key);
    }
    let key = load_or_create_key_inner()?;
    *cached = Some(key);
    Ok(key)
}

fn read_keyfile(path: &Path) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        read_or_repair(path, restore_inherited_permissions)
    }
    #[cfg(not(windows))]
    {
        read_once(path)
    }
}

/// Reads the key file, and once more if it was closed to this account and
/// `repair` could open it. Only the key file itself is repaired: a link or a
/// folder in its place is refused as it is.
#[cfg(any(windows, test))]
fn read_or_repair(
    path: &Path,
    repair: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    let error = match read_once(path) {
        Ok(bytes) => return Ok(bytes),
        Err(error) => error,
    };
    let is_file = fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file());
    let denied = fs::File::open(path)
        .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied);
    if !is_file || !denied {
        return Err(error);
    }
    match repair(path) {
        Ok(()) => read_once(path),
        Err(reason) => Err(format!("{error}. {reason}")),
    }
}

fn read_once(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    let file = crate::safety::open_regular_file(path)?;
    let mut bytes = Vec::with_capacity(KEY_SIZE + 1);
    file.take(KEY_SIZE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("Failed to read keyfile: {error}"))?;
    Ok(bytes)
}

/// Gives the file back the permissions of the folder it is in, which only this
/// account, the system and administrators can read. Earlier versions replaced
/// them with one entry for the user name without its domain, and Windows can
/// take that for another account. The owner may always do this.
#[cfg(windows)]
fn restore_inherited_permissions(path: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let system = std::env::var_os("SystemRoot").ok_or("Windows system folder was not found.")?;
    let output = std::process::Command::new(Path::new(&system).join(r"System32\icacls.exe"))
        .arg(path)
        .arg("/reset")
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|error| format!("Its permissions could not be reset: {error}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "Its permissions could not be reset: {}",
        String::from_utf8_lossy(&output.stderr).trim()
    ))
}

fn load_or_create_key_inner() -> Result<[u8; KEY_SIZE], String> {
    let home = crate::home::dir().ok_or("Cannot determine home directory")?;
    let path = home.join(".pipeline").join("keyfile");

    if path.exists() {
        let bytes = read_keyfile(&path)?;
        if bytes.len() == KEY_SIZE {
            let mut key = [0u8; KEY_SIZE];
            key.copy_from_slice(&bytes);
            return Ok(key);
        }
        // Wrong size — the existing keyfile is corrupt. Overwriting it would
        // permanently lose the ability to decrypt any previously-saved API keys,
        // so preserve it (as keyfile.corrupt-<timestamp>) and fail loudly.
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let backup = path.with_file_name(format!("keyfile.corrupt-{ts}"));
        fs::rename(&path, &backup).map_err(|e| {
            format!(
                "Keyfile at {} has wrong size ({} bytes, expected {}). \
                 Failed to back it up to {}: {e}. \
                 Refusing to overwrite — move or delete it manually to regenerate.",
                path.display(),
                bytes.len(),
                KEY_SIZE,
                backup.display()
            )
        })?;
        return Err(format!(
            "Keyfile at {} had wrong size ({} bytes, expected {}); \
             backed up to {}. A new keyfile will be generated on next save, \
             but previously-saved API keys will no longer decrypt and must be re-entered.",
            path.display(),
            bytes.len(),
            KEY_SIZE,
            backup.display()
        ));
    }

    let mut key = [0u8; KEY_SIZE];
    getrandom::fill(&mut key).map_err(|e| format!("Failed to generate encryption key: {e}"))?;

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create .pipeline dir: {e}"))?;
    }
    // Publish a complete key with no-clobber semantics. Two first-run
    // processes may both generate candidates; exactly one wins the atomic
    // persist and every loser reads that winner instead of caching its own
    // now-orphaned key.
    use std::io::Write as _;
    let parent = path
        .parent()
        .ok_or_else(|| format!("No parent directory for {}", path.display()))?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)
        .map_err(|e| format!("Failed to create keyfile temporary file: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(temp.path(), fs::Permissions::from_mode(0o600))
            .map_err(|e| format!("Failed to restrict keyfile permissions: {e}"))?;
    }
    temp.write_all(&key)
        .map_err(|e| format!("Failed to write keyfile: {e}"))?;
    temp.flush()
        .map_err(|e| format!("Failed to flush keyfile: {e}"))?;
    crate::safety::sync_file(temp.as_file()).map_err(|e| format!("Failed to sync keyfile: {e}"))?;
    // On Windows the file has the permissions of the folder it is created in,
    // and nothing narrows them: an entry for the wrong account would shut the
    // researcher out of every saved key.
    match temp.persist_noclobber(&path) {
        Ok(_) => {}
        Err(error) if error.error.kind() == std::io::ErrorKind::AlreadyExists => {
            let bytes =
                read_keyfile(&path).map_err(|e| format!("Failed to read winning keyfile: {e}"))?;
            if bytes.len() != KEY_SIZE {
                return Err(format!(
                    "Winning keyfile has wrong size ({} bytes, expected {KEY_SIZE})",
                    bytes.len()
                ));
            }
            key.copy_from_slice(&bytes);
        }
        Err(error) => return Err(format!("Failed to publish keyfile: {}", error.error)),
    }

    Ok(key)
}

/// Encrypt a string with AES-256-GCM. Returns "enc:<base64(nonce+ciphertext)>".
/// Empty strings pass through unchanged.
pub(crate) fn encrypt_string(plaintext: &str, key: &[u8; KEY_SIZE]) -> Result<String, String> {
    if plaintext.is_empty() {
        return Ok(String::new());
    }
    let key: Key<Aes256Gcm> = (*key).into();
    let cipher = Aes256Gcm::new(&key);
    let mut nonce_bytes = [0u8; NONCE_SIZE];
    getrandom::fill(&mut nonce_bytes).map_err(|e| format!("RNG failed: {e}"))?;
    let nonce = nonce_bytes.into();

    let ciphertext = cipher
        .encrypt(&nonce, plaintext.as_bytes())
        .map_err(|e| format!("Encryption failed: {e}"))?;

    let mut combined = nonce_bytes.to_vec();
    combined.extend_from_slice(&ciphertext);
    Ok(format!("{}{}", ENC_PREFIX, STANDARD.encode(&combined)))
}

/// Decrypt an "enc:..." string. Plaintext strings (no prefix) pass through
/// unchanged, providing backward compatibility with existing settings files.
pub(crate) fn decrypt_string(stored: &str, key: &[u8; KEY_SIZE]) -> Result<String, String> {
    if stored.is_empty() {
        return Ok(String::new());
    }
    if !stored.starts_with(ENC_PREFIX) {
        // Legacy plaintext value — return as-is (will be encrypted on next save)
        return Ok(stored.to_string());
    }

    let b64 = &stored[ENC_PREFIX.len()..];
    let combined = STANDARD
        .decode(b64)
        .map_err(|e| format!("Base64 decode failed: {e}"))?;
    if combined.len() < NONCE_SIZE + 1 {
        return Err("Encrypted data too short".into());
    }

    let (nonce_bytes, ciphertext) = combined.split_at(NONCE_SIZE);
    let key: Key<Aes256Gcm> = (*key).into();
    let cipher = Aes256Gcm::new(&key);
    let nonce = Nonce::try_from(nonce_bytes)
        .map_err(|_| "Encrypted nonce has an invalid length".to_string())?;

    let plaintext = cipher
        .decrypt(&nonce, ciphertext)
        .map_err(|_| "Decryption failed — keyfile may have been deleted or replaced".to_string())?;

    String::from_utf8(plaintext).map_err(|e| format!("Decrypted text is not valid UTF-8: {e}"))
}

// ── File I/O ───────────────────────────────────────────────────────

/// Write to a uniquely-named temp sibling then rename, so a crash mid-write can't
/// corrupt the file and concurrent writers can't step on each other's temp file.
/// On Unix, tempfile creates the file with 0o600 by default (owner-only), which
/// is what we want since settings may contain encrypted API keys.
/// Not `safety::write_atomic`, because the permissions are set before the rename.
pub(crate) fn atomic_write(path: &Path, content: &str) -> Result<(), String> {
    use std::io::Write as _;
    let dir = path
        .parent()
        .ok_or_else(|| format!("No parent dir for {}", path.display()))?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)
        .map_err(|e| format!("Failed to create temp file in {}: {e}", dir.display()))?;
    tmp.write_all(content.as_bytes())
        .map_err(|e| format!("Failed to write {}: {e}", tmp.path().display()))?;
    tmp.flush()
        .map_err(|e| format!("Failed to flush {}: {e}", tmp.path().display()))?;
    crate::safety::sync_file(tmp.as_file())
        .map_err(|e| format!("Failed to sync {}: {e}", tmp.path().display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // Surface failures: on filesystems that can't honor 0o600, the settings
        // file would otherwise be world-readable silently.
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o600)).map_err(|e| {
            format!(
                "Failed to tighten permissions on {}: {e}",
                tmp.path().display()
            )
        })?;
    }
    crate::safety::persist_file(tmp, path)
        .map_err(|e| format!("Failed to save {}: {}", path.display(), e.error))?;
    #[cfg(unix)]
    if let Ok(directory) = fs::File::open(dir) {
        crate::safety::sync_landed(&directory);
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// How often the repair ran, and what reading the file came to.
    fn read(path: &Path, repair: impl Fn(&Path)) -> (u32, Result<Vec<u8>, String>) {
        let repairs = Cell::new(0);
        let read = read_or_repair(path, |path| {
            repairs.set(repairs.get() + 1);
            repair(path);
            Ok(())
        });
        (repairs.get(), read)
    }

    fn allow(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn a_key_file_closed_to_its_owner_is_repaired_once_and_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("keyfile");
        fs::write(&path, [7; KEY_SIZE]).unwrap();
        assert_eq!(read(&path, |_| {}), (0, Ok(vec![7; KEY_SIZE])));

        allow(&path, 0o000);
        if fs::File::open(&path).is_ok() {
            return; // Root reads anything.
        }
        let (repairs, still_closed) = read(&path, |_| {});
        assert_eq!(repairs, 1);
        assert!(still_closed.unwrap_err().contains("Permission denied"));
        assert_eq!(
            read(&path, |path| allow(path, 0o600)),
            (1, Ok(vec![7; KEY_SIZE]))
        );

        // A repair that failed leaves the first reason in front of its own.
        allow(&path, 0o000);
        let error = read_or_repair(&path, |_| Err("Not the owner.".into())).unwrap_err();
        assert!(error.contains("Permission denied"), "{error}");
        assert!(error.ends_with(". Not the owner."), "{error}");
    }

    #[test]
    fn nothing_but_a_closed_key_file_is_repaired() {
        let folder = tempfile::tempdir().unwrap();
        let target = folder.path().join("target");
        fs::write(&target, [7; KEY_SIZE]).unwrap();
        allow(&target, 0o000);
        let link = folder.path().join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let closed_folder = folder.path().join("folder");
        fs::create_dir(&closed_folder).unwrap();
        allow(&closed_folder, 0o000);
        for path in [link, closed_folder.clone(), folder.path().join("missing")] {
            let (repairs, result) = read(&path, |_| {});
            assert_eq!(repairs, 0, "{}", path.display());
            assert!(result.is_err(), "{}", path.display());
        }
        allow(&closed_folder, 0o700);
    }
}
