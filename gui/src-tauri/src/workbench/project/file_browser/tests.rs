use super::files::{EntryKind, SafeRoot};
use super::{
    list_workspace_directory, require_recycle_bin, stat_workspace_files, FileListRequest,
    FileStatRequest,
};
use std::fs;

#[test]
fn trash_is_refused_where_a_deletion_would_be_permanent() {
    const FIXED: u32 = 3;
    const REMOVABLE: u32 = 2;
    const REMOTE: u32 = 4;
    const UNKNOWN: u32 = 0;
    let local = r"\\?\C:\Users\Mike\paper\main.tex";
    require_recycle_bin(local, |path| {
        assert_eq!(path, r"C:\Users\Mike\paper\main.tex");
        FIXED
    })
    .unwrap();
    for drive in [REMOVABLE, REMOTE, UNKNOWN] {
        let error = require_recycle_bin(local, |_| drive).unwrap_err();
        assert!(
            error.message.contains("no Recycle Bin"),
            "{}",
            error.message
        );
        assert!(error.message.contains("Nothing was deleted"));
    }
    for share in [r"\\?\UNC\server\share\main.tex", r"\\server\share\main.tex"] {
        assert!(require_recycle_bin(share, |_| panic!("no drive to ask about")).is_err());
    }
}

#[test]
fn listing_and_stamps_read_a_folder_without_the_store() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("a.txt"), "a").unwrap();
    let listing = list_workspace_directory(
        temp.path(),
        FileListRequest {
            workspace_id: "unused".into(),
            directory: String::new(),
            checkpoint_id: None,
        },
    )
    .unwrap();
    assert_eq!(listing.entries[0].path, "a.txt");
    let refused = list_workspace_directory(
        temp.path(),
        FileListRequest {
            workspace_id: "unused".into(),
            directory: "../outside".into(),
            checkpoint_id: None,
        },
    );
    assert!(refused.is_err());
    let stamps = stat_workspace_files(
        temp.path(),
        FileStatRequest {
            workspace_id: "unused".into(),
            paths: vec![String::new(), "a.txt".into(), "gone.txt".into()],
            checkpoint_id: None,
        },
    )
    .unwrap();
    assert_eq!(listing.stamp, stamps[0].stamp);
    assert!(stamps[0].stamp.is_some() && stamps[1].stamp.is_some());
    assert_eq!(stamps[2].stamp, None);
}

#[cfg(unix)]
#[test]
fn a_path_that_cannot_be_reached_reads_as_gone_without_stopping_the_others() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    fs::create_dir_all(root.join("data")).unwrap();
    fs::create_dir(root.join("notes")).unwrap();
    fs::write(root.join("data/panel.csv"), "a").unwrap();
    fs::write(root.join("notes/one.md"), "b").unwrap();
    fs::write(root.join("paper.tex"), "c").unwrap();
    // The data moved to another drive, with a link left behind, and a folder
    // became a file.
    fs::rename(root.join("data"), temp.path().join("moved")).unwrap();
    std::os::unix::fs::symlink(temp.path().join("moved"), root.join("data")).unwrap();
    fs::remove_dir_all(root.join("notes")).unwrap();
    fs::write(root.join("notes"), "d").unwrap();

    let stamps = stat_workspace_files(
        &root,
        FileStatRequest {
            workspace_id: "unused".into(),
            paths: vec![
                "data/panel.csv".into(),
                "notes/one.md".into(),
                ".git/config".into(),
                "paper.tex".into(),
                "data".into(),
            ],
            checkpoint_id: None,
        },
    )
    .unwrap();
    let seen: Vec<_> = stamps
        .iter()
        .map(|stamp| (stamp.path.as_str(), stamp.kind))
        .collect();
    assert_eq!(
        seen,
        [
            ("data/panel.csv", None),
            ("notes/one.md", None),
            (".git/config", None),
            ("paper.tex", Some("file")),
            ("data", Some("link")),
        ]
    );
    assert!(stamps[3].stamp.is_some());
}

#[test]
fn listing_is_metadata_only_folders_first_and_hides_reserved_names() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("zeta/deep")).unwrap();
    fs::create_dir(root.join(".git")).unwrap();
    fs::create_dir(root.join(".pipeline-tasks")).unwrap();
    fs::create_dir(root.join(".pipeline-workbench")).unwrap();
    fs::write(root.join("alpha.txt"), "a").unwrap();
    fs::write(root.join("Beta.txt"), "b").unwrap();
    fs::write(root.join("zeta/inner.txt"), "c").unwrap();
    let safe = SafeRoot::open(root).unwrap();
    let (entries, truncated) = safe.list("", 100).unwrap();
    let names: Vec<_> = entries.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["zeta", "alpha.txt", "Beta.txt"]);
    assert!(!truncated);
    let (entries, _) = safe.list("zeta", 100).unwrap();
    assert_eq!(entries[0].0, "deep");
    assert_eq!(entries[0].1.kind, EntryKind::Folder);
    assert_eq!(entries[1].1.size, 1);
    let (entries, truncated) = safe.list("", 2).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(truncated);
    assert!(safe.list("missing", 10).is_err());
    assert!(safe.list(".git", 10).is_err());
    assert!(safe.list("../", 10).is_err());
}

#[cfg(unix)]
#[test]
fn links_are_reported_but_never_followed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let outside = temp.path().join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("secret.txt"), "secret").unwrap();
    std::os::unix::fs::symlink(&outside, root.join("escape")).unwrap();
    std::os::unix::fs::symlink(outside.join("secret.txt"), root.join("link.txt")).unwrap();
    let safe = SafeRoot::open(&root).unwrap();
    let (entries, _) = safe.list("", 10).unwrap();
    assert!(entries.iter().all(|(_, s)| s.kind == EntryKind::Link));
    assert!(safe.list("escape", 10).is_err());
    assert!(safe.stat("escape/secret.txt").is_err());
    assert!(safe.open_read("link.txt").is_err());
    assert!(safe.open_read("escape/secret.txt").is_err());
    assert!(safe.move_entry("link.txt", "moved.txt").is_err());
    assert!(safe.move_entry("escape", "moved").is_err());
    assert!(root.join("link.txt").symlink_metadata().is_ok());
}

#[cfg(unix)]
#[test]
fn fifos_are_listed_but_never_opened() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("pipe");
    let name = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
    // SAFETY: the name is a valid NUL-terminated path.
    assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
    let safe = SafeRoot::open(temp.path()).unwrap();
    assert_eq!(safe.stat("pipe").unwrap().unwrap().kind, EntryKind::Other);
    assert!(safe.open_read("pipe").is_err());
}

#[test]
fn stamps_change_with_contents_and_open_read_has_no_size_limit() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("data.bin");
    let file = fs::File::create(&path).unwrap();
    file.set_len(64 * 1024 * 1024).unwrap();
    let safe = SafeRoot::open(temp.path()).unwrap();
    let (_, stat) = safe.open_read("data.bin").unwrap().unwrap();
    assert_eq!(stat.size, 64 * 1024 * 1024);
    assert!(safe.read("data.bin").is_err());
    let before = safe.stat("data.bin").unwrap().unwrap().stamp();
    assert_eq!(before, stat.stamp());
    file.set_len(5).unwrap();
    assert_ne!(safe.stat("data.bin").unwrap().unwrap().stamp(), before);
    assert_eq!(safe.stat("missing/data.bin").unwrap(), None);
    assert_eq!(safe.stat("gone.bin").unwrap(), None);
}

#[test]
fn moves_never_replace_and_keep_folders_out_of_themselves() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::create_dir(root.join("c")).unwrap();
    fs::write(root.join("one.txt"), "one").unwrap();
    fs::write(root.join("two.txt"), "two").unwrap();
    let safe = SafeRoot::open(root).unwrap();
    let error = safe.move_entry("one.txt", "two.txt").unwrap_err();
    assert!(error.message.contains("Already exists"));
    assert_eq!(fs::read(root.join("two.txt")).unwrap(), b"two");
    assert_eq!(fs::read(root.join("one.txt")).unwrap(), b"one");
    assert!(safe.move_entry("a", "a/b/a").is_err());
    safe.move_entry("one.txt", "c/one.txt").unwrap();
    assert_eq!(fs::read(root.join("c/one.txt")).unwrap(), b"one");
    safe.move_entry("a", "c/a").unwrap();
    assert!(root.join("c/a/b").is_dir());
    assert!(safe.move_entry("c/one.txt", "missing/one.txt").is_err());
    assert!(safe.move_entry("c/one.txt", ".git/one.txt").is_err());
    safe.create_folder("c/new").unwrap();
    assert!(safe.create_folder("c/new").is_err());
    assert!(safe.create_folder("missing/new").is_err());
}

#[test]
fn case_only_renames_succeed_on_every_volume() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("readme.md"), "text").unwrap();
    let safe = SafeRoot::open(temp.path()).unwrap();
    safe.move_entry("readme.md", "README.md").unwrap();
    let (entries, _) = safe.list("", 10).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, "README.md");
}

#[test]
fn a_case_only_rename_may_change_any_letter() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("École.tex"), "text").unwrap();
    let safe = SafeRoot::open(temp.path()).unwrap();
    safe.move_entry("École.tex", "école.tex").unwrap();
    let (entries, _) = safe.list("", 10).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].0, "école.tex");
}

#[test]
fn a_second_name_for_the_same_file_is_still_a_collision() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("one.txt"), "text").unwrap();
    fs::hard_link(temp.path().join("one.txt"), temp.path().join("two.txt")).unwrap();
    let error = SafeRoot::open(temp.path())
        .unwrap()
        .move_entry("one.txt", "two.txt")
        .unwrap_err();
    assert!(error.message.contains("Already exists"));
    assert!(temp.path().join("one.txt").exists());
}

#[test]
fn a_listing_cut_at_its_limit_keeps_every_folder_it_can() {
    let temp = tempfile::tempdir().unwrap();
    for index in 0..40 {
        fs::write(temp.path().join(format!("file{index}.txt")), "a").unwrap();
    }
    for name in ["first", "last"] {
        fs::create_dir(temp.path().join(name)).unwrap();
    }
    let safe = SafeRoot::open(temp.path()).unwrap();
    let (entries, truncated) = safe.list("", 3).unwrap();
    assert!(truncated);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].0, "first");
    assert_eq!(entries[1].0, "last");
    assert_eq!(entries[2].1.kind, EntryKind::File);
    let (entries, truncated) = safe.list("", 1).unwrap();
    assert!(truncated);
    assert_eq!(entries[0].1.kind, EntryKind::Folder);
    assert!(!safe.list("", 42).unwrap().1);
}

#[test]
fn a_listing_stopped_early_keeps_what_it_read_and_says_it_was_cut_short() {
    let temp = tempfile::tempdir().unwrap();
    for index in 0..10 {
        fs::write(temp.path().join(format!("file{index}.txt")), "a").unwrap();
    }
    let safe = SafeRoot::open(temp.path()).unwrap();
    let (entries, truncated) = safe.list_until("", 100, |_| true).unwrap();
    assert!(entries.is_empty());
    assert!(truncated);
    let mut asked = 0;
    let (entries, truncated) = safe
        .list_until("", 100, |_| {
            asked += 1;
            asked > 6
        })
        .unwrap();
    assert!((1..10).contains(&entries.len()));
    assert!(truncated);
    // A full listing stops looking for folders when its time is up.
    let (entries, truncated) = safe.list_until("", 2, |full| full).unwrap();
    assert_eq!(entries.len(), 2);
    assert!(truncated);
    let (entries, truncated) = safe.list_until("", 100, |_| false).unwrap();
    assert_eq!(entries.len(), 10);
    assert!(!truncated);
}
