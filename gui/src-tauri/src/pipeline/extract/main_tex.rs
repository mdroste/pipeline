//! Choose the main file of a LaTeX project folder.
//!
//! The project map chooses its paper by other rules, on purpose: see
//! `workbench/project/map/paper.rs`.
//!
//! Preflight, staging, extraction, the document bundle and Workspace handoffs
//! all call [`select_main_tex`], so they agree on which document a folder
//! means. The rules, in order:
//!
//! - A candidate is a top-level `.tex` file whose uncommented text has
//!   `\documentclass`. A captured (staged) project uses the main file staging
//!   recorded, so later reads never choose again.
//! - `standalone` documents (TikZ figures, tables) are never the paper.
//! - A file another candidate includes is part of that document. Slides
//!   (`beamer` and similar), `subfiles` chapters and letters are companions.
//!   Both are set aside whenever another candidate remains.
//! - The rest are ranked by their `\begin{document}` body plus the size of the
//!   source files they include. Candidates at least half the size of the
//!   largest stay plausible. One plausible candidate wins; among several, the
//!   conventional names `main.tex`, `paper.tex` and `manuscript.tex` win in
//!   that order; with none of them the folder is ambiguous and the researcher
//!   must select the main `.tex` file directly. A smaller file whose
//!   conventional name would outrank the winner, such as `main.tex` beside a
//!   longer separate appendix, also makes the folder ambiguous unless it is
//!   under a tenth of the largest, like a leftover template. Names are
//!   compared in sorted order, never in directory-listing order.
use super::{ext_eq, latex, read_latex_capped, staged, MAX_LATEX_SIZE};
use crate::output::MAIN_TEX_FILE_NOTE;
use std::fs;
use std::path::{Path, PathBuf};

/// Classes that hold a figure or table, never the paper.
const FIGURE_CLASSES: &[&str] = &["standalone"];
/// Classes that accompany a paper: a talk, a chapter compiled through
/// `subfiles`, or a letter.
const COMPANION_CLASSES: &[&str] = &["beamer", "powerdot", "prosper", "subfiles", "letter"];
const PREFERRED_NAMES: [&str; 3] = ["main.tex", "paper.tex", "manuscript.tex"];
/// A conventional name under 1/`LEFTOVER_RATIO` of the largest candidate's
/// size is a leftover template, never a reason to ask.
const LEFTOVER_RATIO: u64 = 10;
/// Other documents named in the chosen-file note.
const MAX_LISTED_OTHERS: usize = 8;

/// The chosen main file and the other top-level documents beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MainTex {
    pub(crate) main: PathBuf,
    /// The main file as the researcher knows it, relative to the project.
    pub(crate) name: String,
    /// Other top-level `\documentclass` files, sorted by name.
    pub(crate) others: Vec<String>,
}

impl MainTex {
    /// The console line and extraction quality note that say which file a
    /// LaTeX review read.
    pub(crate) fn note(&self) -> String {
        if self.others.is_empty() {
            return format!("{MAIN_TEX_FILE_NOTE}{}", self.name);
        }
        let mut listed = self
            .others
            .iter()
            .take(MAX_LISTED_OTHERS)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        let unlisted = self.others.len().saturating_sub(MAX_LISTED_OTHERS);
        if unlisted > 0 {
            listed.push_str(&format!(" and {unlisted} more"));
        }
        format!("{MAIN_TEX_FILE_NOTE}{} (also found: {listed})", self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum MainTexSearch {
    /// No top-level file can be the paper.
    Missing,
    Found(MainTex),
    /// Several files could be the paper; their names, sorted.
    Ambiguous(Vec<String>),
}

impl MainTexSearch {
    pub(crate) fn main(self) -> Option<PathBuf> {
        match self {
            Self::Found(choice) => Some(choice.main),
            Self::Missing | Self::Ambiguous(_) => None,
        }
    }

    /// The names of the documents of the folder that could be the paper, the
    /// likeliest first, for a reader that can't ask which one it is.
    pub(crate) fn likeliest(self) -> Vec<String> {
        let mut names = match self {
            Self::Found(choice) => vec![choice.name],
            Self::Missing => Vec::new(),
            Self::Ambiguous(names) => names,
        };
        names.sort_by_key(|name| {
            let usual = PREFERRED_NAMES.iter().position(|usual| usual == name);
            let lower = name.to_lowercase();
            let beside = ["append", "supplement"].iter().any(|w| lower.contains(w));
            (usual.unwrap_or(PREFERRED_NAMES.len()), beside)
        });
        names
    }

    /// The chosen file, nothing, or the researcher-facing ambiguity error.
    pub(crate) fn chosen(self) -> Result<Option<MainTex>, String> {
        match self {
            Self::Found(choice) => Ok(Some(choice)),
            Self::Missing => Ok(None),
            Self::Ambiguous(names) => Err(ambiguity_message(&names)),
        }
    }
}

pub(crate) fn ambiguity_message(names: &[String]) -> String {
    format!(
        "The selected folder has more than one LaTeX document that could be the paper ({}). \
         Select the paper's main .tex file instead of the folder; Pipeline still reads the \
         files it includes.",
        names.join(", ")
    )
}

/// The main file of a folder; `None` when it has none or is ambiguous.
pub(crate) fn find_main_tex(dir: &Path) -> Option<PathBuf> {
    select_main_tex(dir).main()
}

struct Candidate {
    path: PathBuf,
    name: String,
    class: String,
    size: u64,
    includes: Vec<PathBuf>,
}

pub(crate) fn select_main_tex(dir: &Path) -> MainTexSearch {
    if let Some(captured) = staged::main_choice(dir) {
        return match captured {
            Some((main, name, others)) => MainTexSearch::Found(MainTex { main, name, others }),
            None => MainTexSearch::Missing,
        };
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return MainTexSearch::Missing;
    };
    let root = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let mut tex_files: Vec<(String, PathBuf)> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| ext_eq(path, "tex"))
        .filter_map(|path| Some((path.file_name()?.to_str()?.to_string(), path)))
        .collect();
    tex_files.sort();

    let mut candidates = Vec::new();
    for (name, path) in tex_files {
        let Ok((content, _)) = read_latex_capped(&path, MAX_LATEX_SIZE) else {
            continue;
        };
        let visible = crate::latex_text::latex_without_comments(&content);
        if !visible.contains("\\documentclass") {
            continue;
        }
        let includes = latex::resolved_source_includes(&content, &root);
        let included_bytes: u64 = includes
            .iter()
            .filter_map(|file| fs::metadata(file).ok())
            .map(|metadata| metadata.len())
            .sum();
        candidates.push(Candidate {
            path,
            name,
            class: document_class(&visible),
            size: document_body(&visible).len() as u64 + included_bytes,
            includes,
        });
    }
    choose(candidates)
}

fn choose(candidates: Vec<Candidate>) -> MainTexSearch {
    let all_names: Vec<String> = candidates.iter().map(|c| c.name.clone()).collect();
    let mut remaining: Vec<&Candidate> = candidates
        .iter()
        .filter(|c| !FIGURE_CLASSES.contains(&c.class.as_str()))
        .collect();
    let included = |candidate: &Candidate| {
        let canonical = candidate.path.canonicalize().ok();
        candidates.iter().any(|other| {
            !std::ptr::eq(other, candidate)
                && canonical
                    .as_ref()
                    .is_some_and(|path| other.includes.contains(path))
        })
    };
    set_aside(&mut remaining, |c| included(c));
    set_aside(&mut remaining, |c| {
        COMPANION_CLASSES.contains(&c.class.as_str())
    });
    let Some(largest) = remaining.iter().map(|c| c.size).max() else {
        return MainTexSearch::Missing;
    };
    let (plausible, smaller): (Vec<&Candidate>, Vec<&Candidate>) = remaining
        .into_iter()
        .partition(|c| c.size.saturating_mul(2) >= largest);
    let chosen = if let [only] = plausible.as_slice() {
        Some(*only)
    } else {
        PREFERRED_NAMES
            .iter()
            .find_map(|name| plausible.iter().find(|c| c.name == *name).copied())
    };
    // A conventional name that lost on size alone may still be the paper,
    // beside a longer separate document such as an online appendix. Unless it
    // is a leftover template, the researcher chooses.
    let rank = |c: &Candidate| {
        PREFERRED_NAMES
            .iter()
            .position(|name| c.name == *name)
            .unwrap_or(PREFERRED_NAMES.len())
    };
    let chosen_rank = chosen.map_or(PREFERRED_NAMES.len(), rank);
    let passed_over: Vec<&Candidate> = smaller
        .into_iter()
        .filter(|c| rank(c) < chosen_rank && c.size.saturating_mul(LEFTOVER_RATIO) >= largest)
        .collect();
    match chosen {
        Some(main) if passed_over.is_empty() => MainTexSearch::Found(MainTex {
            main: main.path.clone(),
            name: main.name.clone(),
            others: all_names
                .into_iter()
                .filter(|name| name != &main.name)
                .collect(),
        }),
        _ => {
            let mut names: Vec<String> = plausible
                .iter()
                .chain(&passed_over)
                .map(|c| c.name.clone())
                .collect();
            names.sort();
            MainTexSearch::Ambiguous(names)
        }
    }
}

/// Drop the candidates matching `secondary` unless that would drop them all.
fn set_aside(remaining: &mut Vec<&Candidate>, secondary: impl Fn(&Candidate) -> bool) {
    if remaining.iter().any(|c| !secondary(c)) {
        remaining.retain(|c| !secondary(c));
    }
}

fn document_class(visible: &str) -> String {
    crate::regex_cache::regex(r"\\documentclass\s*(?:\[[^\]]*\]\s*)?\{([^}]*)\}")
        .captures(visible)
        .and_then(|captures| captures.get(1))
        .map(|class| class.as_str().trim().to_ascii_lowercase())
        .unwrap_or_default()
}

/// Text between `\begin{document}` and `\end{document}`, trimmed.
fn document_body(visible: &str) -> &str {
    let Some(start) = visible.find("\\begin{document}") else {
        return "";
    };
    let body = &visible[start + "\\begin{document}".len()..];
    body.rfind("\\end{document}")
        .map_or(body, |end| &body[..end])
        .trim()
}

#[cfg(test)]
mod tests {
    use super::super::stage_selected_source;
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        fs::write(dir.join(name), text).unwrap();
    }

    fn article(words: usize) -> String {
        format!(
            "\\documentclass{{article}}\n\\begin{{document}}\n{}\n\\end{{document}}\n",
            "Results. ".repeat(words)
        )
    }

    #[test]
    fn figures_slides_and_short_letters_never_outrank_the_paper() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path();
        write(dir, "paper_final.tex", &article(400));
        write(
            dir,
            "fig1.tex",
            "\\documentclass[tikz]{standalone}\n\\begin{document}\\begin{tikzpicture}\\end{tikzpicture}\\end{document}",
        );
        write(
            dir,
            "slides.tex",
            &format!(
                "\\documentclass{{beamer}}\n\\begin{{document}}{}\\end{{document}}",
                "Slide. ".repeat(2000)
            ),
        );
        write(dir, "reply.tex", &article(40));

        let MainTexSearch::Found(choice) = select_main_tex(dir) else {
            panic!("the paper is the only plausible main file");
        };
        assert_eq!(choice.main, dir.join("paper_final.tex"));
        assert_eq!(
            choice.note(),
            "Main TeX file: paper_final.tex (also found: fig1.tex, reply.tex, slides.tex)"
        );
    }

    #[test]
    fn similar_documents_are_ambiguous_until_one_has_a_conventional_name() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path();
        write(dir, "paper_v1.tex", &article(300));
        write(dir, "paper_v2.tex", &article(320));
        let search = select_main_tex(dir);
        assert_eq!(
            search,
            MainTexSearch::Ambiguous(vec!["paper_v1.tex".into(), "paper_v2.tex".into()])
        );
        let error = search.chosen().unwrap_err();
        assert!(error.contains("paper_v1.tex, paper_v2.tex"), "{error}");
        assert!(
            error.contains("Select the paper's main .tex file"),
            "{error}"
        );
        assert_eq!(find_main_tex(dir), None);

        write(dir, "main.tex", &article(310));
        assert_eq!(find_main_tex(dir), Some(dir.join("main.tex")));
    }

    #[test]
    fn included_bodies_count_and_an_included_document_is_not_the_main_file() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path();
        fs::create_dir(dir.join("sections")).unwrap();
        fs::write(dir.join("sections/body.tex"), "Text. ".repeat(500)).unwrap();
        write(
            dir,
            "ms.tex",
            "\\documentclass{article}\n\\begin{document}\n\\input{sections/body}\n\\input{appendix}\n\\end{document}\n",
        );
        // A long appendix compiled on its own and also included by the paper.
        write(dir, "appendix.tex", &article(600));
        // A tiny leftover template no longer wins by its name.
        write(dir, "main.tex", &article(5));

        assert_eq!(find_main_tex(dir), Some(dir.join("ms.tex")));
    }

    #[test]
    fn a_main_tex_beside_a_much_longer_separate_appendix_is_never_passed_over() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path();
        // A self-contained paper and a separately compiled appendix with many
        // tables, not included by the paper, about 2.5 times its size.
        write(dir, "main.tex", &article(400));
        write(dir, "online_appendix.tex", &article(1000));
        let search = select_main_tex(dir);
        assert_eq!(
            search,
            MainTexSearch::Ambiguous(vec!["main.tex".into(), "online_appendix.tex".into()])
        );
        assert!(search
            .chosen()
            .unwrap_err()
            .contains("main.tex, online_appendix.tex"));
        // Selecting the paper directly reviews it.
        let private = tempfile::tempdir().unwrap();
        let scoped =
            stage_selected_source(&dir.join("main.tex"), "document", private.path()).unwrap();
        assert_eq!(
            select_main_tex(&scoped.source_path.unwrap())
                .chosen()
                .unwrap()
                .unwrap()
                .name,
            "main.tex"
        );

        // A larger paper.tex wins outright over a smaller manuscript.tex,
        // which its own conventional name already outranks.
        let other = tempfile::tempdir().unwrap();
        write(other.path(), "paper.tex", &article(1000));
        write(other.path(), "manuscript.tex", &article(300));
        assert_eq!(
            find_main_tex(other.path()),
            Some(other.path().join("paper.tex"))
        );
        // A smaller main.tex outranks paper.tex, so the folder is ambiguous.
        write(other.path(), "main.tex", &article(300));
        assert_eq!(
            select_main_tex(other.path()),
            MainTexSearch::Ambiguous(vec!["main.tex".into(), "paper.tex".into()])
        );
    }

    #[test]
    fn slides_alone_remain_reviewable_and_figures_alone_are_not_a_paper() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path();
        write(
            dir,
            "fig.tex",
            "\\documentclass{standalone}\n\\begin{document}x\\end{document}",
        );
        assert_eq!(select_main_tex(dir), MainTexSearch::Missing);
        write(
            dir,
            "talk.tex",
            "\\documentclass{beamer}\n\\begin{document}Slides\\end{document}",
        );
        assert_eq!(find_main_tex(dir), Some(dir.join("talk.tex")));
    }

    #[test]
    fn staging_records_the_choice_for_every_later_reader() {
        let project = tempfile::tempdir().unwrap();
        let dir = project.path();
        write(dir, "paper_final.tex", &article(400));
        write(
            dir,
            "fig1.tex",
            "\\documentclass{standalone}\n\\begin{document}x\\end{document}",
        );
        let private = tempfile::tempdir().unwrap();
        let scoped = stage_selected_source(dir, "document", private.path()).unwrap();
        let staged_root = scoped.source_path.unwrap();
        let MainTexSearch::Found(choice) = select_main_tex(&staged_root) else {
            panic!("the staged project keeps its main file");
        };
        assert_eq!(
            choice.note(),
            "Main TeX file: paper_final.tex (also found: fig1.tex)"
        );
        // The note says what was read, so it never marks a review as limited.
        assert!(crate::output::is_informational_extraction_note(
            &choice.note()
        ));
        assert!(!staged_root.join("fig1.tex").exists());

        write(dir, "paper_draft.tex", &article(390));
        let private = tempfile::tempdir().unwrap();
        let error = stage_selected_source(dir, "document", private.path()).unwrap_err();
        assert!(
            error.contains("paper_draft.tex, paper_final.tex"),
            "{error}"
        );
        // Selecting the file directly still works.
        let scoped =
            stage_selected_source(&dir.join("paper_final.tex"), "document", private.path())
                .unwrap();
        let staged_root = scoped.source_path.unwrap();
        assert_eq!(
            select_main_tex(&staged_root)
                .chosen()
                .unwrap()
                .unwrap()
                .note(),
            "Main TeX file: paper_final.tex"
        );
    }
}
