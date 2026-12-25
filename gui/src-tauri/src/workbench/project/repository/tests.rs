use super::*;
#[test]
fn incoming_commits_follow_the_selected_destination_with_or_without_a_git_upstream() {
    let temp = tempfile::tempdir().unwrap();
    let git = |args: &[&str]| {
        let output = std::process::Command::new("git")
            .current_dir(temp.path())
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=fixture@example.invalid",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "--initial-branch=main"]);
    git(&["commit", "--allow-empty", "-m", "base"]);
    let base = git(&["rev-parse", "HEAD"]);
    let tree = git(&["rev-parse", "HEAD^{tree}"]);
    let incoming = git(&[
        "commit-tree",
        &tree,
        "-p",
        &base,
        "-m",
        "selected remote change",
    ]);
    git(&[
        "remote",
        "add",
        "origin",
        "https://example.invalid/origin.git",
    ]);
    git(&[
        "remote",
        "add",
        "other",
        "https://example.invalid/other.git",
    ]);
    git(&["update-ref", "refs/remotes/origin/main", &base]);
    git(&["update-ref", "refs/remotes/other/review", &incoming]);
    git(&["branch", "--set-upstream-to=origin/main", "main"]);
    git(&["config", "pipeline.remote", "other"]);
    git(&["config", "pipeline.remoteBranch", "review"]);
    git(&["config", "pipeline.localBranch", "main"]);
    for upstream in [true, false] {
        if !upstream {
            git(&["branch", "--unset-upstream"]);
        }
        let status = inspect(temp.path()).unwrap();
        assert_eq!(status.upstream.as_deref(), Some("other/review"));
        assert_eq!(status.behind, 1);
        assert_eq!(
            status
                .incoming
                .iter()
                .map(|c| c.sha.as_str())
                .collect::<Vec<_>>(),
            vec![incoming.as_str()]
        );
    }
    // Two more commits reach the remote branch, as a fetch would bring them.
    let before = inspect(temp.path()).unwrap();
    let direct = Git::open(temp.path()).unwrap();
    let read: &GitRunner<'_> = &|args| direct.read(args);
    assert_eq!(arrived_since(&before, read), None);
    let second = git(&["commit-tree", &tree, "-p", &incoming, "-m", "Add table 3"]);
    let third = git(&["commit-tree", &tree, "-p", &second, "-m", "Fix the seed"]);
    git(&["update-ref", "refs/remotes/other/review", &third]);
    let arrived = arrived_since(&before, read).unwrap();
    assert_eq!(arrived.upstream, "other/review");
    assert_eq!(arrived.count, 2);
    assert_eq!(
        arrived
            .commits
            .iter()
            .map(|c| c.subject.as_str())
            .collect::<Vec<_>>(),
        ["Fix the seed", "Add table 3"]
    );
    // Merging what arrived does not make it arrive again.
    git(&["merge", "--ff-only", "other/review"]);
    assert_eq!(arrived_since(&inspect(temp.path()).unwrap(), read), None);
}
#[cfg(unix)]
use std::process::Command;

#[cfg(unix)]
fn run(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .args([
            "-c",
            "user.name=Ada Author",
            "-c",
            "user.email=ada@example.org",
        ])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&status.stderr)
    );
}

#[test]
fn remote_urls_reduce_to_host_owner_and_name_without_credentials() {
    for url in [
        "git@github.com:mdroste/minwage.git",
        "https://github.com/mdroste/minwage",
        "https://someone:ghp_secret@github.com/mdroste/minwage.git",
        "ssh://git@github.com:22/mdroste/minwage.git",
    ] {
        let remote = parse_remote("origin", url).unwrap();
        assert_eq!(
            (
                remote.host.as_str(),
                remote.owner.as_str(),
                remote.repo.as_str()
            ),
            ("github.com", "mdroste", "minwage"),
            "{url}"
        );
        assert_eq!(
            remote.web_url.as_deref(),
            Some("https://github.com/mdroste/minwage")
        );
        assert!(!serde_json::to_string(&remote).unwrap().contains("secret"));
    }
    let bitbucket = parse_remote("origin", "git@bitbucket.org:lab-team/minwage.git").unwrap();
    assert_eq!(bitbucket.provider.as_deref(), Some("bitbucket"));
    assert_eq!(
        bitbucket.web_url.as_deref(),
        Some("https://bitbucket.org/lab-team/minwage")
    );
    // Bitbucket takes SSH at its own host; its pages stay at bitbucket.org.
    let moved = parse_remote("origin", "git@ssh.bitbucket.org:lab-team/minwage.git").unwrap();
    assert_eq!(moved.host, "ssh.bitbucket.org");
    assert_eq!(moved.provider, bitbucket.provider);
    assert_eq!(moved.web_url, bitbucket.web_url);
    // Overleaf projects have a known browser URL, independent of Git auth.
    let overleaf = parse_remote("origin", "https://git.overleaf.com/64f0c0ffee").unwrap();
    assert_eq!(overleaf.host, "git.overleaf.com");
    assert_eq!(
        overleaf.web_url.as_deref(),
        Some("https://www.overleaf.com/project/64f0c0ffee")
    );
    assert!(parse_remote("origin", "/srv/git/local.git").is_none());
    assert!(parse_remote("origin", "https://github.com/a/b?x=<script>").is_none());
}

#[test]
fn porcelain_status_counts_changes_and_reads_branch_tracking() {
    let status = parse_status(
        "# branch.oid 1111111111111111111111111111111111111111\0\
         # branch.head main\0\
         # branch.upstream origin/main\0\
         # branch.ab +2 -3\0\
         1 .M N... 100644 100644 100644 aaa bbb paper/main.tex\0\
         2 R. N... 100644 100644 100644 aaa bbb R100 analysis/new name.do\0\
         1 this old name looks like an entry.do\0\
         u UU N... 100644 100644 100644 100644 aaa bbb ccc output/table4.tex\0\
         ? data/scratch.csv\0\
         ! ignored.log\0",
    );
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert_eq!(status.upstream.as_deref(), Some("origin/main"));
    assert_eq!((status.ahead, status.behind), (2, 3));
    assert_eq!(
        (status.changed, status.conflicts, status.untracked),
        (2, 1, 1)
    );
    assert_eq!(
        status.changed_paths,
        [
            "paper/main.tex",
            "analysis/new name.do",
            "output/table4.tex",
            "data/scratch.csv"
        ]
    );
    let detached = parse_status("# branch.oid (initial)\0# branch.head (detached)\0");
    assert_eq!((detached.head, detached.branch), (None, None));
}

#[cfg(unix)]
#[test]
fn a_folder_outside_any_repository_has_no_status() {
    let temp = tempfile::tempdir().unwrap();
    assert!(inspect(temp.path()).is_none());
    assert!(fetch(temp.path()).is_err());
}

#[cfg(unix)]
#[test]
fn inspects_a_clone_and_sees_coauthor_commits_only_after_an_explicit_fetch() {
    let temp = tempfile::tempdir().unwrap();
    let remote = temp.path().join("remote.git");
    let mine = temp.path().join("mine");
    let theirs = temp.path().join("theirs");
    fs::create_dir(&remote).unwrap();
    run(&remote, &["init", "--bare", "--initial-branch=main"]);
    run(temp.path(), &["clone", remote.to_str().unwrap(), "mine"]);
    fs::write(mine.join("paper.tex"), "Draft one").unwrap();
    run(&mine, &["add", "."]);
    run(&mine, &["commit", "-m", "First draft"]);
    run(&mine, &["push", "-u", "origin", "HEAD:main"]);

    // A coauthor pushes; the local clone has not looked yet.
    run(temp.path(), &["clone", remote.to_str().unwrap(), "theirs"]);
    fs::write(theirs.join("paper.tex"), "Draft two").unwrap();
    run(&theirs, &["commit", "-am", "Tighten the introduction"]);
    run(&theirs, &["push", "origin", "HEAD:main"]);

    fs::write(mine.join("notes.txt"), "scratch").unwrap();
    fs::write(mine.join("paper.tex"), "Draft one, edited").unwrap();
    let before = inspect(&mine).unwrap();
    assert_eq!(before.branch.as_deref(), Some("main"));
    assert_eq!(before.upstream.as_deref(), Some("origin/main"));
    assert_eq!((before.changed, before.untracked), (1, 1));
    assert_eq!((before.ahead, before.behind), (0, 0));
    assert_eq!(before.commits.len(), 1);
    assert_eq!(before.commits[0].subject, "First draft");
    assert_eq!(before.commits[0].author, "Ada Author");

    let mut arrived = None;
    let after = fetch_reporting(&mine, &mut arrived).unwrap();
    let arrived = arrived.unwrap();
    assert_eq!(
        (arrived.upstream.as_str(), arrived.count),
        ("origin/main", 1)
    );
    assert_eq!(arrived.commits[0].subject, "Tighten the introduction");
    assert_eq!(after.behind, 1);
    assert_eq!(after.incoming.len(), 1);
    assert_eq!(after.incoming[0].subject, "Tighten the introduction");
    assert!(after.fetched_at.is_some());
    // Fetching never touches the working tree or the local branch.
    assert_eq!(
        fs::read_to_string(mine.join("paper.tex")).unwrap(),
        "Draft one, edited"
    );
    assert_eq!(after.head, before.head);
}
