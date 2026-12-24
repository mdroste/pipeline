//! Configured PDF policy and platform-dependent Paddle tuning resolution.

use super::types::Settings;

/// Resolve the global automatic PDF policy without introducing a fallback
/// between extractors. The chosen method remains authoritative for the run.
/// "local" is the same policy for a workflow that must not send the PDF to a
/// model: the Full Parser if it is installed, otherwise the text layer.
///
/// A parser that was installed and no longer works is still the method. The
/// review then stops and asks for a repair, instead of sending the PDF to a
/// model because a file went missing.
pub(crate) fn resolve_pdf_extractor(configured: &str) -> &str {
    if matches!(configured, "auto" | "local") {
        resolve_pdf_extractor_for_parser(configured, crate::engines::full_parser_was_installed())
    } else {
        configured
    }
}

pub(crate) fn resolve_pdf_extractor_for_parser(configured: &str, was_installed: bool) -> &str {
    match configured {
        "auto" | "local" if was_installed => "paddleocr-vl-full",
        "auto" => "llm",
        "local" => "pdftotext",
        other => other,
    }
}

/// Resolve Paddle's automatic settings without persisting machine-specific
/// values. Apple Silicon generally has enough unified-memory bandwidth to
/// benefit from two slots and a larger vision-prefill batch. Conservative
/// defaults remain preferable on other platforms, where GPU availability is
/// not reliably discoverable before llama.cpp starts.
pub fn resolved_paddle_page_concurrency(settings: &Settings) -> u32 {
    match settings.paddle_page_concurrency {
        0 if cfg!(all(target_os = "macos", target_arch = "aarch64")) => 2,
        0 => 1,
        value => value,
    }
}

/// Never ask for more cores than this computer has.
pub fn resolved_paddle_cpu_threads(settings: &Settings) -> u32 {
    let available = std::thread::available_parallelism().map_or(1, |cores| cores.get() as u32);
    settings.paddle_cpu_threads.min(available)
}

pub fn resolved_paddle_mtmd_batch_tokens(settings: &Settings) -> u32 {
    match settings.paddle_mtmd_batch_tokens {
        0 if cfg!(all(target_os = "macos", target_arch = "aarch64")) => 2048,
        0 => 1024,
        value => value,
    }
}
