//! What each slide deck shows: the graphics and tables it includes, so they
//! can be held against the paper's.

use super::flat;
use super::paper::graphics_folders;
use super::paths::{self, Index};
use super::tex::{self, regex};
use super::{Coverage, Deck, DeckFile, Folder};
use regex::Regex;
use std::sync::OnceLock;

const MAX_DECKS: usize = 10;
const MAX_FILES: usize = 300;

fn graphics() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\\includegraphics\*?")
}

/// Each deck's included files, in the order the deck shows them.
pub(super) fn decks(folder: &Folder<'_>, index: &Index<'_>, slides: &[String]) -> Vec<Deck> {
    let mut decks = Vec::new();
    for root in slides.iter().take(MAX_DECKS) {
        // A deck's own limits are not the paper's; they are not reported.
        let mut scratch = Coverage::default();
        let flat = flat::flatten(folder, index, root, &mut scratch);
        let text = flat.text.as_str();
        let folders = graphics_folders(&flat);
        let mut files: Vec<DeckFile> = Vec::new();
        let mut add = |file: DeckFile| {
            if files.len() < MAX_FILES && !files.iter().any(|known| known.path == file.path) {
                files.push(file);
            }
        };
        for found in graphics().find_iter(text) {
            let mut at = found.end();
            while let Some((_, next)) = tex::bracketed(text, at) {
                at = next;
            }
            let Some((target, _)) = tex::braced(text, at) else {
                continue;
            };
            let (from_path, line) = flat.locate(found.start());
            let from = paths::folder(from_path).to_owned();
            if let Some((path, exists)) = flat.resolve(
                index,
                target,
                &from,
                &folders,
                &["pdf", "png", "jpg", "jpeg", "eps"],
            ) {
                add(DeckFile {
                    path,
                    exists,
                    kind: "graphics".into(),
                    source: from_path.to_owned(),
                    line,
                });
            }
        }
        for include in &flat.includes {
            let (from_path, line) = flat.locate(include.at.saturating_sub(1));
            add(DeckFile {
                path: include.path.clone(),
                exists: include.exists,
                kind: "input".into(),
                source: from_path.to_owned(),
                line,
            });
        }
        decks.push(Deck {
            path: root.clone(),
            files,
        });
    }
    decks
}
