//! `replication_static` v1: a read-only check of a replication package
//! folder against common data-editor requirements (the AEA Data Editor's
//! preparation checklist and the Social Science Data Editors README
//! template). It reads files only; it never runs code. Each check reports
//! `pass`, `warn`, `fail`, or `info` with file and line locations.

mod referenced_files;

use referenced_files::referenced_file_checks;
use regex::Regex;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The name a workflow gives this check.
pub(crate) const ID: &str = "replication_static";

const DEFAULT_MAX_FILES: usize = 5_000;
const MAX_TOTAL_SCANNED_BYTES: u64 = 200 * 1024 * 1024;
const MAX_CODE_FILE_BYTES: u64 = 2 * 1024 * 1024;
const LARGE_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_LOCATIONS: usize = 25;
const CODE_COVERAGE: &str = "code_coverage";
/// Checks that look for something in lines of code.
const LINE_CHECKS: &[&str] = &[
    "absolute_paths",
    "backslash_paths",
    "random_seeds",
    "referenced_files",
    "exported_outputs",
];
const SKIPPED_DIRS: &[&str] = &[
    ".git",
    "node_modules",
    "__pycache__",
    ".venv",
    "venv",
    ".Rproj.user",
    "renv/library",
    ".ipynb_checkpoints",
];
const CODE_EXTENSIONS: &[&str] = &[
    "do", "ado", "r", "rmd", "qmd", "py", "ipynb", "m", "jl", "sh", "sas", "sps", "mod", "inc",
];

#[derive(Debug, Clone, Serialize)]
pub struct Location {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    pub snippet: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub id: &'static str,
    pub label: &'static str,
    /// What is wrong when the check does not pass. The label states what a
    /// package should do, so a finding under it would read as a pass.
    #[serde(skip)]
    pub problem: &'static str,
    /// `pass`, `warn`, `fail`, or `info`.
    pub status: &'static str,
    pub detail: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub locations: Vec<Location>,
}

struct Inventory {
    root: PathBuf,
    /// Root-relative, forward-slash paths with sizes.
    files: Vec<(String, u64)>,
    /// Generated folders a Review's copy left out, in lowercase. Their files
    /// are unknown here, which is not the same as missing.
    left_out_folders: Vec<String>,
    truncated: bool,
}

fn inventory(root: &Path, max_files: usize) -> Inventory {
    let mut files = Vec::new();
    let mut truncated = false;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if truncated {
            break;
        }
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut entries: Vec<_> = read.flatten().collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_symlink() {
                continue;
            }
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map(|relative| relative.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            if kind.is_dir() {
                let skip = SKIPPED_DIRS.iter().any(|skipped| {
                    relative == *skipped || relative.ends_with(&format!("/{skipped}"))
                });
                if !skip {
                    stack.push(path);
                }
            } else if kind.is_file() {
                if relative == crate::pipeline::extract::FOLDER_OMISSIONS_FILE {
                    continue;
                }
                if files.len() >= max_files {
                    truncated = true;
                    break;
                }
                let size = entry.metadata().map(|meta| meta.len()).unwrap_or(0);
                files.push((relative, size));
            }
        }
    }
    // Large files stay out of a Review's copy but are part of the package.
    let omissions = crate::pipeline::extract::folder_omissions(root);
    let left_out_folders = omissions
        .folders
        .iter()
        .map(|folder| format!("{}/", folder.to_ascii_lowercase()))
        .collect();
    files.extend(
        omissions
            .too_large
            .into_iter()
            .map(|file| (file.path, file.bytes)),
    );
    files.sort();
    Inventory {
        root: root.to_path_buf(),
        files,
        left_out_folders,
        truncated,
    }
}

fn extension(path: &str) -> String {
    path.rsplit('.')
        .next()
        .filter(|ext| ext.len() < path.len())
        .unwrap_or_default()
        .to_ascii_lowercase()
}

fn file_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase()
}

/// Code files read for line checks, within per-file and total byte limits,
/// and the code files that could not be, each with the reason.
fn code_files(inventory: &Inventory) -> (Vec<(String, String)>, Vec<Location>) {
    let mut total = 0u64;
    let mut files = Vec::new();
    let mut unread = Vec::new();
    let mut total_reached = false;
    for (path, size) in &inventory.files {
        if !CODE_EXTENSIONS.contains(&extension(path).as_str()) {
            continue;
        }
        let reason = if *size > MAX_CODE_FILE_BYTES {
            "Larger than the 2 MB limit for one file"
        } else if total_reached || total + size > MAX_TOTAL_SCANNED_BYTES {
            total_reached = true;
            "Past the 200 MB limit for all code"
        } else {
            match std::fs::read(inventory.root.join(path)) {
                Ok(bytes) => {
                    total += size;
                    files.push((path.clone(), String::from_utf8_lossy(&bytes).into_owned()));
                    continue;
                }
                Err(_) => "Could not be read",
            }
        };
        unread.push(Location {
            path: path.clone(),
            line: None,
            snippet: reason.to_string(),
        });
    }
    (files, unread)
}

/// Says which code the line checks never saw. A check that found nothing says
/// so about the code it read, not about the package.
fn code_coverage_check(unread: &[Location], truncated: bool, checks: &mut Vec<Check>) {
    if unread.is_empty() && !truncated {
        return;
    }
    let count = unread.len();
    let gap = match (count, truncated) {
        (0, _) => "the package has more files than this check lists".to_string(),
        (_, false) => format!("{count} code files were not"),
        (_, true) => format!(
            "{count} code files were not, and the package has more files than this check lists"
        ),
    };
    for check in checks
        .iter_mut()
        .filter(|check| LINE_CHECKS.contains(&check.id) && check.locations.is_empty())
    {
        check
            .detail
            .push_str(&format!(" This covers only the code that was read; {gap}."));
    }
    checks.push(Check {
        id: CODE_COVERAGE,
        label: "Every code file was read",
        problem: "Some code files were not read",
        status: "info",
        detail: format!(
            "Not all code was read: {gap}, so the line checks say nothing about the rest. A notebook with stored output can pass the 2 MB limit for one file. Check that code by hand, or clear the stored output and run the Review again."
        ),
        locations: unread.iter().take(MAX_LOCATIONS).cloned().collect(),
    });
}

fn snippet(line: &str) -> String {
    line.trim().chars().take(160).collect()
}

fn scan(
    files: &[(String, String)],
    filter: impl Fn(&str) -> bool,
    pattern: &Regex,
) -> Vec<Location> {
    scan_code(files, filter, |code| pattern.is_match(code))
}

/// Lines whose code, without comments, passes `matches`.
fn scan_code(
    files: &[(String, String)],
    filter: impl Fn(&str) -> bool,
    matches: impl Fn(&str) -> bool,
) -> Vec<Location> {
    let mut found = Vec::new();
    for (path, text) in files.iter().filter(|(path, _)| filter(path)) {
        let mut comments = StataBlockComments::default();
        for (index, line) in text.lines().enumerate() {
            let code = code_of_line(path, line, &mut comments);
            if matches(&code) {
                found.push(Location {
                    path: path.clone(),
                    line: Some(index + 1),
                    snippet: snippet(line),
                });
                if found.len() >= MAX_LOCATIONS {
                    return found;
                }
            }
        }
    }
    found
}

/// How many `/* */` comments are open at the start of a Stata line. Stata
/// nests them, and `*` and `//` lines inside one are comment text either way.
#[derive(Default)]
struct StataBlockComments {
    depth: usize,
}

impl StataBlockComments {
    /// A line with its block comments removed. Delimiters inside a string are
    /// text, as in `use "data/*.dta"`.
    fn strip(&mut self, line: &str) -> String {
        let mut code = String::with_capacity(line.len());
        let mut in_string = false;
        let mut rest = line;
        while let Some(character) = rest.chars().next() {
            if self.depth == 0 && character == '"' {
                in_string = !in_string;
            }
            // A line comment hides any `/*` after it.
            let line_comment =
                rest.starts_with("//") && code.chars().next_back().is_none_or(char::is_whitespace);
            if self.depth == 0
                && !in_string
                && (line_comment || (rest.starts_with('*') && code.trim().is_empty()))
            {
                break;
            }
            if !in_string && rest.starts_with("/*") {
                self.depth += 1;
                rest = &rest[2..];
            } else if self.depth > 0 && rest.starts_with("*/") {
                self.depth -= 1;
                rest = &rest[2..];
            } else {
                if self.depth == 0 {
                    code.push(character);
                }
                rest = &rest[character.len_utf8()..];
            }
        }
        code
    }
}

/// A line's code: Stata block comments first, then its line comment.
fn code_of_line(path: &str, line: &str, comments: &mut StataBlockComments) -> String {
    if matches!(extension(path).as_str(), "do" | "ado") {
        strip_comment(path, &comments.strip(line)).to_string()
    } else {
        strip_comment(path, line).to_string()
    }
}

/// The part of a line before a line comment, by language.
fn strip_comment<'a>(path: &str, line: &'a str) -> &'a str {
    let trimmed = line.trim_start();
    let ext = extension(path);
    let starts_comment = match ext.as_str() {
        "do" | "ado" => trimmed.starts_with('*') || trimmed.starts_with("//"),
        "m" => trimmed.starts_with('%'),
        "sas" | "sps" => trimmed.starts_with('*'),
        _ => trimmed.starts_with('#'),
    };
    if starts_comment {
        return "";
    }
    let marker = match ext.as_str() {
        "do" | "ado" => " //",
        "m" => " %",
        "r" | "py" | "jl" | "sh" | "rmd" | "qmd" => " #",
        _ => return line,
    };
    line.find(marker).map(|at| &line[..at]).unwrap_or(line)
}

fn regex(cell: &'static OnceLock<Regex>, pattern: &str) -> &'static Regex {
    cell.get_or_init(|| Regex::new(pattern).expect("valid pattern"))
}

struct ReadmeSection {
    label: &'static str,
    keywords: &'static [&'static str],
}

const README_SECTIONS: &[ReadmeSection] = &[
    ReadmeSection {
        label: "Data availability and provenance",
        keywords: &[
            "data availability",
            "provenance",
            "data sources",
            "availability of data",
        ],
    },
    ReadmeSection {
        label: "Rights and licenses for data",
        keywords: &[
            "rights",
            "license",
            "licensed",
            "licence",
            "permission",
            "terms of use",
        ],
    },
    ReadmeSection {
        label: "Computational requirements (software and versions)",
        keywords: &[
            "computational requirements",
            "software requirements",
            "software",
            "stata version",
            "r version",
            "python version",
        ],
    },
    ReadmeSection {
        label: "Memory, runtime, and storage",
        keywords: &[
            "runtime",
            "run time",
            "running time",
            "hours",
            "memory",
            "storage",
            "ram",
            "approximate time",
        ],
    },
    ReadmeSection {
        label: "Controlled randomness (seeds)",
        keywords: &["seed", "random", "randomness"],
    },
    ReadmeSection {
        label: "Description of programs",
        keywords: &[
            "description of programs",
            "programs",
            "code description",
            "description of code",
            "scripts",
        ],
    },
    ReadmeSection {
        label: "Instructions to replicators",
        keywords: &[
            "instructions",
            "to replicate",
            "replicators",
            "how to run",
            "run the",
        ],
    },
    ReadmeSection {
        label: "List of tables, figures, and programs",
        keywords: &[
            "list of tables",
            "tables and figures",
            "table 1",
            "figure 1",
            "exhibits",
        ],
    },
    ReadmeSection {
        label: "Data citations / references",
        keywords: &["references", "citation", "cite"],
    },
];

/// Whether lower-case text holds a phrase as whole words, so that `ram` is not
/// found in "program". A final `s` is optional.
fn mentions(text: &str, phrase: &str) -> bool {
    let is_word = |character: char| character.is_alphanumeric();
    text.match_indices(phrase).any(|(start, _)| {
        let end = start + phrase.len();
        let after = text[end..]
            .strip_prefix('s')
            .filter(|_| !phrase.ends_with('s'))
            .unwrap_or(&text[end..]);
        !text[..start].chars().next_back().is_some_and(is_word)
            && !after.chars().next().is_some_and(is_word)
    })
}

fn readme_checks(inventory: &Inventory, checks: &mut Vec<Check>) {
    let readmes: Vec<&String> = inventory
        .files
        .iter()
        .map(|(path, _)| path)
        .filter(|path| !path.contains('/') && file_name(path).starts_with("readme"))
        .collect();
    let Some(readme) = readmes
        .iter()
        .find(|path| {
            matches!(
                extension(path).as_str(),
                "md" | "txt" | "markdown" | "tex" | ""
            )
        })
        .or_else(|| readmes.first())
    else {
        checks.push(Check {
            id: "readme_present",
            label: "README at the top level",
            problem: "No README at the top level",
            status: "fail",
            detail: "No README was found at the top of the package. Data editors require one, following the Social Science Data Editors template.".into(),
            locations: Vec::new(),
        });
        return;
    };
    let ext = extension(readme);
    checks.push(Check {
        id: "readme_present",
        label: "README at the top level",
        problem: "No README at the top level",
        status: "pass",
        detail: format!("Found {readme}. The AEA asks for a PDF README in the deposit; keep an editable copy as well."),
        locations: Vec::new(),
    });
    if !matches!(ext.as_str(), "md" | "txt" | "markdown" | "tex" | "") {
        checks.push(Check {
            id: "readme_sections",
            label: "README sections",
            problem: "The README may be missing required sections",
            status: "info",
            detail: format!("The README is a .{ext} file, which this check does not read. Compare it with the template sections manually."),
            locations: Vec::new(),
        });
        return;
    }
    let text = std::fs::read(inventory.root.join(readme))
        .map(|bytes| String::from_utf8_lossy(&bytes).to_lowercase())
        .unwrap_or_default();
    let missing: Vec<&str> = README_SECTIONS
        .iter()
        .filter(|section| {
            !section
                .keywords
                .iter()
                .any(|keyword| mentions(&text, keyword))
        })
        .map(|section| section.label)
        .collect();
    checks.push(Check {
        id: "readme_sections",
        label: "README sections",
        problem: "The README may be missing required sections",
        status: if missing.is_empty() { "pass" } else if missing.len() <= 2 { "warn" } else { "fail" },
        detail: if missing.is_empty() {
            "The README mentions every section of the template.".into()
        } else {
            format!("The README does not appear to cover: {}. Wording varies, so confirm by reading it.", missing.join("; "))
        },
        locations: Vec::new(),
    });
}

/// File names, in lower case, of a script that runs all the others.
pub(crate) const MAIN_SCRIPTS: &[&str] = &[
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
    "makefile",
    "main.m",
    "master.m",
    "run_all.m",
    "main.jl",
    "run.jl",
    "run.sh",
    "run_all.sh",
    "main.sh",
];

/// `known` is the script a caller that followed the calls found to run the
/// others, whatever its name.
fn main_script_check(
    inventory: &Inventory,
    code_count: usize,
    known: Option<&str>,
    checks: &mut Vec<Check>,
) {
    let mut found: Vec<Location> = inventory
        .files
        .iter()
        .filter(|(path, _)| {
            path.matches('/').count() <= 1 && MAIN_SCRIPTS.contains(&file_name(path).as_str())
        })
        .map(|(path, _)| Location {
            path: path.clone(),
            line: None,
            snippet: String::new(),
        })
        .collect();
    if let Some(path) = known.filter(|_| found.is_empty()) {
        found.push(Location {
            path: path.to_owned(),
            line: None,
            snippet: String::new(),
        });
    }
    checks.push(Check {
        id: "main_script",
        label: "One main script runs everything",
        problem: "No main script was found",
        status: if !found.is_empty() { "pass" } else if code_count == 0 { "info" } else { "fail" },
        detail: if !found.is_empty() {
            "A main script was found. Confirm that it runs every program in order.".into()
        } else if code_count == 0 {
            "No code files were found.".into()
        } else {
            "No main script (for example main.do, master.do, main.R, or a Makefile) was found at the top level. Data editors ask for one script, or one per language, that runs the whole package.".into()
        },
        locations: found,
    });
}

/// Whether a Stata line holds a quoted Windows path, as opposed to a string
/// with a backslash in it, such as LaTeX for `esttab`. A string counts when it
/// follows a file command or `using`, or ends in a file extension, unless it
/// holds LaTeX commands.
fn has_backslash_path(code: &str) -> bool {
    static STRING: OnceLock<Regex> = OnceLock::new();
    static FILE_COMMAND: OnceLock<Regex> = OnceLock::new();
    static FILE_NAME: OnceLock<Regex> = OnceLock::new();
    static LATEX: OnceLock<Regex> = OnceLock::new();
    let strings = regex(&STRING, r#""([^"\n]*)""#);
    let file_command = regex(
        &FILE_COMMAND,
        r"(?i)(?:^|\s)(?:use|using|cd|save|saveold|do|run|include|import\s+\w+|(?:global|local)\s+\w+\s*=?)\s*$",
    );
    let file_name = regex(&FILE_NAME, r"\.[A-Za-z][A-Za-z0-9]{0,5}$");
    let latex = regex(
        &LATEX,
        r"\\(?:begin|end|hline|toprule|midrule|bottomrule|cmidrule|multicolumn|multirow|textbf|textit|emph|caption|label|footnotesize|small|tiny|item|cline|addlinespace|centering|sym|input|ref|cite|tabularnewline|hspace|vspace|rule|sc|it|bf)\b|\\\\|\\[%&$#_{}]",
    );
    strings.captures_iter(code).any(|capture| {
        let text = &capture[1];
        let before = capture.get(0).map_or(0, |whole| whole.start());
        text.contains('\\')
            && !latex.is_match(text)
            && (file_command.is_match(&code[..before]) || file_name.is_match(text))
    })
}

fn path_checks(files: &[(String, String)], checks: &mut Vec<Check>) {
    static ABSOLUTE: OnceLock<Regex> = OnceLock::new();
    static BACKSLASH: OnceLock<Regex> = OnceLock::new();
    let absolute = regex(
        &ABSOLUTE,
        r#"(?i)["'`(\s=]((?:[a-z]:[\\/])|(?:/users/)|(?:/home/)|(?:~/)|(?:\\\\[a-z0-9_.-]+\\))"#,
    );
    let found = scan(files, |_| true, absolute);
    checks.push(Check {
        id: "absolute_paths",
        label: "No hard-coded absolute paths",
        problem: "Code uses absolute paths",
        status: if found.is_empty() { "pass" } else { "fail" },
        detail: if found.is_empty() {
            "No absolute paths were found in code.".into()
        } else {
            "Code refers to paths on a specific computer. Set one project root dynamically and make every path relative to it.".into()
        },
        locations: found,
    });
    let backslash = regex(
        &BACKSLASH,
        r#""[^"\n]*[A-Za-z0-9_.)]\\[A-Za-z0-9_.$]+[^"\n]*""#,
    );
    let found = scan_code(
        files,
        |path| matches!(extension(path).as_str(), "do" | "ado"),
        |code| backslash.is_match(code) && has_backslash_path(code),
    );
    checks.push(Check {
        id: "backslash_paths",
        label: "Forward slashes in Stata paths",
        problem: "Stata paths use backslashes",
        status: if found.is_empty() { "pass" } else { "warn" },
        detail: if found.is_empty() {
            "No backslash paths were found in Stata code.".into()
        } else {
            "Stata paths with backslashes fail on macOS and Linux. Use forward slashes, which work on every platform.".into()
        },
        locations: found,
    });
}

fn package_checks(inventory: &Inventory, files: &[(String, String)], checks: &mut Vec<Check>) {
    static STATA_INSTALL: OnceLock<Regex> = OnceLock::new();
    static R_INSTALL: OnceLock<Regex> = OnceLock::new();
    static PIP_INSTALL: OnceLock<Regex> = OnceLock::new();
    let has = |names: &[&str]| {
        inventory
            .files
            .iter()
            .any(|(path, _)| names.contains(&file_name(path).as_str()))
    };
    let languages = |exts: &[&str]| {
        files
            .iter()
            .any(|(path, _)| exts.contains(&extension(path).as_str()))
    };
    let stata = scan(
        files,
        |path| matches!(extension(path).as_str(), "do" | "ado"),
        regex(&STATA_INSTALL, r"(?i)^\s*(ssc|net)\s+install\b"),
    );
    if languages(&["do", "ado"]) {
        let project_ado = inventory
            .files
            .iter()
            .any(|(path, _)| path.starts_with("ado/") || path.contains("/ado/"));
        let installs_by_code = !stata.is_empty();
        checks.push(Check {
            id: "stata_packages",
            label: "Stata packages installed by code into the project",
            problem: "Stata packages are not installed by code",
            status: if project_ado || installs_by_code { "pass" } else { "warn" },
            detail: if project_ado {
                "A project ado folder was found.".into()
            } else if installs_by_code {
                "Packages are installed by code. The AEA Data Editor recommends installing them into a project ado folder so the package does not depend on the replicator's own setup.".into()
            } else {
                "No package installation code or project ado folder was found. List every community package and install it by code.".into()
            },
            locations: stata,
        });
    }
    if languages(&["r", "rmd", "qmd"]) {
        let installs = scan(
            files,
            |path| matches!(extension(path).as_str(), "r" | "rmd" | "qmd"),
            regex(&R_INSTALL, r"install\.packages\s*\("),
        );
        let renv = has(&["renv.lock"]);
        checks.push(Check {
            id: "r_packages",
            label: "R package versions recorded",
            problem: "R package versions are not recorded",
            status: if renv { "pass" } else { "warn" },
            detail: if renv {
                "renv.lock records package versions.".into()
            } else {
                "No renv.lock was found. Record package versions with renv, or explain the alternative in the README.".into()
            },
            locations: installs,
        });
    }
    if languages(&["py", "ipynb"]) {
        let declared = has(&[
            "requirements.txt",
            "environment.yml",
            "environment.yaml",
            "pyproject.toml",
            "uv.lock",
            "pipfile.lock",
            "poetry.lock",
        ]);
        checks.push(Check {
            id: "python_packages",
            label: "Python environment declared",
            problem: "No Python environment file was found",
            status: if declared { "pass" } else { "warn" },
            detail: if declared {
                "A Python environment or requirements file was found.".into()
            } else {
                "No requirements.txt, environment.yml, or lockfile was found. List the top-level packages and their versions.".into()
            },
            locations: scan(files, |path| extension(path) == "py", regex(&PIP_INSTALL, r"pip\s+install")),
        });
    }
}

fn seed_checks(files: &[(String, String)], checks: &mut Vec<Check>) {
    let rules: &[(&[&str], &str, &str)] = &[
        (
            &["do", "ado"],
            // `sample` is a command only at the start of a statement; elsewhere
            // it is a variable, as is the `sample` in `e(sample)`.
            r"(?i)\b(?:runiform|rnormal|rbinomial|rpoisson)\s*\(|^\s*(?:(?:quietly|qui|noisily|noi|capture|cap)\s+|by(?:sort)?\s[^:]*:\s*)*(?:sample|bsample|bootstrap|simulate|permute)\b|\bvce\s*\(\s*bootstrap\b",
            r"(?i)set\s+seed|\bseed\s*\(",
        ),
        (
            &["r", "rmd", "qmd"],
            r"\b(sample|rnorm|runif|rbinom|rpois|boot)\s*\(",
            r"set\.seed\s*\(",
        ),
        (
            &["py", "ipynb"],
            r"\b(np\.random\.|random\.(random|randint|choice|shuffle|sample)|default_rng)",
            r"(\bseed\s*\(|default_rng\s*\(\s*[^)\s]|random_state\s*=)",
        ),
        (&["jl"], r"\b(rand|randn|shuffle)\s*\(", r"\bseed!\s*\("),
    ];
    let mut locations = Vec::new();
    for (exts, uses, seeds) in rules {
        let uses = Regex::new(uses).expect("valid");
        let seeds = Regex::new(seeds).expect("valid");
        let any_seed = files
            .iter()
            .filter(|(path, _)| exts.contains(&extension(path).as_str()))
            .any(|(_, text)| seeds.is_match(text));
        if any_seed {
            continue;
        }
        locations.extend(scan(
            files,
            |path| exts.contains(&extension(path).as_str()),
            &uses,
        ));
    }
    locations.truncate(MAX_LOCATIONS);
    checks.push(Check {
        id: "random_seeds",
        label: "Random numbers use a set seed",
        problem: "Random numbers are drawn without a set seed",
        status: if locations.is_empty() { "pass" } else { "warn" },
        detail: if locations.is_empty() {
            "No random-number use without a seed was found.".into()
        } else {
            "Code draws random numbers but no seed is set in that language's files, so results may differ between runs.".into()
        },
        locations,
    });
}

/// Commands that write tables, figures, or data files.
fn exports() -> &'static Regex {
    static EXPORTS: OnceLock<Regex> = OnceLock::new();
    regex(
        &EXPORTS,
        r"(?i)(outreg2?\b.*using|graph\s+export|putexcel|texsave|outsheet|export\s+(delimited|excel)|ggsave\s*\(|write\.(csv|table)|write_csv|stargazer\s*\(.*out\s*=|modelsummary\s*\(.*output\s*=|etable\s*\(.*file|savefig\s*\(|to_latex\s*\(|to_csv\s*\(|print\s*\(.*-dpng|saveas\s*\()",
    )
}

fn output_checks(files: &[(String, String)], checks: &mut Vec<Check>) {
    use crate::stata::{estimate_export, stata_prefix, stata_statements, stata_without_comments};
    let is_stata = |path: &str| matches!(extension(path).as_str(), "do" | "ado");
    let mut found = scan(files, |path| !is_stata(path), exports());
    static STATA: OnceLock<Regex> = OnceLock::new();
    let other = regex(
        &STATA,
        r"(?i)^(?:outreg2?\b.*using|graph\s+export|putexcel|texsave|outsheet|export\s+(delimited|excel))\b",
    );
    for (path, text) in files.iter().filter(|(path, _)| is_stata(path)) {
        if found.len() >= MAX_LOCATIONS {
            break;
        }
        for (offset, statement) in stata_statements(&stata_without_comments(text)) {
            let start = stata_prefix().find(&statement).map_or(0, |m| m.end());
            let command = &statement[start..];
            if estimate_export().is_match(command) || other.is_match(command) {
                found.push(Location {
                    path: path.clone(),
                    line: Some(
                        1 + text[..offset + start]
                            .bytes()
                            .filter(|&b| b == b'\n')
                            .count(),
                    ),
                    snippet: snippet(command),
                });
                if found.len() >= MAX_LOCATIONS {
                    break;
                }
            }
        }
    }
    checks.push(Check {
        id: "exported_outputs",
        label: "Tables and figures are written to files",
        problem: "No code that writes tables or figures was found",
        status: if found.is_empty() { if files.is_empty() { "info" } else { "warn" } } else { "pass" },
        detail: if found.is_empty() {
            "No commands that write tables or figures to files were found. Every table and figure in the paper should be produced as a named file.".into()
        } else if found.len() == 1 {
            "One export command was found. Map the output file to its table or figure in the README.".into()
        } else {
            format!("{} export commands were found. Map each output file to its table or figure in the README.", found.len())
        },
        locations: found.into_iter().take(10).collect(),
    });
}

fn size_checks(inventory: &Inventory, checks: &mut Vec<Check>) {
    let large: Vec<Location> = inventory
        .files
        .iter()
        .filter(|(_, size)| *size >= LARGE_FILE_BYTES)
        .map(|(path, size)| Location {
            path: path.clone(),
            line: None,
            snippet: format!("{:.1} GB", *size as f64 / 1e9),
        })
        .take(MAX_LOCATIONS)
        .collect();
    checks.push(Check {
        id: "large_files",
        label: "Very large files",
        problem: "Some files are 2 GB or larger",
        status: if large.is_empty() { "pass" } else { "info" },
        detail: if large.is_empty() {
            "No file is 2 GB or larger.".into()
        } else {
            "Some files are 2 GB or larger. Check the repository's size limits and whether the data may be deposited.".into()
        },
        locations: large,
    });
    let license = inventory.files.iter().any(|(path, _)| {
        !path.contains('/')
            && (file_name(path).starts_with("license") || file_name(path).starts_with("licence"))
    });
    checks.push(Check {
        id: "license",
        label: "License file",
        problem: "No license file was found",
        status: if license { "pass" } else { "warn" },
        detail: if license {
            "A license file was found at the top level.".into()
        } else {
            "No LICENSE file was found. State the license for code and, where permitted, for data."
                .into()
        },
        locations: Vec::new(),
    });
}

fn findings(checks: &[Check]) -> Vec<Value> {
    checks
        .iter()
        .filter(|check| matches!(check.status, "fail" | "warn") || check.id == CODE_COVERAGE)
        .map(|check| {
            let evidence: Vec<Value> = check
                .locations
                .iter()
                .take(10)
                .map(|location| {
                    let mut item = json!({
                        "evidence_type": "source",
                        "verification_status": "unverified",
                        "source_path": location.path,
                        "description": location.path,
                    });
                    if let Some(line) = location.line {
                        item["line_start"] = json!(line);
                        item["quote"] = json!(location.snippet);
                    }
                    item
                })
                .collect();
            json!({
                "id": format!("replication-{}", check.id.replace('_', "-")),
                "title": check.problem,
                "category": "Replication package",
                "severity": match check.status {
                    "fail" => "high",
                    "warn" => "medium",
                    _ => "info",
                },
                "confidence": "medium",
                "verification_status": "unverified",
                "problem": check.detail,
                "consequence": if check.id == CODE_COVERAGE {
                    "Problems in code that was not read do not appear in this report."
                } else {
                    "A data editor or replicator may be unable to run the package or match its outputs to the paper."
                },
                "recommended_action": check.detail,
                "body": check.detail,
                "evidence": evidence,
            })
        })
        .collect()
}

pub fn run(root: &Path, options: &Value) -> Result<Value, String> {
    if !root.is_dir() {
        return Err("The replication package check needs a folder as its input".to_string());
    }
    let max_files = options
        .get("max_files")
        .and_then(Value::as_u64)
        .map(|count| count as usize)
        .unwrap_or(DEFAULT_MAX_FILES);
    let inventory = inventory(root, max_files);
    let (code, unread) = code_files(&inventory);
    let mut checks = Vec::new();
    readme_checks(&inventory, &mut checks);
    let main_script = options.get("main_script").and_then(Value::as_str);
    main_script_check(
        &inventory,
        code.len() + unread.len(),
        main_script,
        &mut checks,
    );
    path_checks(&code, &mut checks);
    package_checks(&inventory, &code, &mut checks);
    seed_checks(&code, &mut checks);
    referenced_file_checks(&inventory, &code, &mut checks);
    output_checks(&code, &mut checks);
    size_checks(&inventory, &mut checks);
    code_coverage_check(&unread, inventory.truncated, &mut checks);
    let mut summary = std::collections::BTreeMap::<&str, usize>::new();
    for check in &checks {
        *summary.entry(check.status).or_default() += 1;
    }
    Ok(json!({
        "analyzer": ID,
        "version": 1,
        "files": inventory.files.len(),
        "code_files": code.len(),
        "unread_code_files": unread.len(),
        "inventory_truncated": inventory.truncated,
        "summary": summary,
        "meaning": "Static checks of files only; nothing was run. Passing them does not show that the package reproduces the paper.",
        "standards": ["AEA Data Editor: preparing a replication package (2025-12-04)", "Social Science Data Editors template README v1.1"],
        "checks": checks,
        "findings": findings(&checks),
    }))
}

#[cfg(test)]
mod tests;
