//! How much text a review reads from a selected LaTeX document or folder, for
//! the estimate shown before it starts. Includes resolve as extraction
//! resolves them; nothing is copied or converted.
use super::latex::{latex_references, resolve_latex_reference, ResolvedLatexReference};
use super::{
    ext_eq, latex, plan_folder_copy, read_latex_capped, select_main_tex, MainTexSearch,
    MAX_FOLDER_COPY_FILES, MAX_LATEX_SIZE,
};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, Instant};

/// Include files one estimate opens. More would not change what it says.
const MAX_FILES: usize = 500;
/// A slow share ends the count early, and the estimate uses what was seen.
const TIME_LIMIT: Duration = Duration::from_secs(5);

/// Bytes of a `.tex` file or folder's text, or None for any other input.
pub(crate) fn source_text_bytes(path: &Path) -> Option<u64> {
    let deadline = Instant::now() + TIME_LIMIT;
    if !path.is_dir() {
        return (ext_eq(path, "tex") && path.is_file()).then(|| latex_bytes(path, deadline));
    }
    if let MainTexSearch::Found(main) = select_main_tex(path) {
        return Some(latex_bytes(&main.main, deadline));
    }
    // A review of a source folder is sent a list of its files, and opens the
    // ones it needs.
    let plan = plan_folder_copy(path, MAX_FOLDER_COPY_FILES, || Instant::now() >= deadline).ok()?;
    let list: u64 = plan
        .files
        .iter()
        .map(|file| file.as_os_str().len() as u64 + 16)
        .sum();
    Some(list.min(plan.bytes))
}

fn latex_bytes(main: &Path, deadline: Instant) -> u64 {
    let Ok(main) = main.canonicalize() else {
        return 0;
    };
    let root = latex::parent_or_current_dir(&main).to_path_buf();
    let mut seen = HashSet::from([main.clone()]);
    let mut waiting = vec![main];
    let mut bytes = 0u64;
    while let Some(file) = waiting.pop() {
        let Ok((content, _)) = read_latex_capped(&file, MAX_LATEX_SIZE) else {
            continue;
        };
        bytes = bytes.saturating_add(content.len() as u64);
        let folder = latex::parent_or_current_dir(&file);
        for reference in latex_references(&content) {
            if !reference.includes_source() || seen.len() >= MAX_FILES || Instant::now() >= deadline
            {
                continue;
            }
            let (Some(ResolvedLatexReference::Internal(found))
            | Some(ResolvedLatexReference::External(found))) =
                resolve_latex_reference(&reference, folder, &root, false)
            else {
                continue;
            };
            if seen.insert(found.clone()) {
                waiting.push(found);
            }
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_paper_counts_the_sections_it_includes() {
        let temp = tempfile::tempdir().unwrap();
        let paper = temp.path().join("paper");
        fs::create_dir_all(paper.join("sections")).unwrap();
        let main =
            "\\documentclass{article}\\begin{document}\\input{sections/intro}\\end{document}";
        let intro = format!("{}\\input{{sections/data}}", "word ".repeat(60_000));
        fs::write(paper.join("main.tex"), main).unwrap();
        fs::write(paper.join("sections/intro.tex"), &intro).unwrap();
        // Includes its parent again, as a file built on its own might.
        let data = "data \\input{sections/intro}";
        fs::write(paper.join("sections/data.tex"), data).unwrap();
        fs::write(paper.join("unused.tex"), "x".repeat(5_000)).unwrap();
        let whole = (main.len() + intro.len() + data.len()) as u64;
        assert_eq!(source_text_bytes(&paper), Some(whole));
        assert_eq!(source_text_bytes(&paper.join("main.tex")), Some(whole));
        assert_eq!(source_text_bytes(&temp.path().join("draft.pdf")), None);
    }

    #[test]
    fn a_source_folder_counts_its_file_list_and_not_its_data() {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("analysis.do"), "x".repeat(9_000)).unwrap();
        fs::write(temp.path().join("panel.csv"), "x".repeat(900_000)).unwrap();
        assert_eq!(source_text_bytes(temp.path()), Some((11 + 16) + (9 + 16)));
    }
}
