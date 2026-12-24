//! What each slide deck shows: the graphics and tables it includes, so they
//! can be held against the paper's.

use super::flat;
use super::paper::graphics_folders;
use super::paths::{self, Index};
use super::tex::{self, regex};
use super::{Coverage, Deck, DeckFile, Folder};
use regex::Regex;
use std::sync::OnceLock;

const MAX_DECKS: usize = 32;
const MAX_FILES: usize = 300;

/// The command, with the overlays it is shown on, as in `\includegraphics<2>`.
fn graphics() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\\includegraphics\*?(?:\s*<[^<>]*>)?")
}

/// Each deck's included files, in the order the deck shows them.
pub(super) fn decks(
    folder: &Folder<'_>,
    index: &Index<'_>,
    slides: &[String],
    coverage: &mut Coverage,
) -> Vec<Deck> {
    let mut decks = Vec::new();
    if slides.len() > MAX_DECKS {
        coverage.complete = false;
        coverage.notes.push(format!(
            "Read the first {MAX_DECKS} of {} slide decks. Choose a deck to inspect its source.",
            slides.len()
        ));
    }
    for root in slides.iter().take(MAX_DECKS) {
        let mut scratch = Coverage {
            complete: true,
            ..Coverage::default()
        };
        let flat = flat::flatten(folder, index, root, &mut scratch);
        let text = flat.text.as_str();
        let folders = graphics_folders(&flat);
        let mut files: Vec<DeckFile> = Vec::new();
        let mut add = |file: DeckFile| {
            if files.iter().any(|known| known.path == file.path) {
                return;
            }
            if files.len() == MAX_FILES {
                scratch.complete = false;
            } else {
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
        if !scratch.complete {
            coverage.complete = false;
            coverage
                .notes
                .push(format!("Only part of {root} could be mapped."));
            coverage.skipped.extend(scratch.skipped);
            coverage.skipped.truncate(super::MAX_SKIPPED);
        }
        decks.push(Deck {
            path: root.clone(),
            files,
        });
    }
    decks
}
