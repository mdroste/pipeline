use super::super::{ANTHROPIC_MEDIA_POLICY, GOOGLE_MEDIA_POLICY};
use super::*;

fn sized_file(dir: &std::path::Path, name: &str, bytes: u64) -> String {
    let path = dir.join(name);
    std::fs::File::create(&path)
        .unwrap()
        .set_len(bytes)
        .unwrap();
    path.to_string_lossy().to_string()
}

fn null_app() -> crate::emit::EventBus {
    std::sync::Arc::new(crate::emit::NullEvents)
}

#[tokio::test]
async fn an_image_past_the_media_budget_gets_an_item_error_without_charging_a_read() {
    let dir = tempfile::tempdir().unwrap();
    let first = sized_file(dir.path(), "first.png", 3);
    let second = sized_file(dir.path(), "second.png", 3);
    let root = dir.path().to_string_lossy().to_string();
    let access = ToolAccess::new(&[root.as_str()], None);
    // Room for one 3-byte image (4 bytes encoded), not two.
    let policy = MediaPolicy {
        pdf_reads: false,
        encoded_media_budget: 7,
    };
    let mut budget = ToolBudget::default();
    let input = serde_json::json!({ "file_paths": [first, second] });
    let result = execute_read_assets_batch(&input, &mut budget, &access, &policy).await;
    let ToolResult::ImageBatch { metadata, images } = result else {
        panic!("expected a partial image batch")
    };
    assert_eq!(images.len(), 1);
    assert_eq!(budget.read_calls, 1);
    assert_eq!(budget.read_bytes, 3);
    let metadata: serde_json::Value = serde_json::from_str(&metadata).unwrap();
    let error = metadata["items"][1]["error"].as_str().unwrap();
    assert!(error.contains("used up"), "{error}");
}

#[tokio::test]
async fn a_first_google_batch_over_the_media_budget_returns_the_images_that_fit() {
    let dir = tempfile::tempdir().unwrap();
    let page = 1_600 * 1024;
    let paths: Vec<String> = (0..7)
        .map(|index| sized_file(dir.path(), &format!("page-{index}.png"), page))
        .collect();
    let root = dir.path().to_string_lossy().to_string();
    let access = ToolAccess::new(&[root.as_str()], None);
    let mut budget = ToolBudget::default();
    let result = execute_tool(
        &null_app(),
        "ReadDocumentAssetsBatch",
        &serde_json::json!({ "file_paths": paths }),
        "review",
        0,
        &mut budget,
        &access,
        &GOOGLE_MEDIA_POLICY,
    )
    .await;
    let ToolResult::ImageBatch { metadata, images } = result else {
        panic!("expected a partial image batch, not a tool error")
    };
    // 14 MiB encoded is 10.5 MiB raw: six 1.6 MB pages fit, the seventh does not.
    assert_eq!(images.len(), 6);
    assert!(budget.encoded_media_bytes <= GOOGLE_MEDIA_POLICY.encoded_media_budget);
    let metadata: serde_json::Value = serde_json::from_str(&metadata).unwrap();
    let error = metadata["items"][6]["error"].as_str().unwrap();
    assert!(error.contains("fewer or smaller images"), "{error}");
}

#[tokio::test]
async fn a_single_asset_read_is_capped_by_the_remaining_media_budget() {
    let dir = tempfile::tempdir().unwrap();
    let image = sized_file(dir.path(), "figure.png", 1024 * 1024);
    let root = dir.path().to_string_lossy().to_string();
    let access = ToolAccess::new(&[root.as_str()], None);
    let mut budget = ToolBudget {
        encoded_media_bytes: GOOGLE_MEDIA_POLICY.encoded_media_budget - 512 * 1024,
        ..ToolBudget::default()
    };
    let result = execute_tool(
        &null_app(),
        "ReadDocumentAsset",
        &serde_json::json!({ "file_path": image }),
        "review",
        0,
        &mut budget,
        &access,
        &GOOGLE_MEDIA_POLICY,
    )
    .await;
    let ToolResult::Error(error) = result else {
        panic!("expected a media budget error")
    };
    assert!(error.contains("fewer or smaller images"), "{error}");
    assert_eq!(budget.read_bytes, 0);
}

#[test]
fn the_backstop_says_used_up_only_when_almost_nothing_is_left() {
    let policy = MediaPolicy {
        pdf_reads: true,
        encoded_media_budget: 4 * 1024 * 1024,
    };
    let image = |bytes: usize| ToolResult::ImageBase64 {
        data: "A".repeat(bytes),
        media_type: "image/png".into(),
    };
    let mut budget = ToolBudget::default();
    let ToolResult::Error(error) =
        enforce_media_budget(image(5 * 1024 * 1024), &mut budget, &policy)
    else {
        panic!("expected a budget error")
    };
    assert!(error.contains("only 4.0 MB"), "{error}");
    assert!(!error.contains("used up"), "{error}");
    budget.encoded_media_bytes = policy.encoded_media_budget - 1024;
    let ToolResult::Error(error) = enforce_media_budget(image(4096), &mut budget, &policy) else {
        panic!("expected a budget error")
    };
    assert!(error.contains("used up"), "{error}");
}

#[tokio::test]
async fn read_returns_at_most_the_result_cap_and_says_where_to_continue() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("thesis.txt");
    // One ASCII byte first, so the cap falls inside a two-byte character.
    std::fs::write(&path, format!("x{}", "é".repeat(READ_RESULT_BYTES))).unwrap();
    let root = dir.path().to_string_lossy().to_string();
    let access = ToolAccess::new(&[root.as_str()], None);
    let mut budget = ToolBudget::default();
    let result = execute_tool(
        &null_app(),
        "Read",
        &serde_json::json!({ "file_path": path.to_string_lossy() }),
        "review",
        0,
        &mut budget,
        &access,
        &ANTHROPIC_MEDIA_POLICY,
    )
    .await;
    let ToolResult::Text(text) = result else {
        panic!("expected text")
    };
    let (body, note) = text.split_once("\n\n[Read stopped").unwrap();
    let end = READ_RESULT_BYTES - 1;
    assert_eq!(body.len(), end);
    assert!(note.contains(&format!("offset={end}.")), "{note}");
    assert_eq!(budget.read_bytes, end);

    let short = bounded_read_text("short".into(), READ_RESULT_BYTES);
    assert_eq!(short.content, "short");
    assert_eq!(short.returned_bytes, 5);
}
