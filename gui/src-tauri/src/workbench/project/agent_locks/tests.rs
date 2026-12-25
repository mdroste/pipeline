use super::super::test_support::fixture;
use super::super::{id, studio};
use super::*;
use serde_json::Value;
#[test]
fn recorded_generated_folder_paths_still_obey_locks_and_path_validation() {
    let f = fixture();
    let generated = ".pipeline-workbench/generated/a/plot.py".to_string();
    let allowed = |path: &str| check_paths(&f.store, &f.ws, std::iter::once(path));
    allowed(&generated).unwrap();
    assert!(check(&BTreeSet::new(), &generated).is_err());
    for bad in [
        ".git/config",
        "../elsewhere",
        ".pipeline-workbench/../private",
    ] {
        assert!(allowed(bad).is_err());
    }
    f.store
        .connection()
        .unwrap()
        .execute(
            "INSERT INTO agent_file_locks(workspace_id,path) VALUES (?1,?2)",
            rusqlite::params![f.ws, ".pipeline-workbench/generated"],
        )
        .unwrap();
    assert!(allowed(&generated).unwrap_err().message.contains("locked"));
}

#[test]
fn bulk_output_locks_commit_the_whole_review_or_none_of_it() {
    let f = fixture();
    let mut batch = LockPaths {
        root: f.root.clone(),
        paths: Vec::new(),
    };
    for i in 0..20 {
        let dir = format!("seminar-{i}");
        fs::create_dir(f.root.join(&dir)).unwrap();
        for name in ["main.tex", "main.pdf"] {
            let path = format!("{dir}/{name}");
            fs::write(f.root.join(&path), "draft").unwrap();
            batch.paths.push(path);
        }
    }
    set(&f.store, &f.ws, "seminar-0", true).unwrap();
    fs::write(f.root.join("unselected.tex"), "paper").unwrap();
    batch.paths.push("missing.pdf".into());
    assert!(set_output(&f.store, &f.ws, &batch, true).is_err());
    assert_eq!(
        list(&f.store, &f.ws).unwrap(),
        BTreeSet::from(["seminar-0".into()])
    );
    batch.paths.pop();
    batch.paths.push(batch.paths[2].clone());
    let locked = set_output(&f.store, &f.ws, &batch, true).unwrap();
    assert_eq!(locked.len(), 39);
    assert!(!locked.contains("seminar-0/main.tex"));
    for path in &batch.paths {
        assert!(admit(&f.store, &f.ws, &f.root, path).is_err());
    }
    assert!(admit(&f.store, &f.ws, &f.root, "unselected.tex").is_ok());
    assert_eq!(set_output(&f.store, &f.ws, &batch, true).unwrap(), locked);
    assert!(set_output(&f.store, &f.ws, &batch, false).is_err());
}

#[test]
fn output_locks_keep_the_pair_atomic_and_respect_folder_rules() {
    let f = fixture();
    fs::create_dir(f.root.join("talk")).unwrap();
    fs::write(f.root.join("talk/main.tex"), "slides").unwrap();
    let mut pair = LockPaths {
        root: f.root.clone(),
        paths: vec!["talk/main.tex".into(), "slides.pdf".into()],
    };
    assert!(set_output(&f.store, &f.ws, &pair, true).is_err());
    assert!(list(&f.store, &f.ws).unwrap().is_empty());
    fs::write(f.root.join("slides.pdf"), "pdf").unwrap();
    assert_eq!(set_output(&f.store, &f.ws, &pair, true).unwrap().len(), 2);
    assert_eq!(set_output(&f.store, &f.ws, &pair, true).unwrap().len(), 2);
    assert!(admit(&f.store, &f.ws, &f.root, "talk/main.tex").is_err());
    assert!(admit(&f.store, &f.ws, &f.root, "slides.pdf").is_err());
    assert!(set_output(&f.store, &f.ws, &pair, false)
        .unwrap()
        .is_empty());
    set(&f.store, &f.ws, "talk", true).unwrap();
    let expected = BTreeSet::from(["talk".into(), "slides.pdf".into()]);
    assert_eq!(set_output(&f.store, &f.ws, &pair, true).unwrap(), expected);
    pair.root = f.root.join("talk");
    assert!(set_output(&f.store, &f.ws, &pair, false).is_err());
    assert_eq!(list(&f.store, &f.ws).unwrap(), expected);
    pair.root = f.root.clone();
    assert_eq!(
        set_output(&f.store, &f.ws, &pair, false).unwrap(),
        BTreeSet::from(["talk".into()])
    );
    pair.paths = vec!["talk".into()];
    assert!(set_output(&f.store, &f.ws, &pair, false).is_err());
    assert!(set_output(&f.store, &f.ws, &pair, true).is_err());
}

#[test]
fn selected_files_and_folders_change_together_and_only_remove_selected_rules() {
    let f = fixture();
    for folder in ["talk", "data"] {
        fs::create_dir(f.root.join(folder)).unwrap();
        fs::write(f.root.join(folder).join("notes.txt"), "notes").unwrap();
    }
    fs::write(f.root.join("draft.md"), "draft").unwrap();
    set(&f.store, &f.ws, "data", true).unwrap();
    let mut batch = LockPaths {
        root: f.root.clone(),
        paths: [
            "talk/notes.txt",
            "data/notes.txt",
            "draft.md",
            "talk",
            "missing",
        ]
        .map(String::from)
        .to_vec(),
    };
    assert!(set_selection(&f.store, &f.ws, &batch, true).is_err());
    assert_eq!(
        list(&f.store, &f.ws).unwrap(),
        BTreeSet::from(["data".into()])
    );
    batch.paths.pop();
    let rules = set_selection(&f.store, &f.ws, &batch, true).unwrap();
    assert_eq!(
        rules,
        BTreeSet::from(["data".into(), "draft.md".into(), "talk".into()])
    );
    // An independent child rule survives unlocking just its parent.
    set(&f.store, &f.ws, "talk/notes.txt", true).unwrap();
    batch.paths.remove(0);
    batch.root = f.root.join("talk");
    assert!(set_selection(&f.store, &f.ws, &batch, false).is_err());
    batch.root = f.root.clone();
    assert_eq!(
        set_selection(&f.store, &f.ws, &batch, false).unwrap(),
        BTreeSet::from(["data".into(), "talk/notes.txt".into()])
    );
}

#[test]
fn creates_in_new_folders_are_admitted_unless_a_locked_folder_holds_them() {
    let f = fixture();
    fs::create_dir(f.root.join("seminar")).unwrap();
    fs::write(f.root.join("seminar/talk.tex"), "slides").unwrap();
    set(&f.store, &f.ws, "seminar/talk.tex", true).unwrap();
    assert!(admit(&f.store, &f.ws, &f.root, "new/dir/file.md").is_ok());
    assert!(admit(&f.store, &f.ws, &f.root, "seminar/new/x.tex").is_ok());
    assert!(admit(&f.store, &f.ws, &f.root, "seminar/talk.tex").is_err());
    set(&f.store, &f.ws, "seminar", true).unwrap();
    assert!(admit(&f.store, &f.ws, &f.root, "new/dir/file.md").is_ok());
    let refused = admit(&f.store, &f.ws, &f.root, "seminar/new/x.tex").unwrap_err();
    assert!(refused.message.contains("locked seminar"), "{refused:?}");
    #[cfg(unix)]
    {
        // An alias to a locked folder is seen through, even below a new folder.
        std::os::unix::fs::symlink(f.root.join("seminar"), f.root.join("alias")).unwrap();
        assert!(admit(&f.store, &f.ws, &f.root, "alias/new/x.tex").is_err());
        std::os::unix::fs::symlink(f._temp.path(), f.root.join("outside")).unwrap();
        assert!(admit(&f.store, &f.ws, &f.root, "outside/new/x.tex").is_err());
        std::os::unix::fs::symlink(f.root.join("gone"), f.root.join("dangling")).unwrap();
        assert!(admit(&f.store, &f.ws, &f.root, "dangling/x.tex").is_err());
    }
}

fn move_in_files(
    f: &super::super::test_support::Fixture,
    from: &str,
    to: &str,
) -> WorkbenchResult<Value> {
    studio::studio_mutate(
        &f.store,
        studio::StudioMutation {
            workspace_id: f.ws.clone(),
            operation_id: id("move").unwrap(),
            action: studio::StudioAction::MoveEntry {
                from: from.into(),
                to: to.into(),
            },
        },
    )
}

#[test]
fn a_lock_follows_the_file_or_folder_it_protects_when_it_moves() {
    let f = fixture();
    fs::create_dir_all(f.root.join("data/raw")).unwrap();
    fs::write(f.root.join("data/raw/data.csv"), "rows").unwrap();
    fs::write(f.root.join("data/notes.md"), "notes").unwrap();
    fs::create_dir(f.root.join("paper")).unwrap();
    fs::write(f.root.join("paper/fig.pdf"), "pdf").unwrap();
    fs::write(f.root.join("taken.md"), "taken").unwrap();
    set(&f.store, &f.ws, "data/raw", true).unwrap();
    set(&f.store, &f.ws, "data/notes.md", true).unwrap();
    set(&f.store, &f.ws, "paper", true).unwrap();

    // A renamed folder keeps its rule, and the rules beneath it move along.
    move_in_files(&f, "data", "source").unwrap();
    assert_eq!(
        list(&f.store, &f.ws).unwrap(),
        BTreeSet::from([
            "paper".into(),
            "source/notes.md".into(),
            "source/raw".into()
        ])
    );
    assert!(admit(&f.store, &f.ws, &f.root, "source/raw/data.csv").is_err());
    assert!(admit(&f.store, &f.ws, &f.root, "source/raw/new.csv").is_err());
    // A new folder at the old path inherits nothing.
    assert!(admit(&f.store, &f.ws, &f.root, "data/raw/new.csv").is_ok());

    // A file moved out of a locked folder keeps a lock of its own.
    move_in_files(&f, "paper/fig.pdf", "fig.pdf").unwrap();
    assert!(admit(&f.store, &f.ws, &f.root, "fig.pdf").is_err());
    assert!(list(&f.store, &f.ws).unwrap().contains("fig.pdf"));

    // A move that fails leaves every rule as it was.
    let before = list(&f.store, &f.ws).unwrap();
    assert!(move_in_files(&f, "source/notes.md", "taken.md").is_err());
    assert_eq!(list(&f.store, &f.ws).unwrap(), before);
    assert!(admit(&f.store, &f.ws, &f.root, "taken.md").is_ok());
}

#[test]
fn agent_locks_guard_descendants_commands_and_unlocks() {
    let f = fixture();
    fs::create_dir(f.root.join("raw")).unwrap();
    fs::write(f.root.join("raw/data.csv"), "original").unwrap();
    let (write, lease) = shell_access(&f.store, &f.ws).unwrap();
    assert!(write);
    assert!(set(&f.store, &f.ws, "raw", true).is_err());
    drop(lease);
    set(&f.store, &f.ws, "raw", true).unwrap();
    assert!(admit(&f.store, &f.ws, &f.root, "raw/data.csv").is_err());
    assert!(admit(&f.store, &f.ws, &f.root, "raw/new.csv").is_err());
    assert!(admit(&f.store, &f.ws, &f.root, "raw-summary.csv").is_ok());
    assert!(!shell_access(&f.store, &f.ws).unwrap().0);
    set(&f.store, &f.ws, "raw", false).unwrap();
    assert!(admit(&f.store, &f.ws, &f.root, "raw/data.csv").is_ok());
}
