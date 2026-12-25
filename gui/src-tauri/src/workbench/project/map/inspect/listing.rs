//! Reads the map of a folder from its listing, with nothing written. The app reads
//! a project this way and `pipeline-cli project` a bare folder, so the two always
//! agree.
use super::git_times::{history, GitTimes, History};
use super::{
    files, fresh, inventory, lineage, now, paths, Built, Changed, Context, Folder, Grid,
    ProjectMap, ProjectMapView, SourceFile, WorkbenchResult,
};
use regex::Regex;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::UNIX_EPOCH;

/// LaTeX logs are text, but a long run writes more than a source file holds.
const MAX_LOG_BYTES: usize = 16 * 1024 * 1024;

/// Said when the folder's listing stopped at its limits.
pub(super) const LISTING_CUT: &str =
    "The folder holds more files than one reading lists, so part of it was not read: tables, figures and scripts there may not appear here. Leave large data folders out in Project settings.";

/// Said when the listing had room for the paper and the code, but not for
/// every other file.
pub(super) const DATA_CUT: &str =
    "The folder holds more files than one reading lists. The paper and the code were read, and some data files and figures were left out. Leave large data folders out in Project settings.";

/// The largest Word paper read, with its pictures, and the most Word files
/// whose times are looked up to choose among them.
pub(in crate::workbench::project::map) const MAX_WORD_BYTES: usize = 128 * 1024 * 1024;

const MAX_WORD_TIMES: usize = 200;

fn modified_ms(root: &Path, path: &str) -> Option<u64> {
    // The link itself, never what it points at.
    let modified = fs::symlink_metadata(root.join(path))
        .ok()?
        .modified()
        .ok()?;
    let since = modified.duration_since(UNIX_EPOCH).ok()?;
    u64::try_from(since.as_millis()).ok()
}

pub(super) fn pages(log: &str) -> Option<u32> {
    static WRITTEN: OnceLock<Regex> = OnceLock::new();
    let written = WRITTEN.get_or_init(|| {
        Regex::new(r"Output written on .{0,600}?\((\d+) pages?").expect("a valid pattern")
    });
    // The line is at the end, and TeX may wrap it anywhere.
    let from = log.ceil_char_boundary(log.len().saturating_sub(8_000));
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

/// The paper's PDF, among the files that are there.
pub(super) fn pdf(
    map: &ProjectMap,
    expected: Option<&str>,
    there: impl Fn(&str) -> bool,
) -> Option<String> {
    let paper = map.paper.as_ref()?;
    let folder = paths::folder(&paper.root);
    let stem = paths::file_name(&paper.root).strip_suffix(".tex")?;
    let name = format!("{stem}.pdf");
    let mut candidates: Vec<String> = expected.map(str::to_owned).into_iter().collect();
    candidates.extend(paths::join(folder, &name));
    for usual in ["build", "out", "output", "_build", ".build"] {
        candidates.extend(paths::join(folder, &format!("{usual}/{name}")));
    }
    candidates.into_iter().find(|path| there(path.as_str()))
}

/// A time as Word writes it, such as `2026-12-03T16:45:00Z`, in milliseconds.
pub(super) fn iso_ms(at: &str) -> Option<u64> {
    let time = chrono::DateTime::parse_from_rfc3339(at.trim()).ok()?;
    u64::try_from(time.timestamp_millis()).ok()
}

/// What a reading of a folder takes from outside the folder.
#[derive(Debug, Default)]
pub(crate) struct Inputs {
    pub selected_only: bool,
    /// The paper's main file, and where its PDF is written, as the build
    /// settings name them.
    pub main: Option<String>,
    pub expected_pdf: Option<String>,
    /// Earlier readings of each generated table, and dismissed number notes.
    pub tables: BTreeMap<String, Vec<Grid>>,
    pub dismissed: Vec<String>,
    /// Paths left out of the listing on purpose. A cut listing does not look
    /// for them on disk.
    pub ignored: Vec<String>,
    /// The project's other folders. Their files are read with the main
    /// folder's, under `@Name/`, so a table kept with the paper is tied to the
    /// script that writes it from the folder of the code.
    pub linked: Vec<Linked>,
}

/// One of the project's other folders.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Linked {
    pub name: String,
    pub root: PathBuf,
    /// Paths left out of its listing.
    pub ignored: Vec<String>,
}

/// A folder whose files are in the reading, and how their paths begin.
struct Place {
    prefix: String,
    root: PathBuf,
    safe: files::SafeRoot,
    ignored: Vec<String>,
    /// Its listing left files out.
    cut: bool,
    /// Its listing stopped before it had seen every folder.
    stopped: bool,
}

/// The place a path of the reading is in, and the path there.
fn place<'a, 'b>(places: &'a [Place], path: &'b str) -> (&'a Place, &'b str) {
    // The main folder comes first and has no prefix.
    places[1..]
        .iter()
        .find_map(|place| Some((place, path.strip_prefix(place.prefix.as_str())?)))
        .unwrap_or((&places[0], path))
}

/// A folder read as the Overview reads it.
#[derive(Debug)]
pub(crate) struct FolderRead {
    pub view: ProjectMapView,
    /// Each table the paper shows, as it reads now.
    pub grids: HashMap<String, Grid>,
    pub git: GitTimes,
}

/// A listing cut short at its limits: say so, and look on disk for the files
/// the paper and its slides show that the listing left out. `stopped` when it
/// did not see every folder.
fn past_the_cut(map: &mut ProjectMap, stopped: bool, on_disk: &dyn Fn(&str) -> bool) {
    for exhibit in &mut map.exhibits {
        for file in &mut exhibit.files {
            file.exists = file.exists || on_disk(&file.path);
        }
    }
    for deck in &mut map.decks {
        for file in &mut deck.files {
            file.exists = file.exists || on_disk(&file.path);
        }
    }
    map.coverage.complete = false;
    map.coverage.files_unlisted = true;
    map.coverage.code_unread |= stopped;
    let note = if stopped { LISTING_CUT } else { DATA_CUT };
    map.coverage.notes.push(note.into());
}

/// Read the map of the folder at `root`, whose files are `listing`. The app
/// reads a project this way, and `pipeline-cli project` a bare folder, so
/// the two always agree. Nothing is written.
pub(crate) fn read_listing(
    root: &Path,
    listing: &inventory::Inventory,
    inputs: Inputs,
) -> WorkbenchResult<FolderRead> {
    let Inputs {
        selected_only,
        main,
        expected_pdf,
        tables,
        dismissed,
        ignored,
        linked,
    } = inputs;
    // The listing stops at its limits, and a large data folder can use them up
    // before the listing reaches the code or the outputs.
    let mut places = vec![Place {
        prefix: String::new(),
        root: root.to_path_buf(),
        safe: files::SafeRoot::open(root)?,
        ignored,
        cut: inventory::scan_limited(listing),
        stopped: listing.stopped,
    }];
    let mut source: Vec<SourceFile> = listing
        .files
        .iter()
        .map(|file| SourceFile {
            path: file.path.clone(),
            size: file.size,
        })
        .collect();
    let main_files = source.len();
    for folder in linked {
        // A folder that can't be read now leaves the others as they are.
        let Ok(listed) = inventory::listing_at(&folder.root, &folder.ignored, true) else {
            continue;
        };
        let Ok(safe) = files::SafeRoot::open(&folder.root) else {
            continue;
        };
        let prefix = format!("@{}/", folder.name);
        source.extend(listed.files.iter().map(|file| SourceFile {
            path: format!("{prefix}{}", file.path),
            size: file.size,
        }));
        places.push(Place {
            prefix,
            root: folder.root,
            safe,
            ignored: folder.ignored,
            cut: inventory::scan_limited(&listed),
            stopped: listed.stopped,
        });
    }
    let cut = places.iter().any(|place| place.cut);
    let modified_ms = |path: &str| {
        let (place, path) = place(&places, path);
        modified_ms(&place.root, path)
    };
    let sizes: HashMap<&str, u64> = source
        .iter()
        .map(|file| (file.path.as_str(), file.size))
        .collect();
    // A file a cut listing left out is not missing until the disk says so.
    let on_disk = |path: &str| {
        let (place, path) = place(&places, path);
        if !place.cut || inventory::ignored(path, &place.ignored) {
            return false;
        }
        let stat = place.safe.stat(path).ok().flatten();
        stat.is_some_and(|stat| stat.kind != files::EntryKind::Folder)
    };
    let bytes = |path: &str, most: usize| -> Option<Vec<u8>> {
        if sizes.get(path).is_some_and(|size| *size > most as u64) {
            return None;
        }
        let (place, path) = place(&places, path);
        let safe = &place.safe;
        let (file, stat) = safe.open_read(path).ok()??;
        if stat.kind != files::EntryKind::File || stat.size > most as u64 || stat.online_only {
            return None;
        }
        let mut bytes = Vec::new();
        file.take(most as u64 + 1).read_to_end(&mut bytes).ok()?;
        (bytes.len() as u64 == stat.size && safe.stat(path).ok().flatten()?.stamp() == stat.stamp())
            .then_some(bytes)
    };
    let read = |path: &str| -> Option<String> {
        let bytes = bytes(path, super::super::MAX_SOURCE_BYTES as usize)?;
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
    // A Word paper, and the pictures it may hold copies of, are read whole.
    let raw = |path: &str| bytes(path, MAX_WORD_BYTES);

    // The Word document changed last is likelier the paper than an old one.
    let word_times: HashMap<String, Changed> = source
        .iter()
        .filter(|file| paths::extension(&file.path) == "docx")
        .take(MAX_WORD_TIMES)
        .filter_map(|file| {
            let file_ms = modified_ms(&file.path)?;
            let changed = Changed {
                file_ms,
                ..Changed::default()
            };
            Some((file.path.clone(), changed))
        })
        .collect();
    let mut context = Context {
        root: main,
        separate_paper: None,
        several_folders: places.len() > 1,
        aux_folders: expected_pdf
            .as_deref()
            .map(|pdf| paths::folder(pdf).to_owned())
            .into_iter()
            .collect(),
        changed: word_times,
        lineage: lineage::Lineage::default(),
        earlier_tables: tables.into_iter().collect(),
        dismissed,
    };
    // The main folder's paper is the project's, wherever a likelier one is.
    if places.len() > 1 && context.root.is_none() {
        let own = Folder {
            files: &source[..main_files],
            read: &read,
        };
        context.root = super::super::papers::likeliest(&own, &context);
    }
    // Git is read while the folder is parsed: nearly every paper's exhibits or
    // scripts need its commit times, and the two take about as long. It is
    // joined below even when no state needs it, so no Git process outlives
    // the reading.
    let reading_git: Vec<_> = places
        .iter()
        .map(|place| {
            let root = place.root.clone();
            std::thread::spawn(move || history(&root))
        })
        .collect();
    let (mut map, grids) = super::super::read_outputs(&folder, Some(&raw), &context, selected_only);
    let mut histories: Vec<Option<History>> = reading_git
        .into_iter()
        .map(|reading| reading.join().ok().flatten())
        .collect();
    for history in histories.iter_mut().flatten() {
        let parents = std::mem::take(&mut history.commits.parents);
        history.start = context.lineage.add(parents);
    }
    if cut {
        let stopped = places.iter().any(|place| place.stopped);
        past_the_cut(&mut map, stopped, &on_disk);
    }

    // Only the files that decide a state are looked up, and Git is asked once.
    let listed: HashSet<&str> = sizes.keys().copied().collect();
    let paper = map.paper.as_ref();
    let format = paper.map_or("", |paper| paper.format.as_str());
    let pdf = match format {
        "word" => paper.map(|paper| paper.root.clone()),
        "quarto" | "rmarkdown" => paper.and_then(|paper| paper.rendered.clone()),
        _ => pdf(&map, expected_pdf.as_deref(), |path| {
            listed.contains(path) || on_disk(path)
        }),
    };
    let saved = paper.and_then(|paper| paper.saved.clone());
    let changed = |path: &str| {
        let file_ms = modified_ms(path)?;
        let (place, inside) = place(&places, path);
        let history = places
            .iter()
            .zip(&histories)
            .find(|(other, _)| other.prefix == place.prefix)
            .and_then(|(_, history)| history.as_ref());
        let commit = history.and_then(|git| {
            let (ms, at) = git.commits.paths.get(inside).copied()?;
            Some((ms, git.start + at, git.undated.contains(&at)))
        });
        Some(Changed {
            file_ms,
            commit_ms: commit.map(|(ms, ..)| ms),
            commit: commit.map(|(_, at, _)| at),
            undated: commit.is_some_and(|(.., undated)| undated),
        })
    };
    let timed = super::super::timed_paths(&map);
    let mut git = GitTimes::NotAsked;
    if !timed.is_empty() {
        git = histories[0]
            .as_ref()
            .map_or(GitTimes::Unread, |history| GitTimes::Read {
                shallow: history.shallow,
            });
        for path in timed {
            if let Some(changed) = changed(&path) {
                context.changed.insert(path, changed);
            }
        }
        super::super::assess(&mut map, &context);
    }

    let built = pdf.map(|pdf| {
        // A Word paper says when it was saved, and is its own source.
        if let Some(saved) = saved {
            return Built {
                built_ms: saved
                    .at
                    .as_deref()
                    .and_then(iso_ms)
                    .or_else(|| modified_ms(&pdf)),
                pdf,
                pages: saved.pages,
                by: saved.by,
                ..Built::default()
            };
        }
        let built = changed(&pdf);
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
        // Every build writes a PDF with new bytes, so for a PDF a source
        // committed later is one it was not built from.
        let dated = paths::extension(&pdf) == "pdf";
        let newest = built.and_then(|built| {
            sources
                .filter_map(|path| {
                    Some((
                        fresh::compare(changed(path)?, built, &context.lineage),
                        path,
                    ))
                })
                .filter(|(found, _)| match found.order {
                    fresh::Order::Behind => true,
                    fresh::Order::Unknown => dated && found.cause_ms > found.result_ms,
                    fresh::Order::Current => false,
                })
                .map(|(found, path)| (found.cause_ms, path))
                .max()
        });
        Built {
            pdf,
            pages,
            built_ms: built
                .filter(|built| !built.undated)
                .map(|built| built.content_ms()),
            behind: newest.map(|(_, path)| path.clone()),
            behind_ms: newest.map(|(changed, _)| changed),
            by: None,
        }
    });
    Ok(FolderRead {
        view: ProjectMapView {
            map,
            built,
            read_at: now(),
        },
        grids,
        git,
    })
}
