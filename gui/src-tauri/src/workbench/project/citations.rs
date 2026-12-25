//! A derived index; bibliography files remain authoritative and unchanged.
use super::{
    err, files, hash, root, scope, session_task_root, studio, Store, WorkbenchError,
    WorkbenchResult,
};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CitationRequest {
    pub bibliographies: Vec<String>,
    pub source_path: Option<String>,
    pub source_text: Option<String>,
    pub checkpoint_id: Option<String>,
}

fn whitespace(bytes: &[u8], at: &mut usize) {
    while bytes.get(*at).is_some_and(u8::is_ascii_whitespace) {
        *at += 1;
    }
}

/// Read one balanced argument, honoring escaped delimiters and braces inside
/// optional arguments. Byte positions stay on UTF-8 boundaries at delimiters.
fn argument<'a>(text: &'a str, at: &mut usize, open: u8, close: u8) -> Option<&'a str> {
    let bytes = text.as_bytes();
    if bytes.get(*at) != Some(&open) {
        return None;
    }
    *at += 1;
    let start = *at;
    let mut depth = 1usize;
    let mut braces = 0usize;
    while let Some(&byte) = bytes.get(*at) {
        *at += 1;
        if byte == b'\\' {
            *at = (*at + 1).min(bytes.len());
            continue;
        }
        if open != b'{' {
            if byte == b'{' {
                braces += 1;
            }
            if byte == b'}' {
                braces = braces.saturating_sub(1);
            }
        }
        if braces == 0 {
            if byte == open {
                depth += 1;
            }
            if byte == close {
                depth -= 1;
            }
            if depth == 0 {
                return Some(&text[start..*at - 1]);
            }
        }
    }
    None
}

/// What the check can read of a source, by its file name.
#[derive(Clone, Copy, PartialEq)]
enum SourceKind {
    Tex,
    /// Pandoc's Markdown, with Quarto and R Markdown. Raw LaTeX in it counts.
    Markdown,
    Unread,
}

impl SourceKind {
    /// Text without a file name is taken for LaTeX.
    fn of(path: Option<&str>) -> Self {
        let extension = path
            .and_then(|path| path.rsplit('/').next())
            .map(|name| name.rsplit_once('.').map_or("", |(_, extension)| extension));
        match extension.map(str::to_ascii_lowercase).as_deref() {
            None | Some("tex" | "ltx" | "latex" | "sty" | "cls" | "rnw") => Self::Tex,
            Some("md" | "qmd" | "rmd" | "markdown") => Self::Markdown,
            Some(_) => Self::Unread,
        }
    }
}

/// Quarto's cross-references are written like citations.
const CROSS_REFERENCES: &[&str] = &[
    "fig", "tbl", "sec", "eq", "lst", "thm", "lem", "cor", "prp", "cnj", "def", "exm", "exr",
    "sol", "rem", "alg", "nte", "tip", "wrn", "imp", "cau",
];

/// The keys Pandoc reads in Markdown: `@key`, `-@key`, `[@a; @b]` and
/// `@{key}`. Code, comments, the header and cross-references hold none.
fn markdown_keys(text: &str) -> BTreeSet<String> {
    static HIDDEN: OnceLock<Regex> = OnceLock::new();
    static CITED: OnceLock<Regex> = OnceLock::new();
    let hidden = HIDDEN.get_or_init(|| {
        Regex::new(
            r"(?s)\A---\r?\n.*?\n(?:---|\.\.\.)[ \t]*(?:\n|\z)|<!--.*?(?:-->|\z)|`+[^`\n]*`+",
        )
        .expect("hidden Markdown")
    });
    let cited = CITED.get_or_init(|| {
        // Before `@`, a letter makes an address, `/` a link, and `\` a plain
        // sign. Punctuation inside a key is part of it, after it is not.
        Regex::new(r"(?:^|[^\w@\\/.])@(?:\{([^{}\s]+)\}|(\w+(?:[:.#$%&+?<>~/-]+\w+)*))")
            .expect("Markdown citation")
    });
    let mut visible = String::with_capacity(text.len());
    let mut fence: Option<(char, usize)> = None;
    for line in text.split_inclusive('\n') {
        let start = line.trim_start();
        let marker = start.chars().next().filter(|c| matches!(c, '`' | '~'));
        let length = marker.map_or(0, |marker| {
            start.chars().take_while(|c| *c == marker).count()
        });
        match fence {
            Some((open, least)) => {
                if marker == Some(open) && length >= least {
                    fence = None;
                }
            }
            None if length >= 3 && !(start[length..].contains('`') && marker == Some('`')) => {
                fence = marker.map(|marker| (marker, length));
            }
            None => visible.push_str(line),
        }
    }
    let visible = hidden.replace_all(&visible, " ");
    cited
        .captures_iter(&visible)
        .filter_map(|found| found.get(1).or(found.get(2)))
        .map(|key| key.as_str())
        .filter(|key| {
            !key.split_once('-').is_some_and(|(kind, _)| {
                CROSS_REFERENCES
                    .iter()
                    .any(|known| known.eq_ignore_ascii_case(kind))
            })
        })
        .map(str::to_owned)
        .collect()
}

fn scan_citations(text: &str) -> (Vec<String>, Vec<String>) {
    let visible = super::map::tex::without_inactive(studio::citation_source(text));
    let bytes = visible.as_bytes();
    let mut at = 0usize;
    let mut keys = BTreeSet::new();
    let mut warnings = BTreeSet::new();
    while at < bytes.len() {
        if bytes[at] != b'\\' {
            at += 1;
            continue;
        }
        at += 1;
        let start = at;
        while bytes.get(at).is_some_and(u8::is_ascii_alphabetic) {
            at += 1;
        }
        let command = visible[start..at].to_ascii_lowercase();
        if !command.contains("cite") {
            continue;
        }
        let multi = matches!(
            command.as_str(),
            "cites"
                | "parencites"
                | "textcites"
                | "autocites"
                | "footcites"
                | "footcitetexts"
                | "smartcites"
                | "supercites"
        );
        let supported = multi
            || matches!(
                command.as_str(),
                "cite"
                    | "citep"
                    | "citet"
                    | "citealp"
                    | "citealt"
                    | "citeauthor"
                    | "citeyear"
                    | "citeyearpar"
                    | "citetitle"
                    | "citeurl"
                    | "citedate"
                    | "citefield"
                    | "fullcite"
                    | "footfullcite"
                    | "footcite"
                    | "footcitetext"
                    | "textcite"
                    | "autocite"
                    | "parencite"
                    | "smartcite"
                    | "supercite"
                    | "nocite"
                    | "notecite"
                    | "pnotecite"
                    | "fnotecite"
            );
        if !supported {
            warnings.insert(format!(
                "Citation command \\{command} has incomplete parser coverage; review it manually."
            ));
        }
        if bytes.get(at) == Some(&b'*') {
            at += 1;
        }
        whitespace(bytes, &mut at);
        if multi {
            while bytes.get(at) == Some(&b'(') {
                if argument(&visible, &mut at, b'(', b')').is_none() {
                    break;
                }
                whitespace(bytes, &mut at);
            }
        }
        let mut groups = 0usize;
        loop {
            while bytes.get(at) == Some(&b'[') {
                if argument(&visible, &mut at, b'[', b']').is_none() {
                    break;
                }
                whitespace(bytes, &mut at);
            }
            let Some(group) = argument(&visible, &mut at, b'{', b'}') else {
                warnings.insert(format!("Citation command \\{command} could not be read completely; review its arguments."));
                break;
            };
            groups += 1;
            for key in group.split(',').map(str::trim).filter(|key| *key != "*") {
                if key.is_empty() || key.contains(['\\', '{', '}']) {
                    warnings.insert(format!("Citation command \\{command} contains an empty or generated key; review it manually."));
                } else {
                    keys.insert(key.to_owned());
                }
            }
            whitespace(bytes, &mut at);
            if !multi || !matches!(bytes.get(at), Some(b'[' | b'{')) {
                break;
            }
        }
        if groups == 0 {
            warnings.insert(format!("No literal keys were read from \\{command}."));
        }
    }
    (keys.into_iter().collect(), warnings.into_iter().collect())
}

/// The year in a BibLaTeX `date` such as `2019-03` or `2019/2020`.
fn year_of(date: &str) -> String {
    date.trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect()
}

/// The year of a CSL date, which exporters write as a number or as text.
fn csl_year(issued: &Value) -> Option<String> {
    let year = &issued["date-parts"][0][0];
    year.as_i64()
        .map(|year| year.to_string())
        .or_else(|| year.as_str().map(str::to_owned))
        .or_else(|| issued["raw"].as_str().map(year_of))
        .filter(|year| !year.is_empty())
}

pub fn inspect(store: &Store, ws: &str, request: CitationRequest) -> WorkbenchResult<Value> {
    scope(store, ws)?;
    if request.bibliographies.len() > 32 {
        return Err(WorkbenchError::invalid(
            "Choose at most 32 bibliography files",
        ));
    }
    let directory = match request.checkpoint_id.as_deref() {
        Some(id) => session_task_root(store, ws, id)?,
        None => root(store, ws)?,
    };
    let safe = files::SafeRoot::open(&directory)?;
    let mut entries = Vec::new();
    let mut versions = BTreeMap::new();
    let mut warnings = Vec::new();
    let mut total = 0;
    for path in request.bibliographies.iter().collect::<BTreeSet<_>>() {
        let bytes = safe.read(path)?;
        total += bytes.len();
        if total > 4 * 1024 * 1024 {
            return Err(WorkbenchError::invalid("Bibliography index exceeds 4 MiB"));
        }
        let text = std::str::from_utf8(&bytes).map_err(err)?;
        versions.insert(path.clone(), hash(&bytes));
        if path.to_ascii_lowercase().ends_with(".bib") {
            let read = studio::read_bibtex(text)
                .map_err(|error| WorkbenchError::invalid(format!("{path}: {}", error.message)))?;
            warnings.extend(
                read.skipped
                    .into_iter()
                    .map(|problem| format!("{path}: {problem}")),
            );
            let (mut line, mut at) = (1, 0);
            for entry in read.entries {
                line += text[at..entry.start].matches('\n').count();
                at = entry.start;
                let year = entry
                    .fields
                    .get("year")
                    .cloned()
                    .or_else(|| entry.fields.get("date").map(|date| year_of(date)));
                entries.push(json!({"key":entry.key,"title":entry.fields.get("title"),"author":entry.fields.get("author"),"year":year,"doi":entry.fields.get("doi"),"url":entry.fields.get("url"),"path":path,"line":line,"warnings":entry.warnings}));
            }
        } else if path.ends_with(".json") {
            let items: Vec<Value> = serde_json::from_str(text).map_err(err)?;
            for item in items {
                let key = item["id"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| item["id"].as_i64().map(|id| id.to_string()))
                    .ok_or_else(|| WorkbenchError::invalid("CSL items require an id"))?;
                let author = item["author"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|a| a["family"].as_str().or(a["literal"].as_str()).unwrap_or(""))
                    .collect::<Vec<_>>()
                    .join("; ");
                entries.push(json!({"key":key,"title":item["title"],"author":author,"year":csl_year(&item["issued"]),"doi":item["DOI"],"url":item["URL"],"path":path,"line":1,"warnings":[]}));
            }
        } else {
            return Err(WorkbenchError::invalid(
                "Choose BibTeX (.bib) or CSL JSON (.json) files",
            ));
        }
        if entries.len() > 10_000 {
            return Err(WorkbenchError::invalid(
                "Index exceeds 10,000 bibliography entries",
            ));
        }
    }
    let mut seen = BTreeSet::new();
    for entry in &entries {
        if !seen.insert(entry["key"].as_str().unwrap_or("")) {
            warnings.push(format!("Duplicate key: {}", entry["key"]));
        }
    }
    let source = if let Some(text) = request.source_text {
        text
    } else if let Some(path) = &request.source_path {
        let bytes = safe.read(path)?;
        versions.insert(path.clone(), hash(&bytes));
        String::from_utf8(bytes).map_err(err)?
    } else {
        String::new()
    };
    // A new or blank source has no citations to check, which is not an error:
    // its bibliography can still be browsed and cited from.
    if source.len() > 2 * 1024 * 1024 || source.contains('\0') {
        return Err(WorkbenchError::invalid(
            "The source text exceeds 2 MiB or contains NUL bytes",
        ));
    }
    let kind = SourceKind::of(request.source_path.as_deref());
    let (keys, parser_warnings) = match kind {
        SourceKind::Tex => scan_citations(&source),
        SourceKind::Markdown => {
            let (keys, warnings) = scan_citations(&source);
            let mut keys: BTreeSet<String> = keys.into_iter().collect();
            keys.extend(markdown_keys(&source));
            (keys.into_iter().collect(), warnings)
        }
        SourceKind::Unread => (
            Vec::new(),
            vec!["Not checked: Pipeline reads citations in LaTeX, Quarto, R Markdown, and Markdown files.".into()],
        ),
    };
    // Whether the source's citations were read: `all`, `some` or `none`.
    let checked = match kind {
        SourceKind::Unread => "none",
        _ if parser_warnings.is_empty() => "all",
        _ => "some",
    };
    let coverage = match kind {
        SourceKind::Markdown => "Citations written as [@key] and literal TeX citation commands in the selected source and selected bibliography files only. Other source files and scientific support require review.",
        _ => "Literal TeX citation commands in the selected source and selected bibliography files only. Custom macros, other source files, and scientific support require review.",
    };
    warnings.extend(parser_warnings);
    let missing = keys
        .iter()
        .filter(|key| !seen.contains(key.as_str()))
        .cloned()
        .collect::<Vec<_>>();
    Ok(
        json!({"entries":entries,"versions":versions,"sourceHash":hash(source.as_bytes()),"citations":keys,"missing":missing,"checked":checked,"warnings":warnings,"coverage":coverage}),
    )
}

#[cfg(test)]
mod tests {
    use super::super::checks;
    use super::*;
    use std::fs;
    #[test]
    fn spaced_multiline_and_multicite_arguments_are_all_checked() {
        let text = "\\cite {one} \\citep \n [see {p. ] 2}] [3] {two} \\cites(see)(overall)[pre]{three}[post]{four} \\cite% comment\n{five} \\parencites{six}{seven}";
        let (keys, warnings) = scan_citations(text);
        assert_eq!(
            keys,
            ["five", "four", "one", "seven", "six", "three", "two"]
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        for text in [
            "\\cite [broken",
            "\\cites{known}[note]",
            "\\unknowncite{known}",
            "\\cite{\\generated}",
        ] {
            assert!(!scan_citations(text).1.is_empty(), "{text}");
        }
    }

    #[test]
    fn check_receipts_do_not_pass_missing_keys_after_spaces_or_in_later_groups() {
        use super::super::test_support::fixture;
        let f = fixture();
        fs::write(f.root.join("refs.bib"), "@article{known,title={Known}}").unwrap();
        checks::save_policy(
            &f.store,
            &f.ws,
            0,
            checks::CheckPolicy {
                enabled: true,
                source_path: "main.tex".into(),
                bibliographies: vec!["refs.bib".into()],
            },
        )
        .unwrap();
        for text in ["\\cite {missing}", "\\cites{known}{missing}"] {
            fs::write(f.root.join("main.tex"), text).unwrap();
            let receipt = checks::run(&f.store, &f.ws, None).unwrap().unwrap();
            assert_eq!(receipt.body["outcome"], "needs_attention");
            assert_eq!(receipt.body["details"]["missing"], json!(["missing"]));
        }
        fs::write(f.root.join("main.tex"), "\\cite[unterminated").unwrap();
        assert_eq!(
            checks::run(&f.store, &f.ws, None).unwrap().unwrap().body["outcome"],
            "needs_attention"
        );
    }
    #[test]
    fn an_empty_or_blank_source_still_indexes_its_bibliography() {
        use super::super::test_support::fixture;
        let f = fixture();
        fs::write(f.root.join("refs.bib"), "@article{known,title={Known}}").unwrap();
        for text in ["", "  \n"] {
            let index = inspect(
                &f.store,
                &f.ws,
                CitationRequest {
                    bibliographies: vec!["refs.bib".into()],
                    source_path: Some("main.tex".into()),
                    source_text: Some(text.into()),
                    checkpoint_id: None,
                },
            )
            .unwrap();
            assert_eq!(index["entries"][0]["key"], "known");
            assert_eq!(index["citations"], json!([]));
            assert_eq!(index["missing"], json!([]));
        }
        let error = inspect(
            &f.store,
            &f.ws,
            CitationRequest {
                bibliographies: vec!["refs.bib".into()],
                source_path: None,
                source_text: Some("\\cite{a}\0".into()),
                checkpoint_id: None,
            },
        )
        .unwrap_err();
        assert!(error.message.contains("NUL"));
    }
    fn index(f: &super::super::test_support::Fixture, path: &str, text: &str) -> Value {
        inspect(
            &f.store,
            &f.ws,
            CitationRequest {
                bibliographies: vec!["refs.bib".into()],
                source_path: Some(path.into()),
                source_text: Some(text.into()),
                checkpoint_id: None,
            },
        )
        .unwrap()
    }

    #[test]
    fn a_flawed_entry_is_named_and_the_others_are_indexed() {
        let f = super::super::test_support::fixture();
        fs::write(
            f.root.join("refs.bib"),
            "Exported by me@uni.edu\n\n@article{one, title={One}, year = 2020, month = jan,\n url={a}, url={b}}\n\
             @article{, title={No key}}\n@article{open, title={Never closed}\n\n\
             @book{two, title={Two}, stray, journal = aer, date = {2019-03}}\n",
        )
        .unwrap();
        let index = index(&f, "main.tex", "\\cite{one,two,open}");
        let entries: Vec<_> = index["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| {
                (
                    e["key"].as_str().unwrap(),
                    e["line"].as_u64().unwrap(),
                    e["year"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(entries, [("one", 3, "2020"), ("two", 8, "2019")]);
        assert_eq!(index["entries"][0]["url"], "a");
        // A number and a month need no braces.
        assert_eq!(
            index["entries"][0]["warnings"],
            json!(["url is given twice; the first is used"])
        );
        assert_eq!(index["entries"][1]["warnings"].as_array().unwrap().len(), 2);
        assert_eq!(index["missing"], json!(["open"]));
        assert_eq!(
            index["warnings"],
            json!([
                "refs.bib: Line 5: the @article entry was left out, because it has no citation key.",
                "refs.bib: Line 6: open was left out, because its closing brace is missing."
            ])
        );
    }

    #[test]
    fn a_large_bibliography_is_indexed_whole() {
        let f = super::super::test_support::fixture();
        let text: String = (0..3_000)
            .map(|n| format!("@article{{k{n}, title={{T}}}}\n"))
            .collect();
        fs::write(f.root.join("refs.bib"), text).unwrap();
        let index = index(&f, "main.tex", "\\cite{k2999}");
        assert_eq!(index["entries"].as_array().unwrap().len(), 3_000);
        assert_eq!(index["entries"][2_999]["line"], 3_000);
        assert_eq!(index["missing"], json!([]));
    }

    #[test]
    fn a_markdown_paper_has_its_own_citations_checked() {
        let f = super::super::test_support::fixture();
        fs::write(f.root.join("refs.bib"), "@article{known2020,title={Known}}").unwrap();
        let text = "---\nauthor: \"@handle\"\n---\n\n@first1999 shows, and so do [see @known2020, p. 3; -@gone.2001].\n\
                    Write to me@uni.edu or https://x.org/@me. See @fig-map, @sec-data and \\@ref(fig:x).\n\n\
                    `@code1` <!-- @hidden --> @{https://doi.org/x} and \\cite{tex2000}.\n\n\
                    ```{r}\n#' @param x\n```\n";
        let index = index(&f, "paper.qmd", text);
        assert_eq!(
            index["citations"],
            json!([
                "first1999",
                "gone.2001",
                "https://doi.org/x",
                "known2020",
                "tex2000"
            ])
        );
        assert_eq!(
            index["missing"],
            json!(["first1999", "gone.2001", "https://doi.org/x", "tex2000"])
        );
        assert_eq!(index["checked"], "all");
    }

    #[test]
    fn a_source_that_is_not_read_is_never_called_clean() {
        let f = super::super::test_support::fixture();
        fs::write(f.root.join("refs.bib"), "@article{known,title={Known}}").unwrap();
        let unread = index(&f, "notes.typ", "@missing");
        assert_eq!(unread["checked"], "none");
        assert!(unread["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("Not checked"));
        assert_eq!(index(&f, "main.tex", "\\mycite{known}")["checked"], "some");
        assert_eq!(index(&f, "main.tex", "\\cite{known}")["checked"], "all");
    }

    #[test]
    fn commented_out_citations_are_not_missing() {
        let text = "\\begin{comment}\n\\cite{old}\n\\end{comment}\n\\iffalse \\cite{older} \\fi \\cite{kept}";
        assert_eq!(scan_citations(text).0, ["kept"]);
    }

    #[test]
    fn a_csl_year_may_be_text_or_absent() {
        assert_eq!(
            csl_year(&json!({"date-parts":[[2019,3]]})).as_deref(),
            Some("2019")
        );
        assert_eq!(
            csl_year(&json!({"date-parts":[["2019"]]})).as_deref(),
            Some("2019")
        );
        assert_eq!(csl_year(&json!(null)), None);
    }

    #[test]
    fn keys_skip_comments_verbatim_and_all_entries_command() {
        assert_eq!(
            scan_citations(
                "% \\cite{hidden}\n\\verb|\\cite{literal}| \\citep[a]{one,two} \\nocite{*}"
            )
            .0,
            vec!["one", "two"]
        );
    }
}
