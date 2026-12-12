//! Researcher-managed path rules. The lease spans each admitted agent write so
//! a successful lock also covers commands which were already starting.
use super::*;

pub fn list(store: &Store, ws: &str) -> WorkbenchResult<BTreeSet<String>> {
    valid_id(ws)?;
    let conn = store.connection()?;
    let mut query = conn
        .prepare("SELECT path FROM agent_file_locks WHERE workspace_id=?1")
        .map_err(err)?;
    let rows = query
        .query_map([ws], |r| r.get::<_, String>(0))
        .map_err(err)?;
    rows.collect::<rusqlite::Result<BTreeSet<_>>>().map_err(err)
}

fn lease(store: &Store, ws: &str, exclusive: bool) -> WorkbenchResult<fs::File> {
    valid_id(ws)?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(store.root_path().join(format!(".agent-writes-{ws}.lock")))
        .map_err(err)?;
    let acquired = if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    };
    acquired.map_err(|_| {
        WorkbenchError::conflict(
            "An assistant write or file lock change is in progress. Try again when it finishes.",
        )
    })?;
    Ok(file)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LockPaths {
    pub root: PathBuf,
    pub paths: Vec<String>,
}

pub fn set(store: &Store, ws: &str, path: &str, locked: bool) -> WorkbenchResult<BTreeSet<String>> {
    update(store, ws, &[path], Targets::Single, locked)
}

pub fn set_output(
    store: &Store,
    ws: &str,
    output: &LockPaths,
    locked: bool,
) -> WorkbenchResult<BTreeSet<String>> {
    // A discovery scan inspects at most 50,000 entries. Unlocking remains
    // scoped to the individual output reviewed in its file-lock dialog.
    let limit = if locked { 50_000 } else { 2 };
    if output.paths.is_empty() || output.paths.len() > limit {
        return Err(WorkbenchError::invalid(
            "Choose files from the reviewed outputs.",
        ));
    }
    let paths: Vec<_> = output.paths.iter().map(String::as_str).collect();
    update(store, ws, &paths, Targets::Output(&output.root), locked)
}

enum Targets<'a> {
    Single,
    Output(&'a Path),
    Selection(&'a Path),
}

pub fn set_selection(
    store: &Store,
    ws: &str,
    selection: &LockPaths,
    locked: bool,
) -> WorkbenchResult<BTreeSet<String>> {
    if selection.paths.is_empty() || selection.paths.len() > 50_000 {
        return Err(WorkbenchError::invalid(
            "Choose up to 50,000 files and folders at a time.",
        ));
    }
    let mut paths: Vec<_> = selection.paths.iter().map(String::as_str).collect();
    // Visit selected folders before their children, regardless of click order.
    paths.sort_unstable_by_key(|path| path.len());
    update(
        store,
        ws,
        &paths,
        Targets::Selection(&selection.root),
        locked,
    )
}

fn update(
    store: &Store,
    ws: &str,
    paths: &[&str],
    targets: Targets<'_>,
    locked: bool,
) -> WorkbenchResult<BTreeSet<String>> {
    for path in paths {
        files::relative(path)?;
    }
    let _guard = lock_waiting(store, ws)?;
    let _lease = lease(store, ws, true)?;
    if locked && research::jobs::workspace_active(ws) {
        return Err(WorkbenchError::conflict(
            "Finish the project's active jobs before locking files.",
        ));
    }
    scope(store, ws)?;
    let expected_root = match targets {
        Targets::Single => None,
        Targets::Output(root) | Targets::Selection(root) => Some(root),
    };
    if locked || expected_root.is_some() {
        let folder = root(store, ws)?;
        if let Some(expected) = expected_root {
            if !expected.is_absolute() || expected.canonicalize().ok().as_ref() != Some(&folder) {
                return Err(WorkbenchError::conflict(
                    "The project folder changed. Review your selection again before changing its locks.",
                ));
            }
        }
        let safe = files::SafeRoot::open(&folder)?;
        for path in paths {
            let valid = match safe.stat(path)? {
                None => !locked,
                Some(s) => {
                    s.kind == files::EntryKind::File
                        || (!matches!(targets, Targets::Output(_))
                            && s.kind == files::EntryKind::Folder)
                }
            };
            if !valid {
                return Err(WorkbenchError::invalid(format!(
                    "Cannot change locks for {path}. Check its location in the project folder."
                )));
            }
        }
    }
    let mut rules = list(store, ws)?;
    let mut covered: BTreeSet<_> = rules.iter().map(|rule| normalized(rule)).collect();
    let mut db = store.connection()?;
    let tx = db.transaction().map_err(err)?;
    if locked {
        for &path in paths {
            let key = normalized(path);
            // An output inherits its folder's rule. Keep the folder as the
            // sole owner of that protection when locking the other file.
            if expected_root.is_some()
                && (covered.contains(&key)
                    || key
                        .match_indices('/')
                        .any(|(i, _)| covered.contains(&key[..i])))
            {
                continue;
            }
            tx.execute(
                "INSERT OR IGNORE INTO agent_file_locks (workspace_id,path) VALUES (?1,?2)",
                params![ws, path],
            )
            .map_err(err)?;
            covered.insert(key);
            rules.insert(path.to_owned());
        }
    } else {
        let selected: BTreeSet<_> = paths.iter().map(|path| normalized(path)).collect();
        let exact: Vec<_> = rules
            .iter()
            .filter(|rule| selected.contains(&normalized(rule)))
            .cloned()
            .collect();
        for rule in exact {
            tx.execute(
                "DELETE FROM agent_file_locks WHERE workspace_id=?1 AND path=?2",
                params![ws, rule],
            )
            .map_err(err)?;
            rules.remove(&rule);
        }
    }
    tx.commit().map_err(err)?;
    Ok(rules)
}

fn normalized(path: &str) -> String {
    if cfg!(any(windows, target_os = "macos")) {
        path.to_lowercase()
    } else {
        path.to_owned()
    }
}

fn check(paths: &BTreeSet<String>, path: &str) -> WorkbenchResult<()> {
    files::relative(path)?;
    check_rules(paths, path)
}

fn check_rules(paths: &BTreeSet<String>, path: &str) -> WorkbenchResult<()> {
    let candidate = normalized(path);
    if let Some(locked) = paths.iter().find(|p| {
        let rule = normalized(p);
        candidate == rule
            || rule
                .strip_prefix(&candidate)
                .is_some_and(|s| s.starts_with('/'))
            || candidate
                .strip_prefix(&rule)
                .is_some_and(|s| s.starts_with('/'))
    }) {
        return Err(WorkbenchError::invalid(format!(
            "The researcher locked {locked} against assistant edits."
        )));
    }
    Ok(())
}

pub(super) fn check_paths<'a>(
    store: &Store,
    ws: &str,
    paths: impl Iterator<Item = &'a str>,
) -> WorkbenchResult<()> {
    let rules = list(store, ws)?;
    for path in paths {
        files::recorded(path)?;
        check_rules(&rules, path)?;
    }
    Ok(())
}

pub(super) fn admit(
    store: &Store,
    ws: &str,
    folder: &Path,
    path: &str,
) -> WorkbenchResult<fs::File> {
    let guard = lease(store, ws, false)?;
    let rules = list(store, ws)?;
    check(&rules, path)?;
    // Resolve native aliases, including short Windows directory names, for
    // existing files and for creates beneath an existing parent.
    if !rules.is_empty() {
        let target = folder.join(path);
        let actual = if target.exists() {
            target.canonicalize().map_err(err)?
        } else {
            target
                .parent()
                .ok_or_else(|| WorkbenchError::invalid("Invalid file path"))?
                .canonicalize()
                .map_err(err)?
                .join(
                    target
                        .file_name()
                        .ok_or_else(|| WorkbenchError::invalid("Invalid file path"))?,
                )
        };
        let root = folder.canonicalize().map_err(err)?;
        let relative = actual
            .strip_prefix(root)
            .map_err(err)?
            .to_string_lossy()
            .replace(std::path::MAIN_SEPARATOR, "/");
        check(&rules, &relative)?;
    }
    Ok(guard)
}

pub(crate) fn shell_access(store: &Store, ws: &str) -> WorkbenchResult<(bool, Option<fs::File>)> {
    let guard = lease(store, ws, false)?;
    if list(store, ws)?.is_empty() {
        Ok((true, Some(guard)))
    } else {
        Ok((false, None))
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::fixture;
    use super::*;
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
}
