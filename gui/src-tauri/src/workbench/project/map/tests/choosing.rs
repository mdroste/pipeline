//! Which document is the paper when the folder holds several formats.

use super::word::{binary, docx, paragraph, read_binary, run, NAMESPACES};
use super::*;

const TEX: &str = r"\documentclass{article}
\begin{document}
\section{Introduction}
Text.
\end{document}
";

const QUARTO: &str =
    "---\ntitle: A paper\nabstract: What we find.\n---\n\n# Introduction\n\nText.\n";

const NOTEBOOK: &str = "---\ntitle: Exploring the data\n---\n\n# A look\n\nText.\n";

/// A Word document with one heading.
fn word(heading: &str) -> Vec<u8> {
    let body = format!(
        r#"<w:document {NAMESPACES}><w:body>{}</w:body></w:document>"#,
        paragraph("Heading1", &run(heading))
    );
    docx(&[("word/document.xml", body.as_bytes())])
}

fn root(folder: Vec<(&str, Vec<u8>)>, context: &Context) -> (String, Vec<String>) {
    let (map, _) = read_binary(&binary(folder), context);
    let paper = map.paper.expect("a paper");
    (paper.root, paper.others)
}

#[test]
fn tex_comes_before_quarto_and_quarto_before_word() {
    let folder = || {
        vec![
            ("tex/main.tex", TEX.as_bytes().to_vec()),
            ("quarto/paper.qmd", QUARTO.as_bytes().to_vec()),
            ("word/draft.docx", word("Introduction")),
        ]
    };
    let (chosen, others) = root(folder(), &Context::default());
    assert_eq!(chosen, "tex/main.tex");
    assert_eq!(others, ["quarto/paper.qmd", "word/draft.docx"]);

    let without_tex: Vec<_> = folder().into_iter().skip(1).collect();
    let (chosen, others) = root(without_tex, &Context::default());
    assert_eq!(chosen, "quarto/paper.qmd");
    assert_eq!(others, ["word/draft.docx"]);
}

#[test]
fn a_named_main_file_of_any_format_wins() {
    let folder = vec![
        ("tex/main.tex", TEX.as_bytes().to_vec()),
        ("quarto/paper.qmd", QUARTO.as_bytes().to_vec()),
        ("word/draft.docx", word("Introduction")),
    ];
    let context = Context {
        root: Some("word/draft.docx".into()),
        ..Context::default()
    };
    let (map, _) = read_binary(&binary(folder), &context);
    let paper = map.paper.expect("a paper");
    assert_eq!(paper.root, "word/draft.docx");
    assert_eq!(paper.format, "word");
    assert_eq!(paper.others, ["tex/main.tex", "quarto/paper.qmd"]);
    assert_eq!(map.sections[0].title, "Introduction");
}

#[test]
fn a_word_paper_is_chosen_by_name_then_by_its_last_change() {
    let folder = || {
        vec![
            ("notes.docx", word("Notes")),
            ("response_to_referees.docx", word("Response")),
            ("old/manuscript_v3.docx", word("Introduction")),
            ("~$manuscript_v3.docx", b"locked".to_vec()),
        ]
    };
    let context = times(&[
        ("notes.docx", 30),
        ("response_to_referees.docx", 40),
        ("old/manuscript_v3.docx", 10),
    ]);
    let (chosen, others) = root(folder(), &context);
    assert_eq!(chosen, "old/manuscript_v3.docx");
    // Names that say a document is not the paper come last, newest first.
    assert_eq!(others, ["response_to_referees.docx", "notes.docx"]);

    // With no name to go by, the one changed last.
    let folder = vec![("first.docx", word("One")), ("second.docx", word("Two"))];
    let context = times(&[("first.docx", 50), ("second.docx", 20)]);
    let (chosen, _) = root(folder, &context);
    assert_eq!(chosen, "first.docx");
}

#[test]
fn a_document_a_render_wrote_is_not_another_paper() {
    let folder = vec![
        ("paper.qmd", QUARTO.as_bytes().to_vec()),
        ("paper.docx", word("Introduction")),
        ("_book/chapter.docx", word("Introduction")),
    ];
    let (map, _) = read_binary(&binary(folder), &Context::default());
    let paper = map.paper.expect("a paper");
    assert_eq!(paper.root, "paper.qmd");
    assert!(paper.others.is_empty(), "{:?}", paper.others);
    assert_eq!(paper.rendered.as_deref(), Some("paper.docx"));
}

#[test]
fn a_word_paper_comes_before_a_notebook() {
    let folder = vec![
        ("explore.qmd", NOTEBOOK.as_bytes().to_vec()),
        ("draft.docx", word("Introduction")),
    ];
    let (chosen, others) = root(folder, &Context::default());
    assert_eq!(chosen, "draft.docx");
    assert_eq!(others, ["explore.qmd"]);

    // Without a byte reader, the notebook is all there is to read.
    let map = map_of(&[("explore.qmd", NOTEBOOK)]);
    assert_eq!(map.paper.expect("a paper").root, "explore.qmd");
}

/// The main file chosen among TeX documents, each given with its text.
fn tex_root(files: &[(&str, &str)]) -> String {
    map_of(files).paper.expect("a paper").root
}

fn article(text: &str) -> String {
    format!("\\documentclass{{article}}\\begin{{document}}{text}\\end{{document}}")
}

#[test]
fn a_main_file_of_included_sections_comes_before_a_longer_response() {
    let main = article(r"\input{sections/intro}\input{sections/results}");
    let long = article(&"We thank the referee. ".repeat(400));
    let section = "The results. ".repeat(100);
    let sections = [
        ("sections/intro.tex", section.as_str()),
        ("sections/results.tex", section.as_str()),
    ];
    // Its name says what it is, and so can its class.
    let letter = long.replace("{article}", "{letter}");
    for (path, text) in [("response_to_referees.tex", &long), ("editor.tex", &letter)] {
        let mut files = vec![("minwage.tex", main.as_str()), (path, text.as_str())];
        files.extend(sections);
        assert_eq!(tex_root(&files), "minwage.tex", "{path}");
    }
    // What a file includes counts as its own.
    let note = article(&"A note. ".repeat(150));
    let mut files = vec![("minwage.tex", main.as_str()), ("a.tex", note.as_str())];
    files.extend(sections);
    assert_eq!(tex_root(&files), "minwage.tex");
}

#[test]
fn an_earlier_draft_in_a_folder_below_is_not_the_paper() {
    let paper = article(&"The paper. ".repeat(100));
    let draft = article(&"The draft. ".repeat(100));
    let short = article("A short proposal.");
    for (files, root) in [
        (["jmp.tex", "archive/2019/main.tex"], "jmp.tex"),
        (["jmp.tex", "2019/main.tex"], "jmp.tex"),
        (["old/main.tex", "2020/paper/jmp.tex"], "2020/paper/jmp.tex"),
    ] {
        let files = [(files[0], paper.as_str()), (files[1], draft.as_str())];
        assert_eq!(tex_root(&files), root);
    }
    // A short document at the top is not the paper either.
    let files = [
        ("proposal.tex", short.as_str()),
        ("paper/main.tex", paper.as_str()),
    ];
    assert_eq!(tex_root(&files), "paper/main.tex");
    // A usual name beside a longer appendix is.
    let long = article(&"The appendix. ".repeat(300));
    let files = [("main.tex", paper.as_str()), ("online.tex", long.as_str())];
    assert_eq!(tex_root(&files), "main.tex");
}

#[test]
fn an_appendix_and_a_set_aside_copy_are_not_the_paper() {
    let paper = article(&"The paper. ".repeat(100));
    let longer = article(&"The appendix. ".repeat(180));
    for other in [
        "online_appendix.tex",
        "minwage_appendix.tex",
        "minwage copy.tex",
        "minwage_old.tex",
        "response_letter.tex",
    ] {
        let slides = paper.replace("{article}", "{beamer}");
        let files = [
            ("minwage.tex", paper.as_str()),
            (other, longer.as_str()),
            ("talk.tex", slides.as_str()),
        ];
        assert_eq!(tex_root(&files), "minwage.tex", "{other}");
    }
    // One document may be both, and a lone appendix is still a paper.
    let files = [
        ("paper_with_appendix.tex", longer.as_str()),
        ("cover.tex", paper.as_str()),
    ];
    assert_eq!(tex_root(&files), "paper_with_appendix.tex");
    assert_eq!(
        tex_root(&[("appendix.tex", longer.as_str())]),
        "appendix.tex"
    );
}
