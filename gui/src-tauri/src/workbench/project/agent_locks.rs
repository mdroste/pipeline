//! Researcher-managed path rules. The lease spans each admitted agent write so
//! a successful lock also covers commands which were already starting. A rule
//! follows the file or folder it protects when Files moves or renames it.
//! An unlocked path keeps its row, dated, so the change can reach the
//! researcher's other computers (see `sync/locks.rs`).
use super::{
    err, files, lock_waiting, research, root, scope, valid_id, Store, WorkbenchError,
    WorkbenchResult,
};
use rusqlite::Connection;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn list(store: &Store, ws: &str) -> WorkbenchResult<BTreeSet<String>> {
    valid_id(ws)?;
    let conn = store.pooled_connection()?;
    let mut query = conn
        .prepare("SELECT path FROM agent_file_locks WHERE workspace_id=?1 AND locked=1")
        .map_err(err)?;
    let rows = query
        .query_map([ws], |r| r.get::<_, String>(0))
        .map_err(err)?;
    rows.collect::<rusqlite::Result<BTreeSet<_>>>().map_err(err)
}

/// One path's lock, or its removal, as each computer writes it for the others.
/// Clocks can be wrong, so a date never decides whether a path is locked: it
/// names one lock, and an unlock lists the locks it took off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Rule {
    workspace_id: String,
    path: String,
    locked: bool,
    /// When the lock was set or taken off. Empty for a lock older than dates.
    changed_at: String,
    /// The `changed_at` of every lock taken off this path.
    #[serde(default)]
    removed: BTreeSet<String>,
    /// The lock left because its file or folder moved, not because the
    /// researcher unlocked it.
    #[serde(default)]
    moved: bool,
}

/// A date in the one form that sorts as text, or none for an undated lock.
fn dated(text: &str) -> Option<chrono::DateTime<chrono::Utc>> {
    chrono::DateTime::parse_from_rfc3339(text)
        .ok()
        .map(|date| date.to_utc())
}
fn stamp(date: chrono::DateTime<chrono::Utc>) -> String {
    date.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

const RULE_COLUMNS: &str = "workspace_id,path,locked,changed_at,removed_json,moved";
fn read_rule(row: &rusqlite::Row<'_>) -> rusqlite::Result<Rule> {
    Ok(Rule {
        workspace_id: row.get(0)?,
        path: row.get(1)?,
        locked: row.get(2)?,
        changed_at: row.get(3)?,
        removed: serde_json::from_str(&row.get::<_, String>(4)?).unwrap_or_default(),
        moved: row.get(5)?,
    })
}

fn saved_rule(conn: &Connection, ws: &str, path: &str) -> WorkbenchResult<Option<Rule>> {
    conn.query_row(
        &format!("SELECT {RULE_COLUMNS} FROM agent_file_locks WHERE workspace_id=?1 AND path=?2"),
        [ws, path],
        read_rule,
    )
    .optional()
    .map_err(err)
}

fn save_rule(conn: &Connection, rule: &Rule) -> WorkbenchResult<()> {
    conn.execute(
        "INSERT INTO agent_file_locks(workspace_id,path,locked,changed_at,removed_json,moved) VALUES (?1,?2,?3,?4,?5,?6)
         ON CONFLICT(workspace_id,path) DO UPDATE SET locked=excluded.locked,changed_at=excluded.changed_at,removed_json=excluded.removed_json,moved=excluded.moved",
        params![
            rule.workspace_id,
            rule.path,
            rule.locked,
            rule.changed_at,
            serde_json::to_string(&rule.removed).map_err(err)?,
            rule.moved
        ],
    )
    .map_err(err)?;
    Ok(())
}

#[derive(Clone, Copy, PartialEq)]
enum Change {
    Lock,
    Unlock,
    /// The file or folder is no longer at this path.
    Moved,
}

/// Locks or unlocks one path here. The change is dated after every one it
/// follows, so no two locks of a path share a date.
fn write_rule(conn: &Connection, ws: &str, path: &str, change: Change) -> WorkbenchResult<()> {
    let saved = saved_rule(conn, ws, path)?;
    let locked = change == Change::Lock;
    if saved.as_ref().map_or(!locked, |rule| rule.locked == locked) {
        return Ok(());
    }
    let mut removed = BTreeSet::new();
    let mut at = chrono::Utc::now();
    if let Some(before) = saved {
        let known = before.removed.iter().chain([&before.changed_at]);
        if let Some(last) = known.filter_map(|date| dated(date)).max() {
            at = at.max(last + chrono::Duration::milliseconds(1));
        }
        removed = before.removed;
        if before.locked {
            removed.insert(before.changed_at);
        }
    }
    save_rule(
        conn,
        &Rule {
            workspace_id: ws.into(),
            path: path.into(),
            locked,
            changed_at: stamp(at),
            removed,
            moved: change == Change::Moved,
        },
    )
}

/// Every path a lock was set on or taken off, for sync.
pub(crate) fn rules(conn: &Connection) -> WorkbenchResult<Vec<Rule>> {
    let mut query = conn
        .prepare(&format!(
            "SELECT {RULE_COLUMNS} FROM agent_file_locks ORDER BY workspace_id,path"
        ))
        .map_err(err)?;
    let rows = query.query_map([], read_rule).map_err(err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(err)
}

/// What two computers know about one path, together. A lock stays until someone
/// who had it takes it off, so one computer's unlock never removes a lock the
/// other set meanwhile. Of two locks, the later replaces the earlier.
fn combined(here: Rule, mut other: Rule) -> Rule {
    let mut removed = here.removed.clone();
    removed.append(&mut other.removed);
    let mut locks: Vec<_> = [&here, &other]
        .into_iter()
        .filter(|rule| rule.locked && !removed.contains(&rule.changed_at))
        .map(|rule| rule.changed_at.clone())
        .collect();
    locks.sort();
    locks.dedup();
    let lock = locks.pop();
    removed.extend(locks);
    Rule {
        locked: lock.is_some(),
        moved: lock.is_none() && [&here, &other].iter().all(|rule| rule.locked || rule.moved),
        changed_at: lock.unwrap_or_else(|| here.changed_at.clone().max(other.changed_at)),
        removed,
        ..here
    }
}

/// Whether a file or folder is at this path here. One that can't be looked up,
/// as on a drive that is not connected, counts as there.
fn present(conn: &Connection, rule: &Rule) -> WorkbenchResult<bool> {
    let root: Option<String> = conn
        .query_row(
            "SELECT root FROM workspaces WHERE id=?1",
            [&rule.workspace_id],
            |row| row.get(0),
        )
        .map_err(err)?;
    Ok(root
        .map(PathBuf::from)
        .is_none_or(|root| !root.is_dir() || fs::symlink_metadata(root.join(&rule.path)).is_ok()))
}

/// Takes on the changes other computers made, and says how many locks changed
/// here. A project that hasn't arrived is left for a later sync, as is a file
/// that moved there and not yet here. The caller holds every conversation, so
/// no assistant is writing.
pub(crate) fn adopt(conn: &Connection, incoming: &[Rule]) -> WorkbenchResult<usize> {
    // A project can hold thousands of locks, and nearly all are the same on
    // every computer.
    let mut saved: HashMap<_, _> = rules(conn)?
        .into_iter()
        .map(|rule| ((rule.workspace_id.clone(), rule.path.clone()), rule))
        .collect();
    let mut changed = 0;
    for rule in incoming {
        let key = (rule.workspace_id.clone(), rule.path.clone());
        let here = saved.get(&key);
        if here == Some(rule) {
            continue;
        }
        let tidy = |date: &str| dated(date).map(stamp).unwrap_or_default();
        let other = Rule {
            changed_at: tidy(&rule.changed_at),
            removed: rule
                .removed
                .iter()
                .filter(|date| date.is_empty() || dated(date).is_some())
                .map(|date| tidy(date))
                .collect(),
            ..rule.clone()
        };
        let next = combined(here.cloned().unwrap_or_else(|| other.clone()), other);
        if here == Some(&next) || files::recorded(&rule.path).is_err() {
            continue;
        }
        let arrived: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM workspaces WHERE id=?1)",
                [&rule.workspace_id],
                |row| row.get(0),
            )
            .map_err(err)?;
        let was = here.is_some_and(|rule| rule.locked);
        if !arrived || (was && next.moved && present(conn, &next)?) {
            continue;
        }
        save_rule(conn, &next)?;
        changed += usize::from(was != next.locked);
        saved.insert(key, next);
    }
    Ok(changed)
}

/// Sets every lock of one project folder on the folder that takes its place.
pub(crate) fn hand_over(conn: &Connection, from: &str, to: &str) -> WorkbenchResult<()> {
    for rule in rules(conn)? {
        if rule.workspace_id == from && rule.locked {
            write_rule(conn, to, &rule.path, Change::Lock)?;
        }
    }
    Ok(())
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
    if locked {
        research::jobs::ensure_project_idle(ws, "locking files")?;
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
            write_rule(&tx, ws, path, Change::Lock)?;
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
            write_rule(&tx, ws, &rule, Change::Unlock)?;
            rules.remove(&rule);
        }
    }
    tx.commit().map_err(err)?;
    Ok(rules)
}

/// Carries the rules on `from`, and on anything under it, over to `to` when
/// the entry moves, so a renamed folder stays protected. An entry moved out of
/// a locked folder keeps a lock of its own. New rules are written before the
/// move and old ones removed after it, so the entry is never unprotected.
/// Runs under the project lock that every move takes.
pub(super) fn carry_through_move(
    store: &Store,
    ws: &str,
    from: &str,
    to: &str,
    operation: impl FnOnce() -> WorkbenchResult<()>,
) -> WorkbenchResult<()> {
    let rules = list(store, ws)?;
    let mut moved: Vec<(Option<&String>, String)> = rules
        .iter()
        .filter_map(|rule| {
            let rest = below(rule, from)?;
            Some((
                Some(rule),
                std::iter::once(to)
                    .chain(rest)
                    .collect::<Vec<_>>()
                    .join("/"),
            ))
        })
        .filter(|(old, new)| old.is_none_or(|old| old != new))
        .collect();
    let inherited = rules
        .iter()
        .any(|rule| below(from, rule).is_some_and(|rest| !rest.is_empty()));
    let covered = rules
        .iter()
        .chain(moved.iter().map(|(_, new)| new))
        .any(|rule| below(to, rule).is_some());
    if inherited && !covered {
        moved.push((None, to.to_owned()));
    }
    if moved.is_empty() {
        return operation();
    }
    let _lease = lease(store, ws, true)?;
    let added: Vec<&str> = moved
        .iter()
        .map(|(_, new)| new.as_str())
        .filter(|new| !rules.contains(*new))
        .collect();
    write_rules(store, ws, &added, Change::Lock)?;
    if let Err(error) = operation() {
        let _ = write_rules(store, ws, &added, Change::Unlock);
        return Err(error);
    }
    let removed: Vec<&str> = moved
        .iter()
        .filter_map(|(old, _)| old.map(String::as_str))
        .filter(|old| !moved.iter().any(|(_, new)| new == old))
        .collect();
    // The entry has moved. A rule left on its old path would only protect a
    // path that no longer exists, so this cleanup cannot fail the move.
    let _ = write_rules(store, ws, &removed, Change::Moved);
    Ok(())
}

/// The components of `path` beneath `prefix`, when `path` is `prefix` or lies
/// under it.
fn below<'a>(path: &'a str, prefix: &str) -> Option<Vec<&'a str>> {
    let mut parts = path.split('/');
    for expected in prefix.split('/') {
        match parts.next() {
            Some(part) if normalized(part) == normalized(expected) => {}
            _ => return None,
        }
    }
    Some(parts.collect())
}

fn write_rules(store: &Store, ws: &str, paths: &[&str], change: Change) -> WorkbenchResult<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let mut db = store.connection()?;
    let tx = db.transaction().map_err(err)?;
    for path in paths {
        write_rule(&tx, ws, path, change)?;
    }
    tx.commit().map_err(err)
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
    // Resolve native aliases, including short Windows directory names, through
    // the deepest part of the path that exists. A create adds the folders
    // below it, and new folders have no alias. Anything that resolves outside
    // the project is refused.
    if !rules.is_empty() {
        let target = folder.join(path);
        let mut existing = target.as_path();
        let mut created = Vec::new();
        while fs::symlink_metadata(existing).is_err() {
            created.push(
                existing
                    .file_name()
                    .ok_or_else(|| WorkbenchError::invalid("Invalid file path"))?,
            );
            existing = existing
                .parent()
                .ok_or_else(|| WorkbenchError::invalid("Invalid file path"))?;
        }
        let mut actual = existing.canonicalize().map_err(err)?;
        actual.extend(created.iter().rev());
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
}
