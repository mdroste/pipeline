use super::*;
use crate::runs::RunWriter;

const PNG: &[u8] = b"\x89PNG\r\n\x1a\nfixture";

fn listed(writer: &RunWriter) -> Vec<RunExhibit> {
    exhibits_in(writer.dir(), &writer.current_manifest()).unwrap()
}

fn block(id: &str, label: &str, text: &str, bbox: [f64; 4]) -> serde_json::Value {
    let assets: &[String] = &if label == "chart" {
        vec![format!("assets/{id}.jpg")]
    } else {
        Vec::new()
    };
    serde_json::json!({
        "block_id": id, "role": label, "block_label": label,
        "markdown": text, "text": text, "bbox": bbox, "asset_files": assets,
    })
}

fn structure() -> String {
    serde_json::json!({
        "schema_version": 2,
        "parser": "paddleocr-vl-full",
        "pages": [{
            "number": 1, "width": 1224, "height": 1584,
            "blocks": [
                block("cap", "header", "Figure 4. Wages by region", [250.0, 114.0, 960.0, 143.0]),
                block("ha", "figure_title", "A. North", [320.0, 163.0, 429.0, 190.0]),
                block("page-0001-a", "chart", "", [163.0, 190.0, 589.0, 440.0]),
                block("hb", "figure_title", "B. South", [721.0, 163.0, 937.0, 190.0]),
                block("page-0001-b", "chart", "", [617.0, 195.0, 1042.0, 437.0]),
                block("note", "text", "Notes: Invented data.", [120.0, 480.0, 1089.0, 530.0]),
            ],
        }, {
            "number": 2, "width": 1224, "height": 1584,
            "blocks": [
                block("ct", "table_title", "Table A1: Means", [200.0, 100.0, 1000.0, 130.0]),
                block("t", "table", "<table><tr><td>1</td></tr></table>", [150.0, 150.0, 1080.0, 900.0]),
            ],
        }],
    })
    .to_string()
}

#[test]
fn a_saved_review_lists_whole_figures_and_tables() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "exhibits").unwrap();
    writer
        .add_text(
            "context/paddle_structure.json",
            "Layout",
            "context",
            &structure(),
        )
        .unwrap();
    for name in ["page-0001-a.jpg", "page-0001-b.jpg"] {
        writer
            .add_bytes(&format!("artifacts/figures/{name}"), name, "figures", PNG)
            .unwrap();
    }
    let found = listed(&writer);
    let labels: Vec<_> = found
        .iter()
        .map(|e| (e.label.as_str(), e.appendix))
        .collect();
    assert_eq!(labels, [("Figure 4", false), ("Table A1", true)]);
    let figure = &found[0];
    assert_eq!(figure.title, "Wages by region");
    assert_eq!(figure.notes, "Notes: Invented data.");
    assert_eq!(figure.panels.len(), 2);
    assert_eq!(figure.panels[1].title, "South");
    assert_eq!(
        figure.panels[1].rel_paths,
        ["artifacts/figures/page-0001-b.jpg"]
    );
    // Without a whole image, the part says where to crop it from the page.
    let part = &figure.parts[0];
    assert_eq!((part.page, &part.rel_path), (Some(1), &None));
    assert!(part.region.is_some());
    assert_eq!(part.page_size, Some([1224.0, 1584.0]));
    assert_eq!(found[1].text.as_ref().unwrap().format, "html");

    writer
        .add_bytes("artifacts/figures/figure-4.png", "Figure 4", "figures", PNG)
        .unwrap();
    let found = listed(&writer);
    assert_eq!(
        found[0].parts[0].rel_path.as_deref(),
        Some("artifacts/figures/figure-4.png")
    );
}

#[test]
fn latex_floats_have_numbers_until_the_appendix() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "latex").unwrap();
    writer
        .add_text(
            DOCUMENT_TEXT_PATH,
            "Readable document",
            "document",
            r"\documentclass{article}\begin{document}
\begin{figure}[t]\includegraphics[width=\linewidth]{figs/wages.png}
\caption[Short]{Wages in \emph{both} regions of $\beta_{1}$}\end{figure}
% \begin{figure}\caption{Commented out}\end{figure}
\begin{table*}\caption{Means}\begin{tabular}{ll}a & b\end{tabular}\end{table*}
\begin{figure}\begin{subfigure}{.5\textwidth}\caption{Men}\end{subfigure}
\begin{subfigure}{.5\textwidth}\caption{Women}\end{subfigure}\caption{Hours}\end{figure}
\begin{figure}\caption{Rates}\end{figure}
\appendix
\begin{figure}\caption{More hours}\end{figure}
\end{document}",
        )
        .unwrap();
    writer
        .add_bytes(
            "artifacts/document/figures/001_wages.png",
            "figs/wages.png",
            "figures",
            PNG,
        )
        .unwrap();
    writer
        .add_bytes(
            "artifacts/document/figures/009_logo.png",
            "figs/logo.png",
            "figures",
            PNG,
        )
        .unwrap();
    let found = listed(&writer);
    let shape: Vec<_> = found
        .iter()
        .map(|e| {
            (
                e.label.as_str(),
                e.title.as_str(),
                e.parts.len(),
                e.appendix,
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            ("Figure 1", "Wages in both regions of β1", 1, false),
            ("Table 1", "Means", 0, false),
            ("Figure 2", "Hours", 0, false),
            ("Figure 3", "Rates", 0, false),
            ("", "More hours", 0, true),
            ("", "figs/logo.png", 1, false),
        ]
    );
    let text = found[1].text.as_ref().unwrap();
    assert_eq!(text.format, "latex");
    assert!(text.content.contains("a & b"));
}

#[test]
fn a_latex_float_keeps_its_notes() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "notes").unwrap();
    writer
        .add_text(
            DOCUMENT_TEXT_PATH,
            "Readable document",
            "document",
            r"\documentclass{article}\begin{document}
\begin{sidewaystable}\caption{Means\label{tab:m}}
\begin{tabular}{ll}a & b\end{tabular}
\begin{minipage}{\textwidth}\footnotesize
\textit{Notes:} Wages are in \emph{2010} dollars.
\end{minipage}\end{sidewaystable}
\end{document}",
        )
        .unwrap();
    let found = listed(&writer);
    assert_eq!(found[0].label, "Table 1");
    assert_eq!(found[0].notes, "Notes: Wages are in 2010 dollars.");
}

/// A Word table is in the readable text as paragraphs and as a grid at the end,
/// and in the bundle once from that grid and once from the file.
#[test]
fn a_word_table_is_listed_once_under_its_caption() {
    use crate::models::ExtractionResult;
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("paper.docx");
    let paragraph = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let table = |rows: &[[&str; 2]]| {
        let rows: String = rows
            .iter()
            .map(|row| {
                let cells: String = row
                    .iter()
                    .map(|cell| format!("<w:tc>{}</w:tc>", paragraph(cell)))
                    .collect();
                format!("<w:tr>{cells}</w:tr>")
            })
            .collect();
        format!("<w:tbl>{rows}</w:tbl>")
    };
    let body = [
        paragraph("Table 1. Sample by district"),
        table(&[["District", "Women"], ["Harbor", "1,204"]]),
        paragraph("Buses run late."),
        table(&[["Term", "Meaning"], ["Trip", "One ride"]]),
        paragraph("The end of the paper."),
    ]
    .concat();
    let xml = format!(r#"<w:document xmlns:w="word"><w:body>{body}</w:body></w:document>"#);
    let mut archive = zip::ZipWriter::new(std::fs::File::create(&path).unwrap());
    archive
        .start_file(
            "word/document.xml",
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
    std::io::Write::write_all(&mut archive, xml.as_bytes()).unwrap();
    archive.finish().unwrap();
    let text = crate::document_bundle::extract_docx_text(&path).unwrap();
    let run = tempfile::tempdir().unwrap();
    let bundle = crate::document_bundle::build(
        &ExtractionResult {
            text: text.clone(),
            method: "docx".into(),
            source_path: path.to_string_lossy().into_owned(),
            paper_hash: "0123456789abcdef".into(),
            quality_notes: Vec::new(),
        },
        run.path(),
    )
    .unwrap()
    .bundle;
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "word").unwrap();
    writer
        .add_text(DOCUMENT_TEXT_PATH, "Readable document", "document", &text)
        .unwrap();
    writer
        .add_text(
            "context/document_bundle.json",
            "Bundle",
            "document",
            &serde_json::to_string(&bundle).unwrap(),
        )
        .unwrap();
    let found = listed(&writer);
    let shape: Vec<_> = found
        .iter()
        .map(|e| (e.label.as_str(), e.title.as_str()))
        .collect();
    assert_eq!(
        shape,
        [("Table 1", "Sample by district"), ("", "Word table 2")]
    );
    let cells = &found[0].text.as_ref().unwrap().content;
    assert!(cells.contains("<td>Harbor</td><td>1,204</td>"), "{cells}");
}

#[test]
fn plain_page_text_lists_captions_by_page() {
    let root = tempfile::tempdir().unwrap();
    let mut writer = RunWriter::create_in(root.path(), "plain").unwrap();
    writer
        .add_text(
            DOCUMENT_TEXT_PATH,
            "Readable document",
            "document",
            "<!-- PAGE 1 -->\nFigure 1 shows wages.\n$$\\begin{aligned} y &= x \\end{aligned}$$\n<!-- PAGE 2 -->\nFigure 1: Wages\n<!-- PAGE 3 -->\nTable 2. Means\nFigure 1: Wages",
        )
        .unwrap();
    let shape: Vec<_> = listed(&writer)
        .into_iter()
        .map(|e| (e.label, e.parts[0].page, e.parts[0].region))
        .collect();
    assert_eq!(
        shape,
        [
            ("Figure 1".to_string(), Some(2), None),
            ("Table 2".to_string(), Some(3), None)
        ]
    );
}

#[test]
fn a_part_of_a_page_must_lie_on_the_page() {
    let size = [1224.0, 1584.0];
    for region in [
        [0.0, 0.0, 1300.0, 100.0],
        [100.0, 100.0, 100.0, 200.0],
        [-1.0, 0.0, 10.0, 10.0],
        [0.0, 0.0, f64::NAN, 10.0],
    ] {
        assert!(read_page_region("any", 1, region, size)
            .unwrap_err()
            .contains("not valid"));
    }
}

#[test]
#[ignore = "temporary survey"]
fn survey() {
    let mut runs: Vec<_> = std::fs::read_dir(runs_dir().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .collect();
    runs.sort();
    for dir in runs {
        let id = dir.file_name().unwrap().to_str().unwrap().to_string();
        let Ok(manifest) = load_manifest(&id) else {
            continue;
        };
        let started = std::time::Instant::now();
        let found = match exhibits_in(&dir, &manifest) {
            Ok(f) => f,
            Err(e) => {
                println!("{id} ERR {e}");
                continue;
            }
        };
        let name = manifest
            .input_path
            .rsplit('/')
            .next()
            .unwrap_or("")
            .to_string();
        let figures: Vec<_> = found.iter().filter(|e| e.kind == "figure").collect();
        let nolabel = figures
            .iter()
            .filter(|e| e.title.is_empty() || e.label.is_empty())
            .count();
        let noimage = found
            .iter()
            .filter(|e| {
                e.parts
                    .iter()
                    .all(|p| p.region.is_none() && p.rel_path.is_none())
            })
            .map(|e| format!("{}@{:?}", e.label, e.parts.first().and_then(|p| p.page)))
            .collect::<Vec<_>>();
        println!(
            "{} {:28} figs {:3} (unlabelled {:2}) tables {:3} multi {:2} noimage {:?} pdf {} {}ms",
            &id[17..25],
            name,
            figures.len(),
            nolabel,
            found.len() - figures.len(),
            found.iter().filter(|e| e.parts.len() > 1).count(),
            noimage,
            reviewed_pdf(&dir, &manifest).is_some(),
            started.elapsed().as_millis()
        );
        if let Ok(out) = std::env::var("SURVEY_OUT") {
            std::fs::write(
                format!("{out}/{id}.json"),
                serde_json::to_string_pretty(&found).unwrap(),
            )
            .unwrap();
        }
    }
}
