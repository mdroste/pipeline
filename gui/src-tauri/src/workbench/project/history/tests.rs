//! History read from real repositories made for each test.

use super::*;
use std::fs;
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

#[test]
fn a_folder_outside_git_has_no_history() {
    let temp = tempfile::tempdir().unwrap();
    let view = since_at(temp.path(), "2026-12-01T00:00:00Z").unwrap();
    assert!(!view.repository);
    assert!(view.changes.is_empty());
    assert!(!page_at(temp.path(), 0).repository);
    assert!(since_at(temp.path(), "last Thursday").is_err());
}
