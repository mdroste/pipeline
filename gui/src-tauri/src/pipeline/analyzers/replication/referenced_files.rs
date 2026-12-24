//! The "Files read by code" check: literal paths that code reads, against the
//! package's files and the files its own code writes.

use super::{code_of_line, exports, extension, file_name, regex, snippet};
use super::{Check, Inventory, Location, StataBlockComments, MAX_LOCATIONS};
use crate::stata::{estimate_export, stata_prefix, stata_statements, stata_without_comments};
use regex::Regex;
use std::collections::HashSet;
use std::sync::OnceLock;

/// `path` with `.` and `..` resolved, or `None` if it leaves the package.
fn normalized_path(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    Some(parts.join("/"))
}

/// Where a literal path may point: from the package root, the usual working
/// directory, and from the script's own folder. Scripts change directory, so a
/// leading `..` says little about where it starts.
fn package_paths(dir: &str, target: &str) -> Vec<String> {
    let target = target.replace('\\', "/").to_ascii_lowercase();
    let mut from_root = target.as_str();
    while let Some(rest) = from_root
        .strip_prefix("../")
        .or_else(|| from_root.strip_prefix("./"))
    {
        from_root = rest;
    }
    let mut paths: Vec<String> = normalized_path(from_root).into_iter().collect();
    if !dir.is_empty() {
        let beside = format!("{}/{target}", dir.to_ascii_lowercase());
        paths.extend(normalized_path(&beside));
    }
    paths
}

/// Statements that write the files they name. `using` alone says nothing:
/// `merge` and `append` read theirs, and `log` and `tabout` write theirs.
fn writes() -> &'static Regex {
    static WRITES: OnceLock<Regex> = OnceLock::new();
    regex(
        &WRITES,
        r"(?i)^\s*(?:(?:quietly|qui|noisily|noi|capture|cap)\s+)*(?:save|saveold|log\s+using|cmdlog\s+using|postfile|outfile|tabout|estimates\s+save|est\s+save)\b|^\s*(?:(?:quietly|qui|noisily|noi|capture|cap)\s+)*file\s+open\b.*\bwrite\b|\b(?:saveRDS|write_rds|write_dta|fwrite|writeLines|save\.image)\s*\(",
    )
}

/// Stata commands whose `using` names a file they read.
fn stata_reads() -> &'static Regex {
    static READS: OnceLock<Regex> = OnceLock::new();
    regex(
        &READS,
        r"(?i)\b(?:use|merge|append|joinby|cross|fmerge|import|insheet|infile|infix|file\s+open)\b",
    )
}

/// One line of code, or one whole Stata command, which may run over several
/// lines: `using` often starts the second.
struct Statement {
    line: usize,
    code: String,
    snippet: String,
    stata: bool,
}

impl Statement {
    /// Whether this writes the files it names, which need not exist yet.
    fn writes(&self) -> bool {
        exports().is_match(&self.code)
            || writes().is_match(&self.code)
            || (self.stata && estimate_export().is_match(&self.code))
    }

    /// The paths this names, with whether it writes each.
    fn paths(&self) -> Vec<(String, bool)> {
        file_reads()
            .captures_iter(&self.code)
            .map(|captures| {
                let whole = captures.get(0).expect("match");
                // Most Stata commands write the file `using` names.
                let using = whole.as_str().to_ascii_lowercase().starts_with("using");
                let writes = opens_for_writing(&self.code[whole.end()..])
                    || (self.stata
                        && using
                        && !stata_reads().is_match(&self.code[..whole.start()]));
                (captures[1].to_owned(), writes)
            })
            .collect()
    }
}

fn statements(path: &str, text: &str) -> Vec<Statement> {
    if matches!(extension(path).as_str(), "do" | "ado") {
        let code = stata_without_comments(text);
        let mut counted = 0;
        let mut line = 1;
        return stata_statements(&code)
            .into_iter()
            .map(|(offset, statement)| {
                let start = stata_prefix().find(&statement).map_or(0, |m| m.end());
                let at = (offset + start).min(code.len());
                let between = &code.as_bytes()[counted.min(at)..at];
                line += between.iter().filter(|byte| **byte == b'\n').count();
                counted = at;
                let command = &statement[start..];
                Statement {
                    line,
                    snippet: snippet(&command.split_whitespace().collect::<Vec<_>>().join(" ")),
                    code: command.to_owned(),
                    stata: true,
                }
            })
            .collect();
    }
    let mut comments = StataBlockComments::default();
    text.lines()
        .enumerate()
        .map(|(index, line)| Statement {
            line: index + 1,
            code: code_of_line(path, line, &mut comments),
            snippet: snippet(line),
            stata: false,
        })
        .collect()
}

/// Whether the text after an `open(...)` path gives a mode that writes.
fn opens_for_writing(after_path: &str) -> bool {
    static MODE: OnceLock<Regex> = OnceLock::new();
    regex(&MODE, r#"^\s*,\s*(?:mode\s*=\s*)?["'][rbt+]*[wax]"#).is_match(after_path)
}

/// Files the package's own code creates, so that reading one later is how
/// derived data normally works.
#[derive(Default)]
struct Written {
    /// The literal paths.
    paths: HashSet<String>,
    /// For a path with a macro or a variable in it, the file's name before the
    /// first and after the last of them.
    names: Vec<(String, String)>,
}

impl Written {
    fn holds(&self, path: &str) -> bool {
        let name = file_name(path);
        self.paths.contains(path)
            || self.names.iter().any(|(head, tail)| {
                name.len() >= head.len() + tail.len()
                    && name.starts_with(head)
                    && name.ends_with(tail)
            })
    }
}

/// What a file's name starts and ends with, in a path that is known in part.
/// `None` for a name that is all macro, as in `` `file'.dta ``: it would stand
/// for every file.
fn partly_named(target: &str) -> Option<(String, String)> {
    static UNKNOWN: OnceLock<Regex> = OnceLock::new();
    let unknown = regex(&UNKNOWN, r"`[^']*'|\$\{?\w+\}?|\{[^{}]*\}|%\d*[a-z]");
    let target = target.replace('\\', "/").to_ascii_lowercase();
    let known = unknown.replace_all(&target, "\u{1}");
    let name = file_name(&known);
    let head = name.split('\u{1}').next().unwrap_or_default();
    let tail = name.rsplit_once('\u{1}').map_or("", |(_, tail)| tail);
    let stem = tail.rsplit_once('.').map_or(tail, |(stem, _)| stem);
    (head.contains(char::is_alphanumeric) || stem.contains(char::is_alphanumeric))
        .then(|| (head.to_owned(), tail.to_owned()))
}

fn written_paths(files: &[(String, String)]) -> Written {
    static QUOTED: OnceLock<Regex> = OnceLock::new();
    static PARTLY: OnceLock<Regex> = OnceLock::new();
    let partly = regex(&PARTLY, r#""([^"\n]*[$`{%][^"\n]*\.\w{1,8})""#);
    let quoted = regex(&QUOTED, r#"["']([^"'$`{}]+)["']"#);
    let mut paths = HashSet::new();
    let mut names = Vec::new();
    for (path, text) in files {
        let dir = path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        let mut record = |target: &str| {
            paths.extend(package_paths(dir, target));
            // Stata adds this extension when a command leaves it out.
            if !file_name(target).contains('.') {
                paths.extend(package_paths(dir, &format!("{target}.dta")));
            }
        };
        for statement in statements(path, text) {
            if statement.writes() {
                for captures in quoted.captures_iter(&statement.code) {
                    record(&captures[1]);
                }
                for captures in partly.captures_iter(&statement.code) {
                    names.extend(partly_named(&captures[1]));
                }
            } else {
                for (target, _) in statement.paths().iter().filter(|(_, writes)| *writes) {
                    record(target);
                }
            }
        }
    }
    Written { paths, names }
}

/// Commands and calls that name a file to read, with its literal path.
fn file_reads() -> &'static Regex {
    static READS: OnceLock<Regex> = OnceLock::new();
    regex(
        &READS,
        r#"(?i)(?:\buse\s+|\busing\s+|\bdo\s+|\binclude\s+|\binsheet\s+using\s+|import\s+delimited\s+(?:using\s+)?|import\s+excel\s+(?:using\s+)?|read[._](?:csv|dta|table|delim|excel|rds|parquet)\w*\s*\(\s*|read_(?:csv|stata|excel|parquet)\s*\(\s*|source\s*\(\s*|load\s*\(\s*|open\s*\(\s*)["']([^"'$`{}]+\.[A-Za-z0-9]{1,6})["']"#,
    )
}

pub(super) fn referenced_file_checks(
    inventory: &Inventory,
    files: &[(String, String)],
    checks: &mut Vec<Check>,
) {
    // A partial file list can't show that anything is missing.
    if inventory.truncated {
        checks.push(Check {
            id: "referenced_files",
            label: "Files read by code are in the package",
            problem: "Code reads files that are not in the package",
            status: "info",
            detail: "The package has more files than this check lists, so files read by code could not all be looked up.".into(),
            locations: Vec::new(),
        });
        return;
    }
    let known: HashSet<String> = inventory
        .files
        .iter()
        .map(|(path, _)| path.to_ascii_lowercase())
        .collect();
    // Every tail of a known path after a `/`, so that a path relative to a
    // changed working directory is found without scanning the inventory.
    let known_tails: HashSet<&str> = known
        .iter()
        .flat_map(|path| path.match_indices('/').map(|(at, _)| &path[at + 1..]))
        .collect();
    let written = written_paths(files);
    let mut missing = Vec::new();
    'files: for (path, text) in files {
        let dir = path.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
        for statement in statements(path, text) {
            // What writes an output names a file that need not exist yet.
            if statement.writes() {
                continue;
            }
            for (target, writes) in statement.paths() {
                let target = target.replace('\\', "/");
                if writes
                    || target.starts_with('/')
                    || target.contains([':', '%'])
                    || target.starts_with('~')
                {
                    continue;
                }
                let left_out = |path: &str| {
                    inventory
                        .left_out_folders
                        .iter()
                        .any(|folder| path.starts_with(folder))
                };
                let exists = package_paths(dir, &target).iter().any(|candidate| {
                    known.contains(candidate)
                        || written.holds(candidate)
                        || left_out(candidate)
                        || known_tails.contains(candidate.as_str())
                });
                if !exists {
                    missing.push(Location {
                        path: path.clone(),
                        line: Some(statement.line),
                        snippet: statement.snippet.clone(),
                    });
                    if missing.len() >= MAX_LOCATIONS {
                        break 'files;
                    }
                }
            }
        }
    }
    checks.push(Check {
        id: "referenced_files",
        label: "Files read by code are in the package",
        problem: "Code reads files that are not in the package",
        status: if missing.is_empty() { "pass" } else { "warn" },
        detail: if missing.is_empty() {
            "Every literal file path read by code was found. Paths built from macros or variables are not checked.".into()
        } else {
            "Code reads files that are not in the package. If they are restricted or too large to deposit, the README must say how to obtain them.".into()
        },
        locations: missing,
    });
}
