use super::*;
use crate::pipeline::extract::structured::PaddleStructure;

/// A block with a box: left, top, right, bottom on a 1224 by 1584 page.
fn block(id: &str, label: &str, text: &str, bbox: [f64; 4]) -> PaddleStructuredBlock {
    let image = matches!(label, "chart" | "image");
    PaddleStructuredBlock {
        block_id: id.to_string(),
        role: label.to_string(),
        block_label: label.to_string(),
        markdown: if image {
            format!("<img src=\"imgs/{id}.jpg\" />")
        } else {
            text.to_string()
        },
        text: text.to_string(),
        boundary: None,
        note_marker: None,
        order: None,
        bbox: bbox.to_vec(),
        polygon: Vec::new(),
        confidence: None,
        asset_files: if image {
            vec![format!("assets/{id}.jpg")]
        } else {
            Vec::new()
        },
        raw: serde_json::Value::Null,
    }
}

fn unplaced(mut block: PaddleStructuredBlock) -> PaddleStructuredBlock {
    block.bbox.clear();
    block
}

fn page(number: u32, blocks: Vec<PaddleStructuredBlock>) -> PaddleStructuredPage {
    let markdown = blocks
        .iter()
        .filter(|block| !is_margin_label(&block.block_label))
        .map(|block| match block.asset_files.first() {
            Some(asset) => format!("![]({asset})"),
            None => block.markdown.clone(),
        })
        .collect::<Vec<_>>()
        .join("\n\n");
    PaddleStructuredPage {
        number,
        markdown,
        source_text_chars: None,
        blank_page: false,
        width: Some(1224),
        height: Some(1584),
        blocks,
    }
}

fn structure(pages: Vec<PaddleStructuredPage>) -> PaddleStructure {
    PaddleStructure {
        schema_version: 2,
        parser: "paddleocr-vl-full".into(),
        parser_version: String::new(),
        settings: serde_json::Value::Null,
        quality_notes: Vec::new(),
        pages,
    }
}

/// Four panels in two columns, read down the page in the wrong order, under
/// a caption the layout model calls `caption_label`.
fn two_by_two(caption_label: &str) -> PaddleStructuredPage {
    page(
        1,
        vec![
            block(
                "cap",
                caption_label,
                "Figure 4. Wages by region",
                [250.0, 114.0, 960.0, 143.0],
            ),
            block(
                "ha",
                "figure_title",
                "A. North",
                [320.0, 163.0, 429.0, 190.0],
            ),
            block("a", "chart", "", [163.0, 190.0, 589.0, 440.0]),
            block(
                "hb",
                "figure_title",
                "B. South",
                [721.0, 163.0, 937.0, 190.0],
            ),
            block(
                "hc",
                "figure_title",
                "C. East",
                [299.0, 459.0, 450.0, 486.0],
            ),
            block("b", "chart", "", [617.0, 195.0, 1042.0, 437.0]),
            block("c", "chart", "", [163.0, 484.0, 590.0, 735.0]),
            block(
                "hd",
                "figure_title",
                "D. West",
                [783.0, 459.0, 875.0, 486.0],
            ),
            block("d", "chart", "", [617.0, 485.0, 1042.0, 734.0]),
            block(
                "note",
                "text",
                "Notes: Invented data.",
                [120.0, 780.0, 1089.0, 830.0],
            ),
            block("n", "number", "1", [591.0, 1488.0, 620.0, 1511.0]),
        ],
    )
}

#[test]
fn a_caption_is_known_by_its_wording() {
    let read = |text: &str, labeled| {
        parse_caption(text, labeled).map(|caption| (caption.label(), caption.title))
    };
    let some = |label: &str, title: &str| Some((label.to_string(), title.to_string()));
    assert_eq!(read("Figure 4. Wages", false), some("Figure 4", "Wages"));
    assert_eq!(
        read("## **Table A1:** Means", false),
        some("Table A1", "Means")
    );
    assert_eq!(read("Fig. 2 | Growth", false), some("Figure 2", "Growth"));
    assert_eq!(read("FIGURE IV: Costs", false), some("Figure IV", "Costs"));
    assert_eq!(
        read("APPENDIX FIGURE II: Costs", false),
        some("Appendix Figure II", "Costs")
    );
    assert_eq!(
        read("Table IA.2: Tests", false),
        some("Table IA.2", "Tests")
    );
    // A title label forgives a missing separator, but a sentence is never one.
    assert_eq!(read("Figure 3 Wages", true), some("Figure 3", "Wages"));
    assert_eq!(read("Figure 3 Wages", false), None);
    assert_eq!(read("Figure 3 shows the response of wages.", true), None);
    assert_eq!(read("Figure I show here is new", true), None);
    assert_eq!(read("Comparison with Table 2", true), None);
    assert_eq!(
        read(&format!("Table 3. {}", "word ".repeat(90)), false),
        None
    );

    let caption = parse_caption(
        "Figure 5: Response to a shock $ F_{1} $ of 5\\% Notes: Bands are 90\\%.",
        true,
    )
    .unwrap();
    assert_eq!(caption.title, "Response to a shock F1 of 5%");
    assert_eq!(caption.notes, "Notes: Bands are 90%.");
}

#[test]
fn panels_headings_and_notes_join_their_figure() {
    let found = exhibits(&[two_by_two("header")]);
    let [figure] = &found[..] else {
        panic!("{found:?}");
    };
    assert_eq!(figure.id, "figure-4");
    assert_eq!(figure.full_title(), "Figure 4. Wages by region");
    assert_eq!(figure.notes, "Notes: Invented data.");
    assert!(!figure.appendix);
    let part = &figure.parts[0];
    let panels: Vec<_> = part
        .panels
        .iter()
        .map(|p| {
            (
                p.letter.as_deref().unwrap(),
                p.title.as_str(),
                p.images[0].as_str(),
            )
        })
        .collect();
    assert_eq!(
        panels,
        [
            ("A", "North", "a.jpg"),
            ("B", "South", "b.jpg"),
            ("C", "East", "c.jpg"),
            ("D", "West", "d.jpg")
        ]
    );
    // Whole: every panel and heading, without the caption or the notes.
    let [left, top, right, bottom] = part.region.unwrap();
    assert!(left < 163.0 && right > 1042.0);
    assert!((143.0..=163.0).contains(&top));
    assert!((735.0..=780.0).contains(&bottom));
    assert_eq!(image_labels(&found)["b.jpg"], "Figure 4, panel B");
}

#[test]
fn repair_restores_a_header_caption_and_the_panel_order_once() {
    let mut parsed = structure(vec![two_by_two("header")]);
    assert!(!parsed.pages[0].markdown.contains("Figure 4"));
    assert_eq!(repair(&mut parsed, &[]), 1);
    assert_eq!(
        parsed.pages[0].markdown,
        "Figure 4. Wages by region\n\nA. North\n\n![](assets/a.jpg)\n\n\
         B. South\n\n![](assets/b.jpg)\n\nC. East\n\n![](assets/c.jpg)\n\n\
         D. West\n\n![](assets/d.jpg)\n\nNotes: Invented data."
    );
    assert_eq!(parsed.pages[0].blocks[0].block_label, "figure_title");
    let once = serde_json::to_string(&parsed).unwrap();
    assert_eq!(repair(&mut parsed, &[]), 0);
    assert_eq!(serde_json::to_string(&parsed).unwrap(), once);
}

#[test]
fn ordinary_pages_are_left_alone() {
    let running_head = page(
        1,
        vec![
            block("h", "header", "Smith and Jones", [200.0, 40.0, 900.0, 60.0]),
            block(
                "p",
                "text",
                "Figure 3 shows the response.\n\n\nMore.",
                [120.0, 200.0, 1080.0, 400.0],
            ),
        ],
    );
    let mut parsed = structure(vec![running_head]);
    let before = serde_json::to_string(&parsed).unwrap();
    assert_eq!(repair(&mut parsed, &[]), 0);
    assert_eq!(serde_json::to_string(&parsed).unwrap(), before);
    assert!(exhibits(&parsed.pages).is_empty());
}

#[test]
fn a_dropped_caption_comes_back_from_the_text_layer() {
    let bare = |number| {
        page(
            number,
            vec![
                block("a", "chart", "", [160.0, 200.0, 1070.0, 700.0]),
                block(
                    "note",
                    "text",
                    "Note: Invented.",
                    [136.0, 717.0, 1084.0, 768.0],
                ),
            ],
        )
    };
    let printed = printed_captions(
        "      Figure 6:   Output after a shock\n  0.5\n\u{c}Figure 7: One\nFigure 8: Two\n\u{c}",
    );
    let mut parsed = structure(vec![bare(1), bare(2)]);
    assert_eq!(repair(&mut parsed, &printed), 1);
    assert!(parsed.pages[0]
        .markdown
        .starts_with("Figure 6: Output after a shock\n\n![]("));
    // Two candidates on page 2 cannot be told apart.
    let labels: Vec<_> = exhibits(&parsed.pages)
        .into_iter()
        .map(|exhibit| exhibit.label)
        .collect();
    assert_eq!(labels, ["Figure 6", "Image on page 2"]);
    assert_eq!(repair(&mut parsed, &printed), 0);
}

#[test]
fn captions_below_beside_and_across_kinds_find_their_images() {
    let stacked = page(
        1,
        vec![
            block("a", "image", "", [200.0, 100.0, 1000.0, 500.0]),
            block(
                "c1",
                "figure_title",
                "Figure 1: Wages",
                [400.0, 510.0, 800.0, 540.0],
            ),
            block("b", "image", "", [200.0, 700.0, 1000.0, 1100.0]),
            block(
                "c2",
                "figure_title",
                "Figure 2: Hours",
                [400.0, 1110.0, 800.0, 1140.0],
            ),
        ],
    );
    let side_by_side = page(
        2,
        vec![
            block("l", "image", "", [100.0, 100.0, 580.0, 500.0]),
            block("r", "image", "", [640.0, 100.0, 1120.0, 500.0]),
            block(
                "c3",
                "figure_title",
                "Figure 3: Left",
                [200.0, 510.0, 480.0, 540.0],
            ),
            block(
                "c4",
                "figure_title",
                "Figure 4: Right",
                [740.0, 512.0, 1020.0, 540.0],
            ),
        ],
    );
    let scanned = page(
        3,
        vec![
            block("t", "table", "a b", [100.0, 300.0, 1100.0, 900.0]),
            block(
                "c5",
                "text",
                "Figure C.1: A published table",
                [100.0, 920.0, 900.0, 950.0],
            ),
        ],
    );
    let found = exhibits(&[stacked, side_by_side, scanned]);
    let images: Vec<_> = found
        .iter()
        .map(|exhibit| {
            let images: Vec<_> = exhibit.parts[0]
                .panels
                .iter()
                .flat_map(|panel| panel.images.clone())
                .collect();
            (exhibit.label.as_str(), images.join(" "))
        })
        .collect();
    assert_eq!(
        images,
        [
            ("Figure 1", "a.jpg".to_string()),
            ("Figure 2", "b.jpg".to_string()),
            ("Figure 3", "l.jpg".to_string()),
            ("Figure 4", "r.jpg".to_string()),
            ("Figure C.1", String::new()),
        ]
    );
    assert!(found[4].appendix && found[4].parts[0].region.is_some());
}

#[test]
fn a_figure_the_parser_missed_is_the_gap_beside_its_caption() {
    let missed = page(
        1,
        vec![
            block("a", "chart", "", [322.0, 154.0, 902.0, 569.0]),
            block(
                "c8",
                "figure_title",
                "Figure 8: Rates",
                [372.0, 606.0, 849.0, 636.0],
            ),
            block(
                "n8",
                "text",
                "Note: Invented.",
                [184.0, 640.0, 1039.0, 765.0],
            ),
            block(
                "c9",
                "figure_title",
                "Figure 9: Premia",
                [480.0, 1279.0, 742.0, 1310.0],
            ),
            block(
                "n9",
                "text",
                "Note: Invented.",
                [183.0, 1318.0, 1039.0, 1442.0],
            ),
        ],
    );
    let found = exhibits(&[missed]);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].parts[0].panels[0].images, ["a.jpg"]);
    let [_, top, _, bottom] = found[1].parts[0].region.unwrap();
    assert_eq!((top, bottom), (765.0, 1279.0));
    assert!(found[1].parts[0].panels.is_empty());

    // A list of figures is captions without figures.
    let list = page(
        2,
        (1..=4)
            .map(|n| {
                let top = 100.0 * f64::from(n);
                block(
                    "e",
                    "figure_title",
                    &format!("Figure {n}: Title"),
                    [100.0, top, 900.0, top + 30.0],
                )
            })
            .collect(),
    );
    assert!(exhibits(&[list]).is_empty());
}

#[test]
fn a_crop_covers_panels_the_parser_missed() {
    // Only the right column of a two by two figure was detected.
    let half = |left_text: bool| {
        let mut blocks = vec![
            block("b", "chart", "", [625.0, 170.0, 1019.0, 437.0]),
            block("d", "chart", "", [624.0, 462.0, 1019.0, 725.0]),
            block(
                "c",
                "figure_title",
                "Figure 9: Rates",
                [478.0, 776.0, 744.0, 805.0],
            ),
        ];
        if left_text {
            blocks.push(block(
                "p",
                "text",
                "A column of text.",
                [140.0, 200.0, 580.0, 700.0],
            ));
        }
        exhibits(&[page(1, blocks)])[0].parts[0].region.unwrap()
    };
    let [left, _, right, _] = half(false);
    assert!(left < 210.0 && right > 1019.0);
    let [left, _, _, _] = half(true);
    assert!(left > 600.0, "text beside a figure is not a missed panel");

    // Two figures side by side are each centered on their own caption.
    let pair = page(
        2,
        vec![
            block("l", "image", "", [100.0, 100.0, 580.0, 500.0]),
            block(
                "cl",
                "figure_title",
                "Figure 1: Left",
                [200.0, 510.0, 480.0, 540.0],
            ),
        ],
    );
    assert!(exhibits(&[pair])[0].parts[0].region.unwrap()[2] < 600.0);
}

#[test]
fn amounts_formulas_and_section_headings_read_as_printed() {
    assert_eq!(
        plain_text(r"Costs per \$1 Million of Total Output and \$2 more"),
        "Costs per $1 Million of Total Output and $2 more"
    );
    assert_eq!(
        plain_text("Between $5 of sales and other revenue and $6"),
        "Between $5 of sales and other revenue and $6"
    );
    assert_eq!(
        plain_text(r"Shock ( $ F_{1} $ ) on $\beta_{t}$"),
        "Shock (F1) on βt"
    );
    assert_eq!(parse_panel("D.2.4. Model results"), None);
    assert_eq!(parse_panel("D. Sales"), Some(("D".into(), "Sales".into())));

    // A section heading above the caption is not the first panel's.
    let mut first = two_by_two("figure_title");
    first.blocks.remove(1);
    first.blocks.insert(
        0,
        block(
            "s",
            "paragraph_title",
            "A. Appendix Figures",
            [120.0, 70.0, 700.0, 100.0],
        ),
    );
    let found = exhibits(&[first]);
    assert_eq!(found[0].parts[0].panels[0].letter, None);
    assert!(found[0].parts[0].region.unwrap()[1] > 140.0);
}

#[test]
fn a_continued_table_is_one_exhibit_and_a_repeated_number_is_two() {
    let table = |number, title: &str| {
        page(
            number,
            vec![
                block("c", "table_title", title, [200.0, 100.0, 1000.0, 130.0]),
                block("t", "table", "x", [150.0, 150.0, 1080.0, 900.0]),
            ],
        )
    };
    let found = exhibits(&[
        table(1, "Table 3: Sources"),
        table(2, "Table 3 (continued)"),
        table(9, "Table 3: Contributions by sector"),
    ]);
    let shape: Vec<_> = found
        .iter()
        .map(|exhibit| {
            let pages: Vec<_> = exhibit.parts.iter().map(|part| part.page).collect();
            (exhibit.id.as_str(), pages)
        })
        .collect();
    assert_eq!(
        shape,
        [("table-3", vec![1, 2]), ("table-3-copy-2", vec![9])]
    );
    assert_eq!(found[0].image_stem(1), "table-3-part-2");
    assert_eq!(found[0].parts[0].tables, ["x"]);
}

#[test]
fn without_boxes_reading_order_decides_and_ties_stay_unnamed() {
    let anywhere = [0.0; 4];
    let tie = page(
        5,
        vec![
            unplaced(block("c1", "figure_title", "Figure 1: Before", anywhere)),
            unplaced(block("a", "image", "", anywhere)),
            unplaced(block("c2", "figure_title", "Figure 2: After", anywhere)),
        ],
    );
    let labels = image_labels(&exhibits(&[tie]));
    assert_eq!(labels["a.jpg"], "Image on page 5");

    // A table caption above its table, a figure caption below its figure.
    let mixed = page(
        6,
        vec![
            unplaced(block("ct", "table_title", "Table 1: Summary", anywhere)),
            unplaced(block("t", "table", "x", anywhere)),
            unplaced(block("f", "image", "", anywhere)),
            unplaced(block("cf", "figure_title", "Figure 3: Trend", anywhere)),
        ],
    );
    let found = exhibits(&[mixed]);
    assert_eq!(image_labels(&found)["f.jpg"], "Figure 3");
    assert_eq!(found[0].label, "Table 1");
    assert_eq!(found[0].parts[0].tables, ["x"]);

    let small = page(
        7,
        vec![block("logo", "image", "", [100.0, 60.0, 160.0, 120.0])],
    );
    assert!(exhibits(&[small]).is_empty());
}

#[test]
#[ignore = "temporary survey"]
fn survey_repair() {
    let root = dirs::home_dir()
        .unwrap()
        .join(".pipeline/cache/paddleocr-vl-full");
    for hash in std::fs::read_dir(root).unwrap().flatten() {
        for run in std::fs::read_dir(hash.path()).unwrap().flatten() {
            let path = run.path().join("pipeline-paddle-full-structure.json");
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let Ok(mut parsed) = serde_json::from_str::<PaddleStructure>(&text) else {
                continue;
            };
            let before: String = parsed
                .pages
                .iter()
                .map(|p| p.markdown.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let started = std::time::Instant::now();
            let changed = repair(&mut parsed, &[]);
            let ms = started.elapsed().as_millis();
            let after: String = parsed
                .pages
                .iter()
                .map(|p| p.markdown.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            let count = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).count();
            println!(
                "{} pages {} changed {changed} chars {} -> {} again {} {ms}ms",
                hash.file_name().to_string_lossy(),
                parsed.pages.len(),
                count(&before),
                count(&after),
                repair(&mut parsed, &[])
            );
            if let Ok(out) = std::env::var("SURVEY_OUT") {
                std::fs::write(
                    format!(
                        "{out}/{}-{}.before.md",
                        hash.file_name().to_string_lossy(),
                        run.file_name().to_string_lossy()
                    ),
                    before,
                )
                .unwrap();
                std::fs::write(
                    format!(
                        "{out}/{}-{}.after.md",
                        hash.file_name().to_string_lossy(),
                        run.file_name().to_string_lossy()
                    ),
                    after,
                )
                .unwrap();
            }
        }
    }
}
