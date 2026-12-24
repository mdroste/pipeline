//! History read from real repositories made for each test.

use super::*;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn git(dir: &Path, who: (&str, &str), date: &str, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .env("GIT_AUTHOR_NAME", who.0)
        .env("GIT_AUTHOR_EMAIL", who.1)
        .env("GIT_COMMITTER_NAME", who.0)
        .env("GIT_COMMITTER_EMAIL", who.1)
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
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

const OKAFOR: (&str, &str) = ("J. Okafor", "okafor@example.org");
const RIVERA: (&str, &str) = ("A. Rivera", "rivera@example.org");
const NOVEMBER: &str = "2026-11-01T10:00:00Z";
const DECEMBER: &str = "2026-12-03T17:30:00Z";
const NOW: &str = "2026-12-05T09:00:00Z";

fn paper(lines: &[(usize, &str)]) -> String {
    (1..=10)
        .map(|line| {
            lines
                .iter()
                .find(|(at, _)| *at == line)
                .map_or_else(|| format!("line {line}\n"), |(_, text)| format!("{text}\n"))
        })
        .collect()
}

fn commit_all(dir: &Path, who: (&str, &str), date: &str, message: &str) {
    git(dir, who, date, &["add", "."]);
    git(dir, who, date, &["commit", "-q", "-m", message]);
}

#[test]
fn reads_log_records_with_their_files() {
    let identity = Identity {
        name: Some("J. Okafor".into()),
        email: Some("okafor@example.org".into()),
    };
    let log = b"\x01aaa\x1fA. Rivera\x1fRIVERA@example.org\x1f2026-12-03T17:30:00+00:00\x1fRewrite mechanisms\0\n3\t2\tpaper/mechanisms.tex\0-\t-\tfigures/map.png\0\x01bbb\x1fSomeone\x1fOKAFOR@example.org\x1f2026-12-02T09:00:00+00:00\x1fFix\0";
    let commits = parse_log(log, &identity);
    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].author, "A. Rivera");
    assert!(!commits[0].mine);
    assert_eq!(commits[0].subject, "Rewrite mechanisms");
    assert_eq!(
        commits[0].files,
        [
            FileStat {
                path: "paper/mechanisms.tex".into(),
                added: Some(3),
                removed: Some(2),
            },
            FileStat {
                path: "figures/map.png".into(),
                added: None,
                removed: None,
            },
        ]
    );
    // The configured email names the researcher whatever the name says.
    assert!(commits[1].mine);
    assert!(commits[1].files.is_empty());
}

#[test]
fn places_each_hunk_at_its_line_now() {
    let diff = "diff --git paper.tex paper.tex\n--- paper.tex\n+++ paper.tex\n@@ -5 +5 @@ intro\n-old\n+new\n@@ -8,2 +7,0 @@\n-gone\n-gone\n@@ -20,0 +21,3 @@\n+a\n+b\n+c\ndiff --git \"caf\\303\\251.tex\" \"caf\\303\\251.tex\"\n--- /dev/null\n+++ \"caf\\303\\251.tex\"\n@@ -0,0 +1,2 @@\n+x\n+y\n--- removed.tex\n+++ /dev/null\n@@ -1,4 +0,0 @@\n";
    let hunks = parse_hunks(diff);
    assert_eq!(
        hunks["paper.tex"],
        [
            Hunk {
                line: 5,
                added: 1,
                removed: 1,
            },
            Hunk {
                line: 8,
                added: 0,
                removed: 2,
            },
            Hunk {
                line: 21,
                added: 3,
                removed: 0,
            },
        ]
    );
    assert_eq!(
        hunks["café.tex"],
        [Hunk {
            line: 1,
            added: 2,
            removed: 0,
        }]
    );
    // A deleted file has no lines now to place anything on.
    assert_eq!(hunks.len(), 2);
}

#[test]
fn reads_what_changed_since_a_visit_and_what_is_waiting() {
    let temp = tempfile::tempdir().unwrap();
    let remote = temp.path().join("remote.git");
    fs::create_dir(&remote).unwrap();
    git(&remote, OKAFOR, NOVEMBER, &["init", "-q", "--bare"]);
    let url = remote.to_str().unwrap();
    git(temp.path(), OKAFOR, NOVEMBER, &["clone", "-q", url, "mine"]);
    git(
        temp.path(),
        RIVERA,
        NOVEMBER,
        &["clone", "-q", url, "theirs"],
    );
    let mine = temp.path().join("mine");
    let theirs = temp.path().join("theirs");
    git(&mine, OKAFOR, NOVEMBER, &["config", "user.name", OKAFOR.0]);
    git(&mine, OKAFOR, NOVEMBER, &["config", "user.email", OKAFOR.1]);

    // Before the visit: the paper, by the researcher.
    fs::write(mine.join("paper.tex"), paper(&[])).unwrap();
    commit_all(&mine, OKAFOR, NOVEMBER, "Start the paper");
    git(&mine, OKAFOR, NOVEMBER, &["push", "-q", "origin", "main"]);
    let start = git(&mine, OKAFOR, NOVEMBER, &["rev-parse", "HEAD"]);

    // While away: a coauthor's commit, pulled in, and one still on the remote.
    git(&theirs, RIVERA, DECEMBER, &["pull", "-q", "origin", "main"]);
    fs::write(
        theirs.join("paper.tex"),
        paper(&[(5, "line five, rewritten")]),
    )
    .unwrap();
    fs::create_dir(theirs.join("code")).unwrap();
    fs::write(theirs.join("code/est.R"), "fit <- lm(y ~ x)\n").unwrap();
    commit_all(&theirs, RIVERA, DECEMBER, "Rewrite section two");
    git(&theirs, RIVERA, DECEMBER, &["push", "-q", "origin", "main"]);
    git(&mine, OKAFOR, DECEMBER, &["pull", "-q", "origin", "main"]);
    fs::write(theirs.join("code/est.R"), "fit <- lm(y ~ x + z)\n").unwrap();
    commit_all(&theirs, RIVERA, NOW, "Add a control");
    git(&theirs, RIVERA, NOW, &["push", "-q", "origin", "main"]);
    git(&mine, OKAFOR, NOW, &["fetch", "-q", "origin"]);

    // And the researcher's own edit, not committed, with a new file.
    fs::write(
        mine.join("paper.tex"),
        paper(&[(5, "line five, rewritten"), (9, "line nine, mine")]),
    )
    .unwrap();
    fs::write(mine.join("notes.md"), "to do\n").unwrap();

    let view = since_at(&mine, "2026-12-01T00:00:00Z").unwrap();
    assert!(view.repository);
    assert_eq!(view.you.as_deref(), Some("J. Okafor"));
    assert_eq!(view.base.as_deref(), Some(start.as_str()));
    let subjects: Vec<(&str, bool)> = view
        .commits
        .iter()
        .map(|commit| (commit.subject.as_str(), commit.mine))
        .collect();
    assert_eq!(subjects, [("Rewrite section two", false)]);

    let change = |path: &str| {
        view.changes
            .iter()
            .find(|change| change.path == path)
            .unwrap_or_else(|| panic!("{path} not listed"))
    };
    let tex = change("paper.tex");
    assert_eq!((tex.added, tex.removed), (Some(2), Some(2)));
    assert!(tex.uncommitted);
    assert_eq!(tex.authors, ["A. Rivera"]);
    let lines: Vec<u32> = tex.hunks.iter().map(|hunk| hunk.line).collect();
    assert_eq!(lines, [5, 9]);
    let code = change("code/est.R");
    assert!(!code.uncommitted);
    assert!(code.hunks.is_empty());
    let notes = change("notes.md");
    assert!(notes.untracked && notes.authors.is_empty());

    assert_eq!(view.upstream.as_deref(), Some("origin/main"));
    let waiting: Vec<&str> = view
        .incoming
        .iter()
        .map(|commit| commit.subject.as_str())
        .collect();
    assert_eq!(waiting, ["Add a control"]);
    assert_eq!(view.incoming_changes.len(), 1);
    assert_eq!(view.incoming_changes[0].path, "code/est.R");
    assert_eq!(view.incoming_changes[0].authors, ["A. Rivera"]);

    // The journal pages through every commit, newest first.
    let page = page_at(&mine, 0);
    let all: Vec<&str> = page
        .commits
        .iter()
        .map(|commit| commit.subject.as_str())
        .collect();
    assert_eq!(all, ["Rewrite section two", "Start the paper"]);
    assert!(!page.more);
    assert!(page_at(&mine, 2).commits.is_empty());
}

/// A remote, the researcher's clone with a first commit pushed, and a
/// coauthor's clone of it.
fn two_clones(temp: &Path) -> (PathBuf, PathBuf) {
    let remote = temp.join("remote.git");
    fs::create_dir(&remote).unwrap();
    git(&remote, OKAFOR, NOVEMBER, &["init", "-q", "--bare"]);
    let url = remote.to_str().unwrap();
    git(temp, OKAFOR, NOVEMBER, &["clone", "-q", url, "mine"]);
    let mine = temp.join("mine");
    git(&mine, OKAFOR, NOVEMBER, &["config", "user.name", OKAFOR.0]);
    git(&mine, OKAFOR, NOVEMBER, &["config", "user.email", OKAFOR.1]);
    fs::write(mine.join("paper.tex"), paper(&[])).unwrap();
    commit_all(&mine, OKAFOR, NOVEMBER, "Start the paper");
    git(&mine, OKAFOR, NOVEMBER, &["push", "-q", "origin", "main"]);
    git(temp, RIVERA, NOVEMBER, &["clone", "-q", url, "theirs"]);
    (mine, temp.join("theirs"))
}

const BEFORE_THE_VISIT: &str = "2026-11-28T15:00:00Z";
const VISIT: &str = "2026-12-01T00:00:00Z";

#[test]
fn a_coauthor_commit_made_before_the_visit_and_pulled_after_it_is_listed() {
    let temp = tempfile::tempdir().unwrap();
    let (mine, theirs) = two_clones(temp.path());
    // Committed before the visit, pushed and pulled after it.
    fs::write(
        theirs.join("paper.tex"),
        paper(&[(3, "line three, theirs")]),
    )
    .unwrap();
    commit_all(&theirs, RIVERA, BEFORE_THE_VISIT, "Rewrite section one");
    git(&theirs, RIVERA, DECEMBER, &["push", "-q", "origin", "main"]);
    git(
        &mine,
        OKAFOR,
        DECEMBER,
        &["pull", "-q", "--ff-only", "origin", "main"],
    );

    let view = since_at(&mine, VISIT).unwrap();
    let subjects: Vec<&str> = view.commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["Rewrite section one"]);
    let start = git(&mine, OKAFOR, NOW, &["rev-parse", "HEAD~1"]);
    assert_eq!(view.base.as_deref(), Some(start.as_str()));
    let tex = view.changes.iter().find(|c| c.path == "paper.tex").unwrap();
    assert_eq!(tex.authors, ["A. Rivera"]);
    assert_eq!(tex.hunks.iter().map(|h| h.line).collect::<Vec<_>>(), [3]);
}

#[test]
fn a_coauthor_commit_merged_after_the_visit_keeps_its_author() {
    let temp = tempfile::tempdir().unwrap();
    let (mine, theirs) = two_clones(temp.path());
    fs::write(theirs.join("paper.tex"), paper(&[(9, "line nine, theirs")])).unwrap();
    commit_all(&theirs, RIVERA, BEFORE_THE_VISIT, "Rewrite the conclusion");
    git(&theirs, RIVERA, DECEMBER, &["push", "-q", "origin", "main"]);
    // The researcher's own commit after the visit, then a merge.
    fs::write(mine.join("paper.tex"), paper(&[(2, "line two, mine")])).unwrap();
    commit_all(
        &mine,
        OKAFOR,
        "2026-12-02T10:00:00Z",
        "Tighten the introduction",
    );
    git(&mine, OKAFOR, DECEMBER, &["fetch", "-q", "origin"]);
    git(
        &mine,
        OKAFOR,
        DECEMBER,
        &["merge", "-q", "--no-edit", "origin/main"],
    );

    let view = since_at(&mine, VISIT).unwrap();
    let mut subjects: Vec<(&str, bool)> = view
        .commits
        .iter()
        .map(|c| (c.subject.as_str(), c.mine))
        .collect();
    subjects.sort();
    assert_eq!(
        subjects,
        [
            ("Merge remote-tracking branch 'origin/main'", true),
            ("Rewrite the conclusion", false),
            ("Tighten the introduction", true),
        ]
    );
    let tex = view.changes.iter().find(|c| c.path == "paper.tex").unwrap();
    assert!(tex.authors.contains(&"A. Rivera".to_owned()));
    let mut lines: Vec<u32> = tex.hunks.iter().map(|h| h.line).collect();
    lines.sort();
    assert_eq!(lines, [2, 9]);
}

#[test]
fn a_clone_made_after_the_visit_falls_back_to_commit_dates() {
    let temp = tempfile::tempdir().unwrap();
    let (mine, _) = two_clones(temp.path());
    let start = git(&mine, OKAFOR, NOW, &["rev-parse", "HEAD"]);
    // A clone made in December has no reflog from before the visit.
    let url = temp.path().join("remote.git");
    git(
        temp.path(),
        RIVERA,
        DECEMBER,
        &["clone", "-q", url.to_str().unwrap(), "late"],
    );
    let late = temp.path().join("late");
    fs::write(late.join("notes.md"), "to do\n").unwrap();
    commit_all(&late, RIVERA, NOW, "Add notes");
    let view = since_at(&late, VISIT).unwrap();
    let subjects: Vec<&str> = view.commits.iter().map(|c| c.subject.as_str()).collect();
    assert_eq!(subjects, ["Add notes"]);
    assert_eq!(view.base.as_deref(), Some(start.as_str()));
}

#[test]
fn a_mailmap_makes_one_author_of_two_emails_and_names_the_researcher() {
    let temp = tempfile::tempdir().unwrap();
    let (mine, theirs) = two_clones(temp.path());
    let old = ("arivera", "a.rivera@old.example.org");
    fs::write(theirs.join("paper.tex"), paper(&[(4, "four")])).unwrap();
    commit_all(&theirs, old, DECEMBER, "From the old address");
    fs::write(theirs.join("paper.tex"), paper(&[(4, "four"), (6, "six")])).unwrap();
    commit_all(&theirs, RIVERA, DECEMBER, "From the new address");
    git(&theirs, RIVERA, DECEMBER, &["push", "-q", "origin", "main"]);
    git(
        &mine,
        OKAFOR,
        DECEMBER,
        &["pull", "-q", "--ff-only", "origin", "main"],
    );
    // The researcher commits from a second address that the mailmap claims.
    git(
        &mine,
        OKAFOR,
        DECEMBER,
        &["config", "user.email", "jo@home.example.org"],
    );
    fs::write(
        mine.join(".mailmap"),
        format!(
            "{} <{}> {} <{}>\n{} <{}> <jo@home.example.org>\n",
            RIVERA.0, RIVERA.1, old.0, old.1, OKAFOR.0, OKAFOR.1
        ),
    )
    .unwrap();
    fs::write(
        mine.join("paper.tex"),
        paper(&[(4, "four"), (6, "six"), (8, "eight")]),
    )
    .unwrap();
    commit_all(&mine, ("Jo", "jo@home.example.org"), NOW, "From home");

    let view = since_at(&mine, VISIT).unwrap();
    assert_eq!(view.you.as_deref(), Some(OKAFOR.0));
    let commits: Vec<(&str, &str, bool)> = view
        .commits
        .iter()
        .map(|c| (c.subject.as_str(), c.author.as_str(), c.mine))
        .collect();
    assert_eq!(
        commits,
        [
            ("From home", OKAFOR.0, true),
            ("From the new address", RIVERA.0, false),
            ("From the old address", RIVERA.0, false),
        ]
    );
    let tex = view.changes.iter().find(|c| c.path == "paper.tex").unwrap();
    assert_eq!(tex.authors, [OKAFOR.0, RIVERA.0]);
}

#[test]
fn a_folder_outside_git_has_no_history() {
    let temp = tempfile::tempdir().unwrap();
    let view = since_at(temp.path(), "2026-12-01T00:00:00Z").unwrap();
    assert!(!view.repository);
    assert!(view.changes.is_empty());
    assert!(!page_at(temp.path(), 0).repository);
    assert!(since_at(temp.path(), "last Thursday").is_err());
}

#[test]
fn uncommitted_work_from_before_the_visit_is_not_new() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, OKAFOR, NOVEMBER, &["init", "-q"]);
    for name in ["paper.tex", "code.R", "gone.tex"] {
        fs::write(dir.join(name), paper(&[])).unwrap();
    }
    commit_all(dir, OKAFOR, NOVEMBER, "Paper");
    let since = "2026-12-01T10:00:00Z";
    let visit = std::time::UNIX_EPOCH
        + std::time::Duration::from_secs(u64::try_from(seconds(since).unwrap()).unwrap());
    let day = std::time::Duration::from_secs(86_400);
    fs::write(dir.join("paper.tex"), paper(&[(2, "edited")])).unwrap();
    fs::write(dir.join("notes.md"), "notes").unwrap();
    // Also committed since the visit, with more edits on top.
    fs::write(dir.join("code.R"), paper(&[(3, "committed")])).unwrap();
    git(
        dir,
        OKAFOR,
        DECEMBER,
        &["commit", "-q", "-m", "Code", "code.R"],
    );
    fs::write(dir.join("code.R"), paper(&[(3, "edited")])).unwrap();
    for name in ["paper.tex", "notes.md", "code.R"] {
        let file = fs::File::options()
            .write(true)
            .open(dir.join(name))
            .unwrap();
        file.set_modified(visit - day).unwrap();
    }
    let changed = || -> Vec<String> {
        let view = since_at(dir, since).unwrap();
        view.changes.into_iter().map(|change| change.path).collect()
    };
    assert_eq!(changed(), ["code.R"]);

    let file = fs::File::options()
        .write(true)
        .open(dir.join("paper.tex"))
        .unwrap();
    file.set_modified(visit + day).unwrap();
    fs::remove_file(dir.join("gone.tex")).unwrap();
    assert_eq!(changed(), ["code.R", "gone.tex", "paper.tex"]);
}

#[test]
fn a_change_to_a_quarto_paper_says_where_it_is() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    git(dir, OKAFOR, NOVEMBER, &["init", "-q"]);
    git(dir, OKAFOR, NOVEMBER, &["config", "user.name", OKAFOR.0]);
    git(dir, OKAFOR, NOVEMBER, &["config", "user.email", OKAFOR.1]);
    fs::write(dir.join("paper.qmd"), paper(&[])).unwrap();
    fs::write(dir.join("data.csv"), paper(&[])).unwrap();
    commit_all(dir, OKAFOR, NOVEMBER, "Start the paper");
    fs::write(dir.join("paper.qmd"), paper(&[(7, "line seven, mine")])).unwrap();
    fs::write(dir.join("data.csv"), paper(&[(7, "line seven, mine")])).unwrap();
    let view = since_at(dir, "2026-12-01T00:00:00Z").unwrap();
    let hunks = |path: &str| -> Vec<u32> {
        view.changes
            .iter()
            .find(|change| change.path == path)
            .unwrap()
            .hunks
            .iter()
            .map(|hunk| hunk.line)
            .collect()
    };
    assert_eq!(hunks("paper.qmd"), [7]);
    assert!(hunks("data.csv").is_empty());
}
