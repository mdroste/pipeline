use super::super::checks;
use super::*;
use std::fs;
#[test]
fn spaced_multiline_and_multicite_arguments_are_all_checked() {
    let text = "\\cite {one} \\citep \n [see {p. ] 2}] [3] {two} \\cites(see)(overall)[pre]{three}[post]{four} \\cite% comment\n{five} \\parencites{six}{seven}";
    let (keys, warnings) = scan_citations(text);
    assert_eq!(
        keys,
        ["five", "four", "one", "seven", "six", "three", "two"]
    );
    assert!(warnings.is_empty(), "{warnings:?}");
    for text in [
        "\\cite [broken",
        "\\cites{known}[note]",
        "\\unknowncite{known}",
        "\\cite{\\generated}",
    ] {
        assert!(!scan_citations(text).1.is_empty(), "{text}");
    }
}

#[test]
fn check_receipts_do_not_pass_missing_keys_after_spaces_or_in_later_groups() {
    use super::super::test_support::fixture;
    let f = fixture();
    fs::write(f.root.join("refs.bib"), "@article{known,title={Known}}").unwrap();
    checks::save_policy(
        &f.store,
        &f.ws,
        0,
        checks::CheckPolicy {
            enabled: true,
            source_path: "main.tex".into(),
            bibliographies: vec!["refs.bib".into()],
        },
    )
    .unwrap();
    for text in ["\\cite {missing}", "\\cites{known}{missing}"] {
        fs::write(f.root.join("main.tex"), text).unwrap();
        let receipt = checks::run(&f.store, &f.ws, None).unwrap().unwrap();
        assert_eq!(receipt.body["outcome"], "needs_attention");
        assert_eq!(receipt.body["details"]["missing"], json!(["missing"]));
    }
    fs::write(f.root.join("main.tex"), "\\cite[unterminated").unwrap();
    assert_eq!(
        checks::run(&f.store, &f.ws, None).unwrap().unwrap().body["outcome"],
        "needs_attention"
    );
}
#[test]
fn an_empty_or_blank_source_still_indexes_its_bibliography() {
    use super::super::test_support::fixture;
    let f = fixture();
    fs::write(f.root.join("refs.bib"), "@article{known,title={Known}}").unwrap();
    for text in ["", "  \n"] {
        let index = inspect(
            &f.store,
            &f.ws,
            CitationRequest {
                bibliographies: vec!["refs.bib".into()],
                source_path: Some("main.tex".into()),
                source_text: Some(text.into()),
                checkpoint_id: None,
            },
        )
        .unwrap();
        assert_eq!(index["entries"][0]["key"], "known");
        assert_eq!(index["citations"], json!([]));
        assert_eq!(index["missing"], json!([]));
    }
    let error = inspect(
        &f.store,
        &f.ws,
        CitationRequest {
            bibliographies: vec!["refs.bib".into()],
            source_path: None,
            source_text: Some("\\cite{a}\0".into()),
            checkpoint_id: None,
        },
    )
    .unwrap_err();
    assert!(error.message.contains("NUL"));
}
fn index(f: &super::super::test_support::Fixture, path: &str, text: &str) -> Value {
    inspect(
        &f.store,
        &f.ws,
        CitationRequest {
            bibliographies: vec!["refs.bib".into()],
            source_path: Some(path.into()),
            source_text: Some(text.into()),
            checkpoint_id: None,
        },
    )
    .unwrap()
}

#[test]
fn a_flawed_entry_is_named_and_the_others_are_indexed() {
    let f = super::super::test_support::fixture();
    fs::write(
        f.root.join("refs.bib"),
        "Exported by me@uni.edu\n\n@article{one, title={One}, year = 2020, month = jan,\n url={a}, url={b}}\n\
         @article{, title={No key}}\n@article{open, title={Never closed}\n\n\
         @book{two, title={Two}, stray, journal = aer, date = {2019-03}}\n",
    )
    .unwrap();
    let index = index(&f, "main.tex", "\\cite{one,two,open}");
    let entries: Vec<_> = index["entries"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["key"].as_str().unwrap(),
                e["line"].as_u64().unwrap(),
                e["year"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(entries, [("one", 3, "2020"), ("two", 8, "2019")]);
    assert_eq!(index["entries"][0]["url"], "a");
    // A number and a month need no braces.
    assert_eq!(
        index["entries"][0]["warnings"],
        json!(["url is given twice; the first is used"])
    );
    assert_eq!(index["entries"][1]["warnings"].as_array().unwrap().len(), 2);
    assert_eq!(index["missing"], json!(["open"]));
    assert_eq!(
        index["warnings"],
        json!([
            "refs.bib: Line 5: the @article entry was left out, because it has no citation key.",
            "refs.bib: Line 6: open was left out, because its closing brace is missing."
        ])
    );
}

#[test]
fn a_large_bibliography_is_indexed_whole() {
    let f = super::super::test_support::fixture();
    let text: String = (0..3_000)
        .map(|n| format!("@article{{k{n}, title={{T}}}}\n"))
        .collect();
    fs::write(f.root.join("refs.bib"), text).unwrap();
    let index = index(&f, "main.tex", "\\cite{k2999}");
    assert_eq!(index["entries"].as_array().unwrap().len(), 3_000);
    assert_eq!(index["entries"][2_999]["line"], 3_000);
    assert_eq!(index["missing"], json!([]));
}

#[test]
fn a_markdown_paper_has_its_own_citations_checked() {
    let f = super::super::test_support::fixture();
    fs::write(f.root.join("refs.bib"), "@article{known2020,title={Known}}").unwrap();
    let text = "---\nauthor: \"@handle\"\n---\n\n@first1999 shows, and so do [see @known2020, p. 3; -@gone.2001].\n\
                Write to me@uni.edu or https://x.org/@me. See @fig-map, @sec-data and \\@ref(fig:x).\n\n\
                `@code1` <!-- @hidden --> @{https://doi.org/x} and \\cite{tex2000}.\n\n\
                ```{r}\n#' @param x\n```\n";
    let index = index(&f, "paper.qmd", text);
    assert_eq!(
        index["citations"],
        json!([
            "first1999",
            "gone.2001",
            "https://doi.org/x",
            "known2020",
            "tex2000"
        ])
    );
    assert_eq!(
        index["missing"],
        json!(["first1999", "gone.2001", "https://doi.org/x", "tex2000"])
    );
    assert_eq!(index["checked"], "all");
}

#[test]
fn a_source_that_is_not_read_is_never_called_clean() {
    let f = super::super::test_support::fixture();
    fs::write(f.root.join("refs.bib"), "@article{known,title={Known}}").unwrap();
    let unread = index(&f, "notes.typ", "@missing");
    assert_eq!(unread["checked"], "none");
    assert!(unread["warnings"][0]
        .as_str()
        .unwrap()
        .starts_with("Not checked"));
    assert_eq!(index(&f, "main.tex", "\\mycite{known}")["checked"], "some");
    assert_eq!(index(&f, "main.tex", "\\cite{known}")["checked"], "all");
}

#[test]
fn commented_out_citations_are_not_missing() {
    let text =
        "\\begin{comment}\n\\cite{old}\n\\end{comment}\n\\iffalse \\cite{older} \\fi \\cite{kept}";
    assert_eq!(scan_citations(text).0, ["kept"]);
}

#[test]
fn a_csl_year_may_be_text_or_absent() {
    assert_eq!(
        csl_year(&json!({"date-parts":[[2019,3]]})).as_deref(),
        Some("2019")
    );
    assert_eq!(
        csl_year(&json!({"date-parts":[["2019"]]})).as_deref(),
        Some("2019")
    );
    assert_eq!(csl_year(&json!(null)), None);
}

#[test]
fn keys_skip_comments_verbatim_and_all_entries_command() {
    assert_eq!(
        scan_citations("% \\cite{hidden}\n\\verb|\\cite{literal}| \\citep[a]{one,two} \\nocite{*}")
            .0,
        vec!["one", "two"]
    );
}
