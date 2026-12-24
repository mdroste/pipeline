//! A remote chosen for one branch never receives another, with two real
//! remotes: a private one and a public one.
use super::actions::Action;
use super::tests::{act, commit_paths, identity, ready, sh};
use super::*;

struct Remotes {
    _temp: tempfile::TempDir,
    work: PathBuf,
    private: PathBuf,
    public: PathBuf,
}

/// `main` is in both remotes. `draft` is only in the private one, which it
/// tracks as `origin/draft`.
fn private_and_public() -> Remotes {
    let temp = tempfile::tempdir().unwrap();
    let at = |name: &str| temp.path().join(name);
    let (work, private, public) = (at("work"), at("private.git"), at("public.git"));
    for remote in ["private.git", "public.git"] {
        sh(
            temp.path(),
            &["init", "--bare", "--initial-branch=main", remote],
        );
    }
    fs::create_dir(&work).unwrap();
    sh(&work, &["init", "--initial-branch=main"]);
    identity(&work);
    fs::write(work.join("paper.tex"), "draft\n").unwrap();
    sh(&work, &["add", "."]);
    sh(&work, &["commit", "-m", "First draft"]);
    sh(
        &work,
        &["remote", "add", "origin", private.to_str().unwrap()],
    );
    sh(
        &work,
        &["remote", "add", "public", public.to_str().unwrap()],
    );
    sh(&work, &["push", "-u", "origin", "main"]);
    sh(&work, &["push", "public", "main"]);
    sh(&work, &["switch", "-c", "draft"]);
    sh(&work, &["push", "-u", "origin", "draft"]);
    sh(&work, &["switch", "main"]);
    Remotes {
        _temp: temp,
        work,
        private,
        public,
    }
}

fn select(root: &Path, name: &str, branch: &str) {
    act(
        root,
        Action::SelectRemote {
            name: name.into(),
            branch: branch.into(),
        },
    )
    .unwrap();
}

fn switch(root: &Path, name: &str) {
    act(root, Action::SwitchBranch { name: name.into() }).unwrap();
}

fn commit(root: &Path, text: &str) {
    fs::write(root.join("paper.tex"), text).unwrap();
    act(root, commit_paths(&["paper.tex"], text.trim())).unwrap();
}

/// The remote and branch the page shows.
fn shown(root: &Path) -> (String, Option<String>) {
    let status = ready(root).status;
    (status.remote.unwrap().name, status.upstream)
}

fn branches(remote: &Path) -> String {
    sh(
        remote,
        &["for-each-ref", "--format=%(refname:short) %(subject)"],
    )
}

#[test]
fn a_draft_branch_is_never_pushed_to_the_public_remote_chosen_on_main() {
    // As this version saves the choice, and as earlier versions did.
    for earlier in [false, true] {
        let r = private_and_public();
        if earlier {
            for (key, value) in [
                ("pipeline.remote", "public"),
                ("pipeline.remoteBranch", "main"),
                ("pipeline.localBranch", "main"),
            ] {
                sh(&r.work, &["config", "--local", key, value]);
            }
        } else {
            select(&r.work, "public", "main");
        }
        assert_eq!(
            shown(&r.work),
            ("public".into(), Some("public/main".into()))
        );
        let public = branches(&r.public);

        switch(&r.work, "draft");
        commit(&r.work, "Confidential results\n");
        assert_eq!(
            shown(&r.work),
            ("origin".into(), Some("origin/draft".into()))
        );
        assert_eq!(ready(&r.work).status.ahead, 1);
        act(&r.work, Action::Push).unwrap();

        assert_eq!(branches(&r.public), public);
        assert!(branches(&r.private).contains("draft Confidential results"));
        assert_eq!(
            sh(&r.work, &["rev-parse", "--abbrev-ref", "draft@{upstream}"]),
            "origin/draft"
        );
        // The choice still holds where it was made.
        switch(&r.work, "main");
        commit(&r.work, "Replication package\n");
        act(&r.work, Action::Push).unwrap();
        assert_eq!(branches(&r.public), "main Replication package");
        assert_eq!(
            sh(&r.private, &["log", "-1", "--format=%s", "main"]),
            "First draft"
        );
    }
}

#[test]
fn each_branch_keeps_its_own_destination() {
    let r = private_and_public();
    // A choice saved by an earlier version, for `main`.
    for (key, value) in [
        ("pipeline.remote", "public"),
        ("pipeline.remoteBranch", "main"),
        ("pipeline.localBranch", "main"),
    ] {
        sh(&r.work, &["config", "--local", key, value]);
    }
    act(
        &r.work,
        Action::CreateBranch {
            name: "fix/Table 1.x".replace(' ', "-"),
        },
    )
    .unwrap();
    select(&r.work, "public", "release");
    act(&r.work, Action::Push).unwrap();
    assert_eq!(
        shown(&r.work),
        ("public".into(), Some("public/release".into()))
    );
    switch(&r.work, "main");
    assert_eq!(
        shown(&r.work),
        ("public".into(), Some("public/main".into()))
    );
    // Choosing again replaces only this branch's choice, and leaves nothing for an
    // earlier version, which would apply it to every branch.
    select(&r.work, "origin", "main");
    let settings = sh(&r.work, &["config", "--local", "--name-only", "--list"]);
    assert!(!settings.contains("pipeline.remote"), "{settings}");
    assert!(!settings.contains("pipeline.local"), "{settings}");
    assert_eq!(
        shown(&r.work),
        ("origin".into(), Some("origin/main".into()))
    );
    switch(&r.work, "fix/Table-1.x");
    assert_eq!(
        shown(&r.work),
        ("public".into(), Some("public/release".into()))
    );
    // A choice of a remote that is gone doesn't pass to another remote.
    sh(&r.work, &["remote", "remove", "public"]);
    assert_eq!(shown(&r.work), ("origin".into(), None));
    act(&r.work, Action::Push).unwrap();
    assert!(!branches(&r.private).contains("release"));
}

#[test]
fn a_choice_saved_without_its_branch_applies_only_to_a_branch_of_that_name() {
    let r = private_and_public();
    sh(&r.work, &["config", "pipeline.remote", "public"]);
    sh(&r.work, &["config", "pipeline.remoteBranch", "main"]);
    assert_eq!(
        shown(&r.work),
        ("public".into(), Some("public/main".into()))
    );
    switch(&r.work, "draft");
    assert_eq!(
        shown(&r.work),
        ("origin".into(), Some("origin/draft".into()))
    );
}

/// A repository with these remotes, each holding `main`, in the order Git lists
/// them by name.
fn with_remotes(names: &[&str]) -> (tempfile::TempDir, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let work = temp.path().join("work");
    fs::create_dir(&work).unwrap();
    sh(&work, &["init", "--initial-branch=main"]);
    identity(&work);
    fs::write(work.join("paper.tex"), "draft\n").unwrap();
    sh(&work, &["add", "."]);
    sh(&work, &["commit", "-m", "First draft"]);
    for name in names {
        let bare = format!("{name}.git");
        sh(
            temp.path(),
            &["init", "--bare", "--initial-branch=main", &bare],
        );
        let url = temp.path().join(&bare);
        sh(&work, &["remote", "add", name, url.to_str().unwrap()]);
        sh(&work, &["push", name, "main"]);
    }
    (temp, work)
}

fn create(root: &Path, name: &str) {
    act(root, Action::CreateBranch { name: name.into() }).unwrap();
}

#[test]
fn a_new_branch_goes_to_no_remote_until_one_is_chosen_for_it() {
    for names in [["alpha", "beta"], ["beta", "alpha"], ["origin", "zeta"]] {
        for private in names {
            // `main` goes to the private remote because it was chosen, or because it
            // tracks it. Neither says where another branch goes.
            for chosen in [true, false] {
                let (temp, work) = with_remotes(&names);
                let held = || names.map(|name| branches(&temp.path().join(format!("{name}.git"))));
                if chosen {
                    select(&work, private, "main");
                } else {
                    let main = format!("{private}/main");
                    sh(&work, &["branch", "--set-upstream-to", &main, "main"]);
                }
                assert_eq!(shown(&work).0, private);
                create(&work, "confidential");
                commit(&work, "Unpublished results\n");
                let before = held();

                let view = ready(&work);
                assert_eq!((view.status.remote, view.status.upstream), (None, None));
                assert!(view.status.destination_needed);
                for action in [
                    Action::Push,
                    Action::Fetch,
                    Action::SetRemote {
                        url: "https://github.com/ada/paper.git".into(),
                    },
                ] {
                    let refused = act(&work, action).err().expect("nothing was guessed");
                    assert_eq!(refused.code, "git_no_destination", "{}", refused.message);
                    assert!(refused.message.contains("Remote destinations"));
                }
                assert_eq!(held(), before);

                // Chosen for this branch, it reaches that remote and no other.
                select(&work, private, "confidential");
                assert_eq!(shown(&work), (private.into(), None));
                act(&work, Action::Push).unwrap();
                for (name, (now, then)) in names.iter().zip(held().iter().zip(&before)) {
                    if *name == private {
                        assert!(now.contains("confidential Unpublished results"));
                    } else {
                        assert_eq!(now, then);
                    }
                }
                assert!(!ready(&work).status.destination_needed);
            }
        }
    }
}

#[test]
fn the_only_remote_needs_no_choice() {
    let (temp, work) = with_remotes(&["anything"]);
    create(&work, "draft");
    assert_eq!(shown(&work), ("anything".into(), None));
    act(&work, Action::Push).unwrap();
    assert!(branches(&temp.path().join("anything.git")).contains("draft First draft"));
}

#[test]
fn a_local_branch_named_like_a_remote_is_not_that_remote() {
    let (temp, work) = with_remotes(&["journal", "private"]);
    sh(&work, &["branch", "journal/revision"]);
    sh(&work, &["switch", "-c", "draft"]);
    sh(&work, &["config", "branch.draft.remote", "."]);
    sh(
        &work,
        &[
            "config",
            "branch.draft.merge",
            "refs/heads/journal/revision",
        ],
    );
    let status = ready(&work).status;
    assert_eq!(status.upstream.as_deref(), Some("journal/revision"));
    assert_eq!(status.remote, None);
    for action in [Action::Push, Action::Pull] {
        let refused = act(&work, action).err().expect("nothing was guessed");
        assert_eq!(refused.code, "git_no_destination", "{}", refused.message);
    }
    assert_eq!(
        branches(&temp.path().join("journal.git")),
        "main First draft"
    );
}

#[test]
fn a_submodule_is_never_published_along_with_a_branch() {
    let (temp, work) = with_remotes(&["origin"]);
    let (library_temp, library) = with_remotes(&["origin", "private"]);
    let public = library_temp.path().join("origin.git");
    let url = library_temp.path().join("private.git");
    let local = "protocol.file.allow=always";
    sh(
        &work,
        &[
            "-c",
            local,
            "submodule",
            "add",
            url.to_str().unwrap(),
            "lib",
        ],
    );
    sh(&work, &["commit", "-m", "Add the library"]);
    act(&work, Action::Push).unwrap();
    // In the submodule, `origin` is a public remote. Its new commit is nowhere yet.
    let lib = work.join("lib");
    identity(&lib);
    sh(&lib, &["remote", "rename", "origin", "private"]);
    sh(&lib, &["remote", "add", "origin", public.to_str().unwrap()]);
    fs::write(lib.join("paper.tex"), "secret\n").unwrap();
    sh(&lib, &["commit", "-am", "Unpublished"]);
    sh(&work, &["commit", "-am", "Use the new library"]);
    drop(library);
    let recurse = ("submodule.recurse", "true");
    for settings in [
        vec![("push.recurseSubmodules", "on-demand")],
        vec![recurse],
        // Git obeys the last one.
        vec![("push.recurseSubmodules", "check"), recurse],
        vec![("push.recurseSubmodules", "no"), recurse],
    ] {
        for (setting, value) in &settings {
            sh(&work, &["config", setting, value]);
        }
        let refused = act(&work, Action::Push).err().expect("nothing was sent");
        assert!(
            refused.message.contains("submodule here has commits"),
            "{}",
            refused.message
        );
        assert_eq!(branches(&public), "main First draft");
        for (setting, _) in &settings {
            sh(&work, &["config", "--unset", setting]);
        }
    }
    act(&work, Action::Push).unwrap();
    assert_eq!(branches(&public), "main First draft");
    assert!(branches(&temp.path().join("origin.git")).contains("Use the new library"));
}

#[test]
fn a_branch_that_two_remotes_have_is_listed_and_followed_by_remote() {
    let (temp, work) = with_remotes(&["journal", "origin"]);
    sh(&work, &["branch", "--set-upstream-to=origin/main", "main"]);
    // The newest is on `origin`, and only `origin` has `extra`.
    sh(&work, &["push", "journal", "main:revision"]);
    commit(&work, "Second draft\n");
    sh(&work, &["push", "origin", "main:revision", "main:extra"]);
    let listed = || -> Vec<String> {
        let mut names: Vec<_> = ready(&work).branches.into_iter().map(|b| b.name).collect();
        names.sort();
        names
    };
    assert_eq!(
        listed(),
        ["extra", "journal/revision", "main", "origin/revision"]
    );

    switch(&work, "journal/revision");

    assert_eq!(
        shown(&work),
        ("journal".into(), Some("journal/revision".into()))
    );
    assert_eq!(
        fs::read_to_string(work.join("paper.tex")).unwrap(),
        "draft\n"
    );
    assert_eq!(listed(), ["extra", "main", "revision"]);
    let origin = temp.path().join("origin.git");
    let before = branches(&origin);
    commit(&work, "For the journal\n");
    act(&work, Action::Push).unwrap();
    assert_eq!(branches(&origin), before);
    assert!(branches(&temp.path().join("journal.git")).contains("revision For the journal"));
}

#[test]
fn a_choice_is_not_copied_to_another_branch_or_passed_on_when_its_remote_goes() {
    let (_temp, work) = with_remotes(&["alpha", "beta", "public"]);
    select(&work, "public", "main");
    // `git branch -c` copies the branch's settings, the choice included.
    sh(&work, &["branch", "-c", "main", "confidential"]);
    switch(&work, "confidential");
    let status = ready(&work).status;
    assert!(status.destination_needed, "{status:?}");
    // Saved without the branch's name, as before, it holds where it is.
    sh(
        &work,
        &["config", "branch.main.pipelineDestination", "public main"],
    );
    switch(&work, "main");
    assert_eq!(shown(&work).0, "public");
    // With the chosen remote gone, the one it also tracks is no answer.
    sh(&work, &["branch", "--set-upstream-to=alpha/main", "main"]);
    for gone in [
        vec!["remote", "rename", "public", "replication"],
        vec!["remote", "remove", "replication"],
    ] {
        sh(&work, &gone);
        assert!(ready(&work).status.destination_needed);
        let refused = act(&work, Action::Push).err().expect("nothing was guessed");
        assert_eq!(refused.code, "git_no_destination");
    }
}

#[test]
fn a_push_setting_that_names_another_remote_is_asked_about() {
    for setting in ["branch.main.pushRemote", "remote.pushDefault"] {
        let (temp, work) = with_remotes(&["fork", "upstream"]);
        sh(
            &work,
            &["branch", "--set-upstream-to=upstream/main", "main"],
        );
        sh(&work, &["config", setting, "upstream"]);
        assert_eq!(shown(&work).0, "upstream");
        sh(&work, &["config", setting, "fork"]);
        commit(&work, "Mine\n");
        let refused = act(&work, Action::Push).err().expect("nothing was guessed");
        assert_eq!(refused.code, "git_no_destination");
        select(&work, "fork", "main");
        act(&work, Action::Push).unwrap();
        assert_eq!(branches(&temp.path().join("fork.git")), "main Mine");
        assert_eq!(
            branches(&temp.path().join("upstream.git")),
            "main First draft"
        );
    }
}

#[test]
fn replacing_an_address_replaces_the_push_address_too() {
    let (temp, work) = with_remotes(&["origin"]);
    let at = |path: &str| format!("https://github.com/{path}.git");
    let set = |url: &str| act(&work, Action::SetRemote { url: url.into() }).unwrap();
    set(&at("ada/paper"));
    let same = "git@github.com:ada/paper.git";
    sh(&work, &["config", "remote.origin.pushurl", same]);
    assert_eq!(ready(&work).status.push_remote, None);
    let old = temp.path().join("origin.git");
    for push in [at("lab/paper"), old.to_str().unwrap().to_string()] {
        sh(&work, &["config", "--add", "remote.origin.pushurl", &push]);
        let shown = ready(&work).status.push_remote.expect("it differs");
        if push.starts_with("https") {
            assert_eq!(
                (shown.owner.as_str(), shown.repo.as_str()),
                ("lab", "paper")
            );
        }
        set(&at("ada/new-paper"));
        assert_eq!(ready(&work).status.push_remote, None);
        assert_eq!(
            sh(&work, &["remote", "get-url", "--push", "--all", "origin"]),
            at("ada/new-paper")
        );
    }
}

#[test]
fn a_branch_that_follows_a_local_one_is_published_under_its_own_name() {
    let (temp, work) = with_remotes(&["origin"]);
    sh(&work, &["switch", "-c", "draft", "--track", "main"]);
    assert_eq!(shown(&work), ("origin".into(), None));
    act(&work, Action::Push).unwrap();
    assert_eq!(shown(&work), ("origin".into(), Some("origin/draft".into())));
    act(&work, Action::Pull).unwrap();
    assert!(branches(&temp.path().join("origin.git")).contains("draft First draft"));
    // One that follows a remote branch of another name says how to publish either.
    sh(&work, &["switch", "-c", "reply", "origin/main"]);
    let message = act(&work, Action::Push).err().unwrap().message;
    assert!(
        message.contains("select origin/reply to publish it as reply, or origin/main"),
        "{message}"
    );
}
