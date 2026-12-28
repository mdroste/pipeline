//! The LaTeX a plan looks in: one paper of the project's folder and every
//! file it includes. Earlier drafts kept beside it are never searched.

use super::{locate, plan, AcceptedChange, Near, Placed, Plan, Reason, Unplaced};
use crate::workbench::project::map::{tex_papers, tex_sources, Folder, Prepared, SourceFile};
use crate::workbench::project::{files, hash, inventory};
use crate::workbench::store::{WorkbenchError, WorkbenchResult};
use serde::Serialize;
use std::io::Read as _;

const MAX_CHANGES: usize = 2_000;
/// Drafts of the same name to try.
const MAX_DRAFTS: usize = 4;
/// What the editor, which the proposed text goes through, can hold.
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProposedFile {
    pub path: String,
    pub content: String,
    /// The file as read, so a later change to it is noticed.
    pub hash: String,
}

/// What an accepted set of edits would change in a project's paper.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditPlan {
    /// The main file, or None when the project has no LaTeX paper.
    pub root: Option<String>,
    /// Every LaTeX paper in the project, likeliest first.
    pub roots: Vec<String>,
    pub files: Vec<ProposedFile>,
    pub placed: Vec<Placed>,
    pub unplaced: Vec<Unplaced>,
    /// How many changes the paper already has.
    pub done: usize,
}

/// The LaTeX of one paragraph, for the author to write their own from.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParagraphSource {
    /// The main file, or None when the project has no LaTeX paper.
    pub root: Option<String>,
    /// The file the paragraph is in and the line it starts on, so the editor
    /// can open there. None when nothing in the paper is like it.
    pub path: Option<String>,
    pub line: Option<usize>,
    /// Set when that is only the likeliest place, and how it differs.
    pub near: Option<Near>,
    pub text: Option<String>,
    /// Why there is no text, when there is a paper.
    pub reason: Option<Reason>,
}

/// One draft of the paper: its main file, and every file it includes.
struct Draft {
    root: String,
    texts: Vec<(String, String)>,
}

fn stem(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.')
        .map_or(name, |(stem, _)| stem)
        .to_lowercase()
}

/// Every LaTeX paper of the project, likeliest first, and the drafts to look
/// in. `reviewed` is the file the Review read, whose name tells its paper from
/// others; `root` is the researcher's own choice of main file. The folder is
/// read, never written.
fn drafts(
    prepared: &Prepared,
    reviewed: &str,
    root: Option<&str>,
) -> WorkbenchResult<(Vec<String>, Vec<Draft>)> {
    let (folder, ignored, main) = prepared.paper();
    let listing = inventory::listing_at(folder, ignored, true)?;
    let sources: Vec<SourceFile> = listing
        .files
        .iter()
        .map(|file| SourceFile {
            path: file.path.clone(),
            size: file.size,
        })
        .collect();
    let safe = files::SafeRoot::open(folder)?;
    let bytes = |path: &str| -> Option<Vec<u8>> {
        let (file, stat) = safe.open_read(path).ok()??;
        if stat.kind != files::EntryKind::File
            || stat.size > MAX_FILE_BYTES
            || files::ensure_available(&file).is_err()
        {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 <= MAX_FILE_BYTES).then_some(bytes)
    };
    // Text in another encoding can't be written back unchanged, so a file
    // that isn't UTF-8 is left alone.
    let read = |path: &str| String::from_utf8(bytes(path)?).ok();
    let folder = Folder {
        files: &sources,
        read: &read,
    };
    let mut roots = tex_papers(&folder, main);
    // The paper that builds the PDF the Review read.
    let named = stem(reviewed);
    roots.sort_by_key(|path| stem(path) != named);
    let chosen = match root {
        Some(chosen) if roots.iter().any(|path| path == chosen) => vec![chosen.to_string()],
        Some(_) => {
            return Err(WorkbenchError::invalid(
                "That file is no longer in the project. Choose another main file.",
            ))
        }
        None => {
            let same = roots.iter().filter(|path| stem(path) == named).count();
            roots[..same.clamp(1, MAX_DRAFTS).min(roots.len())].to_vec()
        }
    };
    let drafts = chosen
        .into_iter()
        .map(|root| Draft {
            texts: tex_sources(&folder, &root)
                .into_iter()
                .filter_map(|path| read(&path).map(|text| (path, text)))
                .collect(),
            root,
        })
        .collect();
    Ok((roots, drafts))
}

/// Plan `changes` for the project's paper. `tex` says the Review read LaTeX.
pub fn review_edit_plan(
    prepared: &Prepared,
    changes: &[AcceptedChange],
    reviewed: &str,
    root: Option<&str>,
    tex: bool,
) -> WorkbenchResult<EditPlan> {
    if changes.len() > MAX_CHANGES {
        return Err(WorkbenchError::invalid(
            "Accept at most 2,000 changes at a time",
        ));
    }
    let (roots, drafts) = drafts(prepared, reviewed, root)?;
    // Drafts can share the PDF's name. The one it was built from has the most
    // of the text to change, or of what was changed before.
    let had = |plan: &Plan| (plan.placed.len() + plan.done, plan.done);
    let mut best: Option<(Draft, Plan)> = None;
    for draft in drafts {
        let made = plan(&draft.texts, changes, tex);
        if best
            .as_ref()
            .is_none_or(|(_, other)| had(&made) > had(other))
        {
            best = Some((draft, made));
        }
    }
    let Some((Draft { root, texts }, made)) = best else {
        return Ok(EditPlan::default());
    };
    let files = made
        .files
        .into_iter()
        .map(|file| {
            let old = texts.iter().find(|(path, _)| *path == file.path);
            ProposedFile {
                hash: old.map_or_else(String::new, |(_, text)| hash(text.as_bytes())),
                path: file.path,
                content: file.content,
            }
        })
        .collect();
    Ok(EditPlan {
        root: Some(root),
        roots,
        files,
        placed: made.placed,
        unplaced: made.unplaced,
        done: made.done,
    })
}

/// The LaTeX the project's paper has for `passage`, read as a plan reads it, or
/// else the likeliest place to look for it.
pub fn paragraph_source(
    prepared: &Prepared,
    passage: &AcceptedChange,
    reviewed: &str,
    root: Option<&str>,
    tex: bool,
) -> WorkbenchResult<ParagraphSource> {
    let (_, drafts) = drafts(prepared, reviewed, root)?;
    let mut best: Option<(f32, ParagraphSource)> = None;
    for Draft { root, texts } in drafts {
        let root = Some(root);
        // A draft that has the paragraph comes before one that has it nearly,
        // and one that can show it whole before both.
        let (score, made) = match locate(&texts, passage, tex) {
            Ok(found) => {
                let (text, reason) = match found.text {
                    Ok(text) => (Some(text), None),
                    Err(reason) => (None, Some(reason)),
                };
                let score = found.score + if text.is_some() { 1.0 } else { 0.0 };
                let made = ParagraphSource {
                    root,
                    path: Some(found.path),
                    line: Some(found.line),
                    near: found.near,
                    text,
                    reason,
                };
                (score, made)
            }
            Err(reason) => {
                let made = ParagraphSource {
                    root,
                    reason: Some(reason),
                    ..Default::default()
                };
                (-1.0, made)
            }
        };
        if best.as_ref().is_none_or(|(other, _)| score > *other) {
            best = Some((score, made));
        }
    }
    Ok(best.map(|(_, made)| made).unwrap_or_default())
}

#[cfg(test)]
mod tests;
