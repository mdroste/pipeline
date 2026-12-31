//! Sorts a model's files into the versions a person can choose from. One
//! version may be several files, and may need a separate file to see images.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

/// One file, as its publisher describes it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Piece {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    /// How the numbers are stored, such as `Q4_K_M`. A technical detail, but
    /// the only name the publisher gives. Each version of a model has its own:
    /// where several would share one, it is the file's name instead.
    pub label: String,
    /// Everything to download, with the file that sees images last.
    pub pieces: Vec<Piece>,
    pub bytes: u64,
    pub images: bool,
    /// How much of the original precision is kept, for ordering.
    pub quality: Quality,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Quality {
    /// Noticeably worse answers, for a computer with little memory.
    Low,
    /// The usual choice: small, and close to the original.
    Good,
    /// Nearer the original, and larger.
    High,
    Full,
}

impl Version {
    pub fn file(&self) -> String {
        file(&self.pieces)
    }
}

/// The model's file by its place in the repository, without its ending or its
/// part number. It tells versions apart where the label can't, and stays the
/// same when the label changes because another version came or went.
pub fn file(pieces: &[Piece]) -> String {
    pieces
        .first()
        .map_or_else(String::new, |piece| whole(&piece.name).0)
}

pub struct Versions {
    pub list: Vec<Version>,
}

impl Versions {
    pub fn of(model: &Value) -> Self {
        let mut eyes: Vec<Piece> = Vec::new();
        let mut groups: BTreeMap<String, Vec<Piece>> = BTreeMap::new();
        let mut parts: BTreeMap<String, u64> = BTreeMap::new();
        for file in model["siblings"].as_array().into_iter().flatten() {
            let Some(piece) = piece(file) else { continue };
            let base = piece
                .name
                .rsplit('/')
                .next()
                .unwrap_or(&piece.name)
                .to_ascii_lowercase();
            if base.contains("mmproj") {
                eyes.push(piece);
            } else if !helper(&base) {
                let (name, all) = whole(&piece.name);
                parts.insert(name.clone(), all);
                groups.entry(name).or_default().push(piece);
            }
        }
        // Small and precise enough: the half-precision copy where there is one.
        eyes.sort_by_key(|piece| {
            let name = piece.name.to_ascii_lowercase();
            let half = name.contains("f16") && !name.contains("bf16");
            (!half, !name.contains("bf16"), piece.bytes)
        });
        let eyes = eyes.into_iter().next();
        let mut list: Vec<Version> = groups
            .into_iter()
            .filter(|(name, pieces)| pieces.len() as u64 == parts[name])
            .map(|(name, mut pieces)| {
                pieces.sort_by(|a, b| a.name.cmp(&b.name));
                pieces.extend(eyes.clone());
                Version {
                    quality: kind(&name).map_or(Quality::Good, |kind| quality(&kind)),
                    label: label(&name),
                    bytes: pieces.iter().map(|piece| piece.bytes).sum(),
                    images: eyes.is_some(),
                    pieces,
                }
            })
            .collect();
        // A person sees a label and asks for a version by it. All of the ones
        // that share it change, so that none takes a name an earlier download
        // of another file was recorded under.
        let mut shared: BTreeMap<String, usize> = BTreeMap::new();
        for version in &list {
            *shared.entry(version.label.clone()).or_default() += 1;
        }
        for version in list.iter_mut().filter(|one| shared[&one.label] > 1) {
            version.label = version.file();
        }
        list.sort_by(|a, b| a.bytes.cmp(&b.bytes).then(a.label.cmp(&b.label)));
        Self { list }
    }
}

fn piece(file: &Value) -> Option<Piece> {
    let name = file["rfilename"].as_str()?;
    let safe = !name.starts_with('/')
        && name
            .split('/')
            .all(|step| !step.is_empty() && step != "." && step != "..")
        && !name.contains(['\\', ':', '\0']);
    let sha256 = file["lfs"]["sha256"].as_str()?;
    (safe
        && name.to_ascii_lowercase().ends_with(".gguf")
        && sha256.len() == 64
        && sha256.bytes().all(|byte| byte.is_ascii_hexdigit()))
    .then(|| Piece {
        name: name.to_owned(),
        bytes: file["size"].as_u64().unwrap_or(0),
        sha256: sha256.to_ascii_lowercase(),
    })
    .filter(|piece| piece.bytes > 0)
}

/// Files that help another model along, or weigh its training data.
fn helper(name: &str) -> bool {
    ["dflash", "eagle", "draft", "imatrix", "mtp-"]
        .iter()
        .any(|word| name.starts_with(word))
        || name.contains("imatrix")
        || name.contains("-draft")
}

/// A split file's shared name, and how many parts it has.
fn whole(name: &str) -> (String, u64) {
    let end = name.len().saturating_sub(".gguf".len());
    let stem = name.get(..end).unwrap_or(name);
    match super::super::discover::part(stem) {
        Some((shared, _, all)) => (shared.to_owned(), all),
        None => (stem.to_owned(), 1),
    }
}

static KIND: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(
        r"(?i)(?:^|[-._/])((?:UD-)?(?:I?Q\d(?:_[A-Z0-9]+)*|BF16|F16|F32|MXFP4))(?:$|[-._/])",
    )
    .expect("a valid pattern")
});

/// How the numbers really are stored: the last such word in the name. In
/// `X-bf16-q8_0` the first says only what the file was made from.
fn kind(name: &str) -> Option<String> {
    let last_in = |text: &str| {
        let mut found = None;
        let mut from = 0;
        // Each search starts at the mark that ended the last word, because that
        // mark also begins the next.
        while let Some(word) = KIND
            .captures_at(text, from)
            .and_then(|captures| captures.get(1))
        {
            from = word.end();
            found = Some(word.as_str().to_ascii_uppercase());
        }
        found
    };
    last_in(name.rsplit('/').next().unwrap_or(name)).or_else(|| last_in(name))
}

/// The part of a file's name that says how its numbers are stored. Downloads
/// are recorded under it, so it keeps reading a name as it always has, even
/// where [`kind`] knows better.
fn label(name: &str) -> String {
    let last = name.rsplit('/').next().unwrap_or(name);
    let found = KIND
        .captures_iter(last)
        .last()
        .or_else(|| KIND.captures_iter(name).last());
    found.map_or_else(|| last.to_owned(), |found| found[1].to_ascii_uppercase())
}

fn quality(kind: &str) -> Quality {
    let kind = kind.trim_start_matches("UD-").trim_start_matches('I');
    match kind.as_bytes() {
        [b'Q', b'1'..=b'3', ..] => Quality::Low,
        [b'Q', b'4'..=b'5', ..] | [b'M', b'X', ..] => Quality::Good,
        [b'Q', b'6'..=b'9', ..] => Quality::High,
        [b'B' | b'F', ..] => Quality::Full,
        _ => Quality::Good,
    }
}

/// The version to suggest: the best that is still small, if it fits, and
/// otherwise the largest that does. `fits` says whether a size has room on
/// this computer at all, not only at this moment.
pub fn suggested(list: &[Version], fits: impl Fn(u64) -> bool) -> Option<usize> {
    let usable = |quality: Quality| {
        let versions = list.iter().enumerate();
        versions
            .filter(|(_, version)| version.quality == quality && fits(version.bytes))
            .max_by_key(|(_, version)| {
                // Among the good ones, the usual kind over a larger one.
                let usual = kind(&version.label).is_some_and(|kind| kind.contains("Q4_K_M"));
                (usual, version.bytes)
            })
            .map(|(at, _)| at)
    };
    usable(Quality::Good)
        .or_else(|| usable(Quality::High))
        .or_else(|| usable(Quality::Low))
        .or_else(|| usable(Quality::Full))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model(files: &[(&str, u64)]) -> Value {
        let files: Vec<Value> = files
            .iter()
            .map(|(name, size)| json!({"rfilename":name,"size":size,"lfs":{"sha256":"ab".repeat(32),"size":size}}))
            .collect();
        json!({ "siblings": files })
    }

    #[test]
    fn files_become_versions_with_their_parts_and_eyes() {
        let list = Versions::of(&model(&[
            ("README.md", 10),
            ("Muse-Q4_K_M.gguf", 400),
            ("Muse-UD-Q2_K_XL.gguf", 200),
            ("BF16/Muse-BF16-00001-of-00002.gguf", 900),
            ("BF16/Muse-BF16-00002-of-00002.gguf", 800),
            ("Muse-Q8_0-00001-of-00002.gguf", 500),
            ("mmproj-F16.gguf", 50),
            ("mmproj-BF16.gguf", 40),
            ("mmproj-F32.gguf", 90),
            ("dflash-Muse-Q4_K_M.gguf", 30),
            ("../../outside.gguf", 1),
        ]))
        .list;
        let seen: Vec<_> = list
            .iter()
            .map(|version| (version.label.as_str(), version.bytes, version.pieces.len()))
            .collect();
        assert_eq!(
            seen,
            [
                ("UD-Q2_K_XL", 250, 2),
                ("Q4_K_M", 450, 2),
                ("BF16", 1_750, 3)
            ]
        );
        assert!(list[1].images);
        assert_eq!(list[1].pieces[1].name, "mmproj-F16.gguf");
        assert_eq!(list[0].quality, Quality::Low);
    }

    #[test]
    fn the_suggestion_is_the_best_small_version_that_fits() {
        let list = Versions::of(&model(&[
            ("m-Q3_K_S.gguf", 30),
            ("m-Q4_K_M.gguf", 44),
            ("m-Q5_K_M.gguf", 52),
            ("m-Q8_0.gguf", 80),
        ]))
        .list;
        let label =
            |room: u64| suggested(&list, |bytes| bytes <= room).map(|at| list[at].label.as_str());
        assert_eq!(label(100), Some("Q4_K_M"));
        assert_eq!(label(40), Some("Q3_K_S"));
        assert_eq!(label(10), None);
    }

    #[test]
    fn versions_that_would_share_a_label_are_named_by_their_files() {
        let list = Versions::of(&model(&[
            ("X-bf16.gguf", 160),
            ("X-bf16-q8_0.gguf", 80),
            ("X-bf16-q4_k_m.gguf", 40),
            ("a/m-f16-00001-of-00002.gguf", 60),
            ("a/m-f16-00002-of-00002.gguf", 60),
            ("b/m-f16.gguf", 90),
            ("X-Q6_K.gguf", 70),
        ]))
        .list;
        let seen: Vec<_> = list
            .iter()
            .map(|version| (version.label.as_str(), version.quality))
            .collect();
        assert_eq!(
            seen,
            [
                ("X-bf16-q4_k_m", Quality::Good),
                ("Q6_K", Quality::High),
                ("X-bf16-q8_0", Quality::High),
                ("b/m-f16", Quality::Full),
                ("a/m-f16", Quality::Full),
                ("X-bf16", Quality::Full),
            ]
        );
        assert_eq!(suggested(&list, |_| true), Some(0));
        // Alone, a file keeps the label it was always recorded under.
        let one = Versions::of(&model(&[("X-bf16-q8_0.gguf", 80)])).list;
        assert_eq!(
            (one[0].label.as_str(), one[0].quality),
            ("BF16", Quality::High)
        );
    }

    #[test]
    fn labels_come_from_the_name() {
        for (name, expected) in [
            ("Qwen3-0.6B-Q8_0", "Q8_0"),
            ("gpt-oss-20b-mxfp4", "MXFP4"),
            ("Qwen3.8-27B.IQ4_XS", "IQ4_XS"),
            ("Q4_K_M/model", "Q4_K_M"),
            ("plain", "plain"),
        ] {
            assert_eq!(label(name), expected);
        }
    }
}
