use super::*;

/// A one-page PDF padded with comment lines to `padding` bytes.
fn padded_pdf(padding: usize) -> Vec<u8> {
    let stream = "BT /F1 18 Tf 72 720 Td (Page) Tj ET\n";
    let objects = [
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string(),
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 4 0 R >>".to_string(),
        format!("<< /Length {} >>\nstream\n{stream}endstream", stream.len()),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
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
