use super::artifacts::{
    check_live_artifact_quota, event_text_preview, MAX_EVENT_TEXT_PREVIEW_BYTES,
    MAX_LIVE_ARTIFACT_FILE_BYTES,
};
use super::{request_effort, request_provider_label};
use crate::pipeline::request::LlmOverrides;

/// The line is written before admission and counts the shared context,
/// which for a Paper Review step is most of what is sent.
#[test]
fn request_line_names_the_request_and_counts_everything_sent() {
    assert_eq!(
        super::request_summary("OpenAI API", "gpt-5.6", "high", 2_000, 500, 300_000),
        "Request to OpenAI API · model gpt-5.6 · effort high · 302,500 characters"
    );
}

/// Claude and Google requests must name a limit, so the console shows the
/// default they carry; the others name one only when the caller does.
#[test]
fn the_console_shows_the_reply_limit_that_is_sent() {
    let unset = super::LlmOverrides::default();
    for provider in ["claude", "antigravity"] {
        assert_eq!(
            super::sent_output_ceiling(provider, "api", &unset),
            Some(crate::pipeline::api_common::DEFAULT_STEP_MAX_OUTPUT_TOKENS)
        );
    }
    assert_eq!(super::sent_output_ceiling("codex", "api", &unset), None);
    let set = super::LlmOverrides {
        max_output_tokens: Some(64_000),
        ..Default::default()
    };
    assert_eq!(
        super::sent_output_ceiling("claude", "api", &set),
        Some(64_000)
    );
    assert_eq!(
        super::sent_output_ceiling("codex", "api", &set),
        Some(64_000)
    );
    assert_eq!(super::sent_output_ceiling("claude", "cli", &set), None);
}

/// A Claude API step that inherits a thinking level its model doesn't list
/// (Haiku lists none) runs on the provider's default instead of being
/// refused; a listed level, xhigh included, is kept.
#[test]
fn an_unlisted_anthropic_thinking_level_is_dropped_not_refused() {
    let entry = |id: &str, efforts: &[&str]| crate::model_catalog::ModelCatalogEntry {
        id: id.into(),
        supported_efforts: efforts.iter().map(|effort| effort.to_string()).collect(),
        ..Default::default()
    };
    let models = [
        entry("claude-haiku-4-5", &[]),
        entry(
            "claude-opus-5-5",
            &["low", "medium", "high", "xhigh", "max"],
        ),
    ];
    assert!(!super::catalog_lists_effort(
        &models,
        "claude-haiku-4-5",
        "high"
    ));
    assert!(super::catalog_lists_effort(
        &models,
        "claude-opus-5-5",
        "xhigh"
    ));
    assert!(!super::catalog_lists_effort(
        &models,
        "claude-opus-5-5",
        "minimal"
    ));
    // An unknown model keeps the level; the encoder explains the problem.
    assert!(super::catalog_lists_effort(&models, "claude-new", "high"));
}

#[test]
fn console_counts_group_digits() {
    assert_eq!(super::thousands(0), "0");
    assert_eq!(super::thousands(999), "999");
    assert_eq!(super::thousands(7_693), "7,693");
    assert_eq!(super::thousands(1_356_343), "1,356,343");
}

#[test]
fn webview_request_previews_are_utf8_safe_and_bounded() {
    let short = event_text_preview("short request");
    assert_eq!(short.text, "short request");
    assert!(!short.truncated);

    let large = "é".repeat(MAX_EVENT_TEXT_PREVIEW_BYTES);
    let preview = event_text_preview(&large);
    assert!(preview.truncated);
    assert!(preview.text.len() <= MAX_EVENT_TEXT_PREVIEW_BYTES);
    assert!(preview.text.is_char_boundary(preview.text.len()));
    assert!(large.starts_with(&preview.text));
}

#[test]
fn request_provider_labels_do_not_repeat_the_transport() {
    assert_eq!(request_provider_label("claude", "cli"), "Claude Code");
    assert_eq!(request_provider_label("codex", "cli"), "Codex");
    assert_eq!(request_provider_label("claude", "api"), "Anthropic");
    assert_eq!(request_provider_label("codex", "api"), "OpenAI");
    assert_eq!(request_provider_label("antigravity", "api"), "Google");
}

#[test]
fn request_effort_reports_what_each_transport_sends() {
    let settings = crate::settings::Settings {
        claude_effort: "high".to_string(),
        codex_effort: "medium".to_string(),
        antigravity_effort: "low".to_string(),
        ..Default::default()
    };
    let overrides = LlmOverrides::default();

    assert_eq!(
        request_effort("claude", "api", "claude-sonnet-4-6", &settings, &overrides),
        "Anthropic default"
    );
    assert_eq!(
        request_effort("claude", "cli", "", &settings, &overrides),
        "Claude Code default"
    );
    let claude_high = LlmOverrides {
        effort: Some("high"),
        ..Default::default()
    };
    // The fact follows the encoder: every level it sends is shown as sent.
    // A level the model does not list is dropped before this is computed.
    assert_eq!(
        request_effort("claude", "api", "claude-haiku-4-5", &settings, &claude_high),
        "high"
    );
    let claude_xhigh = LlmOverrides {
        effort: Some("xhigh"),
        ..Default::default()
    };
    assert_eq!(
        request_effort("claude", "api", "claude-opus-5-5", &settings, &claude_xhigh),
        "xhigh"
    );
    let claude_minimal = LlmOverrides {
        effort: Some("minimal"),
        ..Default::default()
    };
    assert_eq!(
        request_effort(
            "claude",
            "api",
            "claude-opus-5-5",
            &settings,
            &claude_minimal
        ),
        "Not sent (unsupported value)"
    );
    let codex_medium = LlmOverrides {
        effort: Some("medium"),
        ..Default::default()
    };
    assert_eq!(
        request_effort("codex", "cli", "gpt-5.6", &settings, &codex_medium),
        "medium"
    );
    assert_eq!(
        request_effort(
            "antigravity",
            "api",
            "gemini-3.6-flash",
            &settings,
            &overrides
        ),
        "Google default"
    );
    assert_eq!(
        request_effort(
            "antigravity",
            "api",
            "gemini-3.6-flash",
            &settings,
            &claude_high
        ),
        "high"
    );
}

#[test]
fn live_artifact_monitor_rejects_oversized_files() {
    let dir = tempfile::tempdir().unwrap();
    let file = std::fs::File::create(dir.path().join("too-large.bin")).unwrap();
    file.set_len(MAX_LIVE_ARTIFACT_FILE_BYTES + 1).unwrap();
    assert!(check_live_artifact_quota(dir.path())
        .unwrap_err()
        .contains("quota exceeded"));
}

#[cfg(unix)]
#[test]
fn live_artifact_monitor_rejects_special_files() {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    let dir = tempfile::tempdir().unwrap();
    let fifo = dir.path().join("fifo");
    let fifo_c = CString::new(fifo.as_os_str().as_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(fifo_c.as_ptr(), 0o600) }, 0);
    assert!(check_live_artifact_quota(dir.path())
        .unwrap_err()
        .contains("non-regular"));
}
