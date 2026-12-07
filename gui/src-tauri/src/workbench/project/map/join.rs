//! Where the paper and the code meet: which script writes each exhibit's file.

use super::code::{Scan, ScriptScan, Shape, Target};
use super::paper::Document;
use super::paths::{self, Index};
use super::{
    Exhibit, ExhibitFile, Folder, FolderRole, Freshness, Link, Producer, ProjectMap, Script,
    SourceFile,
};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Main scripts, by file name: the one a replication package is run from.
const MAIN_SCRIPTS: &[&str] = &[
    "main.do",
    "master.do",
    "run_all.do",
    "runall.do",
    "0_master.do",
    "00_master.do",
    "_master.do",
    "main.r",
    "master.r",
    "run_all.r",
    "run.r",
    "00_run.r",
    "main.py",
    "run_all.py",
    "master.py",
    "run.py",
    "main.m",
    "master.m",
    "run_all.m",
    "main.jl",
    "run.jl",
];

const EXHIBIT_EXTENSIONS: &[&str] = &["tex", "pdf", "png", "jpg", "jpeg", "eps", "svg"];
const DATA_EXTENSIONS: &[&str] = &[
    "dta", "csv", "tsv", "parquet", "rds", "rdata", "rda", "xlsx", "xls", "feather", "sas7bdat",
    "sav", "pkl", "pickle", "h5", "hdf5", "fst", "shp", "gpkg", "mat", "jld2", "arrow",
];

/// A path's parts that say where it is, without `.` and `..`.
fn parts(path: &str) -> Vec<String> {
    path.split('/')
        .filter(|part| !matches!(*part, "" | "." | ".."))
        .map(str::to_ascii_lowercase)
        .collect()
}

/// How many trailing parts two paths share.
fn shared_tail(a: &[String], b: &[String]) -> usize {
    a.iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
}

/// How a script's target names `file`, when it does: `path`, `file_name` or
/// `pattern`, strongest first.
fn matched(shape: &Shape, script: &str, file: &str) -> Option<&'static str> {
    let file_parts = parts(file);
    let tail = |written: &str| {
        let written = parts(written);
        match shared_tail(&written, &file_parts) {
            0 => None,
            // The file name alone agrees, though the script named a folder.
            1 if written.len() > 1 || file_parts.len() > 1 => Some("file_name"),
            _ => Some("path"),
        }
    };
    match shape {
        Shape::Path(written) => {
            let same = |candidate: Option<String>| {
                candidate.is_some_and(|candidate| candidate.eq_ignore_ascii_case(file))
            };
            let from_top = written.trim_start_matches("./").trim_start_matches("../");
            if same(paths::normalize(from_top)) || same(paths::join(paths::folder(script), written))
            {
                return Some("path");
            }
            tail(written)
        }
        Shape::Tail(written) => tail(written),
        Shape::Pattern(pattern) => paths::glob(
            &pattern.to_ascii_lowercase(),
            &paths::file_name(file).to_ascii_lowercase(),
        )
        .then_some("pattern"),
    }
}

fn rank(level: &str) -> u8 {
    match level {
        "path" => 3,
        "file_name" => 2,
        _ => 1,
    }
}

/// The project files a target names. An ambiguous file name names none: a
/// wrong link is worse than a missing one.
fn resolved(target: &Target, script: &str, index: &Index<'_>) -> Vec<(String, &'static str)> {
    let tail = |written: &str| -> Vec<(String, &'static str)> {
        let written = parts(written);
        for keep in (2..=written.len()).rev() {
            let found = index.ending(&written[written.len() - keep..].join("/"));
            if !found.is_empty() {
                return found
                    .into_iter()
                    .map(|path| (path.to_owned(), "path"))
                    .collect();
            }
        }
        match written.last().map(|name| index.named(name)) {
            Some([only]) => {
                let level = if written.len() == 1 && !only.contains('/') {
                    "path"
                } else {
                    "file_name"
                };
                vec![((*only).to_owned(), level)]
            }
            _ => Vec::new(),
        }
    };
    match &target.shape {
        Shape::Path(written) => {
            let from_top = written.trim_start_matches("./").trim_start_matches("../");
            let exact = [
                paths::join(paths::folder(script), written),
                paths::normalize(from_top),
            ]
            .into_iter()
            .flatten()
            .find_map(|candidate| index.exact(&candidate));
            match exact {
                Some(found) => vec![(found.to_owned(), "path")],
                None => tail(written),
            }
        }
        Shape::Tail(written) => tail(written),
        Shape::Pattern(pattern) => index
            .matching(pattern)
            .into_iter()
            .take(40)
            .map(|path| (path.to_owned(), "pattern"))
            .collect(),
    }
}

/// Each float as an exhibit, with the scripts that write its files.
pub(super) fn exhibits(document: &Document, scan: &Scan) -> Vec<Exhibit> {
    document
        .floats
        .iter()
        .enumerate()
        .map(|(number, float)| {
            let files = float
                .files
                .iter()
                .map(|(path, exists)| {
                    let mut producers: Vec<(u8, Producer)> = Vec::new();
                    for script in &scan.scripts {
                        for target in &script.writes {
                            if let Some(level) = matched(&target.shape, &script.path, path) {
                                producers.push((
                                    rank(level),
                                    Producer {
                                        script: script.path.clone(),
                                        line: target.line,
                                        statement: target.statement.clone(),
                                        matched: level.to_owned(),
                                    },
                                ));
                            }
                        }
                    }
                    // Only the strongest evidence is shown: a file name that
                    // also appears in an old script says little once another
                    // script names the whole path.
                    let best = producers.iter().map(|(rank, _)| *rank).max().unwrap_or(0);
                    let mut producers: Vec<Producer> = producers
                        .into_iter()
                        .filter(|(rank, _)| *rank == best)
                        .map(|(_, producer)| producer)
                        .collect();
                    producers.sort_by(|a, b| (&a.script, a.line).cmp(&(&b.script, b.line)));
                    producers.dedup_by(|a, b| a.script == b.script && a.line == b.line);
                    producers.truncate(8);
                    ExhibitFile {
                        path: path.clone(),
                        exists: *exists,
                        changed_ms: None,
                        producers,
                    }
                })
                .collect();
            Exhibit {
                id: format!("e{}", number + 1),
                kind: float.kind.to_owned(),
                number: float.number.clone(),
                page: float.page.clone(),
                label: float.label.clone(),
                caption: float.caption.clone(),
                path: float.path.clone(),
                line: float.line,
                section: float.section.clone(),
                discussed_in: float.discussed.clone(),
                files,
                state: Freshness::default(),
            }
        })
        .collect()
}

fn links(targets: &[Target], script: &ScriptScan, index: &Index<'_>) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for target in targets {
        for (path, level) in resolved(target, &script.path, index) {
            if path != script.path && !links.iter().any(|link| link.path == path) {
                links.push(Link {
                    path,
                    line: target.line,
                    matched: level.to_owned(),
                });
            }
        }
    }
    links
}

/// Each script with the project files it writes, reads and runs, and its
/// place in the main script's order.
pub(super) fn scripts(scan: &Scan, index: &Index<'_>) -> Vec<Script> {
    let mut scripts: Vec<Script> = scan
        .scripts
        .iter()
        .map(|script| Script {
            path: script.path.clone(),
            language: script.language.to_owned(),
            writes: links(&script.writes, script, index),
            reads: links(&script.reads, script, index),
            calls: links(&script.calls, script, index)
                .into_iter()
                .map(|link| link.path)
                .collect(),
            order: None,
            changed_ms: None,
        })
        .collect();
    if let Some(main) = main_script(&scripts) {
        let by_path: HashMap<String, usize> = scripts
            .iter()
            .enumerate()
            .map(|(at, script)| (script.path.clone(), at))
            .collect();
        let mut seen = HashSet::from([main]);
        let mut next = 0;
        // Depth first, in the order the calls are written: the order a run
        // reaches each script.
        let mut stack: Vec<usize> = scripts[main]
            .calls
            .iter()
            .rev()
            .filter_map(|path| by_path.get(path).copied())
            .collect();
        while let Some(at) = stack.pop() {
            if !seen.insert(at) {
                continue;
            }
            scripts[at].order = Some(next);
            next += 1;
            let calls: Vec<usize> = scripts[at]
                .calls
                .iter()
                .rev()
                .filter_map(|path| by_path.get(path).copied())
                .collect();
            stack.extend(calls);
        }
    }
    scripts
}

/// The script that runs the others: a usual name near the top of the tree,
/// else the one script that runs several and is run by none.
pub(super) fn main_script(scripts: &[Script]) -> Option<usize> {
    let named = scripts
        .iter()
        .enumerate()
        .filter(|(_, script)| {
            MAIN_SCRIPTS.contains(&paths::file_name(&script.path).to_ascii_lowercase().as_str())
                && !script.calls.is_empty()
        })
        .min_by_key(|(_, script)| (script.path.matches('/').count(), script.path.clone()))
        .map(|(at, _)| at);
    named.or_else(|| {
        let called: HashSet<&str> = scripts
            .iter()
            .flat_map(|script| script.calls.iter().map(String::as_str))
            .collect();
        let mut runners = scripts.iter().enumerate().filter(|(_, script)| {
            script.calls.len() >= 2 && !called.contains(script.path.as_str())
        });
        match (runners.next(), runners.next()) {
            (Some((at, _)), None) => Some(at),
            _ => None,
        }
    })
}

/// Tables and figures that sit with the paper's exhibits but are in no float.
pub(super) fn unused_outputs(map: &ProjectMap, folder: &Folder<'_>) -> Vec<String> {
    let Some(paper) = &map.paper else {
        return Vec::new();
    };
    let used: HashSet<String> = map
        .exhibits
        .iter()
        .flat_map(|exhibit| exhibit.files.iter())
        .map(|file| file.path.to_ascii_lowercase())
        .collect();
    if used.is_empty() {
        return Vec::new();
    }
    let sources: HashSet<&str> = paper.files.iter().map(|path| paths::folder(path)).collect();
    // Folders that hold exhibits and no source of the paper: output folders.
    let folders: HashSet<String> = map
        .exhibits
        .iter()
        .flat_map(|exhibit| exhibit.files.iter())
        .filter(|file| file.exists)
        .map(|file| paths::folder(&file.path).to_ascii_lowercase())
        .filter(|folder| {
            !sources
                .iter()
                .any(|source| source.eq_ignore_ascii_case(folder))
        })
        .collect();
    // Slides and other documents use figures too. Their text is searched for
    // each candidate's name, which is enough to keep a used file off the list.
    let elsewhere: String = map
        .roles
        .slides
        .iter()
        .chain(paper.others.iter())
        .take(25)
        .filter_map(|path| (folder.read)(path))
        .collect::<Vec<_>>()
        .join("\n")
        .to_ascii_lowercase();
    let mut unused: Vec<String> = folder
        .files
        .iter()
        .filter(|file| {
            EXHIBIT_EXTENSIONS.contains(&paths::extension(&file.path).as_str())
                && folders.contains(&paths::folder(&file.path).to_ascii_lowercase())
                && !used.contains(&file.path.to_ascii_lowercase())
        })
        .filter(|file| {
            let name = paths::file_name(&file.path).to_ascii_lowercase();
            let stem = name
                .rsplit_once('.')
                .map_or(name.as_str(), |(stem, _)| stem);
            !elsewhere.contains(stem)
        })
        .map(|file| file.path.clone())
        .collect();
    unused.sort();
    unused.truncate(100);
    unused
}

fn role(path: &str) -> FolderRole {
    FolderRole {
        path: if path.is_empty() {
            ".".into()
        } else {
            path.to_owned()
        },
        ..FolderRole::default()
    }
}

/// How the folder is laid out: where the code, the outputs and the data are.
pub(super) fn roles(map: &mut ProjectMap, files: &[SourceFile]) {
    let sizes: HashMap<&str, u64> = files
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    let top = |path: &str| path.split_once('/').map_or("", |(top, _)| top).to_owned();

    let mut code: BTreeMap<String, FolderRole> = BTreeMap::new();
    for script in &map.scripts {
        let entry = code
            .entry(top(&script.path))
            .or_insert_with(|| role(&top(&script.path)));
        entry.files += 1;
        entry.bytes += sizes.get(script.path.as_str()).copied().unwrap_or(0);
        *entry.languages.entry(script.language.clone()).or_insert(0) += 1;
    }
    map.roles.code = code.into_values().collect();
    map.roles.main_script = main_script(&map.scripts).map(|at| map.scripts[at].path.clone());

    let mut outputs: BTreeMap<String, FolderRole> = BTreeMap::new();
    for file in map.exhibits.iter().flat_map(|exhibit| exhibit.files.iter()) {
        if file.exists {
            let folder = paths::folder(&file.path).to_owned();
            let entry = outputs
                .entry(folder.clone())
                .or_insert_with(|| role(&folder));
            entry.files += 1;
            entry.bytes += sizes.get(file.path.as_str()).copied().unwrap_or(0);
        }
    }
    map.roles.outputs = outputs.into_values().collect();

    let mut data: BTreeMap<String, FolderRole> = BTreeMap::new();
    for file in files {
        if !DATA_EXTENSIONS.contains(&paths::extension(&file.path).as_str()) {
            continue;
        }
        // Two levels are enough to tell `data/raw` from `data/derived`.
        let folder = paths::folder(&file.path);
        let shown: String = folder.split('/').take(2).collect::<Vec<_>>().join("/");
        let entry = data.entry(shown.clone()).or_insert_with(|| role(&shown));
        entry.files += 1;
        entry.bytes += file.size;
    }
    let mut data: Vec<FolderRole> = data.into_values().collect();
    data.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
    data.truncate(8);
    map.roles.data = data;
}
