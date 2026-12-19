//! Page previews and page-image rendering against real Poppler, skipped when
//! pdftoppm or pdfinfo is not installed.

use super::super::rendering::render_span_with_count;
use super::*;

fn poppler_available() -> bool {
    ["pdftoppm", "pdfinfo"]
        .iter()
        .all(|tool| find_command(tool).is_some())
}

/// A PDF with `pages` text pages, each labelled with its number.
fn numbered_pdf(pages: usize) -> Vec<u8> {
    let page_ids: Vec<usize> = (0..pages).map(|index| 4 + 2 * index).collect();
    let kids = page_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");
    let mut objects = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".to_string(),
        format!("<< /Type /Pages /Kids [{kids}] /Count {pages} >>"),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_string(),
    ];
    for index in 0..pages {
        let content_id = 5 + 2 * index;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        let stream = format!("BT /F1 48 Tf 72 600 Td (Page {}) Tj ET\n", index + 1);
        objects.push(format!(
            "<< /Length {} >>\nstream\n{stream}endstream",
            stream.len()
        ));
    }
    let mut pdf = "%PDF-1.4\n".to_string();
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

fn write_pdf(root: &Path, pages: usize) -> PathBuf {
    let path = root.join(format!("doc-{pages}.pdf"));
    fs::write(&path, numbered_pdf(pages)).unwrap();
    path
}

fn listed(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_single_page_preview_renders_only_that_page_and_reads_the_count() {
    if !poppler_available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let pdf = write_pdf(root.path(), 3);
    assert_eq!(pdf_page_count(&pdf), Some(3));

    let first = root.path().join("first");
    let preview = render_pdf_page_span(&pdf, &first, 1, PreviewSpan::Single, None).unwrap();
    assert_eq!(listed(&first), vec![preview.name.clone()]);
    assert!(preview.has_next);
    assert!(preview.next_name.is_none());
    assert!(!preview.next_has_next);
    assert_eq!(preview.page_count, Some(3));

    let last = root.path().join("last");
    let preview = render_pdf_page_span(&pdf, &last, 3, PreviewSpan::Single, Some(3)).unwrap();
    assert_eq!(listed(&last).len(), 1);
    assert!(!preview.has_next);

    let past = root.path().join("past");
    let Err(error) = render_pdf_page_span(&pdf, &past, 4, PreviewSpan::Single, Some(3)) else {
        panic!("page 4 of 3 rendered");
    };
    assert!(
        error.contains("pdftoppm failed to render PDF page 4"),
        "{error}"
    );
}

#[test]
fn a_prefetching_preview_renders_two_pages_and_knows_what_follows() {
    if !poppler_available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let pdf = write_pdf(root.path(), 3);

    let first = root.path().join("first");
    let preview = render_pdf_page_span(&pdf, &first, 1, PreviewSpan::WithNext, None).unwrap();
    assert_eq!(listed(&first).len(), 2);
    assert!(preview.has_next);
    assert!(preview.next_name.is_some());
    assert!(preview.next_has_next);

    let second_to_last = root.path().join("second");
    let preview =
        render_pdf_page_span(&pdf, &second_to_last, 2, PreviewSpan::WithNext, None).unwrap();
    assert_eq!(listed(&second_to_last).len(), 2);
    assert!(preview.has_next);
    assert!(preview.next_name.is_some());
    assert!(!preview.next_has_next);

    let last = root.path().join("last");
    let preview = render_pdf_page_span(&pdf, &last, 3, PreviewSpan::WithNext, None).unwrap();
    assert!(!preview.has_next);
    assert!(preview.next_name.is_none());
    assert!(!preview.next_has_next);

    let single = write_pdf(root.path(), 1);
    let only = root.path().join("only");
    let preview = render_pdf_page_span(&single, &only, 1, PreviewSpan::WithNext, None).unwrap();
    assert!(!preview.has_next);
    assert!(preview.next_name.is_none());
}

#[test]
fn without_a_page_count_previews_probe_like_before() {
    if !poppler_available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let pdf = write_pdf(root.path(), 3);
    for (page, span, rendered, has_next, next_has_next) in [
        (1, PreviewSpan::Single, 2, true, false),
        (3, PreviewSpan::Single, 1, false, false),
        (1, PreviewSpan::WithNext, 3, true, true),
        (2, PreviewSpan::WithNext, 2, true, false),
    ] {
        let out = root.path().join(format!("probe-{page}-{span:?}"));
        let preview = render_span_with_count(&pdf, &out, page, span, None).unwrap();
        assert_eq!(listed(&out).len(), rendered, "page {page} {span:?}");
        assert_eq!(preview.has_next, has_next, "page {page} {span:?}");
        assert_eq!(preview.next_has_next, next_has_next, "page {page} {span:?}");
        assert_eq!(
            preview.next_name.is_some(),
            span == PreviewSpan::WithNext && has_next
        );
        assert_eq!(preview.page_count, None);
    }
}

#[test]
fn a_span_preview_has_the_same_pixels_as_the_three_page_preview() {
    if !poppler_available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    let pdf = write_pdf(root.path(), 4);
    // Without a page count, the span renders pages 2–4 in one pdftoppm call,
    // the range every preview used to render.
    let legacy_dir = root.path().join("legacy");
    let legacy = render_span_with_count(&pdf, &legacy_dir, 2, PreviewSpan::WithNext, None).unwrap();
    assert_eq!(listed(&legacy_dir).len(), 3);
    assert!(legacy.has_next && legacy.next_has_next);
    let span_dir = root.path().join("span");
    let span = render_pdf_page_span(&pdf, &span_dir, 2, PreviewSpan::WithNext, None).unwrap();
    assert_eq!(legacy.has_next, span.has_next);
    assert_eq!(legacy.next_has_next, span.next_has_next);
    assert_eq!(
        fs::read(legacy_dir.join(&legacy.name)).unwrap(),
        fs::read(span_dir.join(&span.name)).unwrap()
    );
    assert_eq!(
        fs::read(legacy_dir.join(legacy.next_name.unwrap())).unwrap(),
        fs::read(span_dir.join(span.next_name.unwrap())).unwrap()
    );
}

#[test]
fn page_image_ranges_split_long_documents_into_contiguous_runs() {
    use super::super::rendering::page_image_ranges;
    assert_eq!(page_image_ranges(301, None, 4), None);
    assert_eq!(page_image_ranges(301, Some(8), 4), None);
    assert_eq!(page_image_ranges(301, Some(71), 1), None);
    assert_eq!(
        page_image_ranges(301, Some(71), 4),
        Some(vec![(1, 18), (19, 36), (37, 54), (55, 71)])
    );
    assert_eq!(
        page_image_ranges(301, Some(9), 2),
        Some(vec![(1, 5), (6, 9)])
    );
    // Long documents stop at the truncation probe page, and more processes
    // than the cap are not started.
    assert_eq!(
        page_image_ranges(301, Some(900), 16),
        Some(vec![(1, 76), (77, 151), (152, 226), (227, 301)])
    );
}

#[test]
fn split_page_images_match_one_process_by_name_and_bytes() {
    use super::super::rendering::render_page_images;
    if !poppler_available() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    // 9, 10, 99 and 101 pages cover one-, two- and three-digit padding; 101
    // pages with a 100-page cap also covers the truncation probe.
    for (pages, max_pages, truncated) in [
        (9, 300, false),
        (10, 300, false),
        (99, 300, false),
        (101, 100, true),
    ] {
        let pdf = write_pdf(root.path(), pages);
        let one_dir = root.path().join(format!("one-{pages}"));
        let one = render_page_images(&pdf, &one_dir, max_pages, 1).unwrap();
        let split_dir = root.path().join(format!("split-{pages}"));
        let split = render_page_images(&pdf, &split_dir, max_pages, 4).unwrap();
        assert_eq!(one.names, split.names, "{pages} pages");
        assert_eq!(one.truncated, truncated, "{pages} pages");
        assert_eq!(split.truncated, truncated, "{pages} pages");
        assert_eq!(one.names.len(), pages.min(max_pages as usize));
        assert_eq!(listed(&split_dir), split.names, "{pages} pages");
        let width = pages.to_string().len();
        assert_eq!(one.names[0], format!("page-{:0width$}.jpg", 1));
        for name in &one.names {
            assert_eq!(
                fs::read(one_dir.join(name)).unwrap(),
                fs::read(split_dir.join(name)).unwrap(),
                "{name} of {pages} pages"
            );
        }
    }
}
