//! What each script writes, reads and runs, from the paths in its text.

use super::expr::{self, Vars, WILD};
use super::paths;
use super::tex::{clip, regex};
use super::{Coverage, Folder, Marker, Skipped, MAX_CODE_FILES, MAX_SOURCE_BYTES};
use regex::Regex;
use std::collections::HashMap;
use std::sync::OnceLock;

/// How much of a script's path is known.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Shape {
    /// Every part is literal.
    Path(String),
    /// The folder is set at run time; the end of the path is literal.
    Tail(String),
    /// The file name itself has a run-time part, written as `*`.
    Pattern(String),
}

#[derive(Debug, Clone)]
pub(super) struct Target {
    pub line: usize,
    pub statement: String,
    pub shape: Shape,
}

pub(super) struct ScriptScan {
    pub path: String,
    pub language: &'static str,
    pub writes: Vec<Target>,
    pub reads: Vec<Target>,
    pub calls: Vec<Target>,
}

#[derive(Default)]
pub(super) struct Scan {
    pub scripts: Vec<ScriptScan>,
    pub markers: Vec<Marker>,
}

pub(super) fn language(path: &str) -> Option<&'static str> {
    Some(match paths::extension(path).as_str() {
        "do" | "ado" => "stata",
        "r" | "rmd" | "qmd" => "r",
        "py" => "python",
        "jl" => "julia",
        "m" => "matlab",
        _ => return None,
    })
}

/// Folders that hold other people's code.
fn vendored(path: &str) -> bool {
    path.split('/').any(|part| {
        matches!(
            part.to_ascii_lowercase().as_str(),
            "renv" | "packrat" | "site-packages" | ".ipynb_checkpoints" | "venv" | ".rproj.user"
        )
    }) || path.to_ascii_lowercase().contains("ado/plus/")
}

/// A template as a shape, or `None` when it names no file.
fn shape(template: &str) -> Option<Shape> {
    let template = template.replace('\\', "/");
    if !expr::names_a_file(&template) {
        return None;
    }
    let (folder, name) = template.rsplit_once('/').unwrap_or(("", &template));
    if name.contains(WILD) {
        // Runs of wildcards are one wildcard.
        let mut pattern = String::new();
        for c in name.chars() {
            match c {
                WILD if pattern.ends_with('*') => {}
                WILD => pattern.push('*'),
                c => pattern.push(c),
            }
        }
        return Some(Shape::Pattern(pattern));
    }
    if !folder.contains(WILD) {
        // A drive or a root says nothing about where the file is here.
        return Some(match paths::normalize(template.trim_start_matches("./")) {
            Some(_) => Shape::Path(template.clone()),
            None if template.starts_with("..") => Shape::Path(template.clone()),
            // Its last folders may still be this project's.
            None => Shape::Tail(
                template
                    .split_once(':')
                    .map_or(template.as_str(), |(_, rest)| rest)
                    .trim_start_matches(['/', '~'])
                    .to_owned(),
            ),
        });
    }
    // Keep the whole folders after the last run-time part.
    let after = folder.rsplit(WILD).next().unwrap_or("");
    let literal = after.split_once('/').map_or("", |(_, rest)| rest);
    Some(Shape::Tail(if literal.is_empty() {
        name.to_owned()
    } else {
        format!("{literal}/{name}")
    }))
}

fn target(text: &str, at: usize, statement: &str, template: &str) -> Option<Target> {
    Some(Target {
        line: 1 + text[..at.min(text.len())].matches('\n').count(),
        statement: clip(
            &statement.split_whitespace().collect::<Vec<_>>().join(" "),
            160,
        ),
        shape: shape(template)?,
    })
}

// ----- R, Python, Julia, MATLAB -----

const WRITERS: &[&str] = &[
    "ggsave",
    "pdf",
    "png",
    "jpeg",
    "tiff",
    "svg",
    "cairo_pdf",
    "bmp",
    "write.csv",
    "write.csv2",
    "write_csv",
    "write.table",
    "write_tsv",
    "write_delim",
    "fwrite",
    "saveRDS",
    "write_rds",
    "write_dta",
    "write.dta",
    "save",
    "save.image",
    "writeLines",
    "write_lines",
    "save_kable",
    "write_parquet",
    "write_feather",
    "write_fst",
    "sink",
    "save_tt",
    "gtsave",
    "write.xlsx",
    "write_xlsx",
    "saveWorkbook",
    "savefig",
    "to_latex",
    "to_csv",
    "to_stata",
    "to_parquet",
    "to_excel",
    "to_pickle",
    "to_feather",
    "to_json",
    "to_html",
    "to_markdown",
    "write_image",
    "write_html",
    "savetxt",
    "saveas",
    "exportgraphics",
    "writetable",
    "writematrix",
    "write",
    "tikz",
    "as_latex",
    "save_as_docx",
    "save_as_image",
];
/// Calls that write only when given a file by name, and print otherwise.
const WRITERS_BY_NAME: &[&str] = &[
    "stargazer",
    "modelsummary",
    "msummary",
    "etable",
    "texreg",
    "htmlreg",
    "cat",
    "print",
    "kable",
    "xtable",
    "datasummary",
    "datasummary_skim",
    "datasummary_balance",
    "esttab",
    "screenreg",
    "summary_col",
];
const READERS: &[&str] = &[
    "read.csv",
    "read.csv2",
    "read_csv",
    "read_csv2",
    "read_tsv",
    "read_delim",
    "read.table",
    "read.delim",
    "read.dta",
    "read_dta",
    "read_stata",
    "read.dta13",
    "read_excel",
    "read_xlsx",
    "read.xlsx",
    "readRDS",
    "read_rds",
    "fread",
    "load",
    "read_parquet",
    "read_feather",
    "read_fst",
    "readLines",
    "read_lines",
    "st_read",
    "read_sf",
    "vroom",
    "import",
    "read_pickle",
    "read_json",
    "read_table",
    "read_fwf",
    "read_sas",
    "read_spss",
    "loadtxt",
    "genfromtxt",
    "read_file",
    "readtable",
    "readmatrix",
    "importdata",
    "csvread",
    "xlsread",
    "readdlm",
    "open_dataset",
    "read",
    "File",
];
const RUNNERS: &[&str] = &["source", "include", "run", "run_path", "sys.source"];

fn call() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"([A-Za-z_][A-Za-z0-9_.:]*)\s*\(")
}

fn assignment() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"(?m)^[ \t]*([A-Za-z_][A-Za-z0-9_.]*)[ \t]*(?:<-|=)[ \t]*([^=\n][^\n]*?)[ \t;]*$",
    )
}

/// Whether a call's full name is `name` or ends with it after `.` or `::`.
fn called(full: &str, names: &[&str]) -> bool {
    names.iter().any(|name| {
        full == *name
            || full
                .strip_suffix(name)
                .is_some_and(|before| before.ends_with('.') || before.ends_with("::"))
    })
}

/// Path variables a file assigns. A name given two different values is left
/// out: which one applies depends on the run.
fn assignments(text: &str, shared: &Vars) -> Vars {
    let mut vars = Vars::new();
    let mut varied: Vec<String> = Vec::new();
    for found in assignment().captures_iter(text) {
        let name = &found[1];
        let mut known = shared.clone();
        known.extend(vars.clone());
        let Some(value) = expr::template(&found[2], &known) else {
            continue;
        };
        if value.chars().all(|c| c == WILD) || value.len() > 300 {
            continue;
        }
        match vars.get(name) {
            Some(earlier) if *earlier != value => varied.push(name.to_owned()),
            _ => {
                vars.insert(name.to_owned(), value);
            }
        }
    }
    for name in varied {
        vars.remove(&name);
    }
    vars
}

fn scan_calls(text: &str, vars: &Vars, scan: &mut ScriptScan) {
    for found in call().captures_iter(text) {
        let name = found.get(1).expect("group").as_str();
        let open = found.get(0).expect("match").end() - 1;
        let by_name = called(name, WRITERS_BY_NAME);
        let writer = by_name || called(name, WRITERS);
        let reader = called(name, READERS);
        let runner = called(name, RUNNERS);
        let opener = name == "open" || name.ends_with(".open");
        if !(writer || reader || runner || opener) {
            continue;
        }
        let Some((arguments, end)) = expr::arguments(text, open) else {
            continue;
        };
        let Some(path) = expr::path_argument(&arguments, vars, by_name) else {
            continue;
        };
        let start = found.get(0).expect("match").start();
        let Some(target) = target(text, start, &text[start..end], &path) else {
            continue;
        };
        if opener {
            // `open(path, "w")`: the mode says which way the file goes.
            let mode = arguments.get(1).map(|mode| {
                mode.trim()
                    .trim_start_matches("mode")
                    .trim_start_matches([' ', '='])
            });
            let writes =
                mode.is_some_and(|mode| mode.trim_matches(['"', '\'']).contains(['w', 'a', 'x']));
            if writes {
                scan.writes.push(target);
            } else {
                scan.reads.push(target);
            }
        } else if runner {
            scan.calls.push(target);
        } else if writer {
            scan.writes.push(target);
        } else {
            scan.reads.push(target);
        }
    }
}

// ----- Stata -----

/// Marks a `///` continuation in blanked Stata text.
const CONTINUES: char = '\u{2}';

/// Stata text with comments blanked, keeping offsets. A `///` continuation
/// becomes `CONTINUES` so that statements can be joined.
fn stata_without_comments(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    let mut block = 0usize;
    let mut quoted = false;
    let mut line_start = true;
    while at < bytes.len() {
        let byte = bytes[at];
        if byte == b'\n' {
            quoted = false;
            line_start = true;
            out.push(byte);
            at += 1;
            continue;
        }
        if block > 0 {
            if bytes[at..].starts_with(b"*/") {
                block -= 1;
                out.extend_from_slice(b"  ");
                at += 2;
            } else if bytes[at..].starts_with(b"/*") {
                block += 1;
                out.extend_from_slice(b"  ");
                at += 2;
            } else {
                out.push(b' ');
                at += 1;
            }
            continue;
        }
        if quoted {
            quoted = byte != b'"';
            out.push(byte);
            at += 1;
            continue;
        }
        let rest_of_line = |from: usize| {
            bytes[from..]
                .iter()
                .position(|&b| b == b'\n')
                .map_or(bytes.len(), |i| from + i)
        };
        let after_space = at == 0 || bytes[at - 1].is_ascii_whitespace();
        if bytes[at..].starts_with(b"/*") {
            block = 1;
            out.extend_from_slice(b"  ");
            at += 2;
        } else if bytes[at..].starts_with(b"///") && after_space {
            let end = rest_of_line(at);
            out.push(CONTINUES as u8);
            out.resize(out.len() + (end - at - 1), b' ');
            at = end;
        } else if (bytes[at..].starts_with(b"//") && after_space) || (byte == b'*' && line_start) {
            let end = rest_of_line(at);
            out.resize(out.len() + (end - at), b' ');
            at = end;
        } else {
            if byte == b'"' {
                quoted = true;
            }
            if !byte.is_ascii_whitespace() {
                line_start = false;
            }
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// Each statement with the offset it starts at. Continuations are joined,
/// and under `#delimit ;` a statement runs to its semicolon.
fn stata_statements(text: &str) -> Vec<(usize, String)> {
    let mut statements = Vec::new();
    let mut pending: Option<(usize, String)> = None;
    let mut semicolons = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        let trimmed = line.trim();
        if let Some(mode) = trimmed.strip_prefix("#delimit") {
            semicolons = mode.trim().starts_with(';');
            continue;
        }
        let continues = line.contains(CONTINUES);
        let piece = line.replace(CONTINUES, " ");
        let (at, mut joined) = pending.take().unwrap_or((start, String::new()));
        joined.push_str(&piece);
        if continues {
            pending = Some((at, joined));
        } else if semicolons {
            let mut parts: Vec<&str> = joined.split(';').collect();
            let last = parts.pop().unwrap_or("");
            for part in parts {
                statements.push((at, part.to_owned()));
            }
            if !last.trim().is_empty() {
                pending = Some((at, last.to_owned()));
            }
        } else {
            statements.push((at, joined));
        }
    }
    statements.extend(pending);
    statements
}

/// A file name in a Stata command: quoted, compound-quoted, or bare.
const TOKEN: &str = r#"(`"[^"\n]*"'|"[^"\n]*"|[^\s,"()]+)"#;

fn stata_prefix() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(
        &PATTERN,
        r"^\s*(?:(?:quietly|qui|noisily|noi|capture|cap|eststo\s*\w*\s*:|xi\s*:|bysort[^:]*:|by[^:]*:)\s*)*",
    )
}

struct StataForms {
    write_using: Regex,
    write_direct: Regex,
    write_option: Regex,
    read_direct: Regex,
    read_using: Regex,
    run: Regex,
    macro_set: Regex,
}

fn stata_forms() -> &'static StataForms {
    static FORMS: OnceLock<StataForms> = OnceLock::new();
    FORMS.get_or_init(|| {
        let make = |pattern: String| Regex::new(&pattern).expect("map pattern");
        StataForms {
            write_using: make(format!(
                r"^(?:esttab|estout|outreg2?|texsave|tabout|outsheet|outfile|log|cmdlog|postfile|regsave|frmttable|listtex|dataout|xml_tab|outtable|texdoc\s+init|asdoc|putexcel\s+set|collect\s+export|etable)\b.*?\busing\s+{TOKEN}"
            )),
            write_direct: make(format!(
                r"^(?:save|saveold|sa|graph\s+export|gr\s+export|graph\s+save|gr\s+save|export\s+delimited|export\s+excel|export\s+sasxport\w*|estimates\s+save|est\s+save|collect\s+export|putexcel\s+set|putdocx\s+save|putpdf\s+save|texdoc\s+init|log\s+using|translate\s+\S+)\s+(?:using\s+)?{TOKEN}"
            )),
            write_option: make(format!(
                r"\b(?:saving|savegraph|export|saveold|texfile|outfile)\(\s*{TOKEN}"
            )),
            read_direct: make(format!(
                r"^(?:use|u|import\s+delimited|import\s+excel|import\s+sas\w*|import\s+spss|insheet|infile|infix|estimates\s+use|est\s+use|sysuse)\b(?:.*?\busing)?\s+{TOKEN}"
            )),
            read_using: make(format!(
                r"^(?:merge|append|joinby|cross|fmerge|cfout|frlink)\b.*?\busing\s+{TOKEN}"
            )),
            run: make(format!(r"^(?:do|run|include)\s+{TOKEN}")),
            macro_set: make(
                r#"^\s*(global|local|gl|loc)\s+([A-Za-z_][A-Za-z0-9_]*)\s*=?\s*(.*?)\s*$"#.into(),
            ),
        }
    })
}

/// A Stata token as a template: quotes removed, known macros written out and
/// unknown ones made wildcards.
fn stata_template(token: &str, vars: &Vars) -> String {
    let token = token
        .trim()
        .trim_start_matches("`\"")
        .trim_end_matches("\"'")
        .trim_matches('"');
    let bytes = token.as_bytes();
    let mut out = String::with_capacity(token.len());
    let mut at = 0;
    let name_end = |from: usize| {
        let mut end = from;
        while bytes
            .get(end)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
            end += 1;
        }
        end
    };
    let put = |out: &mut String, name: &str| match vars.get(name) {
        Some(value) => out.push_str(value),
        None => out.push(WILD),
    };
    while at < bytes.len() {
        match bytes[at] {
            b'$' if bytes.get(at + 1) == Some(&b'{') => {
                let end = token[at..].find('}').map_or(token.len(), |i| at + i);
                put(&mut out, token[at + 2..end].trim());
                at = (end + 1).min(token.len());
            }
            b'$' => {
                let end = name_end(at + 1);
                if end == at + 1 {
                    out.push('$');
                } else {
                    put(&mut out, &token[at + 1..end]);
                }
                at = end.max(at + 1);
            }
            b'`' => {
                let end = token[at..].find('\'').map_or(token.len(), |i| at + i);
                // A local's name is looked up apart from globals of that name.
                put(&mut out, &format!("`{}", token[at + 1..end].trim()));
                at = (end + 1).min(token.len());
            }
            _ => {
                let next = token[at..].find(['$', '`']).map_or(token.len(), |i| at + i);
                out.push_str(&token[at..next]);
                at = next;
            }
        }
    }
    out.replace('\\', "/")
}

/// Globals a Stata file sets, and its locals under a leading backtick.
fn stata_macros(statements: &[(usize, String)], shared: &Vars) -> Vars {
    let forms = stata_forms();
    let mut vars = Vars::new();
    let mut varied: Vec<String> = Vec::new();
    for (_, statement) in statements {
        let Some(found) = forms.macro_set.captures(statement) else {
            continue;
        };
        let value = found[3].trim();
        // A macro holding an expression or a list is not a path.
        if value.is_empty() || value.contains('(') || value.len() > 300 {
            continue;
        }
        let quoted = value.starts_with('"') || value.starts_with("`\"");
        if !quoted && value.contains(char::is_whitespace) {
            continue;
        }
        let local = found[1].starts_with('l');
        let name = if local {
            format!("`{}", &found[2])
        } else {
            found[2].to_owned()
        };
        let mut known = shared.clone();
        known.extend(vars.clone());
        let value = stata_template(value, &known);
        if value.chars().all(|c| c == WILD) {
            continue;
        }
        match vars.get(&name) {
            Some(earlier) if *earlier != value => varied.push(name),
            _ => {
                vars.insert(name, value);
            }
        }
    }
    for name in varied {
        vars.remove(&name);
    }
    vars
}

/// The extension Stata adds when a command's file name has none.
fn stata_default(command: &str, template: String) -> String {
    let name = template.rsplit('/').next().unwrap_or(&template);
    if name.contains('.') {
        return template;
    }
    let command = command.trim_start();
    let extension = if command.starts_with("graph save") || command.starts_with("gr save") {
        "gph"
    } else if command.starts_with("log") || command.starts_with("cmdlog") {
        "smcl"
    } else if command.starts_with("est") {
        "ster"
    } else if ["do", "run", "include"].iter().any(|run| {
        command
            .strip_prefix(run)
            .is_some_and(|rest| rest.starts_with(char::is_whitespace))
    }) {
        "do"
    } else if [
        "save", "sa ", "use", "u ", "merge", "append", "joinby", "cross", "postfile", "saveold",
    ]
    .iter()
    .any(|data| command.starts_with(data))
    {
        "dta"
    } else {
        return template;
    };
    format!("{template}.{extension}")
}

fn scan_stata(text: &str, statements: &[(usize, String)], vars: &Vars, scan: &mut ScriptScan) {
    let forms = stata_forms();
    for (at, statement) in statements {
        let prefix = stata_prefix()
            .find(statement)
            .map_or(0, |found| found.end());
        let command = &statement[prefix..];
        if command.trim().is_empty() || forms.macro_set.is_match(command) {
            continue;
        }
        let make = |token: &str| {
            let template = stata_default(command, stata_template(token, vars));
            target(text, *at + prefix, statement, &template)
        };
        if let Some(found) = forms.run.captures(command) {
            scan.calls.extend(make(&found[1]));
            continue;
        }
        let mut wrote = false;
        for form in [&forms.write_direct, &forms.write_using] {
            if let Some(found) = form.captures(command) {
                scan.writes.extend(make(&found[1]));
                wrote = true;
                break;
            }
        }
        for found in forms.write_option.captures_iter(command) {
            scan.writes.extend(make(&found[1]));
        }
        if wrote {
            continue;
        }
        for form in [&forms.read_direct, &forms.read_using] {
            if let Some(found) = form.captures(command) {
                scan.reads.extend(make(&found[1]));
                break;
            }
        }
    }
}

// ----- every language -----

fn marker_pattern() -> &'static Regex {
    static PATTERN: OnceLock<Regex> = OnceLock::new();
    regex(&PATTERN, r"\b(TODO|FIXME|XXX)\b:?[ \t]*(.*)")
}

/// `TODO` and similar in comments: text that differs between the raw file
/// and the one with comments blanked.
fn markers(path: &str, raw: &str, blanked: &str, found: &mut Vec<Marker>) {
    for (number, (raw_line, code_line)) in raw.lines().zip(blanked.lines()).enumerate() {
        if found.len() >= 500 {
            return;
        }
        let Some(mark) = marker_pattern().captures(raw_line) else {
            continue;
        };
        let at = mark.get(1).expect("group").start();
        // Still there after blanking: it is code or a string, not a comment.
        if code_line.get(at..at + mark[1].len()) == Some(&mark[1]) {
            continue;
        }
        found.push(Marker {
            kind: mark[1].to_owned(),
            text: clip(mark[2].trim().trim_end_matches("*/").trim(), 160),
            path: path.to_owned(),
            line: number + 1,
            section: None,
        });
    }
}

struct Source {
    path: String,
    language: &'static str,
    raw: String,
    code: String,
    statements: Vec<(usize, String)>,
}

/// Read every script. Path variables are gathered first, so that a path set
/// in one file, such as a `globals.do`, is known in the others.
pub(super) fn scan(folder: &Folder<'_>, coverage: &mut Coverage) -> Scan {
    let mut sources = Vec::new();
    let mut bytes = 0u64;
    for file in folder.files {
        let Some(language) = language(&file.path) else {
            continue;
        };
        if vendored(&file.path) {
            continue;
        }
        if file.size > MAX_SOURCE_BYTES {
            if coverage.skipped.len() < 50 {
                coverage.skipped.push(Skipped {
                    path: file.path.clone(),
                    reason: "Larger than 2 MB".into(),
                });
            }
            continue;
        }
        if sources.len() >= MAX_CODE_FILES || bytes > 64 * 1024 * 1024 {
            coverage.complete = false;
            break;
        }
        let Some(raw) = (folder.read)(&file.path) else {
            continue;
        };
        bytes += raw.len() as u64;
        let code = match language {
            "stata" => stata_without_comments(&raw),
            "matlab" => expr::without_comments(&raw, b'%'),
            _ => expr::without_comments(&raw, b'#'),
        };
        let statements = if language == "stata" {
            stata_statements(&code)
        } else {
            Vec::new()
        };
        sources.push(Source {
            path: file.path.clone(),
            language,
            raw,
            code,
            statements,
        });
    }
    coverage.code_files = sources.len();

    // Variables every file of a language can see: those given one value
    // across the project.
    let mut shared: HashMap<&'static str, Vars> = HashMap::new();
    let mut varied: HashMap<&'static str, Vec<String>> = HashMap::new();
    let empty = Vars::new();
    for source in &sources {
        let own = if source.language == "stata" {
            stata_macros(&source.statements, &empty)
        } else {
            assignments(&source.code, &empty)
        };
        let known = shared.entry(source.language).or_default();
        for (name, value) in own {
            // Stata locals end with their file.
            if name.starts_with('`') {
                continue;
            }
            match known.get(&name) {
                Some(earlier) if *earlier != value => {
                    varied.entry(source.language).or_default().push(name);
                }
                _ => {
                    known.insert(name, value);
                }
            }
        }
    }
    for (language, names) in varied {
        if let Some(known) = shared.get_mut(language) {
            for name in names {
                known.remove(&name);
            }
        }
    }

    let mut scan = Scan::default();
    for source in &sources {
        let known = shared.get(source.language).unwrap_or(&empty);
        let mut script = ScriptScan {
            path: source.path.clone(),
            language: source.language,
            writes: Vec::new(),
            reads: Vec::new(),
            calls: Vec::new(),
        };
        if source.language == "stata" {
            // A second pass lets a path build on a shared one.
            let mut vars = known.clone();
            vars.extend(stata_macros(&source.statements, known));
            scan_stata(&source.code, &source.statements, &vars, &mut script);
        } else {
            let mut vars = known.clone();
            vars.extend(assignments(&source.code, known));
            scan_calls(&source.code, &vars, &mut script);
        }
        markers(&source.path, &source.raw, &source.code, &mut scan.markers);
        scan.scripts.push(script);
    }
    scan
}
