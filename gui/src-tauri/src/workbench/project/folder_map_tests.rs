//! Folders read with no project behind them, and beside the app's own reading.

use super::super::test_support::fixture;
use super::*;
use std::process::Command;
use std::time::{Duration, SystemTime};

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

/// Date a file `minutes` before now.
fn age(root: &Path, path: &str, minutes: u64) {
    fs::OpenOptions::new()
        .write(true)
        .open(root.join(path))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(minutes * 60))
        .unwrap();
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

/// A paper, one script, and the table that script writes.
fn project(root: &Path) {
    write(
        root,
        "code/make.do",
        "esttab using \"output/t1.tex\", replace\n",
    );
    write(root, "paper/main.tex", PAPER);
    write(root, "output/t1.tex", &table("0.250"));
    write(root, "paper/main.pdf", "%PDF");
    write(
        root,
        "paper/main.log",
        "Output written on main.pdf (12 pages, 99 bytes).\n",
    );
}

/// Every file under `root`, with its size and when it last changed.
fn files_of(root: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let meta = entry.metadata().unwrap();
            if meta.is_dir() {
                pending.push(entry.path());
            } else {
                found.push((entry.path(), meta.len(), meta.modified().unwrap()));
            }
        }
    }
    found.sort();
    found
}

#[test]
fn reads_a_folder_no_project_uses() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    project(root);
    // The script was saved after the table it writes.
    age(root, "output/t1.tex", 90);
    age(root, "code/make.do", 30);

    let reading = read(root, None, None).unwrap();
    let map = &reading.view.map;
    assert_eq!(map.state, "ready");
    assert_eq!(map.paper.as_ref().unwrap().root, "paper/main.tex");
    let exhibit = &map.exhibits[0];
    assert_eq!(exhibit.files[0].producers[0].script, "code/make.do");
    assert_eq!(exhibit.state.state, "behind_script");
    assert_eq!(exhibit.state.because.as_deref(), Some("code/make.do"));
    let built = reading.view.built.as_ref().unwrap();
    assert_eq!(
        (built.pdf.as_str(), built.pages),
        ("paper/main.pdf", Some(12))
    );
    assert!(!reading.remembered);
    assert!(map
        .coverage
        .notes
        .iter()
        .any(|note| note.starts_with("Numbers in the text were not checked.")));

    let found = checks(root, &reading);
    let status = |id: &str| {
        found
            .checks
            .iter()
            .find(|check| check.id == id)
            .map(|check| check.status.as_str())
    };
    assert_eq!(status("behind"), Some("attention"));
    assert_eq!(status("references"), Some("pass"));
    // Nothing is remembered, so there is no earlier table to hold a number to.
    assert_eq!(status("numbers"), None);
    assert!(found
        .checks
        .iter()
        .any(|check| check.group == "replication"));
}

#[test]
fn names_the_main_paper_or_refuses_a_file_that_is_not_there() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    project(root);
    write(
        root,
        "talks/Draft.tex",
        "\\documentclass{article}\n\\begin{document}\nA draft.\n\\end{document}\n",
    );
    let picked = read(root, None, None).unwrap();
    assert_eq!(
        picked.view.map.paper.as_ref().unwrap().root,
        "paper/main.tex"
    );
    // Named in another case, as a shell on Windows or macOS may give it.
    let named = read(root, Some("talks/draft.tex"), None).unwrap();
    assert_eq!(
        named.view.map.paper.as_ref().unwrap().root,
        "talks/Draft.tex"
    );
    let error = read(root, Some("talks/missing.tex"), None).unwrap_err();
    assert!(error.invalid);
    assert!(error.message.contains("talks/missing.tex"));
    let error = read(&root.join("nowhere"), None, None).unwrap_err();
    assert!(!error.invalid);
}

#[test]
fn an_empty_folder_has_an_empty_map_and_no_checks() {
    let temp = tempfile::tempdir().unwrap();
    let reading = read(temp.path(), None, None).unwrap();
    assert_eq!(reading.view.map.state, "empty");
    assert!(reading.view.built.is_none());
    assert!(checks(temp.path(), &reading).checks.is_empty());
}

#[test]
fn uses_what_the_app_remembers_and_writes_nothing() {
    let f = fixture();
    project(&f.root);
    // The app reads the project, and so remembers the table as it is.
    map::inspect(&f.store, &f.ws).unwrap();
    // The table is written again with another estimate; the text is not.
    write(&f.root, "output/t1.tex", &table("0.310"));
    let store = f.store.root_path();
    let before = (files_of(store), files_of(&f.root));

    let reading = read(&f.root, None, Some(store)).unwrap();
    let found = checks(&f.root, &reading);
    assert_eq!((files_of(store), files_of(&f.root)), before);

    assert!(reading.remembered);
    let changed: Vec<_> = reading
        .view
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
    let numbers = found
        .checks
        .iter()
        .find(|check| check.id == "numbers")
        .unwrap();
    assert_eq!(numbers.status, "attention");

    // The same folder read by the app says the same, but for this reading's
    // own notes.
    let app_checks = map::inspect_checks(&f.store, &f.ws).unwrap();
    let app = map::inspect(&f.store, &f.ws).unwrap();
    let mut mine = reading.view.map.clone();
    mine.coverage.notes.clone_from(&app.map.coverage.notes);
    assert_eq!(mine, app.map);
    assert_eq!(reading.view.built, app.built);
    assert_eq!(found.meaning, app_checks.meaning);
    assert_eq!(found.checks, app_checks.checks);

    // A dismissal made in the app holds here too.
    map::dismiss(&f.store, &f.ws, &changed[0].key, true).unwrap();
    let after = read(&f.root, None, Some(store)).unwrap();
    assert!(after
        .view
        .map
        .numbers
        .iter()
        .all(|note| note.status != "changed"));

    // A folder no project has attached remembers nothing.
    let other = tempfile::tempdir().unwrap();
    project(other.path());
    assert!(!read(other.path(), None, Some(store)).unwrap().remembered);
}

fn git(dir: &Path, date: &str, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
            "-c",
            "protocol.file.allow=always",
        ])
        .args(args)
        .env("GIT_AUTHOR_NAME", "J. Okafor")
        .env("GIT_AUTHOR_EMAIL", "okafor@example.org")
        .env("GIT_COMMITTER_NAME", "J. Okafor")
        .env("GIT_COMMITTER_EMAIL", "okafor@example.org")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_DATE", date)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn compares_commit_times_and_says_when_a_clone_is_shallow() {
    let temp = tempfile::tempdir().unwrap();
    let origin = temp.path().join("origin");
    fs::create_dir(&origin).unwrap();
    project(&origin);
    git(&origin, "2026-11-01T10:00:00Z", &["init", "-q"]);
    git(&origin, "2026-11-01T10:00:00Z", &["add", "."]);
    git(
        &origin,
        "2026-11-01T10:00:00Z",
        &["commit", "-q", "-m", "Paper"],
    );
    write(
        &origin,
        "code/make.do",
        "* robust errors\nesttab using \"output/t1.tex\", replace\n",
    );
    git(&origin, "2026-12-03T17:30:00Z", &["add", "."]);
    git(
        &origin,
        "2026-12-03T17:30:00Z",
        &["commit", "-q", "-m", "Robust errors"],
    );
    // A checkout gives every file the same time; the commits tell them apart.
    for path in ["code/make.do", "output/t1.tex", "paper/main.tex"] {
        age(&origin, path, 5);
    }

    let reading = read(&origin, None, None).unwrap();
    // They cannot say whether the script was run again with the same result.
    let state = &reading.view.map.exhibits[0].state;
    assert_eq!(
        (
            state.state.as_str(),
            state.because.as_deref(),
            state.basis.as_deref()
        ),
        ("unknown", Some("code/make.do"), Some("git"))
    );
    let found = checks(&origin, &reading);
    let behind = found
        .checks
        .iter()
        .find(|check| check.id == "behind")
        .unwrap();
    assert_eq!(behind.status, "unknown");
    let said_shallow = |reading: &FolderReading| {
        reading
            .view
            .map
            .coverage
            .notes
            .iter()
            .any(|note| note.starts_with("This is a shallow clone"))
    };
    assert!(!said_shallow(&reading));

    let url = format!(
        "file:///{}",
        origin
            .to_string_lossy()
            .replace('\\', "/")
            .trim_start_matches('/')
    );
    git(
        temp.path(),
        "2026-12-04T09:00:00Z",
        &["clone", "-q", "--depth", "1", &url, "shallow"],
    );
    let shallow = read(&temp.path().join("shallow"), None, None).unwrap();
    assert!(said_shallow(&shallow));
    assert_eq!(shallow.view.map.exhibits[0].state.state, "unknown");
}

#[test]
fn a_table_committed_before_its_script_changed_is_never_current() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let commit = |date: &str, message: &str| {
        git(root, date, &["add", "."]);
        git(root, date, &["commit", "-q", "-m", message]);
    };
    let script = |text: &str| {
        let code = format!("* {text}\nesttab using \"output/t1.tex\", replace\n");
        write(root, "code/make.do", &code);
    };
    let state = || {
        let map = read(root, None, None).unwrap().view.map;
        map.exhibits[0].state.state.clone()
    };
    project(root);
    git(root, "2026-11-01T10:00:00Z", &["init", "-q", "-b", "main"]);
    commit("2026-11-01T10:00:00Z", "Paper");
    git(root, "2026-11-01T10:00:00Z", &["branch", "coauthor"]);
    write(root, "output/t1.tex", &table("0.260"));
    commit("2026-11-05T10:00:00Z", "Table");
    script("clustered");
    commit("2026-11-06T10:00:00Z", "Script");
    git(root, "2026-11-06T10:00:00Z", &["switch", "-q", "coauthor"]);
    write(root, "paper/notes.txt", "Notes");
    commit("2026-11-07T10:00:00Z", "Notes");

    // A rebase writes both files, and dates both commits, in one moment.
    git(root, "2026-11-08T10:00:00Z", &["switch", "-q", "main"]);
    git(root, "2026-11-08T10:00:00Z", &["rebase", "-q", "coauthor"]);
    assert_eq!(state(), "unknown");
    write(root, "output/t1.tex", &table("0.270"));
    commit("2026-11-09T10:00:00Z", "Table again");

    // A coauthor's change dated before the table reaches it by a merge.
    git(root, "2026-11-09T10:00:00Z", &["switch", "-q", "coauthor"]);
    script("clustered, with controls");
    commit("2026-11-08T12:00:00Z", "Controls");
    let merge = ["merge", "-q", "-X", "theirs", "-m", "Merge", "coauthor"];
    git(root, "2026-11-10T10:00:00Z", &["switch", "-q", "main"]);
    assert_eq!(state(), "current");
    git(root, "2026-11-10T10:00:00Z", &merge);
    for path in ["code/make.do", "output/t1.tex"] {
        age(root, path, 5);
    }
    assert_eq!(state(), "unknown");

    // Made with it, and committed; then an edit to the script is discarded.
    write(root, "output/t1.tex", &table("0.280"));
    commit("2026-11-11T10:00:00Z", "Table with controls");
    age(root, "output/t1.tex", 60);
    script("an idea");
    assert_eq!(state(), "behind_script");
    git(root, "2026-11-12T10:00:00Z", &["restore", "code/make.do"]);
    assert_eq!(state(), "current");
}

#[test]
fn a_built_pdf_is_dated_by_its_commit_after_a_checkout() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    project(root);
    let commit = |date: &str, paths: &[&str]| {
        let mut add = vec!["add", "--"];
        add.extend(paths);
        git(root, date, &add);
        git(root, date, &["commit", "-q", "-m", "Work"]);
    };
    git(root, "2026-11-01T10:00:00Z", &["init", "-q"]);
    commit(
        "2026-11-01T10:00:00Z",
        &["code", "output", "paper/main.tex"],
    );
    commit("2026-11-02T10:00:00Z", &["paper"]);
    // The checkout wrote the PDF before the source.
    age(root, "paper/main.pdf", 6);
    for path in ["code/make.do", "output/t1.tex", "paper/main.tex"] {
        age(root, path, 5);
    }
    let built = read(root, None, None).unwrap().view.built.unwrap();
    assert_eq!(built.behind, None);
    assert_eq!(built.built_ms, Some(1_793_613_600_000));

    // The source was committed again, and the PDF was not.
    write(
        root,
        "paper/main.tex",
        &PAPER.replace("Main result", "Result"),
    );
    commit("2026-11-03T10:00:00Z", &["paper/main.tex"]);
    age(root, "paper/main.tex", 5);
    let built = read(root, None, None).unwrap().view.built.unwrap();
    assert_eq!(built.behind.as_deref(), Some("paper/main.tex"));
}

#[test]
fn checks_distinguish_missing_includes_external_labels_and_an_invalid_root() {
    let folder = tempfile::tempdir().unwrap();
    write(folder.path(), "notes.txt", "A note");
    for (extra, expected) in [
        (r"\input{missing}", "attention"),
        (r"\externaldocument{appendix}", "unknown"),
    ] {
        write(
            folder.path(),
            "paper.tex",
            &format!(
                r"\documentclass{{article}}\begin{{document}}\section{{Results}}See \ref{{tab:typo}}. {extra}\end{{document}}"
            ),
        );
        let reading = read(folder.path(), None, None).unwrap();
        let found = checks(folder.path(), &reading);
        assert!(!reading.view.map.coverage.complete);
        assert_eq!(
            found
                .checks
                .iter()
                .find(|c| c.id == "references")
                .unwrap()
                .status,
            expected
        );
    }
    assert!(
        read(folder.path(), Some("notes.txt"), None)
            .unwrap_err()
            .invalid
    );
}
#[test]
fn an_unrelated_table_cannot_hide_a_change_in_the_cited_table() {
    let f = fixture();
    project(&f.root);
    let paper = PAPER.replace(r"\end{document}", r"\begin{table}\caption{Placebo}\label{tab:other}\input{../output/placebo}\end{table}\end{document}");
    write(&f.root, "paper/main.tex", &paper);
    write(&f.root, "output/placebo.tex", &table("0.250"));
    assert!(
        !read(&f.root, None, Some(f.store.root_path()))
            .unwrap()
            .remembered
    );
    map::inspect(&f.store, &f.ws).unwrap();
    write(&f.root, "output/t1.tex", &table("0.319"));
    let reading = read(&f.root, None, Some(f.store.root_path())).unwrap();
    assert!(reading
        .view
        .map
        .numbers
        .iter()
        .any(|note| note.table == "output/t1.tex"
            && note.status == "changed"
            && note.now.as_deref() == Some("0.319")));
    assert!(!reading
        .view
        .map
        .numbers
        .iter()
        .any(|note| note.table == "output/placebo.tex" && note.status == "matches"));
}
#[test]
fn explicit_coefficient_signs_survive_parsing_and_comparison() {
    let folder = tempfile::tempdir().unwrap();
    project(folder.path());
    for sign in ["-", "−", "+"] {
        write(
            folder.path(),
            "paper/main.tex",
            &PAPER.replace("0.250", &format!("{sign}0.237")),
        );
        for cell in ["-0.237", "0.237"] {
            write(folder.path(), "output/t1.tex", &table(cell));
            let reading = read(folder.path(), None, None).unwrap();
            let tied = reading
                .view
                .map
                .numbers
                .iter()
                .any(|n| n.status == "matches" && n.value == format!("{sign}0.237"));
            assert_eq!(tied, cell.starts_with('-') == (sign != "+"));
        }
    }
}

#[test]
fn word_uses_the_document_limit_independently_of_the_edit_capture_limit() {
    use std::io::Write;
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("paper.docx");
    let mut archive = zip::ZipWriter::new(fs::File::create(&path).unwrap());
    let stored =
        zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    archive.start_file("word/document.xml", stored).unwrap();
    archive.write_all(br#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Current manuscript</w:t></w:r></w:p></w:body></w:document>"#).unwrap();
    archive
        .start_file("word/media/illustration.bin", stored)
        .unwrap();
    std::io::copy(
        &mut std::io::Read::take(std::io::repeat(0), 33 * 1024 * 1024),
        &mut archive,
    )
    .unwrap();
    archive.finish().unwrap();
    let reading = read(folder.path(), Some("paper.docx"), None).unwrap();
    assert_eq!(reading.view.map.paper.unwrap().root, "paper.docx");
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .set_len(129 * 1024 * 1024)
        .unwrap();
    let reading = read(folder.path(), None, None).unwrap();
    assert!(!reading.view.map.coverage.complete);
    assert!(reading
        .view
        .map
        .coverage
        .skipped
        .iter()
        .any(|s| s.path == "paper.docx" && s.reason.contains("128 MiB")));
}

#[test]
fn discovery_distinguishes_skipped_manuscripts_from_empty_and_code_only_folders() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let found = || checks(root, &read(root, None, None).unwrap()).checks;
    assert!(found().is_empty());
    write(root, "script.py", "print(1)\n");
    assert!(!found().iter().any(|check| check.id == "manuscript_unread"));
    write(root, "large.tex", &"a".repeat(2 * 1024 * 1024 + 1));
    write(root, "paper.docx", "Not a document");
    write(root, "article.qmd", &"a".repeat(2 * 1024 * 1024 + 1));
    let checks = found();
    let failure = checks
        .iter()
        .find(|check| check.id == "manuscript_unread")
        .unwrap();
    assert_eq!(failure.status, "attention");
    for path in ["large.tex", "paper.docx", "article.qmd"] {
        assert!(
            failure
                .evidence
                .iter()
                .any(|e| e.path.as_deref() == Some(path) && !e.text.is_empty()),
            "{failure:?}"
        );
        assert!(read(root, Some(path), None).is_err());
    }
    write(root, "main.tex", PAPER);
    assert!(!found().iter().any(|check| check.id == "manuscript_unread"));
}

#[cfg(unix)]
#[test]
fn other_programs_still_find_the_project_after_the_drive_is_connected_again() {
    let drive = crate::workbench::store::test_drive::TestDrive::new("uuid:a");
    let f = fixture();
    super::super::root(&f.store, &f.ws).unwrap();
    // The map is read from the database file as it lies.
    f.store
        .connection()
        .unwrap()
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let attached = || attached(f.store.root_path(), &f.root);
    assert_eq!(attached().as_deref(), Some(f.ws.as_str()));
    // Another drive that was handed the same number.
    drive.swap(Some("uuid:b"));
    assert!(attached().is_none());
    drive.swap(Some("uuid:a"));
    drive.connect_again();
    assert_eq!(attached().as_deref(), Some(f.ws.as_str()));
    drive.swap(Some("uuid:b"));
    assert!(attached().is_none());
}
