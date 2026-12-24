//! What Automatic PDF reading does in each state a parser install can be in.

use super::tests::{write_parser_fixture, write_recognition_fixture};
use super::*;

/// Whether the parser works, and what Automatic and the choice that never
/// sends the PDF to a model read a PDF with.
fn pdf_reading(native: &Path) -> (bool, &'static str, &'static str) {
    let resolve = |configured| {
        crate::settings::resolve_pdf_extractor_for_parser(
            configured,
            parser_was_installed_at(native),
        )
    };
    (
        paddle_full_parser_status_at(native).is_some(),
        resolve("auto"),
        resolve("local"),
    )
}

const PARSER_WORKS: (bool, &str, &str) = (true, "paddleocr-vl-full", "paddleocr-vl-full");
const PARSER_DAMAGED: (bool, &str, &str) = (false, "paddleocr-vl-full", "paddleocr-vl-full");
const NEVER_INSTALLED: (bool, &str, &str) = (false, "llm", "pdftotext");

#[test]
fn automatic_reading_never_passes_over_a_damaged_parser() {
    let native = tempfile::tempdir().unwrap();
    let native = native.path();
    assert_eq!(pdf_reading(native), NEVER_INSTALLED);

    write_recognition_fixture(native);
    let version = write_parser_fixture(native);
    assert_eq!(pdf_reading(native), PARSER_WORKS);

    let recognition = native.join(CURRENT.recognition_root);
    std::fs::remove_file(recognition.join("runtime").join(exe("llama-server"))).unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);

    write_recognition_fixture(native);
    assert_eq!(pdf_reading(native), PARSER_WORKS);
    std::fs::remove_file(recognition.join("models").join(PADDLE_MODEL_FILE)).unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);

    // The recognition folder can be gone altogether, or its build rejected.
    std::fs::remove_dir_all(&recognition).unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);
    write_recognition_fixture(native);
    std::fs::write(recognition.join("install.json"), b"{}").unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);

    // Startup cleanup must not turn a rejected manifest into "never installed".
    write_recognition_fixture(native);
    std::fs::write(version.join("install.json"), b"not json").unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);
    cleanup_managed_engine_storage_at(native, false).unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);

    // Removal deletes the parser's folder first.
    std::fs::remove_dir_all(native.join("paddleocr-parser")).unwrap();
    assert_eq!(pdf_reading(native), NEVER_INSTALLED);
}

#[test]
fn an_interrupted_first_install_counts_as_never_installed() {
    let native = tempfile::tempdir().unwrap();
    let native = native.path();
    // The recognition folder is finished first, so it proves nothing.
    write_recognition_fixture(native);
    assert_eq!(pdf_reading(native), NEVER_INSTALLED);
    let version = write_parser_fixture(native);
    std::fs::remove_file(version.join("install.json")).unwrap();
    assert_eq!(pdf_reading(native), NEVER_INSTALLED);
    cleanup_managed_engine_storage_at(native, false).unwrap();
    assert!(!version.exists());
    assert_eq!(pdf_reading(native), NEVER_INSTALLED);
}

#[test]
fn an_interrupted_repair_still_counts_as_installed() {
    let native = tempfile::tempdir().unwrap();
    let native = native.path();
    write_recognition_fixture(native);
    let version = write_parser_fixture(native);
    let backup = version.with_file_name(format!(".{PADDLE_PARSER_RELEASE}-backup"));
    std::fs::rename(&version, &backup).unwrap();
    std::fs::create_dir_all(&version).unwrap();
    std::fs::write(version.join("partial"), b"partial").unwrap();
    assert_eq!(pdf_reading(native), PARSER_DAMAGED);
    cleanup_managed_engine_storage_at(native, false).unwrap();
    assert_eq!(pdf_reading(native), PARSER_WORKS);
}
