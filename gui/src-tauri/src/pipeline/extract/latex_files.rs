//! The files a LaTeX document is made of, for a caller that keeps its own copy.
//!
//! This follows a document the way a Review does, so both agree on which
//! sections, figures and bibliographies belong to it, under the same limits.
//! Unlike a Review's private copy, files keep their real places, so the
//! document still builds and reads the same from wherever they are saved.
use super::*;

/// Each file's own path with the bytes read, the document included. Paths may
/// lie beside the document's folder, such as `../tables/main.tex`; the caller
/// decides which ones it may take.
pub(crate) fn latex_files(document: &Path) -> Result<Vec<(PathBuf, Vec<u8>)>, String> {
    let document = document.canonicalize().map_err(|e| e.to_string())?;
    let folder = latex::parent_or_current_dir(&document).to_path_buf();
    let private = tempfile::tempdir().map_err(|e| e.to_string())?;
    latex::stage_selected_source(&document, "document", private.path())?;
    let staged = private.path().join("source");
    let mut files = Vec::new();
    let mut folders = vec![staged.clone()];
    while let Some(current) = folders.pop() {
        for entry in fs::read_dir(&current).map_err(|e| e.to_string())? {
            let path = entry.map_err(|e| e.to_string())?.path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            let relative = path.strip_prefix(&staged).map_err(|e| e.to_string())?;
            if staged::is_record(relative) {
                continue;
            }
            if let Some(original) = latex::staged_original(relative, &folder) {
                files.push((original, fs::read(&path).map_err(|e| e.to_string())?));
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_brings_what_it_reads_from_where_it_is() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let paper = root.join("paper");
        fs::create_dir_all(paper.join("sections")).unwrap();
        fs::create_dir_all(root.join("output")).unwrap();
        fs::write(
            paper.join("main.tex"),
            "\\documentclass{article}\\begin{document}\\input{sections/intro}\\input{../output/table1}\\bibliography{refs}\\end{document}",
        )
        .unwrap();
        fs::write(paper.join("sections/intro.tex"), "Introduction").unwrap();
        fs::write(paper.join("refs.bib"), "@book{a,title={A}}").unwrap();
        fs::write(paper.join("unused.tex"), "Notes").unwrap();
        fs::write(root.join("output/table1.tex"), "0.042").unwrap();
        fs::write(root.join("output/raw.csv"), "1,2").unwrap();
        let files = latex_files(&paper.join("main.tex")).unwrap();
        let names: Vec<_> = files
            .iter()
            .map(|(path, _)| {
                path.strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect();
        assert_eq!(
            names,
            [
                "output/table1.tex",
                "paper/main.tex",
                "paper/refs.bib",
                "paper/sections/intro.tex"
            ]
        );
        assert_eq!(files[0].1, b"0.042");
    }
}
