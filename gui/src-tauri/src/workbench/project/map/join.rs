//! Where the paper and the code meet: which script writes each exhibit's file.

use super::code::{Scan, ScriptScan, Shape, Target};
use super::expr::WILD;
use super::flat::Flat;
use super::paper::{Document, Float};
use super::paths::{self, Index};
use super::{
    Context, Exhibit, ExhibitFile, Folder, FolderRole, Freshness, Grid, Link, Producer, ProjectMap,
    Script, SourceFile,
};
use crate::pipeline::analyzers::replication::MAIN_SCRIPTS;
use std::collections::{BTreeMap, HashMap, HashSet};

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

/// Both the script list and the paper use the same file identity. Only a
/// unique suffix may stand in for a path outside the project. Exact matches
/// outrank those suffixes even though both display as path matches.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Match {
    Pattern,
    FileName,
    Suffix,
    Exact,
}

impl Match {
    fn label(self) -> &'static str {
        match self {
            Self::Pattern => "pattern",
            Self::FileName => "file_name",
            Self::Suffix | Self::Exact => "path",
        }
    }
}

fn candidates(script: &str, written: &str) -> impl Iterator<Item = String> {
    let from_top = written.trim_start_matches("./").trim_start_matches("../");
    // The top is that of the script's own folder.
    let top = script
        .strip_prefix('@')
        .and_then(|path| path.split_once('/'))
        .map(|(name, _)| format!("@{name}"))
        .unwrap_or_default();
    [
        paths::join(paths::folder(script), written),
        paths::join(&top, from_top),
    ]
    .into_iter()
    .flatten()
}

/// Resolve a single file. Patterns can name many files and are handled separately.
fn resolved<'a>(shape: &Shape, script: &str, index: &Index<'a>) -> Option<(&'a str, Match)> {
    let written = match shape {
        Shape::Path(written) => {
            if let Some(path) = candidates(script, written).find_map(|path| index.exact(&path)) {
                return Some((path, Match::Exact));
            }
            written
        }
        Shape::Tail(written) => written,
        Shape::Pattern { .. } => return None,
    };
    let parts = parts(written);
    for keep in (2..=parts.len()).rev() {
        match index
            .ending(&parts[parts.len() - keep..].join("/"))
            .as_slice()
        {
            [] => continue,
            [only] => return Some((*only, Match::Suffix)),
            _ => return None,
        }
    }
    let [only] = index.named(parts.last()?) else {
        return None;
    };
    let level = if parts.len() == 1 && !only.contains('/') {
        Match::Suffix
    } else {
        Match::FileName
    };
    Some((*only, level))
}

/// The folders, in lower case, where a pattern's files can be, or `None` for
/// any folder when it names none. A literal folder is found like a path: from
/// the script's folder or the project top, else as the one folder whose path
/// ends with its last folders. `named` are the files whose names match.
fn pattern_folders(folder: &str, script: &str, named: &[&str]) -> Option<Vec<String>> {
    let literal_path = !folder.contains(WILD)
        && (paths::normalize(folder.trim_start_matches("./")).is_some()
            || folder.starts_with(".."));
    let mut folders: Vec<String> = if literal_path {
        candidates(script, folder)
            .map(|found| found.to_ascii_lowercase())
            .collect()
    } else {
        Vec::new()
    };
    let holds = |wanted: &str| {
        named
            .iter()
            .any(|path| paths::folder(path).eq_ignore_ascii_case(wanted))
    };
    if folders.iter().any(|wanted| holds(wanted)) {
        return Some(folders);
    }
    // The whole folders after the last run-time part.
    let tail = parts(folder.rsplit(WILD).next().unwrap_or(""));
    if tail.is_empty() && folders.is_empty() {
        return None;
    }
    for keep in (1..=tail.len()).rev() {
        let end = tail[tail.len() - keep..].join("/");
        let mut found: Vec<String> = named
            .iter()
            .map(|path| paths::folder(path).to_ascii_lowercase())
            .filter(|found| *found == end || found.ends_with(&format!("/{end}")))
            .collect();
        found.sort_unstable();
        found.dedup();
        match found.as_slice() {
            [] => continue,
            [only] => folders.push(only.clone()),
            // Two folders end the same way: neither is meant.
            _ => {}
        }
        break;
    }
    Some(folders)
}

/// Whether `path` can be one of a pattern's files.
fn in_pattern(name: &str, folders: Option<&[String]>, path: &str) -> bool {
    paths::glob(
        &name.to_ascii_lowercase(),
        &paths::file_name(path).to_ascii_lowercase(),
    ) && folders.is_none_or(|folders| {
        folders
            .iter()
            .any(|folder| paths::folder(path).eq_ignore_ascii_case(folder))
    })
}

/// Whether the paper's `shown` file and `other` are kept in separate places, so
/// that one can be the other's copy.
fn apart(context: &Context, shown: &str, other: &str) -> bool {
    let place = |path: &str| {
        path.strip_prefix('@')
            .and_then(|path| path.split_once('/'))
            .map(|(name, _)| name.to_owned())
    };
    match &context.separate_paper {
        Some(paper) => shown.starts_with(paper) && !other.starts_with(paper),
        None => context.several_folders && place(shown) != place(other),
    }
}

/// Each float as an exhibit, with the scripts that write its files.
pub(super) fn exhibits(
    document: &Document,
    scan: &Scan,
    index: &Index<'_>,
    context: &Context,
) -> Vec<Exhibit> {
    // Resolve against the whole folder once per target. Matching each exhibit
    // in isolation would let one script claim two different tables by suffix.
    let mut writes = Vec::new();
    for script in &scan.scripts {
        for target in &script.writes {
            let folders = match &target.shape {
                Shape::Pattern { folder, name } => {
                    pattern_folders(folder, &script.path, &index.matching(name))
                }
                _ => None,
            };
            writes.push((
                script,
                target,
                resolved(&target.shape, &script.path, index),
                folders,
            ));
        }
    }
    document
        .floats
        .iter()
        .enumerate()
        .map(|(number, float)| {
            let files = float
                .files
                .iter()
                .map(|(path, exists)| {
                    // Paper and Code Check can receive the paper and package
                    // separately, and a project can keep them in two folders.
                    // Pair their copies by name only when there is exactly one
                    // on each side. Never alias two outputs of one folder.
                    let counterpart = match index.named(paths::file_name(path)) {
                        [a, b] if *a == path && apart(context, a, b) => Some(*b),
                        [a, b] if *b == path && apart(context, b, a) => Some(*a),
                        _ => None,
                    };
                    let mut producers = Vec::new();
                    for (script, target, file, folders) in &writes {
                        let (script, file) = (*script, *file);
                        let level = match &target.shape {
                            Shape::Pattern { name, .. }
                                if in_pattern(name, folders.as_deref(), path) =>
                            {
                                Match::Pattern
                            }
                            // A missing output isn't in the folder index, but
                            // a script can still name its exact path.
                            Shape::Path(written)
                                if !*exists
                                    && candidates(&script.path, written)
                                        .any(|p| p.eq_ignore_ascii_case(path)) =>
                            {
                                Match::Exact
                            }
                            _ => match file {
                                Some((found, level)) if found.eq_ignore_ascii_case(path) => level,
                                Some((found, _)) if counterpart == Some(found) => Match::FileName,
                                _ => continue,
                            },
                        };
                        producers.push((
                            level,
                            Producer {
                                script: script.path.clone(),
                                line: target.line,
                                statement: target.statement.clone(),
                                matched: level.label().to_owned(),
                            },
                        ));
                    }
                    // Only the strongest evidence is shown: a file name that
                    // also appears in an old script says little once another
                    // script names the whole path.
                    let best = producers
                        .iter()
                        .map(|(rank, _)| *rank)
                        .max()
                        .unwrap_or(Match::Pattern);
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
                        copy: float
                            .copies
                            .iter()
                            .find(|copy| copy.path == *path)
                            .map(|copy| copy.kind.to_owned()),
                    }
                })
                .collect();
            let files = computed(float, one_copy(float, files));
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
                state: Freshness {
                    state: if float.unread { "unknown" } else { "" }.into(),
                    ..Freshness::default()
                },
            }
        })
        .collect()
}

/// When several files have one stored picture's bytes, keep the ones a
/// script writes, by the strongest match: the others are copies of them.
/// With none written by a script, the first stands for all.
fn one_copy(float: &Float, files: Vec<ExhibitFile>) -> Vec<ExhibitFile> {
    let picture = |path: &str| {
        float
            .copies
            .iter()
            .find(|copy| copy.kind == "same" && copy.path == path)
            .map(|copy| copy.picture)
    };
    // A script that names the whole path writes this file; one that names
    // only its file name may write another file of that name.
    let strength = |file: &ExhibitFile| {
        file.producers
            .iter()
            .map(|producer| match producer.matched.as_str() {
                "path" => 3,
                "file_name" => 2,
                _ => 1,
            })
            .max()
            .unwrap_or(0)
    };
    let mut kept: Vec<ExhibitFile> = Vec::with_capacity(files.len());
    for file in &files {
        let Some(group) = picture(&file.path) else {
            kept.push(file.clone());
            continue;
        };
        let best = files
            .iter()
            .filter(|other| picture(&other.path) == Some(group))
            .map(strength)
            .max()
            .unwrap_or(0);
        let first = !kept.iter().any(|other| picture(&other.path) == Some(group));
        if strength(file) == best && (best > 0 || first) {
            kept.push(file.clone());
        }
    }
    kept
}

/// A float the paper computes in a chunk has the chunk as its producer. Its
/// file is the figure the last render left, or the paper's own file when the
/// render left none.
fn computed(float: &Float, mut files: Vec<ExhibitFile>) -> Vec<ExhibitFile> {
    if let (Some(chunk), true) = (&float.chunk, files.is_empty()) {
        files.push(ExhibitFile {
            path: chunk.output.clone().unwrap_or_else(|| chunk.script.clone()),
            exists: true,
            changed_ms: None,
            producers: vec![Producer {
                script: chunk.script.clone(),
                line: chunk.line,
                statement: chunk.statement.clone(),
                matched: "chunk".into(),
            }],
            copy: None,
        });
    }
    files
}

/// A name for a table typed into the paper, steady across readings so that
/// an earlier reading of its cells can be held against this one.
fn typed_key(float: &Float, place: usize) -> String {
    let name: String = float
        .label
        .as_deref()
        .or(float.caption.as_deref())
        .map(|name| name.chars().take(60).collect())
        .unwrap_or_else(|| format!("table {}", place + 1));
    format!("{}#{name}", float.path)
}

/// Put the grid of every table typed into the paper among `grids`, and say
/// which exhibit each belongs to, by exhibit index.
pub(super) fn typed_tables(
    document: &Document,
    exhibits: &[Exhibit],
    grids: &mut HashMap<String, Grid>,
) -> HashMap<String, usize> {
    let mut typed = HashMap::new();
    let tables = document
        .floats
        .iter()
        .enumerate()
        .filter_map(|(at, float)| Some((at, float, float.grid.as_ref()?)));
    for (place, (at, float, grid)) in tables.enumerate() {
        let has_number = grid.rows.iter().any(|row| {
            row.cells
                .iter()
                .any(|cell| super::tables::number(cell).is_some())
        });
        let key = typed_key(float, place);
        if has_number && at < exhibits.len() && grids.len() < 400 && !grids.contains_key(&key) {
            grids.insert(key.clone(), grid.clone());
            typed.insert(key, at);
        }
    }
    typed
}

fn links(targets: &[Target], script: &ScriptScan, index: &Index<'_>) -> Vec<Link> {
    let mut links: Vec<Link> = Vec::new();
    for target in targets {
        let mut add = |path: &str, level: Match| {
            if path != script.path && !links.iter().any(|link| link.path == path) {
                links.push(Link {
                    path: path.to_owned(),
                    line: target.line,
                    matched: level.label().to_owned(),
                });
            }
        };
        if let Shape::Pattern { folder, name } = &target.shape {
            let named = index.matching(name);
            let folders = pattern_folders(folder, &script.path, &named);
            for path in named
                .into_iter()
                .filter(|path| in_pattern(name, folders.as_deref(), path))
                .take(40)
            {
                add(path, Match::Pattern);
            }
        } else if let Some((path, level)) = resolved(&target.shape, &script.path, index) {
            add(path, level);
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
            reads_unlisted: script.reads.iter().any(|target| match &target.shape {
                Shape::Pattern { name, .. } => index.matching(name).is_empty(),
                shape => resolved(shape, &script.path, index).is_none(),
            }),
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

/// Whether `text` names a file `stem` in a path: `figures/event.pdf`,
/// `{event}` or `"event.png"`. Both are in lower case.
fn names_file(text: &str, stem: &str) -> bool {
    let bytes = text.as_bytes();
    text.match_indices(stem).any(|(at, _)| {
        let before = at.checked_sub(1).map(|before| bytes[before]);
        let after = bytes.get(at + stem.len()).copied();
        matches!(before, Some(b'/' | b'{' | b'(' | b'"' | b'\''))
            && matches!(after, Some(b'.' | b'}' | b')' | b'"' | b'\''))
    })
}

/// A path in lower case, without its extension when it is a graphic: a script
/// that writes `event.pdf` and `event.png` writes one figure.
fn output(path: &str) -> String {
    let path = path.to_ascii_lowercase();
    match path.rsplit_once('.') {
        Some((stem, "pdf" | "png" | "jpg" | "jpeg" | "eps" | "svg")) => stem.to_owned(),
        _ => path,
    }
}

/// Tables and figures a script writes beside the paper's exhibits that
/// nothing in the folder shows. `flat` is the paper's text.
pub(super) fn unused_outputs(map: &ProjectMap, flat: &Flat, folder: &Folder<'_>) -> Vec<String> {
    let Some(paper) = &map.paper else {
        return Vec::new();
    };
    let mut used: HashSet<String> = map
        .exhibits
        .iter()
        .flat_map(|exhibit| exhibit.files.iter())
        .map(|file| output(&file.path))
        .collect();
    if used.is_empty() {
        return Vec::new();
    }
    used.extend(flat.includes.iter().map(|include| output(&include.path)));
    let written: HashSet<&str> = map
        .scripts
        .iter()
        .flat_map(|script| script.writes.iter())
        .map(|link| link.path.as_str())
        .collect();
    let text = flat.text.to_ascii_lowercase();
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
                && written.contains(file.path.as_str())
        })
        .filter(|file| {
            let name = paths::file_name(&file.path).to_ascii_lowercase();
            let stem = name
                .rsplit_once('.')
                .map_or(name.as_str(), |(stem, _)| stem);
            !elsewhere.contains(stem) && !names_file(&text, stem)
        })
        .map(|file| file.path.clone())
        .collect();
    unused.sort();
    // One name for each output, however many formats it is written in.
    unused.retain(|path| used.insert(output(path)));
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
    // A chunk's exhibit with no figure file names the paper, which is no output.
    let paper: Vec<&str> = map
        .paper
        .iter()
        .flat_map(|paper| paper.files.iter().map(String::as_str))
        .collect();
    for file in map.exhibits.iter().flat_map(|exhibit| exhibit.files.iter()) {
        if file.exists && !paper.contains(&file.path.as_str()) {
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
