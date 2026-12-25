//! SHA-256, written as lowercase hex.
//!
//! These hashes name saved files and identify runs, approvals, and caches, so a
//! new hash must keep matching a saved one. Don't change what a caller feeds
//! in, its order, or its separators.

use sha2::{Digest as _, Sha256};
use std::io::{self, ErrorKind, Read, Write};

/// Takes its input in pieces. The pieces hash as if they were one.
#[derive(Clone)]
pub(crate) struct Hasher(Sha256);

impl Hasher {
    pub(crate) fn new() -> Self {
        Self(Sha256::new())
    }

    pub(crate) fn update(&mut self, bytes: impl AsRef<[u8]>) {
        self.0.update(bytes);
    }

    pub(crate) fn digest(self) -> [u8; 32] {
        self.0.finalize().into()
    }

    pub(crate) fn hex(self) -> String {
        const DIGITS: &[u8; 16] = b"0123456789abcdef";
        self.digest()
            .iter()
            .flat_map(|byte| [byte >> 4, byte & 0xf])
            .map(|digit| char::from(DIGITS[usize::from(digit)]))
            .collect()
    }
}

impl Write for Hasher {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn digest(bytes: impl AsRef<[u8]>) -> [u8; 32] {
    let mut hasher = Hasher::new();
    hasher.update(bytes);
    hasher.digest()
}

pub(crate) fn hex(bytes: impl AsRef<[u8]>) -> String {
    let mut hasher = Hasher::new();
    hasher.update(bytes);
    hasher.hex()
}

/// The first 16 characters, which name papers and the files a review saves.
pub(crate) fn short(bytes: impl AsRef<[u8]>) -> String {
    hex(bytes)[..16].to_string()
}

/// Hashes the rest of `reader`, and counts its bytes. The caller opens the
/// file, and limits how much is read.
pub(crate) fn reader(reader: impl Read) -> io::Result<(String, u64)> {
    copy(reader, io::sink())
}

/// Copies the rest of `reader` to `writer`, and hashes and counts its bytes.
pub(crate) fn copy(mut reader: impl Read, mut writer: impl Write) -> io::Result<(String, u64)> {
    let mut hasher = Hasher::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut count = 0;
    loop {
        let read = match reader.read(&mut buffer) {
            Ok(0) => return Ok((hasher.hex(), count)),
            Ok(read) => read,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        writer.write_all(&buffer[..read])?;
        hasher.update(&buffer[..read]);
        count += read as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

    #[test]
    fn known_hashes_stay_the_same() {
        let empty = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        assert_eq!(hex(b""), empty);
        assert_eq!(hex("abc"), ABC);
        assert_eq!(short("abc"), ABC[..16]);
        assert_eq!(digest("abc")[..4], [0xba, 0x78, 0x16, 0xbf]);
    }

    #[test]
    fn pieces_hash_as_one() {
        let mut hasher = Hasher::new();
        hasher.update("a");
        hasher.update([]);
        hasher.write_all(b"bc").unwrap();
        assert_eq!(hasher.hex(), ABC);
    }

    #[test]
    fn a_reader_is_hashed_and_copied_to_its_end() {
        let bytes: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut copied = Vec::new();
        let expected = (hex(&bytes), 200_000);
        assert_eq!(copy(&bytes[..], &mut copied).unwrap(), expected);
        assert_eq!(copied, bytes);
        assert_eq!(reader(&bytes[..]).unwrap(), expected);
    }
}
