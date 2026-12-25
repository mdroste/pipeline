//! The project map as bound to one project: readings, table memory and dismissals.
use super::pages;
use super::*;
use std::fs;

#[test]
fn reads_the_newest_commit_of_each_path() {
    let log = b"\x011700000200 c3 b2 a9\0\npaper/main.tex\0code/a.do\0\0\x011700000100 b2 \0\ncode/a.do\0out/t1.tex\0";
    let Commits { paths, parents } = commits(log);
    assert_eq!(paths["paper/main.tex"], (1_700_000_200_000, 0));
    assert_eq!(paths["code/a.do"], (1_700_000_200_000, 0));
    assert_eq!(paths["out/t1.tex"], (1_700_000_100_000, 1));
    assert_eq!(paths.len(), 3);
    assert_eq!(parents, [vec![1], vec![]]);
    assert!(commits(b"").paths.is_empty());
    assert!(commits(b"stray\0").paths.is_empty());
}

#[test]
fn reads_the_page_count_from_a_wrapped_log_line() {
    let log = "This is pdfTeX\n(./main.aux)\nOutput written on build/a-rather-long-name-for-a-paper-that-wraps.pdf (4\n2 pages, 512345 bytes).\nTranscript written on main.log.\n";
    assert_eq!(pages(log), Some(42));
    assert_eq!(
        pages("Output written on main.pdf (1 page, 9 bytes)."),
        Some(1)
    );
    assert_eq!(pages("No pages of output."), None);
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

const PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Results}
The effect is 0.250, as Table~\ref{tab:main} shows.
\begin{table}\caption{Main result}\label{tab:main}
\input{../output/t1}
\end{table}
\end{document}
";

fn table(effect: &str) -> String {
    let rows = [
        r"\begin{tabular}{lc}",
        r" & (1) \\",
        "Effect & EFFECT \\\\",
        r"\end{tabular}",
        "",
    ];
    rows.join("\n").replace("EFFECT", effect)
}

#[test]
fn reads_a_project_and_remembers_its_tables() {
    let f = super::super::super::test_support::fixture();
    write(
        &f.root,
        "code/make.do",
        "esttab using \"output/t1.tex\", replace\n",
    );
    write(&f.root, "paper/main.tex", PAPER);
    write(&f.root, "output/t1.tex", &table("0.250"));
    write(&f.root, "paper/main.pdf", "%PDF");
    write(
        &f.root,
        "paper/main.log",
        "Output written on main.pdf (12 pages, 99 bytes).\n",
    );

    let first = inspect(&f.store, &f.ws).unwrap();
    assert_eq!(first.map.state, "ready");
    assert_eq!(first.map.paper.as_ref().unwrap().root, "paper/main.tex");
    let exhibit = &first.map.exhibits[0];
    assert_eq!(exhibit.files[0].path, "output/t1.tex");
    assert_eq!(exhibit.files[0].producers[0].script, "code/make.do");
    assert!(exhibit.files[0].changed_ms.is_some());
    assert_eq!(exhibit.state.state, "current");
    assert_eq!(first.map.numbers[0].status, "matches");
    let built = first.built.as_ref().unwrap();
    assert_eq!(
        (built.pdf.as_str(), built.pages),
        ("paper/main.pdf", Some(12))
    );
    // The view is one object: the map's fields beside the project's.
    let json = serde_json::to_value(&first).unwrap();
    assert_eq!(json["state"], "ready");
    assert_eq!(json["built"]["pages"], 12);
    assert_eq!(
        json["exhibits"][0]["files"][0]["producers"][0]["match"],
        "path"
    );

    // The table is written again with another estimate; the text is not.
    write(&f.root, "output/t1.tex", &table("0.310"));
    let second = inspect(&f.store, &f.ws).unwrap();
    let changed: Vec<_> = second
        .map
        .numbers
        .iter()
        .filter(|note| note.status == "changed")
        .collect();
    assert_eq!(changed.len(), 1);
    assert_eq!(
        (changed[0].value.as_str(), changed[0].now.as_deref()),
        ("0.250", Some("0.310"))
    );
    let found = inspect_checks(&f.store, &f.ws).unwrap();
    let numbers = found
        .checks
        .iter()
        .find(|check| check.id == "numbers")
        .unwrap();
    assert_eq!(numbers.status, "attention");
    assert!(found
        .checks
        .iter()
        .any(|check| check.group == "replication"));

    let key = changed[0].key.clone();
    dismiss(&f.store, &f.ws, &key, true).unwrap();
    let third = inspect(&f.store, &f.ws).unwrap();
    assert!(third
        .map
        .numbers
        .iter()
        .all(|note| note.status != "changed"));
    dismiss(&f.store, &f.ws, &key, false).unwrap();
    let fourth = inspect(&f.store, &f.ws).unwrap();
    assert!(fourth
        .map
        .numbers
        .iter()
        .any(|note| note.status == "changed"));
    assert!(dismiss(&f.store, &f.ws, "../x", true).is_err());
}

#[test]
fn a_quarto_paper_was_built_when_it_was_rendered() {
    let f = super::super::super::test_support::fixture();
    write(
        &f.root,
        "paper.qmd",
        "---\ntitle: A\n---\n\n# Results\n\nText.\n",
    );
    write(&f.root, "paper.pdf", "%PDF");
    let view = inspect(&f.store, &f.ws).unwrap();
    assert_eq!(view.map.paper.as_ref().unwrap().format, "quarto");
    let built = view.built.unwrap();
    assert_eq!(built.pdf, "paper.pdf");
    assert!(built.built_ms.is_some());
    assert_eq!(built.by, None);
}

#[test]
fn a_word_paper_was_built_when_it_was_saved() {
    use std::io::Write as _;
    let f = super::super::super::test_support::fixture();
    let parts = [
        (
            "word/document.xml",
            r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Results</w:t></w:r></w:p></w:body></w:document>"#,
        ),
        (
            "docProps/core.xml",
            r#"<cp:coreProperties xmlns:cp="c" xmlns:dcterms="t"><cp:lastModifiedBy>J. Okafor</cp:lastModifiedBy><dcterms:modified>2026-12-03T16:45:00Z</dcterms:modified></cp:coreProperties>"#,
        ),
        (
            "docProps/app.xml",
            "<Properties><Pages>14</Pages></Properties>",
        ),
    ];
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, text) in parts {
        zip.start_file(name, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(text.as_bytes()).unwrap();
    }
    let docx = zip.finish().unwrap().into_inner();
    fs::write(f.root.join("draft.docx"), docx).unwrap();
    write(&f.root, "~$draft.docx", "locked");

    let view = inspect(&f.store, &f.ws).unwrap();
    let paper = view.map.paper.as_ref().unwrap();
    assert_eq!(
        (paper.root.as_str(), paper.format.as_str()),
        ("draft.docx", "word")
    );
    assert_eq!(view.map.sections[0].title, "Results");
    let built = view.built.unwrap();
    assert_eq!(built.pdf, "draft.docx");
    assert_eq!(built.pages, Some(14));
    assert_eq!(built.by.as_deref(), Some("J. Okafor"));
    assert_eq!(built.built_ms, iso_ms("2026-12-03T16:45:00Z"));
    assert_eq!(built.built_ms, Some(1_796_316_300_000));
}

#[test]
fn an_empty_project_has_an_empty_map() {
    let f = super::super::super::test_support::fixture();
    let view = inspect(&f.store, &f.ws).unwrap();
    assert_eq!(view.map.state, "empty");
    assert!(view.built.is_none());
    assert!(inspect_checks(&f.store, &f.ws).unwrap().checks.is_empty());
}

#[test]
fn one_reading_serves_the_requests_made_before_it_began() {
    let f = super::super::super::test_support::fixture();
    write(&f.root, "paper/main.tex", PAPER);
    write(&f.root, "output/t1.tex", &table("0.250"));
    let asked = Instant::now();
    let prepared = prepare(&f.store, &f.ws).unwrap();
    // The map and the checks, asked for together, take one reading.
    let first = board(prepared.clone(), asked);
    let second = board(prepare(&f.store, &f.ws).unwrap(), asked);
    assert!(Arc::ptr_eq(&first, &second));
    let one = first.result.get_or_init(|| read_folder(&first.prepared));
    let two = second
        .result
        .get_or_init(|| panic!("the folder was read twice"));
    assert_eq!(
        one.as_ref().unwrap().view.read_at,
        two.as_ref().unwrap().view.read_at
    );

    // A request made after the reading began reads again: the reading may
    // have missed the change the request was made for.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let late = board(prepared.clone(), Instant::now());
    assert!(!Arc::ptr_eq(&first, &late));
    // So does a request with other settings.
    let mut other = prepared.clone();
    other.kept.dismissed.push("0123456789abcdef".into());
    assert!(!Arc::ptr_eq(&late, &board(other, asked)));

    // A reading that has ended is no longer under way.
    let ended = prepared.shared(Instant::now()).unwrap();
    assert_eq!(ended.view.map.state, "ready");
    let flights = under_way().lock().unwrap();
    assert!(!flights.contains_key(&f.ws));
}

#[test]
fn keeping_tables_keeps_a_dismissal_made_while_the_folder_was_read() {
    let f = super::super::super::test_support::fixture();
    write(&f.root, "paper/main.tex", PAPER);
    write(&f.root, "output/t1.tex", &table("0.250"));
    let found = prepare(&f.store, &f.ws)
        .unwrap()
        .read_map(Instant::now())
        .unwrap();
    dismiss(&f.store, &f.ws, "0123456789abcdef", true).unwrap();
    let view = found.remember(&f.store);
    assert_eq!(view.map.state, "ready");
    let kept = kept(&f.store, &f.ws);
    assert_eq!(kept.dismissed, ["0123456789abcdef"]);
    assert_eq!(kept.tables["output/t1.tex"].len(), 1);
}

#[test]
fn dismissals_and_table_readings_kept_at_once_are_all_kept() {
    let f = super::super::super::test_support::fixture();
    let rounds = 40;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for at in 0..rounds {
                dismiss(&f.store, &f.ws, &format!("{at:016x}"), true).unwrap();
            }
        });
        scope.spawn(|| {
            for at in 0..rounds {
                let grid = Grid {
                    columns: vec![format!("({at})")],
                    rows: vec![],
                };
                keep_tables(
                    &f.store,
                    &f.ws,
                    HashMap::from([(format!("output/t{at}.tex"), grid)]),
                );
            }
        });
    });
    let bytes = fs::read(kept_path(&f.store, &f.ws)).unwrap();
    let kept: Kept = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(kept.dismissed.len(), rounds);
    assert_eq!(kept.tables.len(), rounds);
    // No partial file is left beside it.
    let left: Vec<_> = fs::read_dir(kept_path(&f.store, &f.ws).parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from(format!("{}.json", f.ws))]);
}

#[test]
fn table_memory_forgets_tables_no_longer_shown_oldest_first() {
    let f = super::super::super::test_support::fixture();
    let grid = |cell: &str| Grid {
        columns: vec![cell.into()],
        rows: vec![],
    };
    let mut stored = Kept::default();
    for at in 0..MAX_TABLES {
        let path = format!("output/t{at:03}.tex");
        stored.tables.insert(path.clone(), vec![grid("old")]);
        stored.seen.insert(path, 1_000 + at as u64);
    }
    // Kept before the time was recorded, so the oldest.
    stored.seen.remove("output/t200.tex");
    keep(&f.store, &f.ws, &stored).unwrap();

    // The paper shows a new table whose name sorts first, and the table
    // shown longest ago.
    let shown = |paths: &[&str]| {
        paths
            .iter()
            .map(|path| (path.to_string(), grid("0.250")))
            .collect::<HashMap<_, _>>()
    };
    keep_tables(
        &f.store,
        &f.ws,
        shown(&["output/a_main.tex", "output/t000.tex"]),
    );
    let after = kept(&f.store, &f.ws);
    assert_eq!(after.tables.len(), MAX_TABLES);
    assert!(after.tables.contains_key("output/a_main.tex"));
    assert!(after.tables.contains_key("output/t000.tex"));
    assert!(!after.tables.contains_key("output/t200.tex"));
    assert!(!after.seen.contains_key("output/t200.tex"));

    // The next reading keeps the shown table's history and forgets the
    // table shown longest ago among those no longer shown.
    keep_tables(
        &f.store,
        &f.ws,
        shown(&["output/a_main.tex", "output/b_new.tex"]),
    );
    let after = kept(&f.store, &f.ws);
    assert_eq!(after.tables.len(), MAX_TABLES);
    assert_eq!(after.tables["output/a_main.tex"].len(), 1);
    assert!(after.tables.contains_key("output/b_new.tex"));
    assert!(after.tables.contains_key("output/t000.tex"));
    assert!(!after.tables.contains_key("output/t001.tex"));
    assert_eq!(after.seen.len(), MAX_TABLES);
}

#[test]
fn a_file_past_the_listing_limit_is_not_called_missing() {
    let f = super::super::super::test_support::fixture();
    let paper = r"\documentclass{article}
\begin{document}
\section{Results}
Tables~\ref{tab:main} and~\ref{tab:more}.
\begin{table}\caption{Main result}\label{tab:main}
\input{../tables/t1}
\end{table}
\begin{table}\caption{More}\label{tab:more}
\input{../tables/t2}
\end{table}
\end{document}
";
    write(&f.root, "paper/main.tex", paper);
    write(&f.root, "tables/t1.tex", &table("0.250"));
    // As many sources as a listing holds, in a folder read before `tables`.
    fs::create_dir(f.root.join("source")).unwrap();
    for at in 0..super::super::super::MAX_FILES {
        fs::write(f.root.join(format!("source/{at}.bib")), "").unwrap();
    }

    let view = inspect(&f.store, &f.ws).unwrap();
    assert!(!view.map.coverage.complete);
    assert!(view
        .map
        .coverage
        .notes
        .iter()
        .any(|note| note == LISTING_CUT));
    let shown: Vec<(&str, bool)> = view
        .map
        .exhibits
        .iter()
        .flat_map(|exhibit| exhibit.files.iter())
        .map(|file| (file.path.as_str(), file.exists))
        .collect();
    // The first is on disk past the cut; the second is not on disk at all.
    assert_eq!(shown, [("tables/t1.tex", true), ("tables/t2.tex", false)]);
    let states: Vec<&str> = view
        .map
        .exhibits
        .iter()
        .map(|exhibit| exhibit.state.state.as_str())
        .collect();
    // Its script may be past the cut too.
    assert_eq!(states, ["unknown", "missing"]);
    let found = checks::from_map(&view.map);
    let missing = found
        .iter()
        .find(|check| check.id == "exhibit_files")
        .unwrap();
    assert_eq!(missing.evidence.len(), 1);
    assert_eq!(missing.evidence[0].exhibit.as_deref(), Some("e2"));
}

#[test]
fn a_large_data_folder_does_not_hide_the_code() {
    let f = super::super::super::test_support::fixture();
    write(
        &f.root,
        "scripts/make.do",
        "esttab using \"output/t1.tex\", replace\n",
    );
    write(&f.root, "paper/main.tex", PAPER);
    write(&f.root, "output/t1.tex", &table("0.250"));
    fs::create_dir(f.root.join("data")).unwrap();
    for at in 0..super::super::super::MAX_FILES + 100 {
        fs::write(f.root.join(format!("data/{at}.csv")), "").unwrap();
    }
    let state = || {
        let view = inspect(&f.store, &f.ws).unwrap();
        let notes = &view.map.coverage.notes;
        assert!(notes.iter().any(|note| note == DATA_CUT));
        let table = &view.map.exhibits[0];
        let script = table.files[0].producers.first();
        (
            table.state.state.clone(),
            script.map(|producer| producer.script.clone()),
        )
    };
    assert_eq!(state(), ("current".into(), Some("scripts/make.do".into())));

    // Whether data that was left out changed is not known.
    write(
        &f.root,
        "scripts/make.do",
        "use \"data/zz.dta\"\nesttab using \"output/t1.tex\", replace\n",
    );
    write(&f.root, "output/t1.tex", &table("0.250"));
    assert_eq!(state(), ("unknown".into(), Some("scripts/make.do".into())));

    // Every script was seen, so a table none names is not in the code.
    write(&f.root, "scripts/make.do", "display 1\n");
    assert_eq!(state(), ("not_in_code".into(), None));
}
