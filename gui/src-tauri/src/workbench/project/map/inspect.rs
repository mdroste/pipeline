//! Binds the project map to one project: its folder as listed now, its build
//! settings, its Git history, and the little that is kept between readings.

use super::super::version_control::Git;
use super::super::{
    decode, err, files, home_record, inventory, now, records_with_values, root, valid_id,
    ProjectHomeSettings,
};
use super::{checks, paths, Changed, Context, Folder, Grid, ProjectMap, SourceFile};
use crate::workbench::store::{Store, WorkbenchError, WorkbenchResult};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

/// Earlier readings kept for each generated table, besides the newest.
const EARLIER_TABLES: usize = 5;
/// Tables remembered for one project, and dismissals.
const MAX_TABLES: usize = 400;
const MAX_DISMISSED: usize = 2_000;
/// Commits read for change times. Older files fall back to file times.
const MAX_COMMITS: &str = "3000";
/// LaTeX logs are text, but a long run writes more than a source file holds.
const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;
/// A PDF this much older than a source is behind it.
const SLACK_MS: u64 = 2_000;

/// The map, with what only the project knows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMapView {
    #[serde(flatten)]
    pub map: ProjectMap,
    pub built: Option<Built>,
    pub read_at: String,
}

/// The paper's PDF, as LaTeX last left it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Built {
    pub pdf: String,
    pub pages: Option<u32>,
    pub built_ms: Option<u64>,
    /// A file of the paper that changed after the PDF was written.
    pub behind: Option<String>,
    pub behind_ms: Option<u64>,
}

/// What is kept between readings. Everything else is read again each time.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Kept {
    /// Readings of each generated table, newest first.
    tables: BTreeMap<String, Vec<Grid>>,
    /// Number notes the researcher dismissed.
    dismissed: Vec<String>,
}

fn kept_path(store: &Store, workspace_id: &str) -> PathBuf {
    store
        .root_path()
        .join("project-map")
        .join(format!("{workspace_id}.json"))
}

fn kept(store: &Store, workspace_id: &str) -> Kept {
    fs::read(kept_path(store, workspace_id))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn keep(store: &Store, workspace_id: &str, kept: &Kept) -> WorkbenchResult<()> {
    let path = kept_path(store, workspace_id);
    let folder = path.parent().expect("a file in a folder");
    fs::create_dir_all(folder).map_err(err)?;
    // Written beside and renamed, so a reader never sees half a file.
    let partial = folder.join(format!("{workspace_id}.{}.partial", std::process::id()));
    fs::write(&partial, serde_json::to_vec(kept).map_err(err)?).map_err(err)?;
    fs::rename(&partial, &path).map_err(|error| {
        let _ = fs::remove_file(&partial);
        err(error)
    })
}

/// The build settings of the project's paper: its main TeX file, and the
/// folder its PDF is written to.
fn build(store: &Store, workspace_id: &str) -> (Option<String>, Option<String>) {
    let primary = home_record(store, workspace_id)
        .ok()
        .and_then(|record| decode::<ProjectHomeSettings>(&record).ok())
        .and_then(|settings| settings.primary_document_id);
    let saved = records_with_values(
        store,
        workspace_id,
        "build",
        "$.recordType",
        &["configuration"],
    )
    .unwrap_or_default();
    let chosen = saved
        .iter()
        .find(|record| {
            primary.is_some() && record.body["config"]["documentId"].as_str() == primary.as_deref()
        })
        // One saved build is the paper's, whichever document it names.
        .or(match saved.as_slice() {
            [only] => Some(only),
            _ => None,
        });
    let Some(config) = chosen.map(|record| &record.body["config"]) else {
        return (None, None);
    };
    let inside = |name: &str| {
        let file = config[name].as_str()?;
        paths::join(config["directory"].as_str().unwrap_or(""), file)
    };
    (inside("rootDocument"), inside("expectedPdf"))
}

fn ignored_paths(store: &Store, workspace_id: &str) -> Vec<String> {
    home_record(store, workspace_id)
        .ok()
        .and_then(|record| decode::<ProjectHomeSettings>(&record).ok())
        .map(|settings| settings.ignored_paths)
        .unwrap_or_default()
}

fn modified_ms(root: &Path, path: &str) -> Option<u64> {
    // The link itself, never what it points at.
    let modified = fs::symlink_metadata(root.join(path))
        .ok()?
        .modified()
        .ok()?;
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

/// The newest commit of each path in `git log --name-only -z` output written
/// with `--format=%x01%ct`. The log is newest first.
fn commits(log: &[u8]) -> HashMap<String, u64> {
    let mut found = HashMap::new();
    let mut time = None;
    for field in log.split(|byte| *byte == 0) {
        let field = String::from_utf8_lossy(field);
        let mut field = field.trim_matches('\n');
        if let Some(header) = field.strip_prefix('\u{1}') {
            let digits = header.bytes().take_while(u8::is_ascii_digit).count();
            time = header[..digits]
                .parse::<u64>()
                .ok()
                .map(|seconds| seconds * 1_000);
            field = header[digits..].trim_matches('\n');
        }
        if let (false, Some(time)) = (field.is_empty(), time) {
            found.entry(field.to_owned()).or_insert(time);
        }
    }
    found
}

/// When each committed and unchanged file was last committed. Empty when the
/// folder is not in a repository, has no commit, or Git cannot be read.
fn commit_times(root: &Path) -> HashMap<String, u64> {
    let Some(git) = Git::open(root) else {
        return HashMap::new();
    };
    // Paths come back as the project names them, whatever folder of the
    // repository the project is.
    let Ok(changed) = git.read_listing(&[
        "diff",
        "--name-only",
        "--no-renames",
        "--relative",
        "-z",
        "HEAD",
    ]) else {
        return HashMap::new();
    };
    let Ok(log) = git.read_listing(&[
        "log",
        "--name-only",
        "--no-renames",
        "--relative",
        "-z",
        "--format=%x01%ct",
        "-n",
        MAX_COMMITS,
    ]) else {
        return HashMap::new();
    };
    let mut times = commits(&log);
    for path in changed.split(|byte| *byte == 0) {
        times.remove(String::from_utf8_lossy(path).as_ref());
    }
    times
}

fn pages(log: &str) -> Option<u32> {
    static WRITTEN: OnceLock<Regex> = OnceLock::new();
    let written = WRITTEN.get_or_init(|| {
        Regex::new(r"Output written on .{0,600}?\((\d+) pages?").expect("a valid pattern")
    });
    // The line is at the end, and TeX may wrap it anywhere.
    let mut from = log.len().saturating_sub(8_000);
    while !log.is_char_boundary(from) {
        from += 1;
    }
    let tail: String = log[from..]
        .chars()
        .filter(|c| !matches!(c, '\n' | '\r'))
        .collect();
    written
        .captures_iter(&tail)
        .last()?
        .get(1)?
        .as_str()
        .parse()
        .ok()
}

/// The paper's PDF, among the files listed.
fn pdf(map: &ProjectMap, expected: Option<&str>, listed: &HashSet<&str>) -> Option<String> {
    let paper = map.paper.as_ref()?;
    let folder = paths::folder(&paper.root);
    let stem = paths::file_name(&paper.root).strip_suffix(".tex")?;
    let name = format!("{stem}.pdf");
    let mut candidates: Vec<String> = expected.map(str::to_owned).into_iter().collect();
    candidates.extend(paths::join(folder, &name));
    for usual in ["build", "out", "output", "_build", ".build"] {
        candidates.extend(paths::join(folder, &format!("{usual}/{name}")));
    }
    candidates
        .into_iter()
        .find(|path| listed.contains(path.as_str()))
}

struct Reading {
    view: ProjectMapView,
    kept: Kept,
}

fn reading(store: &Store, workspace_id: &str) -> WorkbenchResult<Reading> {
    let root = root(store, workspace_id)?;
    let listing = inventory::listing_at(&root, &ignored_paths(store, workspace_id), true)?;
    let source: Vec<SourceFile> = listing
        .files
        .iter()
        .map(|file| SourceFile {
            path: file.path.clone(),
            size: file.size,
        })
        .collect();
    let sizes: HashMap<&str, u64> = source
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    let safe = files::SafeRoot::open(&root)?;
    let bytes = |path: &str, most: usize| -> Option<Vec<u8>> {
        if sizes.get(path).is_some_and(|size| *size > most as u64) {
            return None;
        }
        let bytes = safe.optional_read(path).ok()??;
        (bytes.len() <= most).then_some(bytes)
    };
    let read = |path: &str| -> Option<String> {
        let bytes = bytes(path, super::MAX_SOURCE_BYTES as usize)?;
        // Stata and older LaTeX files are often not UTF-8; a binary file is not text.
        if bytes.iter().take(8_192).any(|byte| *byte == 0) {
            return None;
        }
        Some(match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => String::from_utf8_lossy(error.as_bytes()).into_owned(),
        })
    };
    let folder = Folder {
        files: &source,
        read: &read,
    };

    let mut kept = kept(store, workspace_id);
    let (main, expected_pdf) = build(store, workspace_id);
    let mut context = Context {
        root: main,
        aux_folders: expected_pdf
            .as_deref()
            .map(|pdf| paths::folder(pdf).to_owned())
            .into_iter()
            .collect(),
        changed: HashMap::new(),
        earlier_tables: kept
            .tables
            .iter()
            .map(|(path, grids)| (path.clone(), grids.clone()))
            .collect(),
        dismissed: kept.dismissed.clone(),
    };
    let (mut map, grids) = super::read(&folder, &context);

    // Only the files that decide a state are looked up, and Git is asked once.
    let listed: HashSet<&str> = sizes.keys().copied().collect();
    let pdf = pdf(&map, expected_pdf.as_deref(), &listed);
    let timed = super::timed_paths(&map);
    if !timed.is_empty() {
        let committed = commit_times(&root);
        for path in timed {
            if let Some(file_ms) = modified_ms(&root, &path) {
                let commit_ms = committed.get(&path).copied();
                context.changed.insert(path, Changed { file_ms, commit_ms });
            }
        }
        super::assess(&mut map, &context);
    }

    let built = pdf.map(|pdf| {
        let built_ms = modified_ms(&root, &pdf);
        let log = pdf.strip_suffix(".pdf").map(|stem| format!("{stem}.log"));
        let pages = log
            .and_then(|log| bytes(&log, MAX_LOG_BYTES))
            .and_then(|log| pages(&String::from_utf8_lossy(&log)));
        // The sources LaTeX reads: the paper's own files and its exhibits'.
        let sources = map.paper.iter().flat_map(|paper| paper.files.iter()).chain(
            map.exhibits
                .iter()
                .flat_map(|exhibit| exhibit.files.iter())
                .filter(|file| file.exists)
                .map(|file| &file.path),
        );
        let newest = built_ms.and_then(|built| {
            sources
                .filter_map(|path| Some((modified_ms(&root, path)?, path)))
                .filter(|(changed, _)| *changed > built.saturating_add(SLACK_MS))
                .max()
        });
        Built {
            pdf,
            pages,
            built_ms,
            behind: newest.map(|(_, path)| path.clone()),
            behind_ms: newest.map(|(changed, _)| changed),
        }
    });

    // Remember each table as it is now, so the next change to it can be seen.
    for (path, grid) in grids {
        let readings = kept.tables.entry(path).or_default();
        if readings.first() != Some(&grid) {
            readings.insert(0, grid);
            readings.truncate(EARLIER_TABLES + 1);
        }
    }
    Ok(Reading {
        view: ProjectMapView {
            map,
            built,
            read_at: now(),
        },
        kept,
    })
}

fn remember(store: &Store, workspace_id: &str, before: &Kept, mut kept: Kept) {
    // A table the paper no longer shows is forgotten with the oldest first.
    while kept.tables.len() > MAX_TABLES {
        kept.tables.pop_first();
    }
    if before.tables != kept.tables {
        // Nothing is lost if this fails but the memory of one reading.
        let _ = keep(store, workspace_id, &kept);
    }
}

/// The map's readings of one generated table, newest first.
pub fn earlier_tables(store: &Store, workspace_id: &str, path: &str) -> Vec<Grid> {
    kept(store, workspace_id)
        .tables
        .remove(path)
        .unwrap_or_default()
}

/// Read the project's map as its folder is now.
pub fn inspect(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectMapView> {
    let before = kept(store, workspace_id);
    let Reading { view, kept } = reading(store, workspace_id)?;
    remember(store, workspace_id, &before, kept);
    Ok(view)
}

/// Dismiss one number note, or bring it back.
pub fn dismiss(
    store: &Store,
    workspace_id: &str,
    key: &str,
    dismissed: bool,
) -> WorkbenchResult<()> {
    valid_id(workspace_id)?;
    root(store, workspace_id)?;
    if key.len() != 16 || !key.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(WorkbenchError::invalid("Unknown number note"));
    }
    let mut kept = kept(store, workspace_id);
    kept.dismissed.retain(|other| other != key);
    if dismissed {
        kept.dismissed.push(key.to_owned());
        let extra = kept.dismissed.len().saturating_sub(MAX_DISMISSED);
        kept.dismissed.drain(..extra);
    }
    keep(store, workspace_id, &kept)
}

/// The checks Pipeline can make from the folder alone.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectChecksView {
    pub checks: Vec<checks::Check>,
    /// What these checks are, and are not, evidence of.
    pub meaning: String,
    pub checked_at: String,
}

/// The map's checks and the replication package's. Nothing is run.
pub fn inspect_checks(store: &Store, workspace_id: &str) -> WorkbenchResult<ProjectChecksView> {
    let folder = root(store, workspace_id)?;
    let before = kept(store, workspace_id);
    let Reading { view, kept } = reading(store, workspace_id)?;
    remember(store, workspace_id, &before, kept);
    let mut found = checks::from_map(&view.map);
    if !view.map.scripts.is_empty() {
        let options = serde_json::json!({});
        match crate::pipeline::analyzers::replication::run(&folder, &options) {
            Ok(report) => found.extend(checks::from_replication(&report)),
            Err(message) => found.push(checks::unread("replication", message)),
        }
    }
    Ok(ProjectChecksView {
        checks: found,
        meaning: "Read from the files as they are now; nothing was run. A check that passes does not show that a result is right."
            .into(),
        checked_at: now(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_newest_commit_of_each_path() {
        let log = b"\x011700000200\0\npaper/main.tex\0code/a.do\0\0\x011700000100\0\ncode/a.do\0out/t1.tex\0";
        let times = commits(log);
        assert_eq!(times["paper/main.tex"], 1_700_000_200_000);
        assert_eq!(times["code/a.do"], 1_700_000_200_000);
        assert_eq!(times["out/t1.tex"], 1_700_000_100_000);
        assert_eq!(times.len(), 3);
        assert!(commits(b"").is_empty());
        assert!(commits(b"stray\0").is_empty());
    }

    #[test]
    fn reads_the_page_count_from_a_wrapped_log_line() {
        let log = "This is pdfTeX\n(./main.aux)\nOutput written on build/a-rather-long-name-for-a-paper-that-wraps.pdf (4\n2 pages, 512345 bytes).\nTranscript written on main.log.\n";
        assert_eq!(pages(log), Some(42));
        assert_eq!(
            pages("Output written on main.pdf (1 page, 9 bytes)."),
            Some(1)
        );
        assert_eq!(pages("No pages of output."), None);
    }

    fn write(root: &Path, path: &str, text: &str) {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }

    const PAPER: &str = r"\documentclass{article}
\begin{document}
\section{Results}
The effect is 0.250, as Table~\ref{tab:main} shows.
\begin{table}\caption{Main result}\label{tab:main}
\input{../output/t1}
\end{table}
\end{document}
";

    fn table(effect: &str) -> String {
        let rows = [
            r"\begin{tabular}{lc}",
            r" & (1) \\",
            "Effect & EFFECT \\\\",
            r"\end{tabular}",
            "",
        ];
        rows.join("\n").replace("EFFECT", effect)
    }

    #[test]
    fn reads_a_project_and_remembers_its_tables() {
        let f = super::super::super::test_support::fixture();
        write(
            &f.root,
            "code/make.do",
            "esttab using \"output/t1.tex\", replace\n",
        );
        write(&f.root, "paper/main.tex", PAPER);
        write(&f.root, "output/t1.tex", &table("0.250"));
        write(&f.root, "paper/main.pdf", "%PDF");
        write(
            &f.root,
            "paper/main.log",
            "Output written on main.pdf (12 pages, 99 bytes).\n",
        );

        let first = inspect(&f.store, &f.ws).unwrap();
        assert_eq!(first.map.state, "ready");
        assert_eq!(first.map.paper.as_ref().unwrap().root, "paper/main.tex");
        let exhibit = &first.map.exhibits[0];
        assert_eq!(exhibit.files[0].path, "output/t1.tex");
        assert_eq!(exhibit.files[0].producers[0].script, "code/make.do");
        assert!(exhibit.files[0].changed_ms.is_some());
        assert_eq!(exhibit.state.state, "current");
        assert_eq!(first.map.numbers[0].status, "matches");
        let built = first.built.as_ref().unwrap();
        assert_eq!(
            (built.pdf.as_str(), built.pages),
            ("paper/main.pdf", Some(12))
        );
        // The view is one object: the map's fields beside the project's.
        let json = serde_json::to_value(&first).unwrap();
        assert_eq!(json["state"], "ready");
        assert_eq!(json["built"]["pages"], 12);
        assert_eq!(
            json["exhibits"][0]["files"][0]["producers"][0]["match"],
            "path"
        );

        // The table is written again with another estimate; the text is not.
        write(&f.root, "output/t1.tex", &table("0.310"));
        let second = inspect(&f.store, &f.ws).unwrap();
        let changed: Vec<_> = second
            .map
            .numbers
            .iter()
            .filter(|note| note.status == "changed")
            .collect();
        assert_eq!(changed.len(), 1);
        assert_eq!(
            (changed[0].value.as_str(), changed[0].now.as_deref()),
            ("0.250", Some("0.310"))
        );
        let found = inspect_checks(&f.store, &f.ws).unwrap();
        let numbers = found
            .checks
            .iter()
            .find(|check| check.id == "numbers")
            .unwrap();
        assert_eq!(numbers.status, "attention");
        assert!(found
            .checks
            .iter()
            .any(|check| check.group == "replication"));

        let key = changed[0].key.clone();
        dismiss(&f.store, &f.ws, &key, true).unwrap();
        let third = inspect(&f.store, &f.ws).unwrap();
        assert!(third
            .map
            .numbers
            .iter()
            .all(|note| note.status != "changed"));
        dismiss(&f.store, &f.ws, &key, false).unwrap();
        let fourth = inspect(&f.store, &f.ws).unwrap();
        assert!(fourth
            .map
            .numbers
            .iter()
            .any(|note| note.status == "changed"));
        assert!(dismiss(&f.store, &f.ws, "../x", true).is_err());
    }

    #[test]
    fn an_empty_project_has_an_empty_map() {
        let f = super::super::super::test_support::fixture();
        let view = inspect(&f.store, &f.ws).unwrap();
        assert_eq!(view.map.state, "empty");
        assert!(view.built.is_none());
        assert!(inspect_checks(&f.store, &f.ws).unwrap().checks.is_empty());
    }
}
