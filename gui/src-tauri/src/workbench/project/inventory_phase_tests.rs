use super::super::test_support::fixture;
use super::*;

fn request(ws: &str) -> super::super::ProjectMutation {
    super::super::ProjectMutation {
        workspace_id: ws.into(),
        operation_id: "scan_test".into(),
        action: super::super::ProjectAction::CheckForChanges,
    }
}

#[test]
fn a_scan_leaves_the_project_free_and_refuses_changed_preferences_before_commit() {
    let f = fixture();
    fs::write(f.root.join("paper.txt"), "body").unwrap();
    let scan = InventoryScan::for_request(&f.store, request(&f.ws)).unwrap();
    assert!(super::super::lock(&f.store, &f.ws).is_ok());
    let scanned = scan.scan().unwrap();
    super::super::home::save_home(
        &f.store,
        &f.ws,
        0,
        ProjectHomeSettings {
            ignored_paths: vec!["ignored".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        scanned.commit(&f.store).unwrap_err().code,
        "storage_conflict"
    );
    assert!(records(&f.store, &f.ws, "inventory").unwrap().is_empty());
    let saved = InventoryScan::for_request(&f.store, request(&f.ws))
        .unwrap()
        .scan()
        .unwrap()
        .commit(&f.store)
        .unwrap();
    let inventory: Inventory = decode(&saved).unwrap();
    assert_eq!(inventory.files.len(), 1);
    assert_eq!(inventory.files[0].path, "paper.txt");
    assert!(super::super::lock(&f.store, &f.ws).is_ok());
}

#[test]
fn root_replacement_is_refused_before_scanning_and_before_publishing() {
    for after_scan in [false, true] {
        let f = fixture();
        fs::write(f.root.join("paper.txt"), "original").unwrap();
        let scan = InventoryScan::for_request(&f.store, request(&f.ws)).unwrap();
        let replace = || {
            fs::rename(&f.root, f.root.with_file_name("old-research")).unwrap();
            fs::create_dir(&f.root).unwrap();
            fs::write(f.root.join("other.txt"), "replacement").unwrap();
        };
        if after_scan {
            let scanned = scan.scan().unwrap();
            replace();
            assert!(scanned.commit(&f.store).is_err());
        } else {
            replace();
            assert!(scan.scan().is_err());
        }
        assert!(records(&f.store, &f.ws, "inventory").unwrap().is_empty());
    }
}

fn write(root: &Path, path: &str, body: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, body).unwrap();
}

fn listed(inventory: &Inventory) -> Vec<&str> {
    inventory.files.iter().map(|f| f.path.as_str()).collect()
}

#[test]
fn worktrees_of_agents_and_git_are_left_out_but_submodules_stay() {
    assert!(ignored(".claude/worktrees", &[]));
    assert!(ignored(".claude/worktrees/agent-1/paper.tex", &[]));
    assert!(ignored("code/.Claude/Worktrees/agent-1/main.do", &[]));
    assert!(!ignored(".claude/settings.json", &[]));
    assert!(!ignored("worktrees/notes.md", &[]));
    assert!(!ignored("claude/worktrees/notes.md", &[]));

    let f = fixture();
    let gitdir = |name: &str| {
        format!(
            "gitdir: {}",
            f.root.join(".git/worktrees").join(name).display()
        )
    };
    write(&f.root, "paper.tex", "body");
    write(&f.root, ".claude/settings.json", "{}");
    write(
        &f.root,
        ".claude/worktrees/agent-1/.git",
        &gitdir("agent-1"),
    );
    write(&f.root, ".claude/worktrees/agent-1/paper.tex", "copy");
    // A worktree folder is left out by name even before Git writes its marker.
    write(&f.root, ".claude/worktrees/agent-2/AGENTS.md", "copy");
    write(&f.root, "feature/main.do", "draft");
    write(
        &f.root,
        "vendor/lib/.git",
        "gitdir: ../../.git/modules/vendor/lib\n",
    );
    write(&f.root, "vendor/lib/tools.ado", "shared");
    write(&f.root, "data/raw.csv", "1,2");
    super::super::home::save_home(
        &f.store,
        &f.ws,
        0,
        ProjectHomeSettings {
            ignored_paths: vec!["data".into()],
            ..Default::default()
        },
    )
    .unwrap();
    let first: Inventory = decode(&refresh(&f.store, &f.ws).unwrap()).unwrap();
    assert_eq!(
        listed(&first),
        [
            ".claude/settings.json",
            "feature/main.do",
            "paper.tex",
            "vendor/lib/tools.ado"
        ]
    );

    // `feature` becomes a linked worktree. Its file was listed before, and is
    // left out now rather than reported missing.
    write(&f.root, "feature/.git", &format!("{}\n", gitdir("feature")));
    let second: Inventory = decode(&refresh(&f.store, &f.ws).unwrap()).unwrap();
    assert_eq!(
        listed(&second),
        [".claude/settings.json", "paper.tex", "vendor/lib/tools.ado"]
    );
    assert!(second.complete);
    assert!(second.files.iter().all(|f| f.status == "current"));
    // A task copy lists every folder, so none of its files reads as deleted.
    assert!(listed(&inventory_at(&f.root, &[]).unwrap()).contains(&"feature/main.do"));
}

#[test]
fn a_file_past_the_capture_budget_is_not_called_large() {
    let f = fixture();
    write(&f.root, "a.txt", "12345678");
    write(&f.root, "b.txt", "12345678");
    fs::File::create(f.root.join("big.bin"))
        .unwrap()
        .set_len(MAX_FILE + 1)
        .unwrap();
    write(&f.root, "c.txt", "1");
    CAPTURE_BUDGET.set(Some(10));
    let scanned = refresh(&f.store, &f.ws);
    CAPTURE_BUDGET.set(None);
    let inventory: Inventory = decode(&scanned.unwrap()).unwrap();
    let status = |path: &str| {
        let file = inventory.files.iter().find(|f| f.path == path).unwrap();
        (file.status.as_str(), file.hash.is_some())
    };
    assert_eq!(status("a.txt"), ("current", true));
    assert_eq!(status("b.txt"), ("unhashed_capture_limit", false));
    assert_eq!(status("big.bin"), ("unhashed_large_file", false));
    // What is left of the budget still covers a smaller file.
    assert_eq!(status("c.txt"), ("current", true));
    assert!(!inventory.complete);
    assert_eq!(
        inventory.warnings,
        ["Pipeline reads at most 256 MB of files in one pass, so 1 file(s) were listed but not read. Leave out large data folders in Project settings and refresh."]
    );
}

#[test]
fn online_only_files_are_listed_and_never_opened() {
    let f = fixture();
    write(&f.root, "kept.csv", "1,2");
    write(&f.root, "raw/old.dta", "data");
    write(&f.root, "paper.tex", "body");
    let first: Inventory = decode(&refresh(&f.store, &f.ws).unwrap()).unwrap();
    let hash_of = |inventory: &Inventory, path: &str| {
        let file = inventory.files.iter().find(|f| f.path == path).unwrap();
        (file.status.clone(), file.hash.clone())
    };
    let kept = hash_of(&first, "kept.csv").1;
    assert!(kept.is_some());
    // Never read before, and changed since it was last read.
    write(&f.root, "raw/new.dta", "more");
    write(&f.root, "raw/old.dta", "longer data");
    // Opening one of these would now fail, so a read would show.
    #[cfg(unix)]
    for path in ["kept.csv", "raw/new.dta", "raw/old.dta"] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(f.root.join(path), fs::Permissions::from_mode(0o000)).unwrap();
    }
    ONLINE_ONLY_PATHS.set(Some(&[
        "kept.csv",
        "raw/new.dta",
        "raw/old.dta",
        // As a snapshot of `raw` itself names it.
        "old.dta",
    ]));
    let read = refresh(&f.store, &f.ws);
    let checked = super::check_for_changes(&f.store, &f.ws);
    let captured = capture_inventory_at(&f.root, &[]);
    let snapshot = task_capture(&f.root, &f.root.join("raw"));
    ONLINE_ONLY_PATHS.set(None);
    for saved in [read, checked] {
        let inventory: Inventory = decode(&saved.unwrap()).unwrap();
        assert_eq!(hash_of(&inventory, "kept.csv").1, kept);
        for path in ["raw/new.dta", "raw/old.dta"] {
            assert_eq!(hash_of(&inventory, path), (ONLINE_ONLY.into(), None));
        }
        assert!(hash_of(&inventory, "paper.tex").1.is_some());
        assert!(inventory.complete);
        assert_eq!(
            inventory.warnings,
            ["2 online-only file(s) were listed but not downloaded."]
        );
    }
    assert_eq!(
        hash_of(&captured.unwrap(), "kept.csv"),
        (ONLINE_ONLY.into(), None)
    );
    assert!(snapshot
        .unwrap_err()
        .message
        .contains("online-only files. Make them available offline"));
}

#[test]
fn a_watched_folder_is_saved_and_reported_only_when_it_changed() {
    use crate::orchestration::project_events::PUBLISHED;
    let f = fixture();
    let check = || {
        InventoryScan::watch(&f.store, &f.ws)?
            .scan()?
            .commit_changes(&f.store)
    };
    let saved = || records(&f.store, &f.ws, "inventory").unwrap()[0].revision;
    let reported = || PUBLISHED.with_borrow_mut(std::mem::take);
    write(&f.root, "output/t1.tex", "1");
    write(&f.root, "output/t2.tex", "1");
    check().unwrap();
    let first = saved();
    // The first reading of a folder is where it starts.
    assert!(reported().is_empty());
    check().unwrap();
    assert_eq!(saved(), first);

    write(&f.root, "output/t1.tex", "22");
    check().unwrap();
    assert_eq!(reported()[0].paths, ["output/t1.tex"]);
    let second = saved();
    assert!(second > first);

    // A quiet check moves the time from which the next report counts, so a
    // file deleted now is not taken for one deleted during an earlier run.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let quiet = chrono::Utc::now().timestamp_millis() as u64;
    check().unwrap();
    assert_eq!(saved(), second);
    assert!(reported().is_empty());
    fs::remove_file(f.root.join("output/t2.tex")).unwrap();
    check().unwrap();
    let deleted = reported().remove(0);
    assert_eq!(deleted.paths, ["output/t2.tex"]);
    assert!(deleted.scan_from_ms.unwrap() >= quiet);
    // The row that says "missing" is not a change of its own.
    let third = saved();
    check().unwrap();
    assert_eq!(saved(), third);

    let held = super::super::lock(&f.store, &f.ws).unwrap();
    write(&f.root, "output/t1.tex", "333");
    assert_eq!(check().unwrap_err().code, "storage_conflict");
    drop(held);
    check().unwrap();
    assert_eq!(reported().len(), 1);
}

/// Runs `during` once, between listing the folder and reading its entries.
fn after_listing(during: impl Fn() + 'static) {
    let once = std::cell::Cell::new(true);
    let hook = move || {
        if once.replace(false) {
            during();
        }
    };
    AFTER_LISTING.with(|slot| *slot.borrow_mut() = Some(Box::new(hook)));
}

fn quiet_check(f: &super::super::test_support::Fixture) -> WorkbenchResult<Vec<String>> {
    use crate::orchestration::project_events::PUBLISHED;
    InventoryScan::watch(&f.store, &f.ws)?
        .scan()?
        .commit_changes(&f.store)?;
    let notices = PUBLISHED.with_borrow_mut(std::mem::take);
    Ok(notices
        .into_iter()
        .flat_map(|notice| notice.paths)
        .collect())
}

fn next_moment() {
    std::thread::sleep(std::time::Duration::from_millis(5));
}

#[test]
fn a_save_made_during_a_folder_check_goes_through_and_the_next_check_sees_it() {
    let f = fixture();
    write(&f.root, "notes.md", "draft");
    write(&f.root, "output/t1.tex", "1");
    quiet_check(&f).unwrap();
    next_moment();
    write(&f.root, "output/t1.tex", "2");
    let scan = InventoryScan::watch(&f.store, &f.ws).unwrap();
    let scanned = scan.scan().unwrap();
    // The check has read the folder and not saved it yet.
    super::super::studio_mutate(
        &f.store,
        super::super::studio::StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: "save".into(),
            action: super::super::studio::StudioAction::SaveText {
                checkpoint_id: None,
                path: "notes.md".into(),
                expected_hash: super::super::hash(b"draft"),
                content: "finished".into(),
            },
        },
    )
    .unwrap();
    scanned.commit_changes(&f.store).unwrap();
    crate::orchestration::project_events::PUBLISHED.take();
    assert_eq!(quiet_check(&f).unwrap(), ["notes.md"]);
}

#[test]
fn what_a_person_does_waits_for_the_moment_a_check_is_saved() {
    let f = fixture();
    write(&f.root, "notes.md", "draft");
    let held = super::super::lock(&f.store, &f.ws).unwrap();
    let release = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(held);
    });
    super::super::test_support::task(&f);
    release.join().unwrap();
    // Nobody waits for the quiet check, so it leaves a busy project alone.
    let held = super::super::lock(&f.store, &f.ws).unwrap();
    assert!(InventoryScan::watch(&f.store, &f.ws).is_err());
    drop(held);
}

#[test]
fn the_quiet_check_never_gets_in_the_way_of_one_on_screen() {
    let f = fixture();
    write(&f.root, "output/t1.tex", "1");
    quiet_check(&f).unwrap();
    next_moment();
    write(&f.root, "output/t1.tex", "2");
    let shown = InventoryScan::for_request(&f.store, request(&f.ws)).unwrap();
    assert!(quiet_check(&f).is_err());
    shown.scan().unwrap().commit(&f.store).unwrap();
    crate::orchestration::project_events::PUBLISHED.take();
    assert!(quiet_check(&f).unwrap().is_empty());
    assert!(ASKED.lock().unwrap().iter().all(|id| *id != f.ws));
}

#[cfg(unix)]
#[test]
fn a_change_made_while_a_file_cannot_be_read_is_reported_once_it_can() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture();
    let mode = |path: &str, mode| {
        fs::set_permissions(f.root.join(path), fs::Permissions::from_mode(mode)).unwrap();
    };
    write(&f.root, "output/t1.tex", "1");
    write(&f.root, "output/t2.tex", "1");
    quiet_check(&f).unwrap();
    next_moment();
    // One is being rewritten and one is new; the third is only out of reach.
    write(&f.root, "output/t1.tex", "2");
    write(&f.root, "output/t3.tex", "3");
    let files = ["output/t1.tex", "output/t2.tex", "output/t3.tex"];
    files.iter().for_each(|path| mode(path, 0o000));
    refresh(&f.store, &f.ws).unwrap();
    crate::orchestration::project_events::PUBLISHED.take();
    assert!(quiet_check(&f).unwrap().is_empty());
    files.iter().for_each(|path| mode(path, 0o644));
    assert_eq!(quiet_check(&f).unwrap(), ["output/t1.tex", "output/t3.tex"]);
    assert!(quiet_check(&f).unwrap().is_empty());
}

#[test]
fn a_file_too_large_to_read_still_counts_as_changed_and_added() {
    let f = fixture();
    let large = |path: &str, more: u64| {
        let file = fs::File::create(f.root.join(path)).unwrap();
        file.set_len(MAX_FILE + more).unwrap();
    };
    large("panel.dta", 1);
    assert!(quiet_check(&f).unwrap().is_empty());
    assert!(quiet_check(&f).unwrap().is_empty());
    next_moment();
    large("panel.dta", 1);
    large("wages.dta", 1);
    assert_eq!(quiet_check(&f).unwrap(), ["panel.dta", "wages.dta"]);
    assert!(quiet_check(&f).unwrap().is_empty());
}

#[test]
fn a_file_away_for_a_moment_is_not_deleted() {
    let f = fixture();
    write(&f.root, "main.pdf", "pdf");
    write(&f.root, "notes.md", "text");
    quiet_check(&f).unwrap();
    let path = f.root.join("main.pdf");
    fs::remove_file(&path).unwrap();
    after_listing(move || fs::write(&path, "pdf").unwrap());
    let during = quiet_check(&f);
    AFTER_LISTING.with(|slot| *slot.borrow_mut() = None);
    assert!(during.unwrap().is_empty());
    assert!(quiet_check(&f).unwrap().is_empty());
    let saved: Inventory = decode(&records(&f.store, &f.ws, "inventory").unwrap()[0]).unwrap();
    assert_eq!(listed(&saved), ["main.pdf", "notes.md"]);

    // One renamed only in its letter case goes, where the disk ignores case too.
    fs::rename(f.root.join("notes.md"), f.root.join("Notes.md")).unwrap();
    assert_eq!(quiet_check(&f).unwrap(), ["Notes.md", "notes.md"]);
    assert!(quiet_check(&f).unwrap().is_empty());
}

#[test]
fn inventory_limits_a_single_wide_directory() {
    use crate::workbench::store::CreateWorkspaceRequest;
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path().join("project");
    fs::create_dir(&dir).unwrap();
    let store = Store::open_at(&temp.path().join("store")).unwrap();
    let ws = store
        .create_workspace(CreateWorkspaceRequest {
            name: "Scan".into(),
            root: Some(dir.to_string_lossy().into()),
            operation_id: "scan".into(),
        })
        .unwrap()
        .record
        .id;
    fs::write(dir.join("zz_original.txt"), b"keep").unwrap();
    refresh(&store, &ws).unwrap();
    for i in 0..MAX_FILES {
        fs::write(dir.join(i.to_string()), []).unwrap();
    }
    let scan: Inventory = decode(&refresh(&store, &ws).unwrap()).unwrap();
    assert!(scan.files.len() <= MAX_FILES);
    assert!(!scan.complete);
    assert!(scan.warnings.iter().any(|w| w == LIMIT_WARNING));
    assert!(scan
        .files
        .iter()
        .any(|f| f.path == "zz_original.txt" && f.hash.is_some() && f.status != "missing"));
}
