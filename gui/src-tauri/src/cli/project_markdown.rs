//! The two Markdown texts the app writes from the map, written the same way
//! here: the README's list of tables and programs (`readmeTable` in
//! `gui/src/lib/project-map/derive.ts`) and the block for AGENTS.md
//! (`agentsBlock` in `agentsMap.ts`).
//!
//! The app and the CLI must print the same text for the same map. Both are
//! held to `gui/tests/fixtures/project-map/cli-outputs-v1.json`; change them
//! together.

use crate::workbench::project::map::{Exhibit, ExhibitFile, FolderRole, Producer, ProjectMapView};

pub(super) const BLOCK_START: &str =
    "<!-- pipeline:project-map start. Pipeline rewrites this block; edit outside it. -->";
pub(super) const BLOCK_END: &str = "<!-- pipeline:project-map end -->";
/// The block stays short enough to read whole.
const MAX_LINES: usize = 60;

/// `Table 3`, or `Figure` alone when it has no number.
pub(super) fn exhibit_name(exhibit: &Exhibit) -> String {
    let kind = if exhibit.kind == "figure" {
        "Figure"
    } else {
        "Table"
    };
    match exhibit.number.as_deref() {
        Some(number) if !number.is_empty() => format!("{kind} {number}"),
        _ => kind.to_owned(),
    }
}

/// The script statement that writes the exhibit, when one was found.
pub(super) fn producer_of(exhibit: &Exhibit) -> Option<&Producer> {
    exhibit.files.iter().find_map(|file| file.producers.first())
}

/// The file the exhibit shows: the generated table, or the graphic.
pub(super) fn exhibit_file(exhibit: &Exhibit) -> Option<&ExhibitFile> {
    exhibit
        .files
        .iter()
        .find(|file| !file.producers.is_empty())
        .or(exhibit.files.first())
}

/// The list of tables and programs a replication README carries. Every row
/// comes from the map; a blank program means none was found.
pub(super) fn readme_table(view: &ProjectMapView) -> String {
    let mut lines = vec![
        "| Table or figure | Program | Line | Output file | Note |".to_owned(),
        "| --- | --- | --- | --- | --- |".to_owned(),
    ];
    for exhibit in &view.map.exhibits {
        let producer = producer_of(exhibit);
        let cells = [
            exhibit_name(exhibit),
            producer.map_or(String::new(), |producer| producer.script.clone()),
            producer.map_or(String::new(), |producer| producer.line.to_string()),
            exhibit_file(exhibit).map_or(String::new(), |file| file.path.clone()),
            exhibit.caption.clone().unwrap_or_default(),
        ];
        lines.push(format!(
            "| {} |",
            cells.map(|cell| cell.replace('|', "\\|")).join(" | ")
        ));
    }
    lines.join("\n")
}

/// How a main script in this language is run from the project folder.
fn command(language: &str) -> Option<&'static str> {
    match language {
        "stata" => Some("stata-mp -b do"),
        "r" => Some("Rscript"),
        "python" => Some("python"),
        "julia" => Some("julia"),
        _ => None,
    }
}

/// Each path in code marks, with `end` after it: `` `code/`, `lib/` ``.
fn ticked<'a>(paths: impl Iterator<Item = &'a str>, end: &str) -> String {
    paths
        .map(|path| format!("`{path}{end}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The block's Markdown, at most `MAX_LINES` lines.
pub(super) fn agents_block(view: &ProjectMapView) -> String {
    let map = &view.map;
    let folders = |roles: &[FolderRole]| ticked(roles.iter().map(|role| role.path.as_str()), "/");
    let mut lines = vec!["## Project map".to_owned(), String::new()];
    if let Some(paper) = &map.paper {
        let included = if paper.files.len() > 1 {
            format!(", with {} included files", paper.files.len() - 1)
        } else {
            String::new()
        };
        lines.push(format!("- Paper: `{}`{included}.", paper.root));
        let top: Vec<String> = map
            .sections
            .iter()
            .filter(|section| section.level == 1)
            .take(12)
            .map(|section| {
                let number = if section.number.is_empty() {
                    String::new()
                } else {
                    format!("{} ", section.number)
                };
                format!("{number}{} (`{}`)", section.title, section.path)
            })
            .collect();
        if !top.is_empty() {
            lines.push(format!("- Sections: {}.", top.join("; ")));
        }
    }
    if !map.roles.slides.is_empty() {
        lines.push(format!(
            "- Slides: {}.",
            ticked(map.roles.slides.iter().map(String::as_str), "")
        ));
    }
    if !map.roles.code.is_empty() {
        lines.push(format!("- Code: {}.", folders(&map.roles.code)));
    }
    if !map.roles.data.is_empty() {
        lines.push(format!("- Data: {}.", folders(&map.roles.data)));
    }
    if !map.roles.outputs.is_empty() {
        lines.push(format!(
            "- Generated tables and figures: {}. Do not edit these by hand; rerun the script that writes them.",
            folders(&map.roles.outputs)
        ));
    }
    lines.extend([String::new(), "### How to build".to_owned(), String::new()]);
    match &map.roles.main_script {
        Some(main) => {
            // A main script the map did not read is known by its extension.
            let language = match map.scripts.iter().find(|script| script.path == *main) {
                Some(script) => script.language.clone(),
                None => match main.rsplit('.').next().map(str::to_lowercase).as_deref() {
                    Some("do") => "stata",
                    Some("r") => "r",
                    Some("py") => "python",
                    Some("jl") => "julia",
                    _ => "",
                }
                .to_owned(),
            };
            lines.push(match command(&language) {
                Some(command) => format!(
                    "- Run `{command} {main}` from the project folder to make every table and figure."
                ),
                None => format!(
                    "- Run `{main}` from the project folder to make every table and figure."
                ),
            });
        }
        None => lines.push("- No main script was found; run each script listed below.".to_owned()),
    }
    // Worded as `agentsMap.ts` words it, for each format the map reads.
    if let Some(paper) = &map.paper {
        let root = &paper.root;
        lines.push(match paper.format.as_str() {
            "word" => format!(
                "- The paper is the Word document `{root}`. Pictures in it are copies; insert a figure again after its script writes it."
            ),
            "quarto" => format!(
                "- Render the paper with `quarto render {root}`. Its code chunks run as it renders."
            ),
            "rmarkdown" => format!(
                "- Render the paper with `Rscript -e 'rmarkdown::render(\"{root}\")'`. Its code chunks run as it renders."
            ),
            _ => format!("- Build the paper from `{root}` with LaTeX."),
        });
    }
    let rows: Vec<String> = map
        .exhibits
        .iter()
        .filter_map(|exhibit| {
            let producer = producer_of(exhibit)?;
            let file = exhibit_file(exhibit)?;
            Some(format!(
                "| {} | `{}` | `{}`:{} |",
                exhibit_name(exhibit),
                file.path,
                producer.script,
                producer.line
            ))
        })
        .collect();
    if !rows.is_empty() {
        lines.extend([
            String::new(),
            "### Which script writes each table and figure".to_owned(),
            String::new(),
            "| In the paper | File | Written by |".to_owned(),
            "| --- | --- | --- |".to_owned(),
        ]);
        // Leave room for the closing lines.
        let room = MAX_LINES.saturating_sub(lines.len() + 3);
        lines.extend(rows.iter().take(room).cloned());
        if rows.len() > room {
            lines.push(format!("| {} more | | |", rows.len() - room));
        }
    }
    // No date: coauthors who write the block from the same files write the
    // same text, so Git has nothing to merge.
    lines.push(String::new());
    lines.push(
        "Read by Pipeline from the files. Links come from literal paths in the code.".to_owned(),
    );
    lines.truncate(MAX_LINES);
    lines.join("\n")
}

/// The block between its marker comments, as **Write to AGENTS.md** puts it
/// in the file.
pub(super) fn marked_block(view: &ProjectMapView) -> String {
    format!("{BLOCK_START}\n{}\n{BLOCK_END}", agents_block(view))
}
