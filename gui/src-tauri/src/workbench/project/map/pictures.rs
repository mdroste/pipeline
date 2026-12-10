//! Which file in the folder a picture in a Word paper shows.
//!
//! A stored picture is matched by its bytes: a file with exactly the same
//! bytes is the same picture, and needs no name to be found. When no file
//! has them, the name Word kept for the picture may give the file it came
//! from. If the two have one format and one size in pixels, the paper holds
//! an earlier copy of that file; otherwise Word stored it in another form and
//! the two cannot be compared. A linked picture names its file.

use super::docx::Archive;
use super::paths::{self, Index};
use super::{Bytes, SourceFile};
use std::collections::HashMap;

/// Files a picture can be a copy of.
const GRAPHICS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "tif", "tiff", "bmp", "emf", "wmf", "svg", "pdf", "eps",
];
/// Files read to compare with stored pictures, for one picture and in all.
const MAX_READS: usize = 20;
const MAX_ALL_READS: usize = 400;

/// A file a picture shows, and how it was matched: `same`, `older` or
/// `named`, as `ExhibitFile::copy` says; `None` for a linked file.
pub(super) struct Shown {
    pub path: String,
    pub exists: bool,
    pub copy: Option<&'static str>,
}

pub(super) struct Matcher<'a> {
    bytes: Bytes<'a>,
    index: &'a Index<'a>,
    /// Graphic files by size, so only a file of a picture's size is read.
    by_size: HashMap<u64, Vec<&'a str>>,
    /// The paper's folder, where a relative link starts.
    from: String,
    reads: usize,
}

/// What a file's first bytes say it is.
fn format(bytes: &[u8]) -> Option<&'static str> {
    Some(match bytes {
        [0x89, b'P', b'N', b'G', ..] => "png",
        [0xFF, 0xD8, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', ..] => "gif",
        [b'B', b'M', ..] => "bmp",
        [b'I', b'I', 42, 0, ..] | [b'M', b'M', 0, 42, ..] => "tiff",
        [b'%', b'P', b'D', b'F', ..] => "pdf",
        [0xD7, 0xCD, 0xC6, 0x9A, ..] => "wmf",
        _ if bytes.get(40..44) == Some(&b" EMF"[..]) => "emf",
        _ => return None,
    })
}

/// A picture's width and height in pixels, for the formats that say so in
/// their first bytes.
pub(super) fn pixels(bytes: &[u8]) -> Option<(u32, u32)> {
    let be16 = |at: usize| Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as u32);
    let le16 = |at: usize| Some(u16::from_le_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as u32);
    let be32 = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let le32 = |at: usize| Some(i32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    match format(bytes)? {
        "png" => Some((be32(16)?, be32(20)?)),
        "gif" => Some((le16(6)?, le16(8)?)),
        "bmp" => Some((le32(18)?.unsigned_abs(), le32(22)?.unsigned_abs())),
        "jpeg" => {
            // The frame header holds the size; markers before it are skipped.
            let mut at = 2;
            while at + 9 < bytes.len() {
                if bytes[at] != 0xFF {
                    return None;
                }
                let marker = bytes[at + 1];
                if (0xC0..=0xCF).contains(&marker) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
                    return Some((be16(at + 7)?, be16(at + 5)?));
                }
                at += 2 + be16(at + 2)? as usize;
            }
            None
        }
        _ => None,
    }
}

impl<'a> Matcher<'a> {
    pub(super) fn new(
        files: &'a [SourceFile],
        bytes: Bytes<'a>,
        index: &'a Index<'a>,
        root: &str,
    ) -> Self {
        let mut by_size: HashMap<u64, Vec<&'a str>> = HashMap::new();
        for file in files {
            if GRAPHICS.contains(&paths::extension(&file.path).as_str()) {
                by_size.entry(file.size).or_default().push(&file.path);
            }
        }
        Self {
            bytes,
            index,
            by_size,
            from: paths::folder(root).to_owned(),
            reads: 0,
        }
    }

    fn read(&mut self, path: &str) -> Option<Vec<u8>> {
        if self.reads >= MAX_ALL_READS {
            return None;
        }
        self.reads += 1;
        (self.bytes)(path)
    }

    /// The one graphic file a stored name gives, such as `fig1.png` or a
    /// whole path from another computer. A name several files share gives
    /// none: a wrong link is worse than a missing one.
    fn named(&self, name: &str) -> Option<&'a str> {
        let name = name.trim().rsplit(['/', '\\']).next()?.trim();
        if name.is_empty() {
            return None;
        }
        if GRAPHICS.contains(&paths::extension(name).as_str()) {
            return match self.index.named(name) {
                [only] => Some(*only),
                _ => None,
            };
        }
        let mut found = GRAPHICS.iter().flat_map(|extension| {
            self.index
                .named(&format!("{name}.{extension}"))
                .iter()
                .copied()
        });
        match (found.next(), found.next()) {
            (Some(only), None) => Some(only),
            _ => None,
        }
    }

    /// The files a stored picture shows. `parts` are the archive's names for
    /// its stored copies; `names` are the names Word kept for it.
    pub(super) fn stored(
        &mut self,
        archive: &mut Archive<'_>,
        parts: &[String],
        names: &[String],
    ) -> Vec<Shown> {
        let mut same: Vec<Shown> = Vec::new();
        let mut first: Option<Vec<u8>> = None;
        for part in parts {
            let Some(size) = archive.size(part) else {
                continue;
            };
            let candidates: Vec<&str> = self.by_size.get(&size).cloned().unwrap_or_default();
            if candidates.is_empty() {
                continue;
            }
            let Some(stored) = archive.part(part) else {
                continue;
            };
            for path in candidates.into_iter().take(MAX_READS) {
                if self.read(path).is_some_and(|bytes| bytes == stored)
                    && !same.iter().any(|known| known.path == path)
                {
                    same.push(Shown {
                        path: path.to_owned(),
                        exists: true,
                        copy: Some("same"),
                    });
                }
            }
            first.get_or_insert(stored);
        }
        if !same.is_empty() {
            return same;
        }
        let Some(path) = names.iter().find_map(|name| self.named(name)) else {
            return Vec::new();
        };
        let stored = first.or_else(|| parts.first().and_then(|part| archive.part(part)));
        let file = self.read(path);
        let comparable = match (&stored, &file) {
            (Some(stored), Some(file)) => {
                format(stored).is_some()
                    && format(stored) == format(file)
                    && pixels(stored).is_some()
                    && pixels(stored) == pixels(file)
            }
            _ => false,
        };
        vec![Shown {
            path: path.to_owned(),
            exists: true,
            copy: Some(if comparable { "older" } else { "named" }),
        }]
    }

    /// The file a linked picture, or a field, names: by its path from the
    /// paper's folder, else by the longest end of it that is one file here,
    /// such as `output/fig1.png` of a path on another computer.
    pub(super) fn linked(&self, target: &str) -> Shown {
        let written = target.trim().trim_matches('"');
        let written = written
            .strip_prefix("file:///")
            .or_else(|| written.strip_prefix("file://"))
            .unwrap_or(written)
            .replace("%20", " ")
            .replace('\\', "/");
        let found = |path: &str| Shown {
            path: path.to_owned(),
            exists: true,
            copy: None,
        };
        if let Some(path) =
            paths::join(&self.from, &written).and_then(|path| self.index.exact(&path))
        {
            return found(path);
        }
        let parts: Vec<&str> = written
            .split('/')
            .filter(|part| !part.is_empty() && *part != "..")
            .collect();
        for keep in (1..=parts.len()).rev() {
            let tail = parts[parts.len() - keep..].join("/");
            let candidates = if keep == 1 {
                self.index.named(&tail).to_vec()
            } else {
                self.index.ending(&tail)
            };
            if let [only] = candidates.as_slice() {
                return found(only);
            }
            if !candidates.is_empty() {
                break;
            }
        }
        let name = parts.last().copied().unwrap_or(written.as_str());
        Shown {
            path: paths::join(&self.from, name).unwrap_or_else(|| name.to_owned()),
            exists: false,
            copy: None,
        }
    }
}
