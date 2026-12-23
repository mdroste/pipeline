//! The saved key: one small encrypted file under the device's own Pipeline
//! folder, never the research data folder, which can be synced or backed up.

use crate::settings;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

const FILE: &str = "pangram-v1.enc";
const MAX_KEY: usize = 512;
const MAX_FILE: u64 = 4 * 1024;
const READ_ERROR: &str = "Couldn’t read the saved Pangram key. Remove it and connect again.";
const SAVE_ERROR: &str =
    "Couldn’t save the Pangram key on this computer. Check disk space and permissions.";
const REMOVE_ERROR: &str = "Couldn’t remove the Pangram key. Check permissions and try again.";

/// A pasted key without the spaces around it. It goes in a request header, so
/// it can hold only visible ASCII.
pub(super) fn clean(key: &str) -> Result<String, String> {
    let key = key.trim();
    if key.is_empty() {
        return Err("Enter your Pangram API key.".into());
    }
    if key.len() > MAX_KEY || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err("This doesn’t look like an API key. Copy it from Pangram again.".into());
    }
    Ok(key.to_string())
}

struct Store {
    path: PathBuf,
    secret: [u8; 32],
}

impl Store {
    fn at(folder: &Path, secret: [u8; 32]) -> Self {
        // Bind the ciphertext to this use, so another saved secret copied over
        // this file doesn't decrypt as a Pangram key.
        let mut hash = Sha256::new();
        hash.update(secret);
        hash.update(FILE.as_bytes());
        Self {
            path: folder.join(FILE),
            secret: hash.finalize().into(),
        }
    }

    fn load(&self) -> Result<Option<String>, String> {
        match fs::symlink_metadata(&self.path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Ok(found) if found.is_file() && found.len() <= MAX_FILE => {}
            _ => return Err(READ_ERROR.into()),
        }
        let mut encoded = String::new();
        crate::safety::open_regular_file(&self.path)
            .map_err(|_| READ_ERROR)?
            .take(MAX_FILE + 1)
            .read_to_string(&mut encoded)
            .map_err(|_| READ_ERROR)?;
        // decrypt_string returns text without this prefix unchanged.
        if !encoded.starts_with("enc:") {
            return Err(READ_ERROR.into());
        }
        let key = settings::decrypt_string(&encoded, &self.secret).map_err(|_| READ_ERROR)?;
        clean(&key).map(Some).map_err(|_| READ_ERROR.into())
    }

    fn save(&self, key: &str) -> Result<(), String> {
        let folder = self.path.parent().ok_or(SAVE_ERROR)?;
        fs::create_dir_all(folder).map_err(|_| SAVE_ERROR)?;
        let encoded = settings::encrypt_string(key, &self.secret).map_err(|_| SAVE_ERROR)?;
        settings::atomic_write(&self.path, &encoded).map_err(|_| SAVE_ERROR.into())
    }

    fn remove(&self) -> Result<(), String> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(REMOVE_ERROR.into()),
            _ => Ok(()),
        }
    }
}

fn folder() -> Result<PathBuf, String> {
    Ok(crate::storage::local_root()?.join("providers"))
}

pub(super) fn load() -> Result<Option<String>, String> {
    let folder = folder()?;
    // Looking for a key that was never saved shouldn't create the keyfile.
    if fs::symlink_metadata(folder.join(FILE)).is_err() {
        return Ok(None);
    }
    Store::at(&folder, settings::load_or_create_key()?).load()
}

pub(super) fn save(key: &str) -> Result<(), String> {
    Store::at(&folder()?, settings::load_or_create_key()?).save(key)
}

/// Works even when the key can no longer be decrypted.
pub(super) fn remove() -> Result<(), String> {
    Store::at(&folder()?, [0; 32]).remove()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_saved_encrypted_and_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::at(&folder.path().join("providers"), [7; 32]);
        assert_eq!(store.load().unwrap(), None);
        store.save("pk-secret-value").unwrap();
        let saved = fs::read_to_string(&store.path).unwrap();
        assert!(saved.starts_with("enc:") && !saved.contains("secret"));
        assert_eq!(store.load().unwrap().as_deref(), Some("pk-secret-value"));

        store.save("pk-second").unwrap();
        assert_eq!(store.load().unwrap().as_deref(), Some("pk-second"));
        store.remove().unwrap();
        store.remove().unwrap();
        assert_eq!(store.load().unwrap(), None);
    }

    #[test]
    fn a_file_that_isnt_this_computers_key_is_refused_and_can_be_removed() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::at(folder.path(), [7; 32]);
        store.save("pk-secret-value").unwrap();
        let other = Store::at(folder.path(), [8; 32]);
        assert_eq!(other.load().unwrap_err(), READ_ERROR);

        // Another saved secret, encrypted with the same keyfile.
        let raw = settings::encrypt_string("sk-other-service", &[7; 32]).unwrap();
        fs::write(&store.path, raw).unwrap();
        assert_eq!(store.load().unwrap_err(), READ_ERROR);
        // Plain text is never taken for a key.
        fs::write(&store.path, "pk-plain").unwrap();
        assert_eq!(store.load().unwrap_err(), READ_ERROR);
        other.remove().unwrap();
        assert_eq!(store.load().unwrap(), None);
    }

    #[cfg(unix)]
    #[test]
    fn the_saved_file_is_private_and_a_link_is_refused() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        let store = Store::at(folder.path(), [7; 32]);
        store.save("pk-secret-value").unwrap();
        let mode = fs::metadata(&store.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");

        let moved = folder.path().join("elsewhere");
        fs::rename(&store.path, &moved).unwrap();
        std::os::unix::fs::symlink(&moved, &store.path).unwrap();
        assert_eq!(store.load().unwrap_err(), READ_ERROR);
    }

    #[test]
    fn a_pasted_key_is_trimmed_and_must_fit_a_header() {
        assert_eq!(clean("  pk-1 \n").unwrap(), "pk-1");
        for bad in ["", "   ", "two words", "pk-\u{e9}", "pk\r\nx-other: 1"] {
            assert!(clean(bad).is_err(), "{bad:?}");
        }
        assert!(clean(&"k".repeat(MAX_KEY + 1)).is_err());
    }
}
