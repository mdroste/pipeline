use super::*;
use std::io::Write;
use std::path::PathBuf;

struct Disk(PathBuf);
impl FileSource for Disk {
    fn open(&self) -> Result<Option<OpenedSource>, String> {
        let Ok(file) = File::open(&self.0) else {
            return Ok(None);
        };
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        Ok(Some(OpenedSource {
            file,
            stamp: format!("size:{size}"),
            size,
        }))
    }
}
fn fixture(bytes: &[u8]) -> (tempfile::TempDir, String) {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("file.bin");
    std::fs::write(&path, bytes).unwrap();
    let token = issue(
        Arc::new(Disk(path)),
        "application/pdf",
        format!("size:{}", bytes.len()),
        bytes.len() as u64,
        Presentation::Bytes,
    )
    .unwrap();
    (temp, token)
}
fn get(token: &str, range: Option<&str>) -> Response<Vec<u8>> {
    let mut request = Request::builder().uri(format!("pipeline-file://localhost/{token}"));
    if let Some(range) = range {
        request = request.header("range", range);
    }
    handle(&request.body(Vec::new()).unwrap(), true, None)
}

#[test]
fn ranges_follow_the_http_rules_we_support() {
    assert_eq!(parse_range("bytes=0-9", 100), Ok(Some((0, 9))));
    assert_eq!(parse_range("bytes=90-", 100), Ok(Some((90, 99))));
    assert_eq!(parse_range("bytes=-10", 100), Ok(Some((90, 99))));
    assert_eq!(parse_range("bytes=-500", 100), Ok(Some((0, 99))));
    assert_eq!(parse_range("bytes=90-500", 100), Ok(Some((90, 99))));
    assert_eq!(parse_range("bytes=100-", 100), Err(()));
    assert_eq!(parse_range("bytes=-0", 100), Err(()));
    assert_eq!(parse_range("bytes=0-1,4-5", 100), Ok(None));
    assert_eq!(parse_range("bytes=5-1", 100), Ok(None));
    assert_eq!(parse_range("items=0-1", 100), Ok(None));
    assert_eq!(parse_range("bytes=abc", 100), Ok(None));
}

#[test]
fn serves_whole_files_and_ranges_with_safe_headers() {
    let (_temp, token) = fixture(b"0123456789");
    let whole = get(&token, None);
    assert_eq!(whole.status(), StatusCode::OK);
    assert_eq!(whole.body(), b"0123456789");
    assert_eq!(whole.headers()["x-content-type-options"], "nosniff");
    assert_eq!(whole.headers()["content-type"], "application/pdf");
    assert!(whole.headers()["content-security-policy"]
        .to_str()
        .unwrap()
        .starts_with("sandbox"));
    let part = get(&token, Some("bytes=2-5"));
    assert_eq!(part.status(), StatusCode::PARTIAL_CONTENT);
    assert_eq!(part.body(), b"2345");
    assert_eq!(part.headers()["content-range"], "bytes 2-5/10");
    let past = get(&token, Some("bytes=50-"));
    assert_eq!(past.status(), StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(past.headers()["content-range"], "bytes */10");
}

#[test]
fn long_ranges_stop_at_the_part_limit() {
    let (_temp, token) = fixture(&vec![7u8; (MAX_PART + 10) as usize]);
    let part = get(&token, Some("bytes=0-"));
    assert_eq!(part.body().len() as u64, MAX_PART);
    assert_eq!(
        part.headers()["content-range"],
        format!("bytes 0-{}/{}", MAX_PART - 1, MAX_PART + 10).as_str()
    );
}

#[test]
fn unknown_tokens_other_webviews_and_writes_are_refused() {
    let (_temp, token) = fixture(b"secret");
    assert_eq!(get("unknown", None).status(), StatusCode::GONE);
    assert_eq!(get("../../etc/passwd", None).status(), StatusCode::GONE);
    let request = Request::builder()
        .uri(format!("pipeline-file://localhost/{token}"))
        .body(Vec::new())
        .unwrap();
    let other = handle(&request, false, None);
    assert_eq!(other.status(), StatusCode::FORBIDDEN);
    assert!(other.body().is_empty());
    let post = Request::builder()
        .method("POST")
        .uri(format!("pipeline-file://localhost/{token}"))
        .body(Vec::new())
        .unwrap();
    assert_eq!(
        handle(&post, true, None).status(),
        StatusCode::METHOD_NOT_ALLOWED
    );
    revoke(&token);
    assert_eq!(get(&token, None).status(), StatusCode::GONE);
}

#[test]
fn a_changed_or_removed_file_is_never_served_under_the_old_token() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("file.bin");
    std::fs::write(&path, b"first").unwrap();
    let token = issue(
        Arc::new(Disk(path.clone())),
        "text/plain",
        "size:5".into(),
        5,
        Presentation::Bytes,
    )
    .unwrap();
    assert_eq!(get(&token, None).status(), StatusCode::OK);
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    file.write_all(b"more").unwrap();
    let changed = get(&token, None);
    assert_eq!(changed.status(), StatusCode::CONFLICT);
    assert!(changed.body().is_empty());
    std::fs::remove_file(&path).unwrap();
    assert_eq!(get(&token, None).status(), StatusCode::NOT_FOUND);
}

#[test]
fn cross_origin_reads_are_open_only_to_the_app() {
    let (_temp, token) = fixture(b"data");
    let request = |origin: &str| {
        Request::builder()
            .uri(format!("pipeline-file://localhost/{token}"))
            .header("origin", origin)
            .body(Vec::new())
            .unwrap()
    };
    let app = handle(&request("tauri://localhost"), true, None);
    assert_eq!(
        app.headers()["access-control-allow-origin"],
        "tauri://localhost"
    );
    for origin in ["null", "https://example.com"] {
        assert!(!handle(&request(origin), true, None)
            .headers()
            .contains_key("access-control-allow-origin"));
    }
}

#[test]
fn development_origin_matches_only_the_configured_server() {
    let dev = Some("http://127.0.0.1:1422");
    assert_eq!(
        allowed_origin("http://127.0.0.1:1422", dev),
        cfg!(debug_assertions)
    );
    assert!(!allowed_origin("http://127.0.0.1:1420", dev));
    assert!(!allowed_origin("http://127.0.0.1:1422", None));
    assert!(!allowed_origin("https://example.com", dev));
}

#[test]
fn capacity_retires_the_least_recently_used_token() {
    let (_temp, first) = fixture(b"first");
    let (_kept, kept) = fixture(b"kept");
    let (pin, reserved) = issue_capture(
        Arc::new(Disk(_kept.path().join("file.bin"))),
        "size:4".into(),
        4,
        true,
    )
    .unwrap();
    assert!(reserved);
    for _ in 0..MAX_TOKENS - 1 {
        let (_temp, _) = fixture(b"filler");
        get(&kept, None);
    }
    assert_eq!(get(&first, None).status(), StatusCode::GONE);
    assert_eq!(get(&kept, None).status(), StatusCode::OK);
    assert_eq!(get(&pin, None).body(), b"kept");
    revoke(&pin);
}
