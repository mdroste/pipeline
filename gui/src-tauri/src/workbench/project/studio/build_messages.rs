//! What a build's output says went wrong, as messages a researcher can act on.
//!
//! latexmk runs each tool several times. Only the last run of each describes
//! the finished paper: an earlier one reports every citation as undefined.
use super::super::{files, research};
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildDiagnostic {
    pub severity: String,
    pub message: String,
    pub path: Option<String>,
    pub line: Option<u64>,
}
const MAX_BUILD_MESSAGES: usize = 500;
/// Lines shown from the end of a failed build that names no error.
const ENDING_LINES: usize = 12;

pub(super) fn of_run(run: &research::ResearchExecution) -> Vec<BuildDiagnostic> {
    let stdout = run.stdout.as_deref().unwrap_or("");
    // latexmk does not repeat a tool that failed on the same sources, though it
    // may still run a later one.
    let repeated = stdout.contains("gave an error in previous invocation of latexmk");
    let text = last_runs(stdout)
        .filter(|_| !repeated)
        .or_else(|| earlier_logs(run, stdout))
        .unwrap_or_else(|| format!("{stdout}\n{}", run.stderr.as_deref().unwrap_or("")));
    let mut messages = parse_diagnostics(&text);
    if run.outcome == "failed" && !messages.iter().any(|m| m.severity == "error") {
        // latexmk ends by naming the tool that failed, after that tool's output.
        let latexmk = stdout.contains("\nLatexmk: ");
        if let Some(end) = ending(if latexmk { stdout } else { &text }) {
            messages.insert(0, end);
        }
    }
    messages
}

/// What the tools printed the last time latexmk ran each of them. `None` when
/// the output is not latexmk's, or it had nothing to run.
fn last_runs(output: &str) -> Option<String> {
    let mut last: Vec<(&str, &str)> = Vec::new();
    for run in output.split("\nRunning '").skip(1) {
        let (command, text) = run.split_once('\n')?;
        last.retain(|(earlier, _)| *earlier != command);
        // latexmk's own summary follows the tool's output.
        last.push((command, text.split("\nLatexmk: ").next().unwrap_or(text)));
    }
    (!last.is_empty()).then(|| {
        last.iter()
            .map(|(_, text)| *text)
            .collect::<Vec<_>>()
            .join("\n")
    })
}

/// latexmk runs nothing when no source changed, even after a failed build. The
/// logs in the build folder then still describe the paper.
fn earlier_logs(run: &research::ResearchExecution, stdout: &str) -> Option<String> {
    if !stdout.contains("Latexmk: Nothing to do") && !stdout.contains("are up-to-date") {
        return None;
    }
    let root = run.command.last().map(Path::new)?.file_stem()?;
    let logs: Vec<String> = ["blg", "log"]
        .iter()
        .filter_map(|extension| {
            // A document may have more dots in its name, such as paper.v2.tex.
            let mut name = root.to_os_string();
            name.push(format!(".{extension}"));
            let path = Path::new(&run.cwd).join(name);
            let mut bytes = Vec::new();
            crate::safety::open_regular_file(&path)
                .ok()?
                .take(4 * 1024 * 1024)
                .read_to_end(&mut bytes)
                .ok()?;
            // Biber's log puts "[94] bibtex.pm:1713> " before each message.
            let place = regex::Regex::new(r"(?m)^\[\d+\] \S+:\d+> ").expect("log regex");
            let text = String::from_utf8_lossy(&bytes);
            Some(place.replace_all(&text, "").into_owned())
        })
        .collect();
    (!logs.is_empty()).then(|| logs.join("\n"))
}

/// A failed build that names no error still shows how its output ended.
fn ending(text: &str) -> Option<BuildDiagnostic> {
    let lines: Vec<_> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let end = lines[lines.len().saturating_sub(ENDING_LINES)..].join("\n");
    (!end.is_empty()).then(|| BuildDiagnostic {
        severity: "error".into(),
        message: format!(
            "The build stopped without naming an error. Its output ended with:\n{end}"
        ),
        path: None,
        line: None,
    })
}

/// A message at a place in a file. Only the project's own sources become links:
/// a package, or the .bbl that BibTeX writes, is named in the message instead.
fn located(severity: &str, message: String, path: &str, line: &str) -> BuildDiagnostic {
    let path = path.trim_start_matches("./");
    let source =
        files::relative(path).is_ok() && super::super::file_workspace::editable_source(path);
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    BuildDiagnostic {
        severity: severity.into(),
        message: if source {
            message
        } else {
            format!("{name}, line {line}: {message}")
        },
        path: source.then(|| path.into()),
        line: if source { line.parse().ok() } else { None },
    }
}

/// Errors come first: a build stops at its fatal error, so in log order hundreds
/// of warnings could push out the one message that says why.
pub fn parse_diagnostics(text: &str) -> Vec<BuildDiagnostic> {
    let regex = |pattern| regex::Regex::new(pattern).expect("diagnostic regex");
    // TeX's -file-line-error names whichever file stopped it, packages included.
    let location = regex(r"^(.+?\.[A-Za-z][A-Za-z0-9]{0,7}):(\d+):\s*(.*)$");
    let typst_location = regex(r"^\s*[┌╭]─\s*(.+?\.typ):(\d+):\d+");
    let bibtex_location = regex(r"^(.*)---line (\d+) of file (.+)$");
    let biber_location = regex(r"^ERROR - BibTeX subsystem: .+?, line (\d+), (.*)$");
    // "(fontspec)      LuaTeX." continues the message of the package named.
    let continuation = regex(r"^\([A-Za-z0-9@_-]+\)\s+(.*)$");
    let lines: Vec<_> = text.lines().collect();
    let continued = |from: usize, message: &str| {
        lines[from + 1..]
            .iter()
            .map_while(|line| continuation.captures(line))
            .map(|found| found[1].trim().to_owned())
            .filter(|more| !more.is_empty())
            .fold(message.to_owned(), |message, more| message + " " + &more)
    };
    let (mut messages, warnings): (Vec<_>, Vec<_>) = lines
        .iter()
        .enumerate()
        .filter_map(|(i, &line)| {
            // What follows the error that caused it, the end of TeX's advice on
            // an unknown command, and the second copy of Biber's messages.
            if [
                "==> Fatal error occurred",
                "forget about whatever was undefined",
                "Biber warning: [",
                "Biber error: [",
            ]
            .iter()
            .any(|repeat| line.contains(repeat))
            {
                return None;
            }
            if line.starts_with("error:") || line.starts_with("warning:") {
                if let Some(c) = lines
                    .iter()
                    .skip(i + 1)
                    .take(2)
                    .find_map(|s| typst_location.captures(s))
                {
                    return Some(BuildDiagnostic {
                        severity: if line.starts_with("error:") {
                            "error"
                        } else {
                            "warning"
                        }
                        .into(),
                        message: line.into(),
                        path: Some(c[1].into()),
                        line: c[2].parse().ok(),
                    });
                }
            }
            if let Some(c) = location.captures(line) {
                // TeX then shows the source up to the point where it stopped.
                let shown = format!("l.{} ", &c[2]);
                let context = lines[i + 1..]
                    .iter()
                    .take(8)
                    .take_while(|line| !location.is_match(line))
                    .find_map(|line| line.strip_prefix(shown.as_str()))
                    .map(|source| format!(" {}", source.trim()))
                    .unwrap_or_default();
                return Some(located(
                    if c[3].contains("Warning") {
                        "warning"
                    } else {
                        "error"
                    },
                    continued(i, &c[3]) + &context,
                    &c[1],
                    &c[2],
                ));
            }
            if let Some(c) = bibtex_location.captures(line) {
                let message = match &c[1] {
                    "" => lines[..i].last().copied().unwrap_or(line),
                    message => message,
                };
                return Some(located("error", message.into(), &c[3], &c[2]));
            }
            if let Some(c) = biber_location.captures(line) {
                // Biber reads a temporary copy with the same lines, and has
                // just named the file it copied.
                let source = lines[..i].iter().rev().find_map(|line| {
                    line.strip_prefix("INFO - Found BibTeX data source '")?
                        .strip_suffix('\'')
                });
                if let Some(source) = source {
                    return Some(located("error", c[2].into(), source, &c[1]));
                }
            }
            let error = ["error:", "ERROR:", "ERROR - ", "! "]
                .iter()
                .any(|start| line.starts_with(start));
            (error
                || ["Warning", "WARN - ", "undefined", "Overfull", "Underfull"]
                    .iter()
                    .any(|word| line.contains(word)))
            .then(|| BuildDiagnostic {
                severity: if error { "error" } else { "warning" }.into(),
                message: continued(i, line),
                path: None,
                line: None,
            })
        })
        .partition(|message: &BuildDiagnostic| message.severity == "error");
    messages.extend(warnings);
    if messages.len() > MAX_BUILD_MESSAGES {
        let kept = MAX_BUILD_MESSAGES - 1;
        let left_out = messages.len() - kept;
        messages.truncate(kept);
        messages.push(BuildDiagnostic {
            severity: "warning".into(),
            message: format!("{left_out} more build messages are not shown."),
            path: None,
            line: None,
        });
    }
    messages
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;

    const HEADER: &str = "Latexmk: applying rule 'pdflatex'...\n------------\nRunning 'pdflatex  -recorder  \"main.tex\"'\n------------\nThis is pdfTeX\n";
    const UNDEFINED: &str = "LaTeX Warning: Citation `smith' on page 1 undefined on input line 3.\nLaTeX Warning: There were undefined references.\nLatexmk: Getting log file 'main.log'\n";
    const BIBTEX: &str =
        "------------\nRunning 'bibtex  \"main.aux\"'\n------------\nThis is BibTeX\n";

    fn messages(output: &str) -> Vec<BuildDiagnostic> {
        parse_diagnostics(&last_runs(output).unwrap())
    }

    #[test]
    fn only_the_last_run_of_each_tool_counts() {
        let settled = format!("{HEADER}{UNDEFINED}{BIBTEX}Latexmk: applying\n{HEADER}Output written on main.pdf\nLatexmk: All targets (main.pdf) are up-to-date\n");
        assert!(messages(&settled).is_empty());
        let broken_entry = format!("{HEADER}{UNDEFINED}{BIBTEX}I was expecting a `,' or a `}}'---line 5 of file refs.bib\nWarning--empty year in smith\nLatexmk: Errors\n");
        let found = messages(&broken_entry);
        assert_eq!(found[0].message, "I was expecting a `,' or a `}'");
        assert_eq!(found[0].path.as_deref(), Some("refs.bib"));
        assert_eq!(found[0].line, Some(5));
        assert_eq!(last_runs("This is pdfTeX\nLaTeX Warning: one\n"), None);
    }

    #[test]
    fn an_error_outside_the_projects_sources_is_named_in_the_message() {
        let bibliography = format!("{HEADER}(./main.bbl\n./main.bbl:10: Misplaced alignment tab character &.\nl.10 \\newblock {{\\em Review of Economics &\n                                 Statistics}}\n");
        let found = messages(&bibliography);
        assert_eq!(found.len(), 1);
        assert_eq!(
            found[0].message,
            "main.bbl, line 10: Misplaced alignment tab character &. \\newblock {\\em Review of Economics &"
        );
        assert_eq!((&found[0].path, found[0].line), (&None, None));
        let package = "/usr/local/texlive/2025/fontspec.sty:101: Fatal Package fontspec Error: The fontspec package requires either XeTeX or\n(fontspec)                      LuaTeX.\n(fontspec)                      \n(fontspec)                      Use \"xelatex\".\n\n/usr/local/texlive/2025/fontspec.sty:101:  ==> Fatal error occurred, no output PDF file produced!\n";
        let found = parse_diagnostics(package);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].message, "fontspec.sty, line 101: Fatal Package fontspec Error: The fontspec package requires either XeTeX or LuaTeX. Use \"xelatex\".");
        assert_eq!(found[0].path, None);
        let own = parse_diagnostics(
            "./sections/intro.tex:4: Undefined control sequence.\nl.4 Hello \\nosuch\n",
        );
        assert_eq!(own[0].message, "Undefined control sequence. Hello \\nosuch");
        assert_eq!(own[0].path.as_deref(), Some("sections/intro.tex"));
        assert_eq!(own[0].line, Some(4));
    }

    #[test]
    fn biber_messages_are_listed_once() {
        let output = "\nRunning 'biber  \"main.bcf\"'\n------------\nWARN - I didn't find a database entry for 'gone' (section 0)\nERROR - Cannot find 'refs.bib'!\nINFO - ERRORS: 1\nBiber warning: [254] Biber.pm:131> WARN - I didn't find a database entry for 'gone' (section 0)\nBiber error: [177] Utils.pm:410> ERROR - Cannot find 'refs.bib'!\nLatexmk: Errors\n";
        let found = messages(output);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].message, "ERROR - Cannot find 'refs.bib'!");
        assert_eq!(found[0].severity, "error");
    }

    #[test]
    fn a_failure_without_an_error_shows_the_end_of_its_output() {
        let folder = tempfile::tempdir().unwrap();
        let mut run: research::ResearchExecution = serde_json::from_value(json!({
            "id":"run", "workspaceId":"ws", "adapter":"latex",
            "command":["latexmk","main.tex"], "cwd":folder.path(), "inputManifest":{},
            "dependencyHash":"", "outcome":"failed", "stdout":"one\n\ntwo\n", "stderr":"",
            "outputManifest":{}, "validation":{}, "snapshotConsistency":"", "createdAt":""
        }))
        .unwrap();
        let ended = of_run(&run);
        assert_eq!(ended.len(), 1);
        assert!(ended[0].message.ends_with("ended with:\none\ntwo"));
        run.outcome = "completed".into();
        assert!(of_run(&run).is_empty());
        // A repeated build runs nothing, so the log on disk gives the reason.
        run.outcome = "failed".into();
        run.stdout = Some("Latexmk: Nothing to do for 'main.tex'.\n".into());
        fs::write(
            folder.path().join("main.log"),
            "This is pdfTeX\n./main.tex:3: Undefined control sequence.\n",
        )
        .unwrap();
        let earlier = of_run(&run);
        assert_eq!(earlier.len(), 1);
        assert_eq!(earlier[0].line, Some(3));
        // The rest of a name with more dots in it is not an extension.
        run.command = vec!["latexmk".into(), "paper.v2.tex".into()];
        fs::write(
            folder.path().join("paper.v2.log"),
            "./paper.v2.tex:7: Undefined control sequence.\n",
        )
        .unwrap();
        let dotted = of_run(&run);
        assert_eq!(dotted[0].path.as_deref(), Some("paper.v2.tex"));
        assert_eq!(dotted[0].line, Some(7));
        // Only a later tool ran again after Biber failed. Its log has the reason.
        run.command = vec!["latexmk".into(), "bib.tex".into()];
        run.stdout = Some("Latexmk: starting\n\nRunning 'xdvipdfmx \"bib.xdv\"'\n------------\nLatexmk: All targets (bib.pdf) are up-to-date\nCollected error summary (may duplicate other messages):\n  biber bib: gave an error in previous invocation of latexmk.\n".into());
        fs::write(
            folder.path().join("bib.blg"),
            "[127] bibtex.pm:1519> INFO - Found BibTeX data source 'my refs.bib'\n[177] Utils.pm:410> ERROR - BibTeX subsystem: /tmp/biber_tmp_Bo5A/8f_86221.utf8, line 4, syntax error: found \"title\"\n",
        )
        .unwrap();
        let biber = of_run(&run);
        assert_eq!(biber[0].message, "syntax error: found \"title\"");
        assert_eq!(biber[0].path.as_deref(), Some("my refs.bib"));
        assert_eq!(biber[0].line, Some(4));
        // A tool that failed without a word is named at the end by latexmk.
        run.stdout = Some(format!(
            "Latexmk: starting\n{HEADER}LaTeX Warning: Please rerun Biber.\n------------\nRunning 'biber  \"main.bcf\"'\n------------\nLatexmk: Errors, so I did not complete making targets\nCollected error summary (may duplicate other messages):\n  biber main: Could not open biber log file for 'main'\n"
        ));
        let silent = of_run(&run);
        assert_eq!(silent[0].severity, "error");
        assert!(silent[0].message.ends_with("log file for 'main'"));
    }
}
