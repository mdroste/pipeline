//! A file Git isn't tracking survives every action that would write over it,
//! with real Git.
use super::actions::{Action, ConflictChoice};
use super::tests::{act, clones, commit_paths, identity, ready, sh, Clones};
use super::*;

const CODE: &str = "git_files_in_the_way";

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap()
}

/// Both clones ignore `output/`, the coauthor's as well as mine.
fn ignoring_output() -> Clones {
    let c = clones();
    write(&c.mine, ".gitignore", "output/\n*.pdf\n");
    sh(&c.mine, &["add", ".gitignore"]);
    sh(&c.mine, &["commit", "-m", "Ignore results"]);
    sh(&c.mine, &["push", "origin", "main"]);
    sh(&c.theirs, &["pull", "origin", "main"]);
    c
}

/// The coauthor adds files Git ignores and pushes them.
fn coauthor_adds(c: &Clones, files: &[&str]) {
    for file in files {
        write(&c.theirs, file, "coauthor\n");
        sh(&c.theirs, &["add", "--force", "--", file]);
    }
    sh(&c.theirs, &["commit", "-m", "Add results"]);
    sh(&c.theirs, &["push", "origin", "main"]);
}

fn my_commit(c: &Clones) {
    write(&c.mine, "notes.md", "mine\n");
    act(&c.mine, commit_paths(&["notes.md"], "My notes")).unwrap();
}

fn refused(root: &Path, action: Action) -> String {
    let head = sh(root, &["rev-parse", "HEAD"]);
    let branch = sh(root, &["rev-parse", "--abbrev-ref", "HEAD"]);
    let Err(error) = act(root, action) else {
        panic!("the action went ahead");
    };
    assert_eq!(error.code, CODE, "{}", error.message);
    assert!(
        error.message.contains("no copy to go back to"),
        "{}",
        error.message
    );
    assert_eq!(sh(root, &["rev-parse", "HEAD"]), head);
    assert_eq!(sh(root, &["rev-parse", "--abbrev-ref", "HEAD"]), branch);
    error.message
}

fn switch_to(name: &str) -> Action {
    Action::SwitchBranch { name: name.into() }
}

#[test]
fn a_pull_names_an_ignored_file_it_would_write_over_and_leaves_it() {
    for diverged in [false, true] {
        let c = ignoring_output();
        coauthor_adds(&c, &["output/table1.tex", "output/table2.tex"]);
        if diverged {
            my_commit(&c);
        }
        write(&c.mine, "output/table1.tex", "my own results\n");
        write(&c.mine, "output/other.log", "mine\n");

        let error = perform(&c.mine, Action::Pull, &mut None).expect_err("the pull went ahead");

        assert_eq!(error.code, CODE);
        assert_eq!(
            error.message,
            "This pull would write over a file that isn't in Git, so there would be no copy to \
             go back to: output/table1.tex. Nothing was merged. Move or rename it, then try again."
        );
        assert_eq!(read(&c.mine, "output/table1.tex"), "my own results\n");
        assert!(!c.mine.join("output/table2.tex").exists());
        // The first step still ran, so the page knows what is waiting.
        assert_eq!(ready(&c.mine).status.behind, 1);

        fs::rename(
            c.mine.join("output/table1.tex"),
            c.mine.join("output/table1-mine.tex"),
        )
        .unwrap();
        act(&c.mine, Action::Pull).unwrap();
        assert_eq!(read(&c.mine, "output/table1.tex"), "coauthor\n");
        assert_eq!(read(&c.mine, "output/table1-mine.tex"), "my own results\n");
        assert_eq!(ready(&c.mine).status.behind, 0);
    }
}

#[test]
fn a_pull_that_touches_nothing_of_mine_goes_ahead() {
    let c = ignoring_output();
    // Not something a coauthor changed, so nothing would write over it.
    write(&c.mine, "output/table9.tex", "mine\n");
    write(&c.mine, "new.txt", "untracked\n");
    // Finder and Explorer write these again by themselves.
    write(&c.mine, ".gitignore", "output/\n*.pdf\n.DS_Store\n");
    act(&c.mine, commit_paths(&[".gitignore"], "Ignore more")).unwrap();
    write(&c.mine, ".DS_Store", "mine\n");
    coauthor_adds(&c, &["output/table1.tex", ".DS_Store"]);
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "output/table9.tex"), "mine\n");
    assert_eq!(read(&c.mine, "output/table1.tex"), "coauthor\n");
    // Tracked now, so a later change to it arrives like any other.
    write(&c.theirs, "output/table1.tex", "coauthor again\n");
    sh(&c.theirs, &["commit", "-am", "Update"]);
    sh(
        &c.theirs,
        &["pull", "--no-rebase", "--no-edit", "origin", "main"],
    );
    sh(&c.theirs, &["push", "origin", "main"]);
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "output/table1.tex"), "coauthor again\n");
}

#[test]
fn a_file_i_stopped_tracking_is_kept_when_a_coauthor_changes_it() {
    let c = ignoring_output();
    coauthor_adds(&c, &["output/table1.tex"]);
    act(&c.mine, Action::Pull).unwrap();
    sh(&c.mine, &["rm", "--cached", "output/table1.tex"]);
    sh(&c.mine, &["commit", "-m", "Stop tracking results"]);
    write(&c.mine, "output/table1.tex", "my own results\n");
    write(&c.theirs, "output/table1.tex", "coauthor again\n");
    sh(&c.theirs, &["commit", "-am", "Update results"]);
    sh(&c.theirs, &["push", "origin", "main"]);
    let message = refused(&c.mine, Action::Pull);
    assert!(message.contains("output/table1.tex"), "{message}");
    assert_eq!(read(&c.mine, "output/table1.tex"), "my own results\n");
    assert_eq!(ready(&c.mine).operation, None);
}

#[test]
fn switching_keeps_an_ignored_file_on_a_local_or_a_new_tracking_branch() {
    let c = ignoring_output();
    sh(&c.theirs, &["switch", "-c", "results"]);
    write(&c.theirs, "output/table1.tex", "coauthor\n");
    sh(&c.theirs, &["add", "--force", "output/table1.tex"]);
    sh(&c.theirs, &["commit", "-m", "Track results"]);
    sh(&c.theirs, &["push", "origin", "results"]);
    act(&c.mine, Action::Fetch).unwrap();
    write(&c.mine, "output/table1.tex", "my own results\n");

    let message = refused(&c.mine, switch_to("results"));
    assert_eq!(
        message,
        "Switching to results would write over a file that isn't in Git, so there would be no \
         copy to go back to: output/table1.tex. Your files and branch are as they were. Move or \
         rename it, then try again."
    );
    assert!(ready(&c.mine)
        .branches
        .iter()
        .all(|branch| branch.name != "results" || branch.remote_ref.is_some()));
    // The same with the branch already here.
    sh(&c.mine, &["branch", "results", "origin/results"]);
    refused(&c.mine, switch_to("results"));
    assert_eq!(read(&c.mine, "output/table1.tex"), "my own results\n");

    fs::remove_file(c.mine.join("output/table1.tex")).unwrap();
    act(&c.mine, switch_to("results")).unwrap();
    assert_eq!(read(&c.mine, "output/table1.tex"), "coauthor\n");
    act(&c.mine, switch_to("main")).unwrap();
}

#[test]
fn switching_before_the_first_commit_keeps_what_is_in_the_folder() {
    let c = clones();
    let fresh = c.mine.parent().unwrap().join("fresh");
    fs::create_dir(&fresh).unwrap();
    sh(&fresh, &["init", "--initial-branch=start"]);
    identity(&fresh);
    let url = sh(&c.mine, &["remote", "get-url", "origin"]);
    sh(&fresh, &["remote", "add", "origin", &url]);
    sh(&fresh, &["fetch", "origin"]);
    write(&fresh, ".gitignore", "*.tex\n");
    write(&fresh, "paper.tex", "my own draft\n");
    let error = act(&fresh, switch_to("main")).err().unwrap();
    assert_eq!(error.code, CODE, "{}", error.message);
    assert_eq!(read(&fresh, "paper.tex"), "my own draft\n");
    fs::remove_file(fresh.join("paper.tex")).unwrap();
    act(&fresh, switch_to("main")).unwrap();
}

#[test]
fn a_folder_where_a_file_is_expected_and_the_reverse_are_both_kept() {
    // The coauthor's file `output` would replace my folder of ignored files.
    let c = ignoring_output();
    coauthor_adds(&c, &["output"]);
    write(&c.mine, "output/logs/run.log", "my log\n");
    let message = refused(&c.mine, Action::Pull);
    assert!(message.contains(": output/logs/run.log."), "{message}");
    assert_eq!(read(&c.mine, "output/logs/run.log"), "my log\n");
    // Folders with nothing in them hold nothing to lose.
    fs::remove_file(c.mine.join("output/logs/run.log")).unwrap();
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "output"), "coauthor\n");

    // The coauthor's folder would replace my file, or my link to a folder.
    let c = clones();
    write(&c.mine, ".gitignore", "results\n");
    act(&c.mine, commit_paths(&[".gitignore"], "Ignore")).unwrap();
    coauthor_adds(&c, &["results/a.tex", "results/b.tex"]);
    write(&c.mine, "results", "my notes\n");
    let message = refused(&c.mine, Action::Pull);
    assert!(message.contains("a file that isn't"), "{message}");
    assert!(message.contains(": results."), "{message}");
    assert_eq!(read(&c.mine, "results"), "my notes\n");
    fs::remove_file(c.mine.join("results")).unwrap();
    let elsewhere = c.mine.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, c.mine.join("results")).unwrap();
    let message = refused(&c.mine, Action::Pull);
    assert!(message.contains(": results."), "{message}");
    assert_eq!(fs::read_link(c.mine.join("results")).unwrap(), elsewhere);
}

#[test]
fn names_with_spaces_and_accents_and_files_outside_the_project_folder_count() {
    let c = clones();
    write(&c.mine, ".gitignore", "*.tex\n");
    write(&c.mine, "papers/one/notes.md", "n\n");
    act(&c.mine, commit_paths(&[".gitignore", "papers"], "Papers")).unwrap();
    act(&c.mine, Action::Push).unwrap();
    sh(&c.theirs, &["pull", "origin", "main"]);
    coauthor_adds(&c, &["papers/one/Résumé final.tex", "shared data/été.tex"]);
    let project = c.mine.join("papers/one");
    write(&project, "Résumé final.tex", "mine\n");
    write(&c.mine, "shared data/été.tex", "mine\n");
    let message = refused(&project, Action::Pull);
    assert!(message.contains("2 files that aren't"), "{message}");
    // Named from the project folder, or in full when it lies outside.
    assert!(message.contains(": Résumé final.tex, /"), "{message}");
    assert!(message.contains("/mine/shared data/été.tex."), "{message}");
    assert_eq!(read(&project, "Résumé final.tex"), "mine\n");
    assert_eq!(read(&c.mine, "shared data/été.tex"), "mine\n");
}

#[test]
fn a_file_renamed_only_in_case_is_still_the_tracked_file() {
    let c = clones();
    sh(&c.theirs, &["mv", "paper.tex", "Paper.tex"]);
    sh(&c.theirs, &["commit", "-m", "Rename"]);
    sh(&c.theirs, &["push", "origin", "main"]);
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "Paper.tex"), "line one\nline two\n");
    // An ignored file under another case is the same file on most Macs and PCs.
    if !c.mine.join("PAPER.TEX").exists() {
        return;
    }
    write(&c.mine, ".gitignore", "output/\n");
    act(&c.mine, commit_paths(&[".gitignore"], "Ignore")).unwrap();
    coauthor_adds(&c, &["Output/Table1.tex"]);
    write(&c.mine, "output/table1.tex", "mine\n");
    refused(&c.mine, Action::Pull);
    assert_eq!(read(&c.mine, "output/table1.tex"), "mine\n");
}

#[test]
fn thousands_of_files_are_counted_and_a_few_are_named() {
    let c = ignoring_output();
    for n in 0..3000 {
        write(&c.theirs, &format!("output/{n:04}.csv"), "coauthor\n");
        write(&c.mine, &format!("output/{n:04}.csv"), "mine\n");
    }
    sh(&c.theirs, &["add", "--force", "output"]);
    sh(&c.theirs, &["commit", "-m", "Add results"]);
    sh(&c.theirs, &["push", "origin", "main"]);
    let message = refused(&c.mine, Action::Pull);
    assert!(message.contains("3,000 files that aren't"), "{message}");
    assert!(
        message.contains(
            "output/0000.csv, output/0001.csv, output/0002.csv, output/0003.csv, \
             output/0004.csv, and 2,995 more."
        ),
        "{message}"
    );
    assert_eq!(read(&c.mine, "output/2999.csv"), "mine\n");
}

#[test]
fn a_new_submodule_is_not_stopped_by_a_folder_git_would_leave_alone() {
    let c = clones();
    let library = c.mine.parent().unwrap().join("library.git");
    sh(
        c.mine.parent().unwrap(),
        &["clone", "--bare", c.mine.to_str().unwrap(), "library.git"],
    );
    let add = |root: &Path| {
        sh(
            root,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                library.to_str().unwrap(),
                "library",
            ],
        );
    };
    add(&c.theirs);
    sh(&c.theirs, &["commit", "-m", "Add the library"]);
    sh(&c.theirs, &["push", "origin", "main"]);
    write(&c.mine, ".gitignore", "library\n");
    act(&c.mine, commit_paths(&[".gitignore"], "Ignore")).unwrap();
    write(&c.mine, "library/mine.txt", "mine\n");
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "library/mine.txt"), "mine\n");
}

/// Both sides changed `paper.tex`, and the coauthor stopped tracking my table.
fn results_no_longer_tracked() -> Clones {
    let c = clones();
    write(&c.mine, "output/table1.tex", "committed\n");
    act(&c.mine, commit_paths(&["output"], "Results")).unwrap();
    act(&c.mine, Action::Push).unwrap();
    sh(&c.theirs, &["pull", "origin", "main"]);
    sh(&c.theirs, &["rm", "-r", "output"]);
    write(&c.theirs, ".gitignore", "output/\n");
    write(&c.theirs, "paper.tex", "their line\nline two\n");
    sh(&c.theirs, &["add", "-A"]);
    sh(&c.theirs, &["commit", "-m", "Stop tracking results"]);
    sh(&c.theirs, &["push", "origin", "main"]);
    write(&c.mine, "paper.tex", "my line\nline two\n");
    act(&c.mine, commit_paths(&["paper.tex"], "My edit")).unwrap();
    c
}

#[test]
fn abandoning_a_merge_or_a_rebase_keeps_results_made_since_it_started() {
    for operation in ["merge", "rebase"] {
        let c = results_no_longer_tracked();
        if operation == "merge" {
            act(&c.mine, Action::Pull).unwrap();
        } else {
            // The page starts no rebase, but it can abandon one from a terminal.
            let stopped = std::process::Command::new("git")
                .args(["pull", "--rebase", "origin", "main"])
                .current_dir(&c.mine)
                .output()
                .unwrap();
            assert!(!stopped.status.success());
        }
        assert_eq!(ready(&c.mine).operation.as_deref(), Some(operation));
        // A new run writes where the committed table was.
        write(&c.mine, "output/table1.tex", "new results\n");

        let message = refused(&c.mine, Action::AbortOperation);

        assert!(
            message.starts_with(&format!(
                "Aborting this {operation} would delete or write over a file"
            )),
            "{message}"
        );
        assert!(message.contains(": output/table1.tex."), "{message}");
        assert_eq!(read(&c.mine, "output/table1.tex"), "new results\n");
        assert_eq!(ready(&c.mine).operation.as_deref(), Some(operation));
        fs::rename(c.mine.join("output/table1.tex"), c.mine.join("kept.tex")).unwrap();
        act(&c.mine, Action::AbortOperation).unwrap();
        assert_eq!(ready(&c.mine).operation, None);
        assert_eq!(read(&c.mine, "output/table1.tex"), "committed\n");
        assert_eq!(read(&c.mine, "paper.tex"), "my line\nline two\n");
    }
}

#[test]
fn restoring_a_deleted_file_keeps_a_file_that_took_its_folders_place() {
    let c = clones();
    write(&c.mine, "output/table1.tex", "committed\n");
    write(&c.mine, ".gitignore", "/output\n");
    sh(&c.mine, &["add", "--force", "output", ".gitignore"]);
    sh(&c.mine, &["commit", "-m", "Results"]);
    fs::remove_dir_all(c.mine.join("output")).unwrap();
    write(&c.mine, "output", "my notes\n");
    write(&c.mine, "paper.tex", "edited\n");
    let discard = || Action::Discard {
        paths: vec!["output/table1.tex".into(), "paper.tex".into()],
    };
    let message = refused(&c.mine, discard());
    assert!(message.contains(": output."), "{message}");
    assert_eq!(read(&c.mine, "output"), "my notes\n");
    // Nothing else in the selection was discarded either.
    assert_eq!(read(&c.mine, "paper.tex"), "edited\n");
    fs::remove_file(c.mine.join("output")).unwrap();
    act(&c.mine, discard()).unwrap();
    assert_eq!(read(&c.mine, "output/table1.tex"), "committed\n");
}

#[test]
fn choosing_a_side_keeps_a_folder_that_took_the_files_place() {
    let c = clones();
    for (clone, line) in [(&c.theirs, "their line\n"), (&c.mine, "my line\n")] {
        write(clone, "paper.tex", line);
        act(clone, commit_paths(&["paper.tex"], "Edit")).unwrap();
        let _ = act(clone, Action::Push);
    }
    act(&c.mine, Action::Pull).unwrap();
    fs::remove_file(c.mine.join("paper.tex")).unwrap();
    write(&c.mine, "paper.tex/section1.tex", "split by hand\n");
    let message = refused(
        &c.mine,
        Action::Resolve {
            path: "paper.tex".into(),
            choice: ConflictChoice::Theirs,
        },
    );
    assert!(message.contains(": paper.tex/section1.tex."), "{message}");
    assert_eq!(read(&c.mine, "paper.tex/section1.tex"), "split by hand\n");
}

/// Commits everything at a set time, for histories whose order matters.
fn commit_at(dir: &Path, time: u32, message: &str) {
    sh(dir, &["add", "--all"]);
    let done = std::process::Command::new("git")
        .args(["commit", "--allow-empty", "-m", message])
        .env("GIT_COMMITTER_DATE", format!("{time} +0000"))
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(done.success());
}

#[test]
fn a_coauthors_file_does_not_follow_a_folder_i_renamed_onto_mine() {
    for conflict in [false, true] {
        let c = clones();
        write(&c.mine, "out/a.tex", "a\n");
        write(&c.mine, "out/b.tex", "b\n");
        write(&c.mine, ".gitignore", "table5.tex\n");
        act(&c.mine, commit_paths(&["out", ".gitignore"], "Tables")).unwrap();
        act(&c.mine, Action::Push).unwrap();
        sh(&c.theirs, &["pull", "origin", "main"]);
        if conflict {
            write(&c.theirs, "paper.tex", "their line\nline two\n");
        }
        coauthor_adds(
            &c,
            &["out/table5.tex", "paper.tex"][..if conflict { 2 } else { 1 }],
        );
        sh(&c.mine, &["mv", "out", "results"]);
        if conflict {
            write(&c.mine, "paper.tex", "my line\nline two\n");
        }
        sh(&c.mine, &["commit", "-am", "Rename the folder"]);
        write(&c.mine, "results/table5.tex", "my own results\n");

        act(&c.mine, Action::Pull).unwrap();

        assert_eq!(read(&c.mine, "results/table5.tex"), "my own results\n");
        assert_eq!(read(&c.mine, "out/table5.tex"), "coauthor\n");
        let operation = ready(&c.mine).operation;
        assert_eq!(operation.is_some(), conflict, "{operation:?}");
        if conflict {
            act(&c.mine, Action::AbortOperation).unwrap();
            assert_eq!(read(&c.mine, "results/table5.tex"), "my own results\n");
        }
    }
}

#[test]
fn every_commit_a_merge_compares_with_counts() {
    // Both sides merged the other's first commit, so the merge has two bases. Git
    // names the newer one first, and only the older one shows what will be written.
    for mine_is_newer in [false, true] {
        let c = clones();
        let (me, them) = if mine_is_newer {
            (2_000_000_002, 2_000_000_001)
        } else {
            (2_000_000_001, 2_000_000_002)
        };
        write(&c.mine, "table.csv", "first\n");
        commit_at(&c.mine, 2_000_000_000, "Table");
        sh(&c.mine, &["push", "origin", "main"]);
        sh(&c.theirs, &["pull", "origin", "main"]);
        // I stop tracking the table; the coauthor changes it.
        fs::remove_file(c.mine.join("table.csv")).unwrap();
        write(&c.mine, ".gitignore", "table.csv\n");
        commit_at(&c.mine, me, "Stop tracking the table");
        write(&c.theirs, "table.csv", "second\n");
        commit_at(&c.theirs, them, "Change the table");
        let theirs = c.theirs.to_str().unwrap();
        let mine = c.mine.to_str().unwrap();
        sh(&c.mine, &["fetch", theirs, "main:refs/heads/seen"]);
        sh(&c.theirs, &["fetch", mine, "main:refs/heads/seen"]);
        // Each keeps its own version of the table.
        for clone in [&c.mine, &c.theirs] {
            sh(clone, &["merge", "--strategy=ours", "--no-edit", "seen"]);
        }
        sh(&c.theirs, &["push", "origin", "main"]);
        act(&c.mine, Action::Fetch).unwrap();
        let bases = sh(&c.mine, &["merge-base", "--all", "HEAD", "origin/main"]);
        assert_eq!(bases.lines().count(), 2, "{bases}");
        write(&c.mine, "table.csv", "my own numbers\n");

        let message = refused(&c.mine, Action::Pull);

        assert!(message.contains(": table.csv."), "{message}");
        assert_eq!(read(&c.mine, "table.csv"), "my own numbers\n");
    }
}

#[test]
fn a_file_that_already_holds_what_git_would_write_stops_nothing() {
    let c = clones();
    let m = &c.mine;
    write(m, ".gitignore", "*.pdf\n");
    act(m, commit_paths(&[".gitignore"], "Ignore")).unwrap();
    act(
        m,
        Action::CreateBranch {
            name: "submitted".into(),
        },
    )
    .unwrap();
    write(m, "paper.pdf", "built\n");
    write(m, "figures/plot 1.pdf", "plot\n");
    sh(m, &["add", "--force", "paper.pdf", "figures"]);
    sh(m, &["commit", "-m", "Submitted version"]);
    act(m, switch_to("main")).unwrap();
    // The same build again, now ignored.
    write(m, "paper.pdf", "built\n");
    write(m, "figures/plot 1.pdf", "plot\n");
    act(m, switch_to("submitted")).unwrap();
    assert!(ready(m).files.is_empty());
    act(m, switch_to("main")).unwrap();
    // As long as before, but another build.
    write(m, "paper.pdf", "BUILT\n");
    write(m, "figures/plot 1.pdf", "plot\n");
    let message = refused(m, switch_to("submitted"));
    assert!(message.contains("a file that isn't in Git"), "{message}");
    assert!(message.contains(": paper.pdf."), "{message}");
    assert_eq!(read(m, "paper.pdf"), "BUILT\n");
    // Git refuses a file it doesn't ignore whatever it holds, so this names it.
    fs::remove_file(m.join("paper.pdf")).unwrap();
    fs::remove_file(m.join("figures/plot 1.pdf")).unwrap();
    write(m, ".gitignore", "*.aux\n");
    act(m, commit_paths(&[".gitignore"], "Ignore less")).unwrap();
    write(m, "paper.pdf", "built\n");
    let message = refused(m, switch_to("submitted"));
    assert!(message.contains(": paper.pdf."), "{message}");

    // A pull that brings what is already there.
    let c = ignoring_output();
    coauthor_adds(&c, &["output/table1.tex"]);
    my_commit(&c);
    write(&c.mine, "output/table1.tex", "coauthor\n");
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "output/table1.tex"), "coauthor\n");
}

#[test]
fn files_outside_a_sparse_checkout_stop_only_what_would_write_them() {
    let start = || {
        let c = clones();
        write(&c.mine, "code/run.do", "run\n");
        write(&c.mine, "data/old.csv", "old\n");
        write(&c.mine, ".gitignore", "*.csv\n");
        sh(&c.mine, &["add", "--force", "."]);
        sh(&c.mine, &["commit", "-m", "Data"]);
        sh(&c.mine, &["push", "origin", "main"]);
        sh(&c.theirs, &["pull", "origin", "main"]);
        c
    };
    for diverged in [false, true] {
        let c = start();
        coauthor_adds(&c, &["data/new.csv", "code/new.csv"]);
        if diverged {
            my_commit(&c);
        }
        sh(&c.mine, &["sparse-checkout", "set", "code"]);
        write(&c.mine, "data/new.csv", "mine\n");
        // Inside, a file is still in the way.
        write(&c.mine, "code/new.csv", "mine\n");
        let message = refused(&c.mine, Action::Pull);
        assert!(message.contains("a file that isn't in Git"), "{message}");
        assert!(message.contains(": code/new.csv."), "{message}");
        fs::remove_file(c.mine.join("code/new.csv")).unwrap();
        act(&c.mine, Action::Pull).unwrap();
        assert_eq!(read(&c.mine, "data/new.csv"), "mine\n");
    }
    // A disk that ignores case can hold the file under another name.
    let c = start();
    if c.mine.join("PAPER.TEX").exists() {
        coauthor_adds(&c, &["Code/New.csv"]);
        sh(&c.mine, &["sparse-checkout", "set", "code", "Code"]);
        write(&c.mine, "code/new.csv", "mine\n");
        refused(&c.mine, Action::Pull);
        assert_eq!(read(&c.mine, "code/new.csv"), "mine\n");
    }
    // A merge does write a conflicted file outside, so that one is still named.
    let c = start();
    sh(&c.mine, &["rm", "--cached", "data/old.csv"]);
    sh(&c.mine, &["commit", "-m", "Stop tracking data"]);
    coauthor_adds(&c, &["data/old.csv"]);
    sh(&c.mine, &["sparse-checkout", "set", "code"]);
    write(&c.mine, "data/old.csv", "mine\n");
    let message = refused(&c.mine, Action::Pull);
    assert!(message.contains(": data/old.csv."), "{message}");
    assert_eq!(read(&c.mine, "data/old.csv"), "mine\n");
    // A switch writes nothing there.
    sh(&c.mine, &["branch", "theirs", "origin/main"]);
    act(&c.mine, switch_to("theirs")).unwrap();
    assert_eq!(read(&c.mine, "data/old.csv"), "mine\n");
}

#[test]
fn an_abort_that_git_refuses_names_the_rebuilt_files() {
    let c = clones();
    for pdf in ["paper.pdf", "fig 1.pdf"] {
        write(&c.mine, pdf, "first\n");
    }
    act(&c.mine, commit_paths(&["paper.pdf", "fig 1.pdf"], "Builds")).unwrap();
    act(&c.mine, Action::Push).unwrap();
    sh(&c.theirs, &["pull", "origin", "main"]);
    coauthor_adds(&c, &["paper.pdf", "fig 1.pdf", "paper.tex"]);
    write(&c.mine, "paper.tex", "my line\nline two\n");
    act(&c.mine, commit_paths(&["paper.tex"], "My edit")).unwrap();
    act(&c.mine, Action::Pull).unwrap();
    // A build before the merge is finished.
    write(&c.mine, "paper.pdf", "rebuilt\n");
    let refused = |message: &str| {
        let error = act(&c.mine, Action::AbortOperation).err().unwrap();
        assert_eq!(
            (error.message.as_str(), error.code.as_str()),
            (message, CODE)
        );
        assert_eq!(read(&c.mine, "paper.pdf"), "rebuilt\n");
    };
    refused(
        "paper.pdf has changed since this merge started, and aborting would replace it. Your \
         files are as they were. Move or rename it, then try again.",
    );
    write(&c.mine, "fig 1.pdf", "rebuilt\n");
    refused(
        "fig 1.pdf, paper.pdf have changed since this merge started, and aborting would replace \
         them. Your files are as they were. Move or rename them, then try again.",
    );
    // The advice works.
    for pdf in ["paper.pdf", "fig 1.pdf"] {
        fs::rename(c.mine.join(pdf), c.mine.join(format!("new {pdf}"))).unwrap();
    }
    act(&c.mine, Action::AbortOperation).unwrap();
    assert_eq!(read(&c.mine, "paper.pdf"), "first\n");
    assert_eq!(read(&c.mine, "new paper.pdf"), "rebuilt\n");
}

#[test]
fn commits_a_stopped_pull_brought_are_still_reported_once() {
    for refused_by_git in [false, true] {
        let c = ignoring_output();
        coauthor_adds(&c, &["output/table1.tex", "paper.tex"]);
        let mine = if refused_by_git {
            "paper.tex"
        } else {
            "output/table1.tex"
        };
        write(&c.mine, mine, "mine\n");
        let mut arrived = None;
        perform(&c.mine, Action::Pull, &mut arrived).expect_err("the pull went ahead");
        let arrived = arrived.expect("the fetch had finished");
        assert_eq!(
            (arrived.upstream.as_str(), arrived.count),
            ("origin/main", 1)
        );
        assert_eq!(arrived.commits[0].subject, "Add results");
        let mut again = None;
        perform(&c.mine, Action::Pull, &mut again).expect_err("the pull went ahead");
        assert_eq!(again, None);
    }
}

#[test]
fn an_abort_keeps_my_file_at_a_name_both_sides_left() {
    let c = clones();
    write(&c.mine, "output/table.csv", "1\n2\n3\n4\n5\n");
    act(&c.mine, commit_paths(&["output"], "Table")).unwrap();
    act(&c.mine, Action::Push).unwrap();
    sh(&c.theirs, &["pull", "origin", "main"]);
    // Each side renames the table, so the merge leaves its old name in conflict.
    sh(&c.theirs, &["mv", "output/table.csv", "table-final.csv"]);
    sh(&c.theirs, &["commit", "-m", "Rename"]);
    sh(&c.theirs, &["push", "origin", "main"]);
    sh(&c.mine, &["mv", "output/table.csv", "table-1.csv"]);
    write(&c.mine, ".gitignore", "output/\n");
    sh(&c.mine, &["add", ".gitignore"]);
    sh(&c.mine, &["commit", "-m", "Rename and ignore"]);
    write(&c.mine, "output/table.csv", "a new run\n");
    act(&c.mine, Action::Pull).unwrap();
    assert_eq!(read(&c.mine, "output/table.csv"), "a new run\n");

    let message = refused(&c.mine, Action::AbortOperation);

    assert!(message.contains(": output/table.csv."), "{message}");
    assert_eq!(read(&c.mine, "output/table.csv"), "a new run\n");
    fs::rename(c.mine.join("output"), c.mine.join("kept")).unwrap();
    act(&c.mine, Action::AbortOperation).unwrap();
    assert_eq!(read(&c.mine, "kept/table.csv"), "a new run\n");
    assert_eq!(ready(&c.mine).operation, None);
}

/// A merge or a rebase that stopped over `paper.tex`.
fn stopped(operation: &str) -> Clones {
    let c = clones();
    write(&c.mine, "notes.md", "first\n");
    write(&c.mine, "globals.do", "global data shared\n");
    act(&c.mine, commit_paths(&["notes.md", "globals.do"], "Notes")).unwrap();
    act(&c.mine, Action::Push).unwrap();
    sh(&c.theirs, &["pull", "origin", "main"]);
    coauthor_adds(&c, &["paper.tex", "their table.tex"]);
    write(&c.mine, "paper.tex", "my line\nline two\n");
    act(&c.mine, commit_paths(&["paper.tex"], "My edit")).unwrap();
    if operation == "merge" {
        act(&c.mine, Action::Pull).unwrap();
    } else {
        let args = ["pull", "--rebase", "origin", "main"];
        let mut git = std::process::Command::new("git");
        let git = git.args(args).current_dir(&c.mine).output().unwrap();
        assert!(!git.status.success());
    }
    assert_eq!(ready(&c.mine).operation.as_deref(), Some(operation));
    c
}

#[test]
fn an_abort_names_new_files_staged_since_it_stopped() {
    for operation in ["merge", "rebase"] {
        let c = stopped(operation);
        write(&c.mine, "new results.csv", "mine\n");
        sh(&c.mine, &["add", "."]);

        let message = refused(&c.mine, Action::AbortOperation);

        // Not the coauthor's new file, which the abort takes away again.
        assert!(message.contains("a file that isn't"), "{message}");
        assert!(message.contains(": new results.csv."), "{message}");
        assert_eq!(read(&c.mine, "new results.csv"), "mine\n");
        fs::rename(c.mine.join("new results.csv"), c.mine.join("kept.csv")).unwrap();
        act(&c.mine, Action::AbortOperation).unwrap();
        assert_eq!(ready(&c.mine).operation, None);
        assert_eq!(read(&c.mine, "kept.csv"), "mine\n");
        assert!(!c.mine.join("their table.tex").exists());
    }
}

#[test]
fn aborting_a_rebase_names_tracked_files_edited_since_it_stopped() {
    let c = stopped("rebase");
    write(&c.mine, "notes.md", "an hour of notes\n");
    // The conflicted file is what an abort is for.
    write(&c.mine, "paper.tex", "half resolved\n");
    let error = act(&c.mine, Action::AbortOperation).err().unwrap();
    assert_eq!(error.code, CODE);
    assert_eq!(
        error.message,
        "notes.md has changed since this rebase started, and aborting would replace it. Your \
         files are as they were. Move or rename it, then try again."
    );
    assert_eq!(read(&c.mine, "notes.md"), "an hour of notes\n");
    fs::rename(c.mine.join("notes.md"), c.mine.join("notes-new.md")).unwrap();
    act(&c.mine, Action::AbortOperation).unwrap();
    assert_eq!(read(&c.mine, "notes.md"), "first\n");
    assert_eq!(read(&c.mine, "notes-new.md"), "an hour of notes\n");
}

#[test]
fn a_file_marked_as_unchanged_survives_a_failed_merge_and_an_abort() {
    let mark = |root: &Path| {
        sh(root, &["update-index", "--assume-unchanged", "globals.do"]);
        write(root, "globals.do", "global data /Users/me\n");
    };
    // Git refuses the merge over another file, or over the marked one itself.
    for (theirs, dirty) in [("paper.tex", true), ("globals.do", false)] {
        let c = clones();
        write(&c.mine, "globals.do", "global data shared\n");
        act(&c.mine, commit_paths(&["globals.do"], "Globals")).unwrap();
        act(&c.mine, Action::Push).unwrap();
        sh(&c.theirs, &["pull", "origin", "main"]);
        coauthor_adds(&c, &[theirs]);
        my_commit(&c);
        mark(&c.mine);
        if dirty {
            write(&c.mine, "paper.tex", "not committed\n");
        }
        assert!(act(&c.mine, Action::Pull).is_err());
        assert_eq!(read(&c.mine, "globals.do"), "global data /Users/me\n");
        // A merge that goes through leaves it alone too, and no copy behind.
        if dirty {
            sh(&c.mine, &["checkout", "paper.tex"]);
            act(&c.mine, Action::Pull).unwrap();
            assert_eq!(read(&c.mine, "globals.do"), "global data /Users/me\n");
        }
        assert_eq!(sh(&c.mine, &["status", "--short", "--ignored"]), "");
    }
    for operation in ["merge", "rebase"] {
        let c = stopped(operation);
        mark(&c.mine);
        act(&c.mine, Action::AbortOperation).unwrap();
        assert_eq!(read(&c.mine, "globals.do"), "global data /Users/me\n");
        assert_eq!(sh(&c.mine, &["status", "--short", "--ignored"]), "");
    }
}

#[test]
fn commits_are_reported_when_the_fetch_itself_then_fails() {
    // Another branch can't be updated, or the time of the check can't be recorded.
    for held in ["refs/remotes/origin/other.lock", "config.lock"] {
        for whole_page in [true, false] {
            let c = clones();
            sh(&c.theirs, &["branch", "other"]);
            sh(&c.theirs, &["push", "origin", "other"]);
            coauthor_adds(&c, &["table.tex"]);
            fs::write(c.mine.join(".git").join(held), "").unwrap();
            let mut arrived = None;
            if whole_page {
                assert!(perform(&c.mine, Action::Fetch, &mut arrived).is_err());
            } else {
                assert!(repository::fetch_reporting(&c.mine, &mut arrived).is_err());
            }
            let arrived = arrived.expect("the branch had moved");
            assert_eq!(
                (arrived.count, arrived.upstream.as_str()),
                (1, "origin/main")
            );
        }
    }
}
