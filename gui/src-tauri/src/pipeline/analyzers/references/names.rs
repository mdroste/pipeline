//! What the reference check calls its findings. A finding's ID carries a
//! researcher's decision to the next review, so it names the entry or the gap
//! and never its place in a list, which another entry can take in the next
//! draft.

use super::{bounded, label, Reference};
use crate::pipeline::analyzers::fold;
use serde::Serialize;
use sha2::{Digest as _, Sha256};

/// Something a check could not cover. It is saved as its text; the kind names
/// its finding, so that the same gap is the same finding in every review.
#[derive(Debug)]
pub struct Limitation {
    pub(super) kind: &'static str,
    pub(super) title: &'static str,
    pub(super) text: String,
}

impl Limitation {
    pub(super) fn new(kind: &'static str, title: &'static str, text: impl Into<String>) -> Self {
        Self {
            kind,
            title,
            text: text.into(),
        }
    }
}

impl std::ops::Deref for Limitation {
    type Target = str;
    fn deref(&self) -> &str {
        &self.text
    }
}

impl Serialize for Limitation {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text)
    }
}

/// The start of an entry's text, without the number a list gives it.
fn unnumbered(text: &str) -> &str {
    let start = text.find(char::is_alphabetic).unwrap_or(0);
    text[start..].trim_end()
}

/// `label`, with the start of the entry when it has no key. A place in the list
/// alone would read the same for another work in the next draft.
pub(super) fn specific_label(reference: &Reference) -> String {
    const SHOWN: usize = 70;
    if !reference.key.is_empty() || reference.text.trim().is_empty() {
        return label(reference);
    }
    let text = bounded(unnumbered(&reference.text), SHOWN + 1);
    let shown = if text.chars().count() > SHOWN {
        let cut = text.chars().take(SHOWN).collect::<String>();
        let end = cut.rfind(' ').unwrap_or(cut.len());
        format!(
            "{}…",
            cut[..end].trim_end_matches([',', ';', ':', '.', ' '])
        )
    } else {
        text
    };
    format!("{} (“{shown}”)", label(reference))
}

/// Names an entry the same way wherever it stands in the bibliography: by its
/// key, else its DOI, else a hash of its text. The word in front keeps it apart
/// from the plain numbers earlier releases used.
pub(super) fn identity(reference: &Reference) -> String {
    let named = |kind: &str, value: &str| {
        let slug = value
            .split(|character: char| !character.is_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join("-");
        (!slug.is_empty() && slug.len() <= 120).then(|| format!("{kind}-{slug}"))
    };
    named("key", &reference.key)
        .or_else(|| named("doi", reference.doi.as_deref().unwrap_or_default()))
        .unwrap_or_else(|| {
            let text = format!("{}{}", reference.key, folded(unnumbered(&reference.text)));
            let digest = Sha256::digest(text.as_bytes());
            let hash = digest[..8].iter().map(|byte| format!("{byte:02x}"));
            format!("text-{}", hash.collect::<String>())
        })
}

/// An entry's letters and digits, however its text was spaced.
pub(super) fn folded(text: &str) -> String {
    fold::fold(text, fold::Fold::Latex)
        .text
        .chars()
        .filter(|character| character.is_alphanumeric())
        .collect()
}

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
