//! Papers written in Word, built here as small documents.

use super::*;
use std::io::Write as _;

/// A folder whose files are bytes, some of them text.
pub(super) struct Binary {
    pub files: Vec<SourceFile>,
    pub bytes: HashMap<String, Vec<u8>>,
}

pub(super) fn binary(files: Vec<(&str, Vec<u8>)>) -> Binary {
    Binary {
        files: files
            .iter()
            .map(|(path, bytes)| SourceFile {
                path: (*path).to_owned(),
                size: bytes.len() as u64,
            })
            .collect(),
        bytes: files
            .into_iter()
            .map(|(path, bytes)| (path.to_owned(), bytes))
            .collect(),
    }
}

pub(super) fn read_binary(
    folder: &Binary,
    context: &Context,
) -> (ProjectMap, HashMap<String, Grid>) {
    let text = |path: &str| {
        let bytes = folder.bytes.get(path)?;
        String::from_utf8(bytes.clone()).ok()
    };
    let bytes = |path: &str| folder.bytes.get(path).cloned();
    read_with_bytes(
        &Folder {
            files: &folder.files,
            read: &text,
        },
        Some(&bytes),
        context,
    )
}

/// The start of a PNG file of `width` by `height` pixels; `tag` makes two
/// pictures of one size differ.
fn png(width: u32, height: u32, tag: &[u8]) -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 2, 0, 0, 0]);
    bytes.extend(tag);
    bytes
}

/// A Word document of the given parts.
pub(super) fn docx(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, bytes) in parts {
        zip.start_file(*name, zip::write::SimpleFileOptions::default())
            .expect("a part");
        zip.write_all(bytes).expect("written");
    }
    zip.finish().expect("an archive").into_inner()
}

pub(super) const NAMESPACES: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture""#;

pub(super) fn paragraph(style: &str, runs: &str) -> String {
    let style = if style.is_empty() {
        String::new()
    } else {
        format!(r#"<w:pPr><w:pStyle w:val="{style}"/></w:pPr>"#)
    };
    format!("<w:p>{style}{runs}</w:p>")
}

pub(super) fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn field(instruction: &str, result: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {instruction} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>{}<w:r><w:fldChar w:fldCharType="end"/></w:r>"#,
        run(result)
    )
}

fn picture(relation: &str, name: &str, description: &str) -> String {
    format!(
        r#"<w:r><w:drawing><wp:inline><wp:docPr id="1" name="{name}" descr="{description}"/><a:graphic><a:graphicData><pic:pic><pic:nvPicPr><pic:cNvPr id="0" name="{name}"/></pic:nvPicPr><pic:blipFill><a:blip r:embed="{relation}"/></pic:blipFill></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
}

fn cell(text: &str) -> String {
    if text.is_empty() {
        return "<w:tc><w:p/></w:tc>".into();
    }
    format!("<w:tc>{}</w:tc>", paragraph("", &run(text)))
}

fn body() -> String {
    let rows = [
        ("Outcome", "Estimate"),
        ("Employment", "-2.47"),
        ("", "(0.81)"),
    ]
    .iter()
    .map(|(a, b)| format!("<w:tr>{}{}</w:tr>", cell(a), cell(b)))
    .collect::<String>();
    let paragraphs = [
        paragraph("Title", &run("Minimum wages and teen employment")),
        paragraph("Heading1", &run("Introduction")),
        paragraph(
            "",
            &format!(
                r#"{}{}{}<w:commentRangeStart w:id="0"/>{}<w:commentRangeEnd w:id="0"/><w:r><w:commentReference w:id="0"/></w:r>"#,
                run("Employment falls by 2.47 percent, as Table 1 shows and "),
                field(r"REF _Ref1 \h", "Figure 1"),
                run(" plots. "),
                run("Wages rose."),
            ),
        ),
        paragraph(
            "",
            &format!(
                r#"{}{}<w:ins w:id="1" w:author="J. Okafor" w:date="2026-12-01T10:00:00Z">{}</w:ins><w:del w:id="2" w:author="J. Okafor" w:date="2026-12-01T10:05:00Z"><w:r><w:delText>the old words</w:delText></w:r></w:del>"#,
                run("See "),
                field(r"REF _Ref9 \h", "Error! Reference source not found."),
                run(" in the appendix"),
            ),
        ),
        paragraph("Heading1", &run("Results")),
        paragraph("", &picture("rId10", "Picture 1", "")),
        paragraph(
            "Caption",
            &format!(
                r#"<w:bookmarkStart w:id="5" w:name="_Ref1"/>{}{}<w:bookmarkEnd w:id="5"/>{}"#,
                run("Figure "),
                field(r"SEQ Figure \* ARABIC", "1"),
                run(": Teen wages"),
            ),
        ),
        paragraph("", &picture("rId11", "Picture 2", "fig_trend.png")),
        paragraph("Caption", &run("Figure 2. Employment over time")),
        paragraph("Caption", &run("Table 1: Main estimates")),
        format!("<w:tbl>{rows}</w:tbl>"),
        paragraph("", &run("TODO: add the robustness checks")),
    ]
    .concat();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NAMESPACES}><w:body>{paragraphs}</w:body></w:document>"#
    )
}

const RELATIONS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/><Relationship Id="rId10" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image1.png"/><Relationship Id="rId11" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="media/image2.png"/></Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?><w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:type="paragraph" w:styleId="Title"><w:name w:val="Title"/></w:style><w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:outlineLvl w:val="0"/></w:pPr></w:style><w:style w:type="paragraph" w:styleId="Caption"><w:name w:val="caption"/></w:style></w:styles>"#;

const COMMENTS: &str = r#"<?xml version="1.0" encoding="UTF-8"?><w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:comment w:id="0" w:author="M. Chen" w:date="2026-12-02T09:00:00Z"><w:p><w:r><w:t>Cite the survey here.</w:t></w:r></w:p></w:comment></w:comments>"#;

const CORE: &str = r#"<?xml version="1.0" encoding="UTF-8"?><cp:coreProperties xmlns:cp="http://schemas.openxmlformats.org/package/2006/metadata/core-properties" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:dcterms="http://purl.org/dc/terms/"><dc:title></dc:title><dc:creator>A. Rivera</dc:creator><cp:lastModifiedBy>J. Okafor</cp:lastModifiedBy><dcterms:modified>2026-12-03T16:45:00Z</dcterms:modified></cp:coreProperties>"#;

const APP: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Properties xmlns="http://schemas.openxmlformats.org/officeDocument/2006/extended-properties"><Pages>14</Pages></Properties>"#;

/// The figure as the script writes it now, and as Word stored it before.
fn wages() -> Vec<u8> {
    png(640, 480, b"wages")
}

fn trend_now() -> Vec<u8> {
    png(640, 480, b"trend-v2")
}

fn trend_then() -> Vec<u8> {
    png(640, 480, b"trend-v1")
}

fn word_paper() -> Vec<u8> {
    let body = body();
    let (wages, trend) = (wages(), trend_then());
    docx(&[
        ("word/document.xml", body.as_bytes()),
        ("word/_rels/document.xml.rels", RELATIONS.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
        ("word/comments.xml", COMMENTS.as_bytes()),
        ("docProps/core.xml", CORE.as_bytes()),
        ("docProps/app.xml", APP.as_bytes()),
        ("word/media/image1.png", &wages),
        ("word/media/image2.png", &trend),
    ])
}

fn word_folder() -> Binary {
    binary(vec![
        ("paper.docx", word_paper()),
        // Word's lock file while the paper is open.
        ("~$paper.docx", b"locked".to_vec()),
        ("output/fig_wages.png", wages()),
        // A copy kept by hand, with the same bytes.
        ("backup/fig_wages.png", wages()),
        ("output/fig_trend.png", trend_now()),
        (
            "code/figures.R",
            b"ggsave(\"output/fig_wages.png\")\nggsave(\"output/fig_trend.png\")\n".to_vec(),
        ),
    ])
}

fn timed() -> Context {
    times(&[
        ("code/figures.R", 10),
        ("output/fig_wages.png", 20),
        ("backup/fig_wages.png", 20),
        ("output/fig_trend.png", 20),
        ("paper.docx", 30),
    ])
}

fn numbered<'a>(map: &'a ProjectMap, kind: &str, number: &str) -> &'a Exhibit {
    map.exhibits
        .iter()
        .find(|e| e.kind == kind && e.number.as_deref() == Some(number))
        .unwrap_or_else(|| panic!("{kind} {number} in {:#?}", map.exhibits))
}

#[test]
fn reads_a_word_paper_from_its_properties_and_headings() {
    let (map, _) = read_binary(&word_folder(), &timed());
    assert_eq!(map.state, "ready");
    let paper = map.paper.as_ref().expect("a paper");
    assert_eq!(paper.root, "paper.docx");
    assert_eq!(paper.format, "word");
    assert_eq!(
        paper.title.as_deref(),
        Some("Minimum wages and teen employment")
    );
    assert_eq!(paper.authors.as_deref(), Some("A. Rivera"));
    let saved = paper.saved.as_ref().expect("its last save");
    assert_eq!(saved.at.as_deref(), Some("2026-12-03T16:45:00Z"));
    assert_eq!(saved.by.as_deref(), Some("J. Okafor"));
    assert_eq!(saved.pages, Some(14));
    // The lock file is not another paper.
    assert!(paper.others.is_empty(), "{:?}", paper.others);
    let sections: Vec<(&str, usize)> = map
        .sections
        .iter()
        .map(|s| (s.title.as_str(), s.line))
        .collect();
    assert_eq!(sections, [("Introduction", 2), ("Results", 5)]);
    assert!(paper.words > 10);
    assert_eq!(map.numbering.source, "captions");
}

#[test]
fn a_picture_with_a_files_bytes_is_that_file() {
    let (map, _) = read_binary(&word_folder(), &timed());
    let wages = numbered(&map, "figure", "1");
    assert_eq!(wages.caption.as_deref(), Some("Teen wages"));
    assert_eq!(wages.line, 6);
    // Two files have its bytes; the one a script writes is the one shown.
    let files: Vec<(&str, Option<&str>)> = wages
        .files
        .iter()
        .map(|f| (f.path.as_str(), f.copy.as_deref()))
        .collect();
    assert_eq!(files, [("output/fig_wages.png", Some("same"))]);
    assert_eq!(wages.files[0].producers[0].script, "code/figures.R");
    assert_eq!(wages.state.state, "current");
    // It sits in Results and the introduction refers to it.
    assert_eq!(wages.section.as_deref(), Some("s2"));
    assert_eq!(wages.discussed_in.as_deref(), Some("s1"));
}

#[test]
fn a_picture_named_for_a_file_with_other_bytes_is_an_older_copy() {
    let (map, _) = read_binary(&word_folder(), &timed());
    let trend = numbered(&map, "figure", "2");
    assert_eq!(trend.caption.as_deref(), Some("Employment over time"));
    assert_eq!(trend.files[0].path, "output/fig_trend.png");
    assert_eq!(trend.files[0].copy.as_deref(), Some("older"));
    assert_eq!(trend.state.state, "older_copy");
    assert_eq!(trend.state.because.as_deref(), Some("output/fig_trend.png"));

    // Pasted again: the same bytes, and nothing is older.
    let mut folder = word_folder();
    folder
        .bytes
        .insert("output/fig_trend.png".into(), trend_then());
    let (map, _) = read_binary(&folder, &timed());
    let trend = numbered(&map, "figure", "2");
    assert_eq!(trend.files[0].copy.as_deref(), Some("same"));
    assert_eq!(trend.state.state, "current");
}

#[test]
fn a_picture_stored_in_another_form_cannot_be_compared() {
    // Word kept a smaller picture than the file, so the two differ in size.
    let mut folder = word_folder();
    folder
        .bytes
        .insert("output/fig_trend.png".into(), png(1280, 960, b"trend-v2"));
    let (map, _) = read_binary(&folder, &timed());
    let trend = numbered(&map, "figure", "2");
    assert_eq!(trend.files[0].copy.as_deref(), Some("named"));
    assert_eq!(trend.state.state, "unknown");
}

#[test]
fn a_caption_may_share_its_pictures_paragraph() {
    let body = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document {NAMESPACES}><w:body>{}{}</w:body></w:document>"#,
        paragraph("Heading1", &run("Results")),
        paragraph(
            "",
            &format!(
                "{}<w:r><w:br/></w:r>{}",
                picture("rId10", "Picture 1", ""),
                run("Figure 1: Teen wages")
            ),
        ),
    );
    let wages = wages();
    let paper = docx(&[
        ("word/document.xml", body.as_bytes()),
        ("word/_rels/document.xml.rels", RELATIONS.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
        ("word/media/image1.png", &wages),
    ]);
    let folder = binary(vec![
        ("paper.docx", paper),
        ("output/fig_wages.png", wages.clone()),
    ]);
    let (map, _) = read_binary(&folder, &Context::default());
    let figure = numbered(&map, "figure", "1");
    assert_eq!(figure.caption.as_deref(), Some("Teen wages"));
    assert_eq!(figure.files[0].path, "output/fig_wages.png");
    assert_eq!(figure.files[0].copy.as_deref(), Some("same"));
}

#[test]
fn a_word_table_is_typed_in_the_paper_and_its_cells_are_read() {
    let (map, grids) = read_binary(&word_folder(), &timed());
    let table = numbered(&map, "table", "1");
    assert_eq!(table.caption.as_deref(), Some("Main estimates"));
    assert!(table.files.is_empty());
    assert_eq!(table.state.state, "in_paper");
    assert_eq!(table.discussed_in.as_deref(), Some("s1"));
    let grid = grids.values().next().expect("the table's cells");
    assert_eq!(grid.columns, ["Estimate"]);
    assert_eq!(grid.rows[0].label, "Employment");
    assert_eq!(grid.rows[1].line, 1);
    let note = map
        .numbers
        .iter()
        .find(|note| note.value == "2.47")
        .expect("the estimate is tied to the table");
    assert_eq!(note.exhibit, table.id);
    assert_eq!(note.path, "paper.docx");
    assert_eq!(note.line, 3);
}

#[test]
fn reads_broken_references_comments_and_tracked_changes() {
    let (map, _) = read_binary(&word_folder(), &timed());
    assert_eq!(map.references.len(), 1, "{:?}", map.references);
    assert_eq!(map.references[0].label, "_Ref9");
    assert_eq!(map.references[0].line, 4);
    assert!(map.references[0]
        .snippet
        .contains("Error! Reference source not found."));
    let markers: Vec<(&str, &str, Option<&str>, usize)> = map
        .markers
        .iter()
        .map(|m| {
            (
                m.kind.as_str(),
                m.text.as_str(),
                m.author.as_deref(),
                m.line,
            )
        })
        .collect();
    assert_eq!(
        markers,
        [
            ("COMMENT", "Cite the survey here.", Some("M. Chen"), 3),
            ("INSERTION", "in the appendix", Some("J. Okafor"), 4),
            ("DELETION", "the old words", Some("J. Okafor"), 4),
            ("TODO", "add the robustness checks", None, 17),
        ]
    );
    let comment = &map.markers[0];
    assert_eq!(comment.date.as_deref(), Some("2026-12-02T09:00:00Z"));
    assert_eq!(comment.section.as_deref(), Some("s1"));
    // Deleted text is not part of the paper; inserted text is.
    assert_eq!(
        map.references[0].snippet,
        "See Error! Reference source not found. in the appendix"
    );
}

#[test]
fn the_checks_speak_of_word() {
    let (map, _) = read_binary(&word_folder(), &timed());
    let found = checks::from_map(&map);
    let check = |id: &str| {
        found
            .iter()
            .find(|check| check.id == id)
            .unwrap_or_else(|| panic!("{id} in {found:#?}"))
    };
    let references = check("references");
    assert_eq!(references.status, "attention");
    assert!(references.detail.contains("Word shows"));
    let markers = check("markers");
    assert_eq!(
        markers.detail,
        "1 open comment, 2 tracked changes and 1 note in the paper."
    );
    assert_eq!(
        markers.evidence[1].text,
        "Inserted by J. Okafor: in the appendix"
    );
    let copies = check("older_copies");
    assert_eq!(copies.status, "attention");
    assert_eq!(
        copies.evidence[0].text,
        "Figure 2 holds an earlier copy of output/fig_trend.png"
    );
}

#[test]
fn without_a_byte_reader_a_word_paper_is_not_read() {
    let folder = word_folder();
    let text = |path: &str| {
        let bytes = folder.bytes.get(path)?;
        String::from_utf8(bytes.clone()).ok()
    };
    let (map, _) = read(
        &Folder {
            files: &folder.files,
            read: &text,
        },
        &Context::default(),
    );
    assert_eq!(map.state, "no_paper");
}

#[test]
fn text_word_left_broken_costs_only_itself() {
    let broken = |xml: String| {
        xml.replace("BROKEN", "\u{1}")
            .into_bytes()
            .iter()
            .map(|b| if *b == 1 { 0xFF } else { *b })
            .collect::<Vec<u8>>()
    };
    let xml = format!(
        "<w:document {NAMESPACES}><w:body>{}{}</w:body></w:document>",
        paragraph(
            "",
            &[run("a &amp; &#945;&unknown;<![CDATA[<b>]]>"), run("BROKEN")].concat()
        ),
        paragraph("", &run("after  ü")),
    );
    let body = docx::body(&broken(xml)).unwrap();
    assert!(body.paragraphs[0].text.starts_with("a & α<b>"));
    assert_eq!(body.paragraphs[1].text, "after ü");
    let comment = |id: u8, text: &str| {
        format!(
            r#"<w:comment w:id="{id}" w:author="A &lt; ü">{}</w:comment>"#,
            paragraph("", &run(text))
        )
    };
    let xml = format!(
        "<w:comments {NAMESPACES}>{}{}</w:comments>",
        comment(1, "BROKEN"),
        comment(2, "b &gt; ü")
    );
    let comments = docx::comments(&broken(xml));
    assert_eq!(comments["2"].text, "b > ü");
    assert_eq!(comments["2"].author.as_deref(), Some("A < ü"));
    let core = docx::properties(&broken(
        "<p><a:title>BROKEN</a:title><a:creator> Ana &amp; Zoë </a:creator></p>".into(),
    ));
    assert_eq!(core["creator"], "Ana & Zoë");
}
