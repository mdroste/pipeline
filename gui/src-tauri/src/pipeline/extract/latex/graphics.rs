//! Follow graphics declarations in source order, inheriting the path at the
//! point each chapter is included. The source graph has already been staged.
//! Keep the occurrence order of the expanded paper so bare names reused in
//! different chapters still link to the right images.
use super::expand::{include_name, INCLUDE, MAX_INCLUDE_VISITS};
use super::references::within_external_read_bound;
use super::staging::external_staging_destination;
use super::{latex_without_comments, staged, tex_file_name, TEX_GRAPHICS_PATTERN};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

// Count unsuccessful disk probes too. A directory list and a list of figure
// names can both be small without their product being small.
const MAX_PROBES: usize = 65_536;
const MAX_COMMANDS: usize = 32_768;
const MAX_NAME_BYTES: usize = 8 * 1024 * 1024;
const MAX_PROBE_BYTES: usize = 16 * 1024 * 1024;
const LIMIT: &str = "LaTeX figure lookup exceeded its safety limit. Reduce the number or length of figure names and graphics search paths.";
const EXTENSIONS: &[&str] = &["pdf", "png", "jpg", "jpeg", "webp", "eps", "svg"];

#[derive(Default)]
struct Budget {
    commands: usize,
    name_bytes: usize,
    probes: usize,
    probe_bytes: usize,
}

impl Budget {
    fn record(&mut self, bytes: usize) -> Result<(), String> {
        self.commands += 1;
        self.name_bytes = self.name_bytes.saturating_add(bytes);
        if self.commands > MAX_COMMANDS || self.name_bytes > MAX_NAME_BYTES {
            return Err(LIMIT.into());
        }
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        Ok(())
    }

    fn probe(&mut self, bytes: usize) -> Result<(), String> {
        self.probes += 1;
        self.probe_bytes = self.probe_bytes.saturating_add(bytes);
        if self.probes > MAX_PROBES || self.probe_bytes > MAX_PROBE_BYTES {
            return Err(LIMIT.into());
        }
        if crate::cancellation::is_cancelled() {
            return Err("Pipeline cancelled".into());
        }
        Ok(())
    }
}

enum Command {
    Paths(usize),
    Image(String),
    Include(String),
}

struct File {
    directory: PathBuf,
    commands: Vec<(usize, Command)>,
}

#[derive(Default)]
pub(super) struct Graphics {
    budget: Budget,
    files: BTreeMap<PathBuf, File>,
    // One entry per declaration, shared by all its uses. Zero means no paths.
    paths: Vec<Vec<String>>,
}

fn literal(name: &str) -> bool {
    !name.is_empty()
        && !name.contains(['#', '\\'])
        && !name.contains("://")
        && !Path::new(name).is_absolute()
}

impl Graphics {
    pub(super) fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub(super) fn record(
        &mut self,
        relative: &Path,
        source: &Path,
        content: &str,
    ) -> Result<(), String> {
        let visible = latex_without_comments(content);
        let mut commands = Vec::new();
        for capture in INCLUDE.captures_iter(&visible) {
            let name = include_name(&capture);
            self.budget.record(name.len())?;
            commands.push((capture.get(0).unwrap().start(), Command::Include(name)));
        }
        let declarations =
            crate::regex_cache::regex(r"\\graphicspath\s*\{((?:\s*\{[^{}]*\})*)\s*\}");
        let entries = crate::regex_cache::regex(r"\{([^{}]+)\}");
        for capture in declarations.captures_iter(&visible) {
            self.budget.record(0)?;
            let mut paths = Vec::new();
            let mut seen = HashSet::new();
            for entry in entries.captures_iter(&capture[1]) {
                let name = tex_file_name(&entry[1]);
                let path = name.trim_end_matches('/');
                if literal(path) && seen.insert(path.to_string()) {
                    self.budget.record(path.len())?;
                    paths.push(path.to_string());
                }
            }
            self.paths.push(paths);
            commands.push((
                capture.get(0).unwrap().start(),
                Command::Paths(self.paths.len()),
            ));
        }
        for capture in crate::regex_cache::regex(TEX_GRAPHICS_PATTERN).captures_iter(&visible) {
            let name = tex_file_name(&capture[1]);
            self.budget.record(name.len())?;
            commands.push((capture.get(0).unwrap().start(), Command::Image(name)));
        }
        commands.sort_by_key(|(at, _)| *at);
        self.files.insert(
            relative.into(),
            File {
                directory: source.parent().unwrap_or(Path::new("")).into(),
                commands,
            },
        );
        Ok(())
    }

    pub(super) fn resolve(
        self,
        root: &Path,
        destination: &Path,
        map: &mut staged::SourceMap,
        notes: &mut Vec<String>,
    ) -> Result<Vec<PathBuf>, String> {
        let main = map.main.clone();
        let mut walk = Walk {
            root,
            destination,
            map,
            notes,
            budget: self.budget,
            paths: &self.paths,
            answers: HashMap::new(),
            assets: Vec::new(),
            seen: HashSet::new(),
            stack: Vec::new(),
            visits: 0,
        };
        walk.visit(&self.files, &main, 0, true)?;
        // Styles and classes can also name graphics. Their commands do not
        // appear in the expanded text, so they have no occurrence numbers.
        for name in self.files.keys() {
            if !walk.seen.contains(name) {
                walk.visit(&self.files, name, 0, false)?;
            }
        }
        Ok(walk.assets)
    }
}

struct Walk<'a> {
    root: &'a Path,
    destination: &'a Path,
    map: &'a mut staged::SourceMap,
    notes: &'a mut Vec<String>,
    budget: Budget,
    paths: &'a [Vec<String>],
    answers: HashMap<(PathBuf, usize, String), Option<PathBuf>>,
    assets: Vec<PathBuf>,
    seen: HashSet<PathBuf>,
    stack: Vec<PathBuf>,
    visits: usize,
}

impl Walk<'_> {
    fn visit(
        &mut self,
        files: &BTreeMap<PathBuf, File>,
        source: &Path,
        mut paths: usize,
        paper: bool,
    ) -> Result<(), String> {
        let Some(file) = files.get(source) else {
            return Ok(());
        };
        self.seen.insert(source.into());
        self.stack.push(source.into());
        let directory = source.parent().unwrap_or(Path::new(""));
        let mut ordinal = 0;
        for (_, command) in &file.commands {
            match command {
                Command::Paths(id) => paths = *id,
                Command::Include(target) => {
                    if !paper || self.visits >= MAX_INCLUDE_VISITS {
                        continue;
                    }
                    if let Some(child) = self.map.included(directory, target) {
                        if !self.stack.contains(&child) {
                            self.visits += 1;
                            if self.stack.len() <= 10 {
                                self.visit(files, &child, paths, true)?;
                            }
                        }
                    }
                }
                Command::Image(name) => {
                    self.budget
                        .record(name.len() + file.directory.as_os_str().len())?;
                    let key = (file.directory.clone(), paths, name.clone());
                    let mapped = if let Some(path) = self.answers.get(&key) {
                        path.clone()
                    } else {
                        let path = self.lookup(&file.directory, paths, name)?;
                        self.answers.insert(key, path.clone());
                        path
                    };
                    if let Some(path) = &mapped {
                        self.budget.record(path.as_os_str().len())?;
                        self.map.add_graphic(directory, name, path);
                    }
                    if paper {
                        self.map.record_graphic(source, ordinal, name, mapped);
                        ordinal += 1;
                    }
                }
            }
        }
        self.stack.pop();
        Ok(())
    }

    fn lookup(
        &mut self,
        directory: &Path,
        paths: usize,
        name: &str,
    ) -> Result<Option<PathBuf>, String> {
        if !literal(name) {
            return Ok(None);
        }
        let mut found = None;
        let mut other = None;
        let mut outside = None;
        let dirs = paths
            .checked_sub(1)
            .map_or(&[][..], |id| self.paths[id].as_slice());
        let extensions = if Path::new(name).extension().is_some() {
            &[""][..]
        } else {
            EXTENSIONS
        };
        // As elsewhere in staging, a file inside the project wins over a
        // similarly named external file. Probe one path at a time.
        'search: for prefix in std::iter::once("").chain(dirs.iter().map(String::as_str)) {
            let bases =
                std::iter::once(directory).chain((directory != self.root).then_some(self.root));
            for base in bases {
                for extension in extensions {
                    self.budget.probe(
                        base.as_os_str().len() + prefix.len() + name.len() + extension.len() + 3,
                    )?;
                    let mut candidate = base.join(prefix).join(name);
                    if !extension.is_empty() {
                        candidate.set_extension(extension);
                    }
                    let Ok(path) = candidate.canonicalize() else {
                        continue;
                    };
                    if !path.is_file() || !staged::Resource::Graphic.accepts(name, &path) {
                        continue;
                    }
                    if path.starts_with(self.root) {
                        if found.as_ref().is_some_and(|earlier| earlier != &path) {
                            other = Some(path);
                            break 'search;
                        }
                        found = Some(path);
                    } else if outside.is_none() && within_external_read_bound(&path, self.root) {
                        outside = Some(path);
                    }
                }
            }
        }
        let Some(path) = found.or(outside) else {
            self.note(format!(
                "Could not find the referenced figure '{name}' in the captured project."
            ));
            return Ok(None);
        };
        if let Some(other) = other {
            self.note(format!(
                "Two files match the figure '{name}'. The Review uses {} in preference to {}.",
                path.strip_prefix(self.root)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .replace('\\', "/"),
                other
                    .strip_prefix(self.root)
                    .unwrap_or(&other)
                    .to_string_lossy()
                    .replace('\\', "/")
            ));
        }
        let mapped = match path.strip_prefix(self.root) {
            Ok(relative) => relative.into(),
            Err(_) => external_staging_destination(&path, self.root, self.destination)?
                .strip_prefix(self.destination)
                .unwrap()
                .into(),
        };
        self.assets.push(path);
        Ok(Some(mapped))
    }

    fn note(&mut self, message: String) {
        if self.notes.len() < 100 {
            self.notes.push(message);
        } else if self.notes.len() == 100 {
            self.notes
                .push("Further figure lookup notes were omitted.".into());
        }
    }
}
