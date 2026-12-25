//! Existing PDF extraction cache identities and active-parser bookkeeping.

use super::super::core::{PADDLE_FULL_ACTIVE_FILE, PADDLE_STRUCTURE_SCHEMA};
use super::super::paddle_structure::{
    atomic_write_cache, cache_fingerprint, EXTRACTION_CACHE_SCHEMA,
};
use super::llm::{
    provider_uses_direct_api, EXTRACTION_MAX_OUTPUT_TOKENS, LLM_CHUNK_MAX_PAGES,
    LLM_CHUNK_TARGET_BASELINE_CHARS,
};
use std::path::{Path, PathBuf};

pub(in crate::pipeline::extract) fn llm_extraction_cache_path(
    hash: &str,
    settings: &crate::settings::Settings,
) -> Option<PathBuf> {
    if hash.len() != 16 || !hash.chars().all(|value| value.is_ascii_hexdigit()) {
        return None;
    }
    let local_endpoint = if settings.preferred_provider == "local" {
        Some(
            crate::settings::validate_local_base_url(settings.local_base_url.trim())
                .ok()?
                .as_str()
                .trim_end_matches('/')
                .to_owned(),
        )
    } else {
        None
    };
    let identity = serde_json::json!({
        "schema": EXTRACTION_CACHE_SCHEMA,
        "app_version": env!("CARGO_PKG_VERSION"),
        "engine": "llm-pdf-bounded-v4",
        "provider": settings.preferred_provider,
        "transport": if provider_uses_direct_api(settings) { "api" } else { "cli" },
        "model_policy": settings.model_selection(&settings.preferred_provider),
        "local_endpoint": local_endpoint,
        "effort_policy": settings.model_effort(&settings.preferred_provider),
        "chunk_pages": LLM_CHUNK_MAX_PAGES,
        "chunk_chars": LLM_CHUNK_TARGET_BASELINE_CHARS,
        "max_output_tokens": EXTRACTION_MAX_OUTPUT_TOKENS,
    });
    Some(
        crate::home::dir()?
            .join(".pipeline")
            .join("cache")
            .join("llm-pdf")
            .join(hash)
            .join(format!("{}.md", cache_fingerprint(&identity))),
    )
}

pub(in crate::pipeline::extract) fn full_parser_cache_fingerprint(
    paths: &crate::engines::PaddleFullParserPaths,
    settings: &crate::settings::Settings,
) -> String {
    cache_fingerprint(&serde_json::json!({
        "schema": EXTRACTION_CACHE_SCHEMA,
        "structure_schema": PADDLE_STRUCTURE_SCHEMA,
        "engine": "paddleocr-vl-full",
        "parser_release": paths.release,
        "parser_integrity": paths.integrity_sha256,
        "sidecar_sha256": paths.sidecar_sha256,
        "recognition_integrity": match &paths.recognition {
            crate::engines::PaddleRecognition::Llama(engine) => engine.integrity_sha256.as_str(),
            // The parser's own integrity digest binds built-in weights.
            crate::engines::PaddleRecognition::BuiltIn { .. } => "built-in",
        },
        "concurrency": crate::settings::resolved_paddle_page_concurrency(settings),
        "vision_batch": crate::settings::resolved_paddle_mtmd_batch_tokens(settings),
        "flash_attention": settings.paddle_flash_attention,
        "max_output_tokens": settings.paddle_max_output_tokens,
        "page_retries": settings.paddle_page_retries,
        "layout_detection": settings.paddle_full_layout_detection,
        "layout_threshold": settings.paddle_full_layout_threshold,
        "layout_nms": settings.paddle_full_layout_nms,
        "layout_merge_bboxes_mode": settings.paddle_full_layout_merge_bboxes_mode,
        "merge_layout_blocks": settings.paddle_full_merge_layout_blocks,
        "ocr_image_blocks": settings.paddle_full_ocr_image_blocks,
        "format_block_content": settings.paddle_full_format_block_content,
        "merge_tables": settings.paddle_full_merge_tables,
        "relevel_titles": settings.paddle_full_relevel_titles,
        "show_formula_numbers": settings.paddle_full_show_formula_numbers,
    }))
}

pub(in crate::pipeline::extract) fn activate_paddle_full_cache(
    root: &Path,
    fingerprint: &str,
) -> Result<(), String> {
    let active = serde_json::json!({
        "schema": EXTRACTION_CACHE_SCHEMA,
        "fingerprint": fingerprint,
    });
    atomic_write_cache(
        &root.join(PADDLE_FULL_ACTIVE_FILE),
        &serde_json::to_vec_pretty(&active)
            .map_err(|error| format!("Failed to serialize parser cache activation: {error}"))?,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_cache_tracks_the_effective_model_and_endpoint() {
        let mut settings = crate::settings::Settings {
            preferred_provider: "local".into(),
            local_model: "model-a".into(),
            local_base_url: "http://localhost:1234/v1".into(),
            ..Default::default()
        };
        let key = |s: &crate::settings::Settings| llm_extraction_cache_path("1234567890abcdef", s);
        let first = key(&settings).unwrap();
        settings.local_model = "model-b".into();
        let second = key(&settings).unwrap();
        assert_ne!(first, second);
        settings.local_base_url = "http://localhost:4321/v1".into();
        let third = key(&settings).unwrap();
        assert_ne!(second, third);
        settings.local_base_url = "  http://LOCALHOST:4321/v1/  ".into();
        settings.local_model = " model-b ".into();
        settings.default_model = "unused-local-default".into();
        settings.anthropic_api_key = "unrelated secret".into();
        assert_eq!(third, key(&settings).unwrap());
        settings.local_base_url = "http://user:secret@localhost:4321/v1".into();
        assert_eq!(key(&settings), None);
    }
    #[test]
    fn thinking_changes_the_cache_but_credentials_and_ui_settings_do_not() {
        let mut settings = crate::settings::Settings {
            preferred_provider: "claude".into(),
            default_effort: "low".into(),
            ..Default::default()
        };
        let original = llm_extraction_cache_path("1234567890abcdef", &settings).unwrap();
        settings.default_effort = "high".into();
        let changed = llm_extraction_cache_path("1234567890abcdef", &settings).unwrap();
        assert_ne!(original, changed);
        settings.anthropic_api_key = "another credential".into();
        settings.max_saved_runs += 1;
        assert_eq!(
            changed,
            llm_extraction_cache_path("1234567890abcdef", &settings).unwrap()
        );
    }
}
