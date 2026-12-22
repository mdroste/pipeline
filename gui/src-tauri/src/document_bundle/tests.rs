use super::*;

#[test]
fn docx_entry_limit_uses_bytes_actually_read() {
    let mut exact = std::io::Cursor::new(b"12345678");
    assert_eq!(
        read_docx_entry_limited(&mut exact, 8, "test entry").unwrap(),
        b"12345678"
    );

    let mut oversized = std::io::Cursor::new(b"123456789");
    let error = read_docx_entry_limited(&mut oversized, 8, "test entry").unwrap_err();
    assert!(error.contains("decompressed safety limit"), "{error}");
}

#[test]
fn docx_media_over_a_limit_is_left_out_with_a_note() {
    use std::io::Write as _;
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("oversized.docx");
    let file = fs::File::create(&path).unwrap();
    let mut archive = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for (name, bytes) in [
        ("word/media/huge.png", b"0123456789abcdefghij".as_slice()),
        ("word/media/first.png", b"12345678"),
        ("word/media/second.png", b"abcdefgh"),
        ("word/media/third.png", b"ABCD"),
    ] {
        archive.start_file(name, options).unwrap();
        archive.write_all(bytes).unwrap();
    }
    archive.finish().unwrap();

    let run = tempfile::tempdir().unwrap();
    let (added, notes) = copy_docx_media_with_limits(&path, run.path(), 16, 12, 10, 100).unwrap();
    let names: Vec<_> = added.iter().map(|(_, name, _)| name.as_str()).collect();
    assert_eq!(names, ["first.png", "third.png"]);
    assert!(added
        .iter()
        .all(|(rel_path, _, _)| run.path().join(rel_path).is_file()));
    assert_eq!(notes.len(), 2, "{notes:?}");
    assert!(notes[0].contains("word/media/huge.png"), "{notes:?}");
    assert!(
        notes[1].contains("Left out 1 Word image(s) once"),
        "{notes:?}"
    );
    assert!(fs::read_dir(run.path()).unwrap().all(|entry| !entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".pipeline-docx-media-")));
}

#[test]
fn docx_archive_entry_count_is_bounded_before_media_scan() {
    use std::io::Write as _;
    let source = tempfile::tempdir().unwrap();
    let path = source.path().join("many-entries.docx");
    let file = fs::File::create(&path).unwrap();
    let mut archive = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    for index in 0..3 {
        archive
            .start_file(format!("metadata/{index}.xml"), options)
            .unwrap();
        archive.write_all(b"x").unwrap();
    }
    archive.finish().unwrap();

    let run = tempfile::tempdir().unwrap();
    let error = copy_docx_media_with_limits(&path, run.path(), 16, 64, 10, 2).unwrap_err();
    assert!(error.contains("contains 3 entries"), "{error}");
    assert!(!run.path().read_dir().unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".pipeline-docx-media-")));
}

#[test]
fn jpeg_dimension_parser_reads_start_of_frame() {
    let bytes = [
        0xff, 0xd8, // SOI
        0xff, 0xc0, // baseline SOF
        0x00, 0x11, // segment length
        0x08, // precision
        0x04, 0xb0, // 1200px high
        0x03, 0xf0, // 1008px wide
        0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x00, 0x03, 0x11, 0x00,
    ];
    assert_eq!(jpeg_dimensions(&bytes), (Some(1008), Some(1200)));
}

/// A baseline JPEG whose frame header follows `padding` bytes of an APP1
/// segment chain, so it sits past the first read chunk when padding is large.
fn padded_jpeg(padding: usize, trailing: usize) -> Vec<u8> {
    let mut bytes = vec![0xff, 0xd8];
    let mut left = padding;
    while left > 0 {
        let len = left.min(60_000);
        bytes.extend([0xff, 0xe1]);
        bytes.extend(((len + 2) as u16).to_be_bytes());
        bytes.extend(std::iter::repeat_n(0x20, len));
        left -= len;
    }
    bytes.extend([
        0xff, 0xc0, 0x00, 0x11, 0x08, 0x04, 0xb0, 0x03, 0xf0, 0x03, 0x01, 0x22, 0x00, 0x02, 0x11,
        0x01, 0x03, 0x11, 0x01,
    ]);
    bytes.extend(std::iter::repeat_n(0x00, trailing));
    bytes.extend([0xff, 0xd9]);
    bytes
}

#[test]
fn image_dimensions_read_only_as_far_as_the_frame_header() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("page.jpg");
    for (padding, trailing, expected) in [
        (0, 2_000_000, (Some(1008), Some(1200))),
        (10_000, 0, (Some(1008), Some(1200))),
        (300_000, 10, (Some(1008), Some(1200))),
        // Past the 1 MiB bound the frame header is not found, as before.
        (1_100_000, 10, (None, None)),
    ] {
        let bytes = padded_jpeg(padding, trailing);
        fs::write(&path, &bytes).unwrap();
        assert_eq!(image_dimensions(&path), expected, "padding {padding}");
        let bounded = &bytes[..bytes.len().min(1024 * 1024)];
        assert_eq!(jpeg_dimensions(bounded), expected, "padding {padding}");
    }
    fs::write(&path, b"GIF89a\x01\x00\x01\x00 not a jpeg at all").unwrap();
    assert_eq!(image_dimensions(&path), (None, None));
    fs::write(&path, [0xff, 0xd8, 0xff]).unwrap();
    assert_eq!(image_dimensions(&path), (None, None));
}

#[test]
fn file_hashes_stream_and_match_the_whole_file_digest() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("paper.docx");
    let bytes: Vec<u8> = (0..200_003u32).map(|value| (value % 251) as u8).collect();
    fs::write(&path, &bytes).unwrap();
    assert_eq!(
        bundle::file_sha256(&path).unwrap(),
        format!("{:x}", Sha256::digest(&bytes))[..16].to_string()
    );
}

fn extraction(text: &str) -> ExtractionResult {
    ExtractionResult {
        text: text.to_string(),
        method: "llm".to_string(),
        source_path: "/tmp/paper.pdf".to_string(),
        paper_hash: "0123456789abcdef".to_string(),
        quality_notes: Vec::new(),
    }
}

#[test]
fn builds_page_and_structural_nodes() {
    let temp = tempfile::tempdir().unwrap();
    let build = build(
        &extraction(
            "<!-- PAGE 1 -->\n# Introduction\n\nText\n\n$$y=x$$\n\nFigure 1: Impulse response",
        ),
        temp.path(),
    )
    .unwrap();
    assert_eq!(build.bundle.schema_version, "1.0");
    assert!(build
        .bundle
        .nodes
        .iter()
        .any(|node| node.kind == "page_text"));
    assert!(build.bundle.nodes.iter().any(|node| node.kind == "section"));
    assert!(build
        .bundle
        .nodes
        .iter()
        .any(|node| node.kind == "equation"));
    assert!(build.bundle.nodes.iter().any(|node| node.kind == "figure"));
}

#[test]
fn an_unclosed_display_equation_does_not_swallow_the_page() {
    let temp = tempfile::tempdir().unwrap();
    let bundle = build(
        &extraction("<!-- PAGE 1 -->\n$$ y = x\n\n# Results\n\nFigure 2: Wages\n\n\\[\na\n\\]"),
        temp.path(),
    )
    .unwrap()
    .bundle;
    let equations: Vec<_> = bundle
        .nodes
        .iter()
        .filter(|node| node.kind == "equation")
        .map(|node| node.text.as_str())
        .collect();
    assert_eq!(equations, ["$$ y = x", "\\[\na\n\\]"]);
    assert!(bundle.nodes.iter().any(|node| node.kind == "section"));
    assert!(bundle.nodes.iter().any(|node| node.kind == "figure"));
}

#[test]
fn rejects_unsafe_asset_paths() {
    let mut bundle = build(&extraction("Text"), tempfile::tempdir().unwrap().path())
        .unwrap()
        .bundle;
    bundle.assets.push(DocumentAsset {
        identity: None,
        id: "bad".to_string(),
        kind: "figure".to_string(),
        label: "Bad".to_string(),
        rel_path: "../outside.png".to_string(),
        media_type: "image/png".to_string(),
        page: None,
        width: None,
        height: None,
        provenance: DocumentProvenance {
            origin_id: "origin-primary".to_string(),
            method: "test".to_string(),
            confidence: None,
        },
    });
    assert!(bundle.validate().is_err());
}

#[test]
fn markdown_view_contains_stable_node_markers() {
    let bundle = build(
        &extraction("A complete paragraph."),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let markdown = bundle.to_markdown();
    assert!(markdown.contains("DOCUMENT_NODE page_text-00001"));
    assert!(markdown.contains("A complete paragraph."));
}

#[test]
fn readable_projection_can_use_exact_text_without_page_node_duplication() {
    let mut bundle = build(
        &extraction("Compatibility text"),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    bundle.nodes.retain(|node| node.kind != "page_text");

    let markdown = bundle.to_markdown_with_text("<!-- PAGE 1 -->\nExact native text");
    assert!(markdown.contains("Exact native text"));
    assert!(!markdown.contains("DOCUMENT_NODE page_text"));
}

#[test]
fn canonical_bundle_serialization_enforces_artifact_limit() {
    let mut bundle = build(
        &extraction("Compatibility text"),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    bundle.nodes[0].text = "x".repeat(MAX_DOCUMENT_BUNDLE_BYTES);

    assert!(bundle
        .to_json_pretty()
        .unwrap_err()
        .contains("durable artifact limit"));
    assert!(bundle
        .to_jsonl()
        .unwrap_err()
        .contains("durable artifact limit"));
}

#[test]
fn model_index_enforces_direct_provider_limit() {
    let mut bundle = build(
        &extraction("Compatibility text"),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    bundle.nodes[0].kind = "equation".to_string();
    bundle.nodes[0].text = "x".repeat(MAX_MODEL_DOCUMENT_INDEX_BYTES);

    assert!(bundle.to_json_pretty().is_ok());
    let files = bundle.to_model_index_files().unwrap();
    assert!(files.len() > 1);
    assert!(files
        .iter()
        .all(|(_, text)| text.len() <= MAX_MODEL_DOCUMENT_INDEX_BYTES));
    assert!(files[0].1.contains("pipeline.document-index.paged.v1"));
}

#[test]
fn model_index_omits_duplicate_prose_but_keeps_semantic_content() {
    let bundle = build(
        &extraction("<!-- PAGE 1 -->\nA paragraph.\n\n$$y=x$$"),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let index: serde_json::Value =
        serde_json::from_str(&bundle.to_model_index_pretty().unwrap()).unwrap();
    let nodes = index["nodes"].as_array().unwrap();
    let equation = nodes
        .iter()
        .find(|node| node["kind"] == "equation")
        .unwrap();

    assert!(!nodes.iter().any(|node| node["kind"] == "page_text"));
    assert_eq!(equation["text"], "$$y=x$$");
    assert_eq!(index["format"], "pipeline.document-index.v1");
}

#[test]
fn paddle_structure_preserves_roles_exact_markdown_and_page_evidence() {
    let mut bundle = build(
        &extraction("<!-- PAGE 2 -->\nA complete paragraph."),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let structure = crate::pipeline::extract::PaddleStructure {
        schema_version: 1,
        parser: "paddleocr-vl-fast".to_string(),
        parser_version: "1.6".to_string(),
        settings: serde_json::Value::Null,
        quality_notes: Vec::new(),
        pages: vec![crate::pipeline::extract::PaddleStructuredPage {
            number: 2,
            markdown: String::new(),
            blank_page: false,
            source_text_chars: None,
            width: None,
            height: None,
            blocks: vec![
                crate::pipeline::extract::PaddleStructuredBlock {
                    block_id: "paddle-page-0002-block-0001".to_string(),
                    role: "page_header".to_string(),
                    block_label: String::new(),
                    markdown: "Running title".to_string(),
                    text: "Running title".to_string(),
                    boundary: Some("top".to_string()),
                    note_marker: None,
                    order: Some(1),
                    bbox: Vec::new(),
                    polygon: Vec::new(),
                    confidence: None,
                    asset_files: Vec::new(),
                    raw: serde_json::Value::Null,
                },
                crate::pipeline::extract::PaddleStructuredBlock {
                    block_id: "paddle-page-0002-block-0003".to_string(),
                    role: "possible_footnote".to_string(),
                    block_label: String::new(),
                    markdown: "2 A qualification with *source emphasis*.".to_string(),
                    text: "2 A qualification with source emphasis.".to_string(),
                    boundary: Some("bottom".to_string()),
                    note_marker: Some("2".to_string()),
                    order: Some(2),
                    bbox: Vec::new(),
                    polygon: Vec::new(),
                    confidence: None,
                    asset_files: Vec::new(),
                    raw: serde_json::Value::Null,
                },
            ],
        }],
    };
    add_paddle_structured_nodes(&mut bundle, &structure);

    let header = bundle
        .nodes
        .iter()
        .find(|node| node.kind == "page_header")
        .unwrap();
    assert_eq!(header.text, "Running title");
    assert_eq!(header.provenance.confidence, Some(0.8));
    let possible = bundle
        .nodes
        .iter()
        .find(|node| node.kind == "possible_footnote")
        .unwrap();
    assert_eq!(possible.number.as_deref(), Some("2"));
    assert_eq!(possible.provenance.confidence, Some(0.6));
    let representation = possible
        .representations
        .iter()
        .find(|representation| representation.format == "paddle_block")
        .unwrap();
    assert_eq!(
        representation.content["markdown"],
        "2 A qualification with *source emphasis*."
    );
}

#[test]
fn figure_images_are_named_and_a_caption_leads_to_the_whole_figure() {
    let run = tempfile::tempdir().unwrap();
    let figures = run.path().join("artifacts/figures");
    fs::create_dir_all(&figures).unwrap();
    for name in ["figure-4.png", "page-0001-a.jpg", "page-0001-b.jpg"] {
        fs::write(figures.join(name), b"image").unwrap();
    }
    let mut bundle = build(&extraction("<!-- PAGE 1 -->\nText"), run.path())
        .unwrap()
        .bundle;
    let block = |id: &str, label: &str, text: &str, bbox: [f64; 4], asset: Option<&str>| {
        serde_json::json!({
            "block_id": id, "role": label, "block_label": label, "markdown": text,
            "text": text, "bbox": bbox,
            "asset_files": asset.map(|name| format!("assets/{name}")).into_iter().collect::<Vec<_>>(),
        })
    };
    let structure: crate::pipeline::extract::PaddleStructure =
        serde_json::from_value(serde_json::json!({
            "schema_version": 2, "parser": "paddleocr-vl-full",
            "pages": [{ "number": 1, "width": 1224, "height": 1584, "blocks": [
                block("cap", "figure_title", "Figure 4. Wages", [250.0, 100.0, 960.0, 130.0], None),
                block("ha", "figure_title", "A. North", [300.0, 150.0, 440.0, 180.0], None),
                block("a", "chart", "", [160.0, 190.0, 590.0, 440.0], Some("page-0001-a.jpg")),
                block("hb", "figure_title", "B. South", [760.0, 150.0, 900.0, 180.0], None),
                block("b", "chart", "", [617.0, 190.0, 1042.0, 440.0], Some("page-0001-b.jpg")),
            ]}],
        }))
        .unwrap();
    add_paddle_structured_nodes(&mut bundle, &structure);

    let labels: Vec<_> = bundle
        .assets
        .iter()
        .map(|asset| (asset.label.as_str(), asset.page))
        .collect();
    assert_eq!(
        labels,
        [
            ("Figure 4. Wages", Some(1)),
            ("Figure 4, panel A", Some(1)),
            ("Figure 4, panel B", Some(1))
        ]
    );
    let caption = bundle.nodes.iter().find(|n| n.text == "Figure 4. Wages");
    assert_eq!(caption.unwrap().asset_ids, [bundle.assets[0].id.clone()]);
    assert!(bundle
        .nodes
        .iter()
        .any(|node| node.label.as_deref() == Some("Figure 4, panel B: South on page 1")));
    bundle.validate().unwrap();

    // Reviewers get the whole figure in the list, not its pieces as well.
    let list = bundle.to_markdown();
    assert!(list.contains("Figure 4. Wages (page 1) — `artifacts/figures/figure-4.png`"));
    assert!(!list.contains("page-0001-a.jpg"));
}

#[test]
fn withheld_image_text_stays_labeled_and_cannot_be_quoted() {
    use crate::pipeline::analyzers::quotes::{verify_evidence, DocumentIndex, NOT_FOUND, VERIFIED};

    let notice = "[Image text withheld as unverified.]";
    let mut bundle = build(
        &extraction(&format!(
            "<!-- PAGE 1 -->\nThe response peaks after a year.\n\n{notice}"
        )),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let structure = crate::pipeline::extract::PaddleStructure {
        schema_version: 2,
        parser: "paddleocr-vl-full".to_string(),
        parser_version: "3.7.0".to_string(),
        settings: serde_json::Value::Null,
        quality_notes: Vec::new(),
        pages: vec![crate::pipeline::extract::PaddleStructuredPage {
            number: 1,
            markdown: notice.to_string(),
            blank_page: false,
            source_text_chars: None,
            width: Some(1224),
            height: Some(1584),
            blocks: vec![crate::pipeline::extract::PaddleStructuredBlock {
                block_id: "paddle-full-page-0001-block-1".to_string(),
                role: "image".to_string(),
                block_label: "image".to_string(),
                markdown: notice.to_string(),
                text: notice.to_string(),
                boundary: None,
                note_marker: None,
                order: Some(1),
                bbox: vec![321.0, 157.0, 908.0, 570.0],
                polygon: Vec::new(),
                confidence: Some(0.87),
                asset_files: Vec::new(),
                raw: serde_json::json!({
                    "block_content": notice,
                    "unverified_image_text": "Month | Baseline\n1 | -0.1\n5 | -0.8",
                }),
            }],
        }],
    };
    add_paddle_structured_nodes(&mut bundle, &structure);

    let index = bundle.to_model_index_pretty().unwrap();
    assert!(index.contains("\"unverified_image_text\": \"Month | Baseline"));

    let index = DocumentIndex::from_bundle(&bundle);
    let status = |quote: &str| {
        let evidence = crate::models::FindingEvidence {
            evidence_type: "document".to_string(),
            quote: quote.to_string(),
            page: Some(1),
            ..Default::default()
        };
        verify_evidence(&index, &evidence, &mut |_| None).status
    };
    assert_eq!(status("Month | Baseline"), NOT_FOUND);
    assert_eq!(status("5 | -0.8"), NOT_FOUND);
    assert_eq!(status("The response peaks after a year."), VERIFIED);
}

#[test]
fn full_paddle_structure_preserves_layout_semantics_and_merges_formula_numbers() {
    let mut bundle = build(
        &extraction("<!-- PAGE 1 -->\n# Results\n\nA table follows."),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let block =
        |id: &str, label: &str, markdown: &str, order: u32, confidence: f32, bbox: [f64; 4]| {
            crate::pipeline::extract::PaddleStructuredBlock {
                block_id: id.to_string(),
                role: label.to_string(),
                block_label: label.to_string(),
                markdown: markdown.to_string(),
                text: markdown.trim_start_matches('#').trim().to_string(),
                boundary: None,
                note_marker: None,
                order: Some(order),
                bbox: bbox.to_vec(),
                polygon: Vec::new(),
                confidence: Some(confidence),
                asset_files: Vec::new(),
                raw: serde_json::json!({ "block_order": order }),
            }
        };
    let structure = crate::pipeline::extract::PaddleStructure {
        schema_version: 2,
        parser: "paddleocr-vl-full".to_string(),
        parser_version: "3.7.0".to_string(),
        settings: serde_json::json!({ "merge_tables": true, "relevel_titles": true }),
        quality_notes: Vec::new(),
        pages: vec![crate::pipeline::extract::PaddleStructuredPage {
            number: 1,
            markdown: "# Results\n\n## Baseline\n\n| x | y |".to_string(),
            blank_page: false,
            source_text_chars: None,
            width: Some(1200),
            height: Some(1600),
            blocks: vec![
                block(
                    "title",
                    "doc_title",
                    "# Results",
                    1,
                    0.98,
                    [50.0, 20.0, 800.0, 60.0],
                ),
                block(
                    "subtitle",
                    "paragraph_title",
                    "## Baseline",
                    2,
                    0.94,
                    [50.0, 80.0, 600.0, 110.0],
                ),
                block(
                    "table",
                    "table",
                    "| x | y |\n|---|---|\n|1|2|",
                    3,
                    0.91,
                    [50.0, 140.0, 900.0, 300.0],
                ),
                block(
                    "formula",
                    "formula",
                    r"$$y=\beta x$$",
                    4,
                    0.89,
                    [250.0, 340.0, 750.0, 380.0],
                ),
                block(
                    "formula-number",
                    "formula_number",
                    "(1)",
                    5,
                    0.96,
                    [1050.0, 342.0, 1100.0, 378.0],
                ),
                block(
                    "caption",
                    "vision_footnote",
                    "Figure 1. Fit",
                    6,
                    0.87,
                    [50.0, 420.0, 600.0, 450.0],
                ),
                block(
                    "orphan-number",
                    "formula_number",
                    "(99)",
                    7,
                    0.82,
                    [1050.0, 500.0, 1100.0, 530.0],
                ),
                block(
                    "prose",
                    "text",
                    "Not an equation",
                    8,
                    0.90,
                    [50.0, 500.0, 700.0, 535.0],
                ),
                block(
                    "leading-number",
                    "formula_number",
                    r"$[A.2]$",
                    9,
                    0.95,
                    [1050.0, 602.0, 1100.0, 638.0],
                ),
                block(
                    "formula-2",
                    "display_formula",
                    r"$$z=\gamma x$$",
                    10,
                    0.88,
                    [250.0, 600.0, 750.0, 640.0],
                ),
            ],
        }],
    };
    add_paddle_structured_nodes(&mut bundle, &structure);

    let title = bundle
        .nodes
        .iter()
        .find(|node| node.text == "Results" && node.provenance.method == "paddleocr-vl-full")
        .unwrap();
    let subtitle = bundle
        .nodes
        .iter()
        .find(|node| node.text == "Baseline" && node.provenance.method == "paddleocr-vl-full")
        .unwrap();
    let table = bundle
        .nodes
        .iter()
        .find(|node| node.kind == "table")
        .unwrap();
    let equations: Vec<&DocumentNode> = bundle
        .nodes
        .iter()
        .filter(|node| node.kind == "equation" && node.provenance.method == "paddleocr-vl-full")
        .collect();
    let equation = equations[0];
    let caption = bundle
        .nodes
        .iter()
        .find(|node| node.text == "Figure 1. Fit")
        .unwrap();
    assert_eq!(title.kind, "section");
    assert_eq!(subtitle.parent_id.as_deref(), Some(title.id.as_str()));
    assert_eq!(table.parent_id.as_deref(), Some(subtitle.id.as_str()));
    assert_eq!(equations.len(), 2);
    assert_eq!(equations[0].number.as_deref(), Some("1"));
    assert_eq!(equations[1].number.as_deref(), Some("A.2"));
    assert_eq!(equations[0].representations.len(), 2);
    assert_eq!(equations[1].representations.len(), 2);
    assert_eq!(
        equations[0].representations[1].content["block_label"],
        "formula_number"
    );
    assert!(bundle.nodes.iter().any(|node| {
        node.kind == "text_block"
            && node.text == "(99)"
            && node.provenance.method == "paddleocr-vl-full"
    }));
    assert_eq!(equation.provenance.method, "paddleocr-vl-full");
    assert_eq!(caption.kind, "caption");
    assert_eq!(table.provenance.confidence, Some(0.91));
    assert_eq!(table.representations[0].content["bbox"][0], 50.0);
    // Parser settings are recorded once, not on every block.
    let parser = bundle.origins[0].parser.as_ref().unwrap();
    assert_eq!(parser["parser_settings"]["merge_tables"], true);
    assert_eq!(parser["parser_version"], "3.7.0");
    assert!(table.representations[0].content.get("parser").is_none());
    // Markdown that only repeats the node's text is not stored twice; a
    // formula number's own Markdown is kept beside its equation.
    assert!(equation.representations[0]
        .content
        .get("markdown")
        .is_none());
    assert_eq!(title.representations[0].content["markdown"], "# Results");
    assert_eq!(equation.representations[1].content["markdown"], "(1)");
}

#[test]
fn a_paddle_block_keeps_raw_fields_only_once() {
    let mut bundle = build(
        &extraction("<!-- PAGE 1 -->\nText."),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let markdown = "Plain *text*.";
    let structure = crate::pipeline::extract::PaddleStructure {
        schema_version: 2,
        parser: "paddleocr-vl-full".to_string(),
        parser_version: "3.7.0".to_string(),
        settings: serde_json::json!({ "merge_tables": true }),
        quality_notes: Vec::new(),
        pages: vec![crate::pipeline::extract::PaddleStructuredPage {
            number: 1,
            markdown: markdown.to_string(),
            blank_page: false,
            source_text_chars: None,
            width: None,
            height: None,
            blocks: vec![crate::pipeline::extract::PaddleStructuredBlock {
                block_id: "block".to_string(),
                role: "text".to_string(),
                block_label: "text".to_string(),
                markdown: markdown.to_string(),
                text: "Plain text.".to_string(),
                boundary: None,
                note_marker: None,
                order: Some(1),
                bbox: Vec::new(),
                polygon: Vec::new(),
                confidence: None,
                asset_files: Vec::new(),
                raw: serde_json::json!({
                    "block_content": markdown,
                    "block_label": "text",
                    "block_bbox": [1, 2, 3, 4],
                }),
            }],
        }],
    };
    add_paddle_structured_nodes(&mut bundle, &structure);
    let node = bundle
        .nodes
        .iter()
        .find(|node| node.provenance.method == "paddleocr-vl-full")
        .unwrap();
    let content = &node.representations[0].content;
    assert_eq!(content["markdown"], markdown);
    assert_eq!(
        content["raw"],
        serde_json::json!({ "block_bbox": [1, 2, 3, 4] })
    );
}

#[test]
fn paddle_formula_numbers_require_unambiguous_page_geometry() {
    let mut bundle = build(
        &extraction("<!-- PAGE 1 -->\nEquations."),
        tempfile::tempdir().unwrap().path(),
    )
    .unwrap()
    .bundle;
    let block =
        |id: &str, label: &str, markdown: &str, order: u32, confidence: f32, bbox: [f64; 4]| {
            crate::pipeline::extract::PaddleStructuredBlock {
                block_id: id.to_string(),
                role: label.to_string(),
                block_label: label.to_string(),
                markdown: markdown.to_string(),
                text: markdown.to_string(),
                boundary: None,
                note_marker: None,
                order: Some(order),
                bbox: bbox.to_vec(),
                polygon: Vec::new(),
                confidence: Some(confidence),
                asset_files: Vec::new(),
                raw: serde_json::Value::Null,
            }
        };
    let structure = crate::pipeline::extract::PaddleStructure {
        schema_version: 2,
        parser: "paddleocr-vl-full".to_string(),
        parser_version: "3.7.0".to_string(),
        settings: serde_json::Value::Null,
        quality_notes: Vec::new(),
        pages: vec![crate::pipeline::extract::PaddleStructuredPage {
            number: 1,
            markdown: String::new(),
            blank_page: false,
            source_text_chars: None,
            width: Some(1200),
            height: Some(1600),
            blocks: vec![
                // Reading-order-leading number for the left column.
                block(
                    "left-number",
                    "formula_number",
                    "(1)",
                    1,
                    0.96,
                    [480.0, 100.0, 520.0, 130.0],
                ),
                block(
                    "left-equation",
                    "formula",
                    "$$a=1$$",
                    2,
                    0.94,
                    [50.0, 98.0, 440.0, 132.0],
                ),
                block(
                    "right-equation",
                    "formula",
                    "$$b=2$$",
                    3,
                    0.93,
                    [650.0, 98.0, 1040.0, 132.0],
                ),
                // Reading-order-trailing number for the right column.
                block(
                    "right-number",
                    "formula_number",
                    "(2)",
                    4,
                    0.95,
                    [1070.0, 100.0, 1110.0, 130.0],
                ),
                block(
                    "orphan",
                    "formula_number",
                    "(77)",
                    5,
                    0.90,
                    [1070.0, 250.0, 1110.0, 280.0],
                ),
                block(
                    "intervening-prose",
                    "text",
                    "An unrelated number follows.",
                    6,
                    0.90,
                    [50.0, 245.0, 600.0, 285.0],
                ),
                block(
                    "low-confidence-equation",
                    "formula",
                    "$$c=3$$",
                    7,
                    0.92,
                    [650.0, 300.0, 1040.0, 332.0],
                ),
                block(
                    "low-confidence-number",
                    "formula_number",
                    "(8)",
                    8,
                    0.20,
                    [1070.0, 301.0, 1110.0, 331.0],
                ),
                block(
                    "ambiguous-left",
                    "formula",
                    "$$d=4$$",
                    9,
                    0.92,
                    [50.0, 400.0, 400.0, 432.0],
                ),
                block(
                    "ambiguous-number",
                    "formula_number",
                    "(9)",
                    10,
                    0.95,
                    [575.0, 401.0, 625.0, 431.0],
                ),
                block(
                    "ambiguous-right",
                    "formula",
                    "$$e=5$$",
                    11,
                    0.92,
                    [800.0, 400.0, 1150.0, 432.0],
                ),
            ],
        }],
    };

    add_paddle_structured_nodes(&mut bundle, &structure);

    let equation = |text: &str| {
        bundle
            .nodes
            .iter()
            .find(|node| node.kind == "equation" && node.text == text)
            .unwrap()
    };
    assert_eq!(equation("$$a=1$$").number.as_deref(), Some("1"));
    assert_eq!(equation("$$b=2$$").number.as_deref(), Some("2"));
    for text in ["$$c=3$$", "$$d=4$$", "$$e=5$$"] {
        assert_eq!(equation(text).number.as_deref(), None, "{text}");
    }
    for number in ["(77)", "(8)", "(9)"] {
        assert!(bundle.nodes.iter().any(|node| {
            node.kind == "text_block"
                && node.text == number
                && node.provenance.method == "paddleocr-vl-full"
        }));
    }
}

#[test]
fn docx_preserves_tables_equations_and_media() {
    use std::io::Write as _;
    let source_dir = tempfile::tempdir().unwrap();
    let path = source_dir.path().join("paper.docx");
    let file = fs::File::create(&path).unwrap();
    let mut archive = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("word/document.xml", options).unwrap();
    archive
            .write_all(
                br#"<?xml version="1.0" encoding="UTF-8"?>
                <w:document xmlns:w="w" xmlns:m="m"><w:body>
                  <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Introduction</w:t></w:r></w:p>
                  <w:p><w:r><w:t>Aggregate output falls.</w:t></w:r><m:oMath><m:r><m:t>y_t=x_t</m:t></m:r></m:oMath></w:p>
                  <w:tbl><w:tr><w:tc><w:p><w:r><w:t>Variable</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>Estimate</w:t></w:r></w:p></w:tc></w:tr>
                  <w:tr><w:tc><w:p><w:r><w:t>Output</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>-0.2</w:t></w:r></w:p></w:tc></w:tr></w:tbl>
                </w:body></w:document>"#,
            )
            .unwrap();
    archive
        .start_file("word/media/image1.png", options)
        .unwrap();
    let mut png = vec![0u8; 24];
    png[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    png[16..20].copy_from_slice(&640u32.to_be_bytes());
    png[20..24].copy_from_slice(&480u32.to_be_bytes());
    archive.write_all(&png).unwrap();
    archive.finish().unwrap();

    let text = extract_docx_text(&path).unwrap();
    assert!(text.contains("# Introduction"));
    assert!(text.contains("| Variable | Estimate |"));

    let run = tempfile::tempdir().unwrap();
    let build = build(
        &ExtractionResult {
            text,
            method: "docx".to_string(),
            source_path: path.to_string_lossy().to_string(),
            paper_hash: "0123456789abcdef".to_string(),
            quality_notes: Vec::new(),
        },
        run.path(),
    )
    .unwrap();
    assert!(build.bundle.nodes.iter().any(|node| {
        node.kind == "equation"
            && node
                .representations
                .iter()
                .any(|representation| representation.format == "omml")
    }));
    assert!(build.bundle.nodes.iter().any(|node| {
        node.kind == "table"
            && node
                .representations
                .iter()
                .any(|representation| representation.format == "grid")
    }));
    assert_eq!(build.bundle.assets.len(), 1);
    assert_eq!(build.bundle.assets[0].width, Some(640));
}

#[test]
fn docx_appends_substantive_footnotes_and_endnotes() {
    use std::io::Write as _;
    let source_dir = tempfile::tempdir().unwrap();
    let path = source_dir.path().join("paper.docx");
    let file = fs::File::create(&path).unwrap();
    let mut archive = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default();
    archive.start_file("word/document.xml", options).unwrap();
    archive
        .write_all(
            br#"<w:document xmlns:w="w"><w:body>
              <w:p><w:r><w:t>Body text.</w:t></w:r></w:p>
            </w:body></w:document>"#,
        )
        .unwrap();
    archive.start_file("word/footnotes.xml", options).unwrap();
    archive
        .write_all(
            br#"<w:footnotes xmlns:w="w">
              <w:footnote w:type="separator" w:id="-1"><w:p><w:r><w:t>sep</w:t></w:r></w:p></w:footnote>
              <w:footnote w:type="continuationSeparator" w:id="0"><w:p/></w:footnote>
              <w:footnote w:id="2"><w:p><w:r><w:t>See the appendix.</w:t></w:r></w:p></w:footnote>
              <w:footnote w:id="3"><w:p><w:r><w:t>Second</w:t></w:r></w:p><w:p><w:r><w:t>note.</w:t></w:r></w:p></w:footnote>
            </w:footnotes>"#,
        )
        .unwrap();
    // Endnotes part with separator stubs only: no section is emitted.
    archive.start_file("word/endnotes.xml", options).unwrap();
    archive
        .write_all(
            br#"<w:endnotes xmlns:w="w">
              <w:endnote w:type="separator" w:id="-1"><w:p/></w:endnote>
            </w:endnotes>"#,
        )
        .unwrap();
    archive.finish().unwrap();

    let text = extract_docx_text(&path).unwrap();
    assert!(text.contains("Body text."));
    assert!(text.contains("## Footnotes"));
    assert!(text.contains("1. See the appendix."));
    assert!(text.contains("2. Second note."));
    assert!(!text.contains("sep"), "separator stubs are not notes");
    assert!(!text.contains("## Endnotes"));
}

#[test]
fn asset_links_require_label_or_page_evidence() {
    let temp = tempfile::tempdir().unwrap();
    let extraction = ExtractionResult {
        text: "# Test".into(),
        method: "text".into(),
        source_path: "paper.md".into(),
        paper_hash: "fixture".into(),
        quality_notes: vec![],
    };
    let mut bundle = build(&extraction, temp.path()).unwrap().bundle;
    for number in 1..=4 {
        bundle.assets.push(DocumentAsset {
            identity: None,
            id: format!("asset-{number}"),
            kind: "figure".into(),
            label: format!("Figure {number}"),
            rel_path: format!("{number}.png"),
            media_type: "image/png".into(),
            page: None,
            width: None,
            height: None,
            provenance: DocumentProvenance {
                origin_id: "fixture".into(),
                method: "fixture".into(),
                confidence: None,
            },
        });
    }
    assert_eq!(closest_assets(&bundle, "figure", None, "4"), ["asset-4"]);
    assert!(closest_assets(&bundle, "figure", None, "40").is_empty());
    for asset in &mut bundle.assets {
        asset.label = "Unlabelled image".into();
    }
    assert!(closest_assets(&bundle, "figure", None, "4").is_empty());
}

#[test]
fn every_form_of_includegraphics_names_its_figure() {
    let project = tempfile::tempdir().unwrap();
    for name in ["a.png", "b.png", "c.png", "d.png", "e.png", "f.png"] {
        fs::write(project.path().join(name), b"image").unwrap();
    }
    let mut source = extraction(
        r"\includegraphics{a.png} \includegraphics*{b.png} \includegraphics [width=2in] {c.png} \includegraphics*[scale=1]{d.png} \includegraphics<2>[width=2in]{e.png} \includegraphics[scale=1]<3->{f.png}",
    );
    source.source_path = project.path().join("main.tex").display().to_string();
    let run = tempfile::tempdir().unwrap();
    let copied = copy_tex_assets(&source, run.path()).unwrap();
    assert_eq!(copied.len(), 6, "{copied:?}");
}

#[test]
fn a_latex_figure_links_exactly_the_images_it_names() {
    let project = tempfile::tempdir().unwrap();
    fs::create_dir(project.path().join("figures")).unwrap();
    for name in ["figures/fig1.png", "fig1.png", "fig10.png"] {
        fs::write(project.path().join(name), b"image").unwrap();
    }
    let mut source = extraction(concat!(
        r"\begin{figure}\includegraphics{figures/fig1}\caption{Nested}\end{figure}",
        r"\begin{figure}\includegraphics{fig1}\caption{Short}\end{figure}",
        r"\begin{figure}\includegraphics{fig10.png}\includegraphics{fig1}\caption{Pair}\end{figure}",
    ));
    source.method = "latex".into();
    source.source_path = project.path().join("main.tex").display().to_string();
    let run = tempfile::tempdir().unwrap();
    let bundle = build(&source, run.path()).unwrap().bundle;
    let linked = |caption: &str| -> Vec<String> {
        let figure = bundle
            .nodes
            .iter()
            .find(|node| node.kind == "figure" && node.text == caption)
            .unwrap();
        let assets = bundle.asset_map();
        figure
            .asset_ids
            .iter()
            .map(|id| {
                assets[id.as_str()]
                    .rel_path
                    .rsplit('/')
                    .next()
                    .unwrap()
                    .to_string()
            })
            .collect()
    };
    assert_eq!(linked("Nested"), ["001_fig1.png"]);
    assert_eq!(linked("Short"), ["002_fig1.png"]);
    assert_eq!(linked("Pair"), ["003_fig10.png", "002_fig1.png"]);
}

#[test]
fn latex_folder_and_file_choose_the_same_companion_pdf() {
    let project = tempfile::tempdir().unwrap();
    let main = project.path().join("talk.tex");
    fs::write(
        &main,
        r"\documentclass{article}\begin{document}Text\end{document}",
    )
    .unwrap();
    assert!(companion_pdf(project.path().to_str().unwrap()).is_none());
    for name in ["main.pdf", "paper.pdf", "talk.pdf"] {
        fs::write(project.path().join(name), b"pdf fixture").unwrap();
        assert_eq!(
            companion_pdf(project.path().to_str().unwrap()),
            companion_pdf(main.to_str().unwrap())
        );
        assert_eq!(
            companion_pdf(project.path().to_str().unwrap()),
            Some(project.path().join(name))
        );
    }
}
