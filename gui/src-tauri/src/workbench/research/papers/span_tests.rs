//! Bounded span reads match a whole-text read of the same window.

use super::read_stored_text;
use super::*;
use std::fs;
use std::path::Path;

/// The window a whole-text read returned before span reads.
fn whole_text_window(
    path: &Path,
    start: usize,
    requested: usize,
) -> Result<(usize, usize, String), String> {
    let text = read_stored_text(path, "paper").map_err(|error| error.message)?;
    let start = start.min(text.len());
    if !text.is_char_boundary(start) {
        return Err("boundary".into());
    }
    let mut end = start.saturating_add(requested).min(text.len());
    while end > start && !text.is_char_boundary(end) {
        end -= 1;
    }
    Ok((start, end, text[start..end].to_string()))
}

fn span_window(
    path: &Path,
    start: usize,
    requested: usize,
) -> Result<(usize, usize, String), String> {
    read_stored_text_span(path, "paper", start, requested, "boundary")
        .map(|span| (span.start, span.end, span.text))
        .map_err(|error| error.message)
}

#[test]
fn span_reads_match_whole_text_reads_at_every_offset() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("text.txt");
    // One-, two-, three- and four-byte characters.
    let text = "Intro é ünï 中文字 𝔼[x] end. ".repeat(40);
    fs::write(&path, &text).unwrap();
    for requested in [0, 1, 2, 3, 5, 17, 64, 1024, text.len() + 10] {
        for start in 0..=text.len() + 2 {
            assert_eq!(
                span_window(&path, start, requested),
                whole_text_window(&path, start, requested),
                "start {start}, requested {requested}"
            );
        }
    }
}

#[test]
fn span_reads_cover_the_start_middle_end_and_a_split_character() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("text.txt");
    fs::write(&path, "abcé中def").unwrap();
    assert_eq!(span_window(&path, 0, 3), Ok((0, 3, "abc".into())));
    // "é" is two bytes at 3..5 and "中" three bytes at 5..8.
    assert_eq!(span_window(&path, 3, 3), Ok((3, 5, "é".into())));
    assert_eq!(span_window(&path, 3, 4), Ok((3, 5, "é".into())));
    assert_eq!(span_window(&path, 5, 3), Ok((5, 8, "中".into())));
    assert_eq!(span_window(&path, 8, 100), Ok((8, 11, "def".into())));
    assert_eq!(span_window(&path, 11, 5), Ok((11, 11, String::new())));
    assert_eq!(span_window(&path, 50, 5), Ok((11, 11, String::new())));
    assert_eq!(span_window(&path, 4, 2), Err("boundary".into()));
    assert_eq!(span_window(&path, 6, 2), Err("boundary".into()));

    fs::write(&path, "").unwrap();
    assert_eq!(span_window(&path, 0, 10), Ok((0, 0, String::new())));
}

#[test]
fn span_reads_keep_the_size_limit_and_refuse_links() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("large.txt");
    let file = fs::File::create(&path).unwrap();
    file.set_len(MAX_TEXT_BYTES as u64 + 1).unwrap();
    drop(file);
    let error = span_window(&path, 0, 10).unwrap_err();
    assert!(error.contains("exceeds the read limit"), "{error}");
    assert_eq!(
        whole_text_window(&path, 0, 10).unwrap_err(),
        error,
        "both reads refuse the same way"
    );

    #[cfg(unix)]
    {
        let target = root.path().join("target.txt");
        fs::write(&target, "linked").unwrap();
        let link = root.path().join("link.txt");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let error = span_window(&link, 0, 10).unwrap_err();
        assert!(
            error.contains("Failed to open stored paper text"),
            "{error}"
        );
    }
}
