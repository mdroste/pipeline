//! The LaTeX a plan looks in: one paper of the project's folder and every
//! file it includes. Earlier drafts kept beside it are never searched.

use super::{locate, plan, AcceptedChange, Placed, Plan, Reason, Unplaced};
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
    /// The file the paragraph is in and the line it starts on, when it was
    /// found, so the editor can open there.
    pub path: Option<String>,
    pub line: Option<usize>,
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

/// The LaTeX the project's paper has for `passage`, read as a plan reads it.
pub fn paragraph_source(
    prepared: &Prepared,
    passage: &AcceptedChange,
    reviewed: &str,
    root: Option<&str>,
    tex: bool,
) -> WorkbenchResult<ParagraphSource> {
    let (_, drafts) = drafts(prepared, reviewed, root)?;
    let mut first = ParagraphSource::default();
    for draft in drafts {
        let found = locate(&draft.texts, passage, tex);
        let (place, text) = match found {
            Ok(found) => (Some((found.path, found.line)), found.text),
            Err(reason) => (None, Err(reason)),
        };
        let (path, line) = place.unzip();
        match text {
            Ok(text) => {
                return Ok(ParagraphSource {
                    root: Some(draft.root),
                    path,
                    line,
                    text: Some(text),
                    reason: None,
                })
            }
            // A paragraph that can't be shown whole can still be opened.
            Err(reason) if first.root.is_none() || (first.path.is_none() && path.is_some()) => {
                first = ParagraphSource {
                    root: Some(draft.root),
                    path,
                    line,
                    text: None,
                    reason: Some(reason),
                };
            }
            Err(_) => {}
        }
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{DocumentEdit, EditChange, EditSet};
    use crate::workbench::project::map::prepare;
    use crate::workbench::project::review_edits::{accepted_changes, Reason};
    use crate::workbench::project::test_support::{copy, fixture, mutation, Fixture};
    use crate::workbench::project::{studio_mutate, ProjectAction, StudioAction, StudioMutation};

    const INTRO: &str = "Small schools teach most pupils in the region \\citep{lee-2020}. In order to see why, we follow them for ten years.\n";

    /// A paper with its introduction in another file, and an old draft of it.
    fn project() -> Fixture {
        let f = fixture();
        let write = |path: &str, text: &str| {
            let path = f.root.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("draft/schools.tex", &paper("\\input{sections/intro}"));
        write("draft/sections/intro.tex", INTRO);
        write("main.tex", &paper(&format!("An earlier draft.\n\n{INTRO}")));
        f
    }

    fn paper(body: &str) -> String {
        format!("\\documentclass{{article}}\n\\begin{{document}}\n{body}\n\\end{{document}}\n")
    }

    fn accept(edit: &str) -> [crate::models::EditChoice; 1] {
        [crate::models::EditChoice {
            edit: edit.into(),
            ..Default::default()
        }]
    }

    fn changes(original: &str, replacement: &str) -> Vec<AcceptedChange> {
        let document = format!("<!-- PAGE 1 -->\n{original} After it.");
        let set = EditSet {
            edits: vec![
                DocumentEdit {
                    id: "opening-1".into(),
                    original: original.into(),
                    replacement: replacement.into(),
                    page: Some(1),
                    ..Default::default()
                },
                DocumentEdit {
                    id: "opening-2".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        accepted_changes(&set, Some(&document), &accept("opening-1"))
    }

    #[test]
    fn the_paper_the_review_read_is_changed_and_an_old_draft_is_not() {
        let f = project();
        let prepared = prepare(&f.store, &f.ws).unwrap();
        let changes = changes(
            "In order to see why, we follow them for ten years.",
            "To see why, we follow them for ten years.",
        );
        assert_eq!(changes[0].after, " After it.");
        let plan = |reviewed: &str, root: Option<&str>| {
            review_edit_plan(&prepared, &changes, reviewed, root, false)
        };
        let made = plan("/elsewhere/Schools.pdf", None).unwrap();
        assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
        assert_eq!(made.roots, ["draft/schools.tex", "main.tex"]);
        assert_eq!(made.files.len(), 1);
        assert_eq!(made.files[0].path, "draft/sections/intro.tex");
        assert_eq!(
            made.files[0].content,
            INTRO.replace("In order to see why", "To see why")
        );
        // The researcher's own choice wins, and must still be there.
        let made = plan("schools.pdf", Some("main.tex")).unwrap();
        assert_eq!(made.files[0].path, "main.tex");
        assert!(plan("schools.pdf", Some("gone.tex")).is_err());
        // Of two drafts with the PDF's name, the one that has the text.
        let other = f.root.join("old");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(
            other.join("schools.tex"),
            "\\documentclass{article}\n\\begin{document}\nNothing alike.\n\\end{document}\n",
        )
        .unwrap();
        let made = plan("schools.pdf", None).unwrap();
        assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
        std::fs::remove_dir_all(&other).unwrap();
        // Planning wrote nothing.
        let intro = f.root.join("draft/sections/intro.tex");
        assert_eq!(std::fs::read_to_string(&intro).unwrap(), INTRO);

        // The app stages the text in a private copy, and accepting it there
        // is what changes the project.
        let file = &plan("schools.pdf", None).unwrap().files[0];
        let edit = copy(&f, &[&file.path]);
        studio_mutate(
            &f.store,
            StudioMutation {
                workspace_id: f.ws.clone(),
                operation_id: "stage-edits".into(),
                action: StudioAction::SaveText {
                    checkpoint_id: Some(edit.id.clone()),
                    path: file.path.clone(),
                    expected_hash: file.hash.clone(),
                    content: file.content.clone(),
                },
            },
        )
        .unwrap();
        let edit = mutation(
            &f,
            ProjectAction::CaptureChanges {
                checkpoint_id: edit.id,
            },
        );
        assert_eq!(std::fs::read_to_string(&intro).unwrap(), INTRO);
        mutation(
            &f,
            ProjectAction::Apply {
                checkpoint_id: edit.id.clone(),
                paths: vec![file.path.clone()],
                expected_revision: edit.revision,
            },
        );
        assert_eq!(std::fs::read_to_string(&intro).unwrap(), file.content);

        // Now it is there, also when a draft that never had it is.
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("schools.tex"), paper(INTRO)).unwrap();
        let made = plan("schools.pdf", None).unwrap();
        assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
        assert!(made.files.is_empty() && made.placed.is_empty() && made.unplaced.is_empty());
    }

    #[test]
    fn a_paragraph_is_read_from_the_paper_the_review_read() {
        let f = project();
        let prepared = prepare(&f.store, &f.ws).unwrap();
        let passage = &changes(
            "Small schools teach most pupils in the region (Lee, 2020). In order to see why, we follow them for ten years.",
            "",
        )[0];
        let source =
            |root: Option<&str>| paragraph_source(&prepared, passage, "schools.pdf", root, false);
        let made = source(None).unwrap();
        assert_eq!(made.root.as_deref(), Some("draft/schools.tex"));
        assert_eq!(made.text.as_deref(), Some(INTRO.trim()));
        // The file it is in and its line there, for the editor to open.
        let place = |made: &ParagraphSource| (made.path.clone(), made.line);
        assert_eq!(
            place(&made),
            (Some("draft/sections/intro.tex".to_string()), Some(1))
        );
        let other = source(Some("main.tex")).unwrap();
        assert_eq!(other.root.as_deref(), Some("main.tex"));
        assert_eq!(place(&other), (Some("main.tex".to_string()), Some(5)));
        assert!(source(Some("gone.tex")).is_err());

        // What the author writes from it goes into the same file.
        let mut change = passage.clone();
        change.whole = true;
        change.source = made.text;
        change.replacement = "We follow small schools \\citep{lee-2020} for a decade.".into();
        let made =
            review_edit_plan(&prepared, &[change.clone()], "schools.pdf", None, false).unwrap();
        assert_eq!(made.files[0].path, "draft/sections/intro.tex");
        assert_eq!(made.files[0].content, format!("{}\n", change.replacement));

        // Without the paragraph there is a reason, and without a paper neither.
        std::fs::write(f.root.join("draft/sections/intro.tex"), "Gone.\n").unwrap();
        let made = source(None).unwrap();
        assert_eq!(place(&made), (None, None));
        assert_eq!((made.text, made.reason), (None, Some(Reason::NotFound)));
        let empty = fixture();
        let prepared = prepare(&empty.store, &empty.ws).unwrap();
        let made = paragraph_source(&prepared, passage, "schools.pdf", None, false).unwrap();
        assert!(made.root.is_none() && made.text.is_none() && made.reason.is_none());
    }

    #[test]
    fn a_project_without_latex_has_nothing_to_change() {
        let f = fixture();
        std::fs::write(f.root.join("notes.md"), INTRO).unwrap();
        let prepared = prepare(&f.store, &f.ws).unwrap();
        let made =
            review_edit_plan(&prepared, &changes("a b c", "d"), "x.pdf", None, false).unwrap();
        assert!(made.root.is_none() && made.roots.is_empty() && made.files.is_empty());
    }

    #[test]
    fn a_file_that_is_not_utf_8_is_left_alone() {
        let f = project();
        let mut latin = b"Caf\xe9s closed. ".to_vec();
        latin.extend_from_slice(INTRO.as_bytes());
        std::fs::write(f.root.join("draft/sections/intro.tex"), latin).unwrap();
        let prepared = prepare(&f.store, &f.ws).unwrap();
        let changes = changes("In order to see why, we follow them for ten years.", "");
        let made = review_edit_plan(&prepared, &changes, "schools.pdf", None, false).unwrap();
        assert!(made.files.is_empty());
        assert_eq!(made.unplaced[0].reason, Reason::NotFound);
    }

    #[test]
    fn every_place_of_an_accepted_edit_comes_with_its_own_surroundings() {
        let document = "One. Same words here. Two. Same words here. Three.";
        let second = document.rfind("Same").unwrap();
        let set = EditSet {
            source_hash: crate::pipeline::editorial::product::source_hash(Some(document)),
            edits: vec![DocumentEdit {
                id: "e".into(),
                original: "One.".into(),
                together: true,
                more: vec![EditChange {
                    original: "Same words here.".into(),
                    span: Some((second, second + 16)),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let made = accepted_changes(&set, Some(document), &accept("e"));
        assert_eq!(made.len(), 2);
        assert_eq!(
            (made[1].place, made[1].copies, made[1].together),
            (1, 2, true)
        );
        assert!(made[1].before.ends_with("here. Two. "));
        assert_eq!(made[1].after, " Three.");
        assert!(accepted_changes(&set, Some(document), &[]).is_empty());
    }
}
