use super::super::hash;
use super::*;

#[test]
fn abandoned_and_withdrawn_scope_previews_revoke_their_unpublished_tokens() {
    let f = super::super::test_support::fixture();
    fs::write(f.root.join("page.html"), "<html>preview</html>").unwrap();
    let open = || {
        WorkspaceOpen::prepare(
            &f.store,
            FileReadRequest {
                workspace_id: f.ws.clone(),
                path: "page.html".into(),
                checkpoint_id: None,
                revision_id: None,
            },
        )
        .unwrap()
        .read()
        .unwrap()
    };
    let opened = open();
    let token = opened
        .preview
        .as_ref()
        .unwrap()
        .stream_token
        .clone()
        .unwrap();
    drop(opened);
    let gone = |token: &str| {
        let request = tauri::http::Request::builder()
            .uri(format!("pipeline-file://localhost/{token}"))
            .body(Vec::new())
            .unwrap();
        assert_eq!(
            file_stream::handle(&request, true, None).status(),
            tauri::http::StatusCode::GONE
        );
    };
    gone(&token);
    let opened = open();
    let token = opened
        .preview
        .as_ref()
        .unwrap()
        .stream_token
        .clone()
        .unwrap();
    f.store
        .connection()
        .unwrap()
        .execute(
            "UPDATE workspaces SET archived_at='now' WHERE id=?1",
            [&f.ws],
        )
        .unwrap();
    assert!(opened.finish(&f.store).is_err());
    gone(&token);
}

#[test]
fn staged_working_file_read_keeps_the_same_preview_and_hash() {
    let f = super::super::test_support::fixture();
    let source = "Résumé 😀\r\n".repeat(1000);
    fs::write(f.root.join("paper.txt"), &source).unwrap();
    let request = FileReadRequest {
        workspace_id: f.ws.clone(),
        path: "paper.txt".into(),
        checkpoint_id: None,
        revision_id: None,
    };
    let actual = WorkspaceOpen::prepare(&f.store, request)
        .unwrap()
        .read()
        .unwrap()
        .finish(&f.store)
        .unwrap();
    assert_eq!(actual.text.as_deref(), Some(source.as_str()));
    assert_eq!(actual.bytes, source.len());
    assert_eq!(actual.hash, hash(source.as_bytes()));
    assert!(!actual.truncated);
    assert!(!actual.approximate_text);
}

#[test]
fn truncated_text_hashes_the_unshown_tail_and_preserves_the_utf8_boundary() {
    let f = super::super::test_support::fixture();
    let source = format!("{}étail", "a".repeat(TEXT_LIMIT - 1));
    fs::write(f.root.join("paper.txt"), &source).unwrap();
    let preview = open_scoped_file(f.root.clone(), "paper.txt".into(), true).unwrap();
    assert_eq!(preview.hash, hash(source.as_bytes()));
    assert_eq!(preview.text_bytes, Some(TEXT_LIMIT - 1));
    assert_eq!(preview.text.as_deref(), Some(&source[..TEXT_LIMIT - 1]));
    assert!(preview.truncated);
    assert!(!preview.approximate_text);
    assert!(!preview.editable);
    file_stream::revoke(preview.stream_token.as_deref().unwrap());
}

#[test]
fn bytes_win_over_names() {
    let png = b"\x89PNG\r\n\x1a\n0000";
    assert_eq!(classify("figure.png", png).mime, "image/png");
    assert_eq!(classify("figure.jpg", png).mime, "image/png");
    assert_eq!(classify("notes.txt", b"%PDF-1.7\n").kind, "pdf");
    assert_eq!(classify("paper.pdf", b"not really a pdf").kind, "text");
    assert_eq!(classify("paper.pdf", b"\0\x01\x02").kind, "binary");
    assert_eq!(classify("page.html", b"\0\x01\x02").kind, "binary");
    assert_eq!(classify("scan.tif", b"II*\0rest").kind, "tiff");
    assert_eq!(classify("scan.tif", b"MM\0*rest").kind, "tiff");
}

#[test]
fn text_that_starts_like_a_bitmap_stays_text() {
    assert_eq!(classify("a.csv", b"BMI,age\n1,2\n").kind, "table");
    assert_eq!(classify("n.txt", b"BMW sales\n").kind, "text");
    assert_eq!(classify("n.txt", b"BM").kind, "text");
    // Long enough for a header, with text where its fields would be.
    let long = b"BMI,age,height,weight,income\n";
    assert_eq!(classify("a.txt", long).kind, "text");
    assert_eq!(classify("fake.bmp", long).kind, "text");
    let mut image = b"BM\x46\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0".to_vec();
    image.extend_from_slice(&[0; 36]);
    assert_eq!(classify("figure", &image).mime, "image/bmp");
    assert_eq!(classify("figure.bmp", &image).mime, "image/bmp");
    image[14] = 41;
    assert_ne!(classify("figure", &image).mime, "image/bmp");
}

#[test]
fn office_and_data_formats_need_their_signatures() {
    assert_eq!(classify("a.docx", b"PK\x03\x04").kind, "docx");
    assert_eq!(classify("a.docx", b"plain text").kind, "text");
    assert_eq!(classify("a.xlsx", b"PK\x03\x04").kind, "table");
    assert_eq!(classify("a.xlsx", b"\xd0\xcf\x11\xe0\0").kind, "binary");
    assert_eq!(classify("a.dta", b"<stata_dta><header>").kind, "data");
    assert_eq!(classify("a.parquet", b"PAR1\x15\0\x15").kind, "data");
    assert_eq!(classify("a.parquet", b"PARE\x15\0\x15").kind, "binary");
    assert_eq!(classify("a.parquet", b"not parquet").kind, "text");
    assert_eq!(classify("a.csv", b"x,y\n1,2\n").kind, "table");
    assert_eq!(classify("a.tsv", b"x\ty\n1\t2\n").kind, "table");
    assert_eq!(classify("a.csv", b"x,y\0\n").kind, "binary");
}

#[test]
fn media_is_recognized_from_its_container() {
    assert_eq!(classify("a.mp4", b"\0\0\0\x20ftypisom0000").kind, "video");
    assert_eq!(
        classify("a.mov", b"\0\0\0\x14ftypqt  0000").mime,
        "video/quicktime"
    );
    assert_eq!(classify("a.m4a", b"\0\0\0\x20ftypM4A 0000").kind, "audio");
    assert_eq!(classify("a.webm", b"\x1aE\xdf\xa3000").kind, "video");
    assert_eq!(classify("a.wav", b"RIFF0000WAVEfmt ").kind, "audio");
    assert_eq!(classify("a.webp", b"RIFF0000WEBPVP8 ").kind, "image");
    assert_eq!(classify("a.mp3", b"\xff\xfb\x90\x00").kind, "audio");
    assert_eq!(classify("a.heic", b"\0\0\0\x18ftypheic0000").kind, "binary");
}

#[test]
fn text_formats_use_their_names_only_when_bytes_look_like_text() {
    assert_eq!(classify("a.svg", b"<svg></svg>").mime, "image/svg+xml");
    assert_eq!(classify("a.html", b"<html>").kind, "html");
    assert_eq!(classify("a.ipynb", b"{\"cells\":[]}").kind, "notebook");
    assert_eq!(classify("a.py", b"print(1)").kind, "text");
    assert_eq!(classify("LICENSE", b"MIT").kind, "text");
}

#[test]
fn truncation_never_splits_a_character() {
    assert_eq!(utf8_prefix("aé".as_bytes()), "aé".as_bytes());
    assert_eq!(utf8_prefix(&"aé".as_bytes()[..2]), b"a");
    assert_eq!(decode_text(b"caf\xe9"), ("caf\u{fffd}".to_string(), true));
    assert_eq!(decode_text(b"plain"), ("plain".to_string(), false));
}
