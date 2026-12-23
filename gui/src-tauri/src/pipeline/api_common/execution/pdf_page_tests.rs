use super::*;

/// A one-page PDF padded with comment lines to `padding` bytes.
fn padded_pdf(padding: usize) -> Vec<u8> {
    pdf_of(1, padding)
}

/// A PDF of `pages` letter pages, padded with comment lines to `padding` bytes.
fn pdf_of(pages: usize, padding: usize) -> Vec<u8> {
    let stream = "BT /F1 18 Tf 72 720 Td (Page) Tj ET\n";
    let kids: Vec<_> = (0..pages).map(|page| format!("{} 0 R", page + 5)).collect();
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!(
            "<< /Type /Pages /Kids [{}] /Count {pages} >>",
            kids.join(" ")
        ),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    objects.extend((0..pages).map(|_| {
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 3 0 R >>".to_string()
    }));
    let mut pdf = "%PDF-1.4\n".to_string();
    let line = format!("%{}\n", "x".repeat(1022));
    while pdf.len() < padding {
        pdf.push_str(&line);
    }
    let mut offsets = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        offsets.push(pdf.len());
        pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", index + 1));
    }
    let xref = pdf.len();
    pdf.push_str(&format!(
        "xref\n0 {}\n0000000000 65535 f \n",
        objects.len() + 1
    ));
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
        objects.len() + 1
    ));
    pdf.into_bytes()
}

#[tokio::test]
async fn paging_a_large_pdf_charges_page_images_and_stages_the_file_once() {
    if std::process::Command::new("pdftoppm")
        .arg("-v")
        .output()
        .is_err()
    {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("paper.pdf");
    std::fs::write(&path, padded_pdf(12 * 1024 * 1024)).unwrap();
    let access = ToolAccess::new(&[&root.path().to_string_lossy()], None);
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let mut budget = ToolBudget::default();
    let input = serde_json::json!({"file_path": path.to_string_lossy(), "page": 1});
    for view in 0..8 {
        let result = execute_native_tool(&bus, "ReadPdfPage", &input, &mut budget, &access).await;
        match result {
            ToolResult::ImageBatch { .. } => {}
            ToolResult::Error(error) => panic!("view {view}: {error}"),
            _ => panic!("view {view}: unexpected result"),
        }
    }
    assert!(budget.read_bytes < 8 * MAX_PDF_PAGE_IMAGE_BYTES);
    assert_eq!(budget.staged_pdfs.len(), 1);
}

/// The width a JPEG states in its start-of-frame segment.
fn jpeg_width(bytes: &[u8]) -> u32 {
    let mut at = 2;
    while at + 9 < bytes.len() {
        let length = usize::from(u16::from_be_bytes([bytes[at + 2], bytes[at + 3]]));
        if matches!(bytes[at + 1], 0xC0..=0xC2) {
            return u32::from(u16::from_be_bytes([bytes[at + 7], bytes[at + 8]]));
        }
        at += 2 + length;
    }
    panic!("not a JPEG");
}

/// The installers bundle no `pdfinfo`, so the size and the end of the document
/// can't depend on a page count.
#[test]
fn a_page_view_is_the_same_with_and_without_a_page_count() {
    if std::process::Command::new("pdftoppm")
        .arg("-v")
        .output()
        .is_err()
    {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("paper.pdf");
    std::fs::write(&path, pdf_of(2, 0)).unwrap();
    for (name, count) in [("counted", Some(2)), ("uncounted", None)] {
        let view = |page: u32, large: bool| {
            let out = root.path().join(format!("{name}-{page}-{large}"));
            render_page_view(&path, &out, page, large, count)
                .map(|(image, next)| (jpeg_width(&std::fs::read(image).unwrap()), next))
        };
        assert_eq!(view(1, false), Ok((1_020, true)), "{name}");
        assert_eq!(view(2, false), Ok((1_020, false)), "{name}");
        let (width, next) = view(1, true).unwrap();
        assert!(width > 1_800 && next, "{name}: {width}");
        let past = view(3, false).unwrap_err();
        assert!(past.contains("not available"), "{name}: {past}");
    }
}

/// Reviewers open dozens of pages, so a page arrives at the size of a run's
/// own page images unless its print is too small to read there.
#[tokio::test]
async fn a_page_arrives_small_unless_the_large_one_is_asked_for() {
    if std::process::Command::new("pdftoppm")
        .arg("-v")
        .output()
        .is_err()
    {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("paper.pdf");
    std::fs::write(&path, padded_pdf(0)).unwrap();
    let access = ToolAccess::new(&[&root.path().to_string_lossy()], None);
    let bus: crate::emit::EventBus = std::sync::Arc::new(crate::emit::NullEvents);
    let mut budget = ToolBudget::default();
    let mut widths = Vec::new();
    for large in [false, true] {
        let input =
            serde_json::json!({"file_path": path.to_string_lossy(), "page": 1, "large": large});
        match execute_native_tool(&bus, "ReadPdfPage", &input, &mut budget, &access).await {
            ToolResult::ImageBatch { metadata, images } => {
                assert!(metadata.contains("\"has_next\":false"), "{metadata}");
                widths.push(jpeg_width(&STANDARD.decode(&images[0].data).unwrap()));
            }
            _ => panic!("the page was not returned"),
        }
    }
    assert_eq!(widths[0], 1_020, "letter paper at 120 dots an inch");
    assert!(widths[1] > 1_800, "{widths:?}");

    let past = serde_json::json!({"file_path": path.to_string_lossy(), "page": 2});
    match execute_native_tool(&bus, "ReadPdfPage", &past, &mut budget, &access).await {
        ToolResult::Error(error) => assert!(error.contains("not available"), "{error}"),
        _ => panic!("a page past the end was returned"),
    }
}
