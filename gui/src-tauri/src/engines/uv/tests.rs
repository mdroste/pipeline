//! What lets an installed uv be reused.
use super::*;

#[test]
fn an_installed_uv_is_reused_only_with_a_matching_receipt() {
    let archive = "a".repeat(64);
    let binary = "b".repeat(64);
    let receipt = uv_receipt(&archive, &binary);
    assert!(uv_receipt_matches(&receipt, &archive, &binary));
    // The archive checksum alone never vouches for the extracted binary.
    assert!(!uv_receipt_matches("", &archive, &archive));
    assert!(!uv_receipt_matches(&receipt, &archive, &"c".repeat(64)));
    assert!(!uv_receipt_matches(&receipt, &"d".repeat(64), &binary));
    assert_eq!(
        uv_receipt_path(Path::new("runtime").join("uv.exe").as_path()),
        Path::new("runtime").join("uv.sha256")
    );
}
