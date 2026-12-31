//! Which macros stand for part of a file name, and which stay unresolved.
use super::*;

fn read(source: &str) -> Macros {
    let mut macros = Macros::default();
    macros.read(source);
    macros
}

#[test]
fn a_macro_without_arguments_stands_for_its_text_in_a_file_name() {
    let macros = read(concat!(
        "\\newcommand{\\outdir}{../output}\n",
        "\\newcommand*\\tabdir{\\outdir/tables}\n",
        "\\def\\figdir{ figures }\n",
        "% \\newcommand{\\old}{stale}\n",
    ));
    assert_eq!(
        macros.file_name("\\tabdir/main_results").as_deref(),
        Some("../output/tables/main_results")
    );
    assert_eq!(
        macros.file_name("\\figdir/f1").as_deref(),
        Some("figures/f1")
    );
    assert_eq!(macros.file_name("\\old/f1"), None);
    assert_eq!(macros.file_name("\\unknown/f1"), None);
    assert_eq!(macros.file_name("a\\_b"), None);
}

#[test]
fn a_macro_that_places_the_figure_it_is_given_is_found_when_it_is_used() {
    let wrappers = |body: &str| {
        figure_wrappers(&format!(
            "{}{body}",
            concat!(
                "\\newcommand{\\fig}[2][\\textwidth]{\\begin{center}\\includegraphics[width=#1]{figs/#2}\\end{center}}\n",
                "\\def\\plot#1{\\includegraphics{#1}}\n",
                "\\newcommand{\\logo}{\\includegraphics{logo}}\n",
            )
        ))
    };
    assert_eq!(wrappers("\\fig{map} \\plot{irf} \\logo"), ["fig", "plot"]);
    assert!(wrappers("\\figure \\plotting % \\fig{map}").is_empty());
}

#[test]
fn a_macro_that_cannot_stand_for_one_path_stays_unresolved() {
    let macros = read(concat!(
        "\\newcommand{\\tab}[1]{tables/#1}\n",
        "\\def\\fig#1{figures/#1}\n",
        "\\newcommand{\\bold}{\\textbf{x}}\n",
        "\\newcommand{\\chapdir}{chapter1}\n",
        "\\renewcommand{\\chapdir}{chapter2}\n",
        "\\newcommand{\\same}{shared}\n",
        "\\providecommand{\\same}{shared}\n",
        "\\newcommand{\\home}{/Users/me/paper}\n",
        "\\newcommand{\\drive}{C:/paper}\n",
        "\\newcommand{\\loop}{\\loop/x}\n",
    ));
    for name in [
        "\\tab/t1",
        "\\fig/f1",
        "\\bold/t1",
        "\\chapdir/intro",
        "\\home/tables/t1",
        "\\drive/tables/t1",
        "\\loop/t1",
    ] {
        assert_eq!(macros.file_name(name), None, "{name}");
    }
    assert_eq!(macros.file_name("\\same/t1").as_deref(), Some("shared/t1"));
}
