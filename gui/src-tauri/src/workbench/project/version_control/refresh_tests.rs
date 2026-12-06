//! A refresh reads the identity, the remotes' addresses, and whether the latest
//! commit can be undone with fewer Git calls. Each check here compares the
//! shorter route with the calls it replaces, in real repositories.
use super::repository::{self, RemoteConfig};
use super::*;
use std::collections::BTreeMap;
use std::process::Command;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args([
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
        ])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "init.defaultBranch=main",
        ])
        .args(["-c", "protocol.file.allow=always"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn file_url(path: &Path) -> String {
    let path = path.to_string_lossy().replace('\\', "/");
    match path.strip_prefix('/') {
        Some(rest) => format!("file:///{rest}"),
        None => format!("file:///{path}"),
    }
}

fn text(bytes: Vec<u8>) -> String {
    String::from_utf8_lossy(&bytes).trim().to_string()
}

/// The identity both ways, through a new handle so the config is listed again.
fn identity_both_ways(root: &Path) -> Option<(String, String)> {
    let handle = Git::open(root).unwrap();
    let asked = |key: &str| {
        let value = text(handle.read(&["config", "--get", key]).ok()?);
        (!value.is_empty()).then_some(value)
    };
    let asked = asked("user.name").zip(asked("user.email"));
    let guard = handle.guard().unwrap();
    assert!(
        guard.configured("user.name").is_some(),
        "the listing was not used"
    );
    let listed = status::identity(&handle).map(|identity| (identity.name, identity.email));
    assert_eq!(listed, asked);
    listed
}

#[test]
fn the_identity_is_the_last_value_as_config_get_reads_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "-q"]);
    git(root, &["config", "user.name", "Ada Author"]);
    git(root, &["config", "user.email", "ada@example.org"]);
    let pair = |name: &str, email: &str| Some((name.to_string(), email.to_string()));
    assert_eq!(
        identity_both_ways(root),
        pair("Ada Author", "ada@example.org")
    );

    git(root, &["config", "--add", "user.name", "  Second Author  "]);
    assert_eq!(
        identity_both_ways(root),
        pair("Second Author", "ada@example.org")
    );

    let config = root.join(".git").join("config");
    let saved = fs::read_to_string(&config).unwrap();
    // A last setting with no value reads as empty, whatever came before.
    fs::write(&config, format!("{saved}[user]\n\tname\n")).unwrap();
    assert_eq!(identity_both_ways(root), None);

    fs::write(&config, &saved).unwrap();
    git(root, &["config", "user.email", "   "]);
    assert_eq!(identity_both_ways(root), None);

    // A value from an included file counts where the include stands.
    fs::write(
        root.join(".git").join("extra.cfg"),
        "[user]\n\temail = included@example.org\n",
    )
    .unwrap();
    git(root, &["config", "include.path", "extra.cfg"]);
    assert_eq!(
        identity_both_ways(root),
        pair("Second Author", "included@example.org")
    );
}

/// The remotes both ways. Returns what one `remote -v` gave, if it was used.
fn remotes_both_ways(root: &Path) -> Option<Vec<(String, String)>> {
    let handle = Git::open(root).unwrap();
    let asked = repository::list_remotes(&|args| handle.read(args));
    let listed = status::remote_urls(&handle);
    if let Some(urls) = &listed {
        assert_eq!(repository::remotes_from(urls), asked);
        let names = text(handle.read(&["remote"]).unwrap());
        let names: Vec<&str> = names.lines().collect();
        let listed_names: Vec<&str> = urls.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(listed_names, names);
        for (name, url) in urls {
            let asked = text(handle.read(&["remote", "get-url", name]).unwrap());
            assert_eq!(url, &asked, "{name}");
        }
    }
    // The page's own summary names the same remote with the same address.
    let VersionControl::Ready(view) = view(&handle).unwrap() else {
        panic!("not a repository");
    };
    assert_eq!(view.remotes, asked);
    assert_eq!(
        view.status.remote,
        repository::inspect(root).and_then(|status| status.remote)
    );
    listed
}

#[test]
fn one_remote_listing_gives_the_addresses_get_url_gives() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "-q"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "first"]);
    assert_eq!(remotes_both_ways(root), Some(Vec::new()));

    let set = |key: &str, value: &str| git(root, &["config", "--add", key, value]);
    set("remote.origin.url", "https://github.com/a/b.git");
    set("remote.origin.url", "https://second.example/x.git");
    set("remote.origin.pushurl", "https://push.example/y.git");
    set(
        "remote.sp ace.url",
        "/srv/path with spaces/repo (fetch).git",
    );
    set("url.https://rewritten.example/.insteadOf", "short:");
    set("remote.ins.url", "short:owner/repo.git");
    set(
        "url.https://pushed.example/.pushInsteadOf",
        "https://github.com/",
    );
    set("remote.part.url", "https://github.com/p/q.git");
    set("remote.part.partialclonefilter", "blob:limit=1k");
    set("remote.part.promisor", "true");
    let urls = remotes_both_ways(root).expect("the listing was not used");
    let urls: BTreeMap<&str, &str> = urls
        .iter()
        .map(|(name, url)| (name.as_str(), url.as_str()))
        .collect();
    assert_eq!(urls["origin"], "https://github.com/a/b.git");
    assert_eq!(urls["sp ace"], "/srv/path with spaces/repo (fetch).git");
    assert_eq!(urls["ins"], "https://rewritten.example/owner/repo.git");
    assert_eq!(urls["part"], "https://github.com/p/q.git");

    // Each of these makes the listing ambiguous or unlike get-url, so the
    // refresh asks per remote and still shows the same remotes.
    let remove = |section: &str| git(root, &["config", "--remove-section", section]);
    set("remote.nourl.fetch", "+refs/heads/*:refs/remotes/nourl/*");
    assert_eq!(remotes_both_ways(root), None);
    remove("remote.nourl");
    set("remote.-dash.url", "https://github.com/d/e.git");
    assert_eq!(remotes_both_ways(root), None);
    remove("remote.-dash");
    set("remote.t\tab.url", "https://github.com/t/u.git");
    assert_eq!(remotes_both_ways(root), None);
    remove("remote.t\tab");
    set(
        "remote.nl.url",
        "x (fetch)\nfake\thttps://github.com/f/g.git",
    );
    assert_eq!(remotes_both_ways(root), None);
    remove("remote.nl");
    set("transfer.credentialsInUrl", "warn");
    assert_eq!(remotes_both_ways(root), None);
    remove("transfer");
    assert!(remotes_both_ways(root).is_some());
}

#[test]
fn a_listing_is_used_only_when_every_line_reads_one_way() {
    let config = RemoteConfig {
        in_repository: &|name| name != "global",
        filter: &|name| (name == "part").then(|| "blob:none".to_string()),
    };
    let read = |listing: &str| repository::remote_urls(listing.as_bytes(), &config);
    assert_eq!(read(""), Some(Vec::new()));
    assert_eq!(
        read(
            "a\thttps://x/a.git (fetch)\na\thttps://p/a.git (push)\na\thttps://q/a.git (push)\n\
             part\thttps://x/p.git (fetch) [blob:none]\npart\thttps://x/p.git (push)\n\
             sp ace\t/srv/my (fetch) dir  (fetch)\nsp ace\t/srv/my (fetch) dir  (push)\n"
        ),
        Some(vec![
            ("a".to_string(), "https://x/a.git".to_string()),
            ("part".to_string(), "https://x/p.git".to_string()),
            ("sp ace".to_string(), "/srv/my (fetch) dir".to_string()),
        ])
    );
    for listing in [
        "global\thttps://x/g.git (fetch)\nglobal\thttps://x/g.git (push)\n",
        "nourl\t\n",
        "nourl\thttps://x/p.git (push)\n",
        "a\thttps://x/a.git (fetch)\nb\thttps://x/b.git (fetch)\na\thttps://x/a.git (push)\n",
        "a\thttps://x/a.git (fetch)\na\thttps://x/b.git (fetch)\n",
        "-d\thttps://x/d.git (fetch)\n",
        " a\thttps://x/a.git (fetch)\n",
        "\thttps://x/a.git (fetch)\n",
        "t\tab\thttps://x/t.git (fetch)\n",
        "part\thttps://x/p.git (fetch)\n",
        "a\thttps://x/a.git (fetch) [blob:none]\n",
        "a\thttps://x/a.git (fetch)",
        "a\thttps://x/a.git (fetch)\n\n",
    ] {
        assert_eq!(read(listing), None, "{listing:?}");
    }
}

/// Whether undo is offered, both ways, for a status read at `head`.
fn undo_both_ways(root: &Path, head: Option<&str>) -> bool {
    let handle = Git::open(root).unwrap();
    let status = RepositoryStatus {
        head: head.map(str::to_string),
        ..RepositoryStatus::default()
    };
    let walked = status::latest_commit_is_local(&handle, &status);
    let asked = head.is_some_and(|head| status::asked_latest_commit_is_local(&handle, head));
    assert_eq!(walked, asked, "{head:?}");
    walked
}

fn undo_at_head(root: &Path) -> bool {
    let head = git(root, &["rev-parse", "HEAD"]);
    undo_both_ways(root, Some(&head))
}

#[test]
fn one_walk_decides_undo_as_the_three_calls_did() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    git(root, &["init", "-q"]);
    assert!(!undo_both_ways(root, None));
    // No remotes: a first commit has no parent, a second one can be undone.
    git(root, &["commit", "-q", "--allow-empty", "-m", "first"]);
    assert!(!undo_at_head(root));
    git(root, &["commit", "-q", "--allow-empty", "-m", "second"]);
    assert!(undo_at_head(root));
    // A remote has it: nothing is listed, though it has a parent.
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert!(!undo_at_head(root));
    git(root, &["commit", "-q", "--allow-empty", "-m", "local"]);
    assert!(undo_at_head(root));
    // A status read before the latest commit: the walk starts elsewhere, so
    // the three calls answer.
    let earlier = git(root, &["rev-parse", "HEAD"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "later"]);
    assert!(undo_both_ways(root, Some(&earlier)));
    git(root, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    assert!(!undo_both_ways(root, Some(&earlier)));
    // A merge, local or not, is never undone.
    git(root, &["checkout", "-q", "-b", "side", "HEAD~1"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "side"]);
    git(root, &["checkout", "-q", "main"]);
    git(root, &["merge", "-q", "--no-edit", "side"]);
    assert!(!undo_at_head(root));
    // A root commit on another branch, with remotes present.
    git(root, &["checkout", "-q", "--orphan", "fresh"]);
    git(root, &["commit", "-q", "--allow-empty", "-m", "root"]);
    assert!(!undo_at_head(root));
}

fn source_repository(parent: &Path) -> PathBuf {
    let source = parent.join("source");
    fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q"]);
    git(&source, &["config", "uploadpack.allowFilter", "true"]);
    for index in 0..3 {
        fs::write(source.join("data.csv"), format!("row {index}\n")).unwrap();
        git(&source, &["add", "data.csv"]);
        git(&source, &["commit", "-q", "-m", &format!("commit {index}")]);
    }
    source
}

#[test]
fn shallow_and_partial_clones_read_the_same_both_ways() {
    let temp = tempfile::tempdir().unwrap();
    let source = source_repository(temp.path());
    let url = file_url(&source);

    git(
        temp.path(),
        &["clone", "-q", "--depth", "1", &url, "shallow"],
    );
    let shallow = temp.path().join("shallow");
    assert!(remotes_both_ways(&shallow).is_some());
    // The only commit is on the remote, and its parent is cut off.
    assert!(!undo_at_head(&shallow));
    git(&shallow, &["commit", "-q", "--allow-empty", "-m", "local"]);
    assert!(undo_at_head(&shallow));
    git(&shallow, &["checkout", "-q", "--detach", "HEAD~1"]);
    git(&shallow, &["remote", "set-head", "origin", "--delete"]);
    git(&shallow, &["update-ref", "-d", "refs/remotes/origin/main"]);
    // Unpushed now, but Git sees no parent past the shallow boundary.
    assert!(!undo_at_head(&shallow));

    let filter = [
        "clone",
        "-q",
        "--filter=blob:none",
        "--no-local",
        &url,
        "partial",
    ];
    git(temp.path(), &filter);
    let partial = temp.path().join("partial");
    let handle = Git::open(&partial).unwrap();
    assert_eq!(
        handle.guard().unwrap().partial_clone_filter("origin"),
        Some("blob:none")
    );
    let urls = remotes_both_ways(&partial).expect("the listing was not used");
    assert_eq!(urls.len(), 1);
    assert!(!undo_at_head(&partial));
    git(&partial, &["commit", "-q", "--allow-empty", "-m", "local"]);
    assert!(undo_at_head(&partial));
}
