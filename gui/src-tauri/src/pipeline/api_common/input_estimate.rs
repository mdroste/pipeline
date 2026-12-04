//! Input-token estimates for cost-limit admission. Base64 media is priced by
//! what providers bill for it, not by the length of its encoding: an image
//! costs a bounded number of tokens however many bytes encode it.

use base64::Engine as _;

/// Upper bound on what one image costs. Anthropic stays under about 1,600
/// tokens per image and OpenAI and Google under about 1,100 at full detail.
pub(super) const IMAGE_TOKEN_ALLOWANCE: u64 = 3_000;
/// Upper bound on one PDF page: its extracted text plus its page image.
pub(super) const PDF_PAGE_TOKEN_ALLOWANCE: u64 = 3_000;
/// Smaller bodies cannot carry enough media to matter; skip parsing them.
const MEDIA_SCAN_THRESHOLD: usize = 256 * 1024;
/// Base64 strings shorter than this are counted as text.
const MIN_MEDIA_CHARS: usize = 1024;

#[derive(Default)]
struct Tally {
    encoded_bytes: u64,
    tokens: u64,
}

/// Estimated input tokens for a serialized request body: text at four bytes
/// per token, and each embedded image or PDF page at its allowance.
pub(super) fn input_tokens(body: &[u8]) -> u64 {
    let text_estimate = (body.len() as u64).div_ceil(4);
    if body.len() < MEDIA_SCAN_THRESHOLD {
        return text_estimate;
    }
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return text_estimate;
    };
    let mut tally = Tally::default();
    walk(&value, &mut tally);
    (body.len() as u64)
        .saturating_sub(tally.encoded_bytes)
        .div_ceil(4)
        .saturating_add(tally.tokens)
}

fn walk(value: &serde_json::Value, tally: &mut Tally) {
    match value {
        serde_json::Value::Object(map) => {
            // Anthropic (`media_type`) and Google (`mime_type`, `mimeType`)
            // name the type beside the payload; OpenAI uses data URLs.
            let mime = ["media_type", "mime_type", "mimeType"]
                .iter()
                .find_map(|key| map.get(*key)?.as_str());
            for (key, child) in map {
                if let serde_json::Value::String(text) = child {
                    if text.len() >= MIN_MEDIA_CHARS {
                        if let Some((pdf, payload)) = media(key, text, mime) {
                            tally.encoded_bytes += text.len() as u64;
                            tally.tokens += if pdf {
                                pdf_tokens(payload)
                            } else {
                                IMAGE_TOKEN_ALLOWANCE
                            };
                            continue;
                        }
                    }
                }
                walk(child, tally);
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                walk(item, tally);
            }
        }
        _ => {}
    }
}

/// Whether a string is base64 media, whether it is a PDF, and its payload.
fn media<'a>(key: &str, text: &'a str, mime: Option<&str>) -> Option<(bool, &'a str)> {
    if let Some(rest) = text.strip_prefix("data:") {
        let (header, payload) = rest.split_once(',')?;
        let media_type = header.strip_suffix(";base64")?;
        return kind(media_type).map(|pdf| (pdf, payload));
    }
    if key == "data" {
        return kind(mime?).map(|pdf| (pdf, text));
    }
    None
}

fn kind(media_type: &str) -> Option<bool> {
    let media_type = media_type.trim().to_ascii_lowercase();
    if media_type == "application/pdf" {
        Some(true)
    } else if media_type.starts_with("image/") {
        Some(false)
    } else {
        None
    }
}

/// A PDF's pages at their allowance. When the page count can't be read (for
/// example, page objects inside compressed streams), the encoded length is
/// used, as for text, so the estimate never drops below the old one.
fn pdf_tokens(payload: &str) -> u64 {
    let fallback = (payload.len() as u64).div_ceil(4);
    let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(payload.trim()) else {
        return fallback;
    };
    match page_count(&bytes) {
        0 => fallback,
        pages => (pages as u64)
            .saturating_mul(PDF_PAGE_TOKEN_ALLOWANCE)
            .min(fallback),
    }
}

/// Counts `/Type /Page` dictionaries (not `/Pages`) in uncompressed objects.
fn page_count(pdf: &[u8]) -> usize {
    let mut count = 0;
    for pattern in [&b"/Type/Page"[..], &b"/Type /Page"[..]] {
        let mut rest = pdf;
        while let Some(at) = rest.windows(pattern.len()).position(|w| w == pattern) {
            let after = rest.get(at + pattern.len()).copied();
            if !after.is_some_and(|byte| byte.is_ascii_alphanumeric()) {
                count += 1;
            }
            rest = &rest[at + pattern.len()..];
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn page_images_cost_their_allowance_not_their_encoding() {
        let image = base64(&vec![7u8; 1024 * 1024]);
        let blocks = (0..8)
            .map(|_| serde_json::json!({"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": image}}))
            .collect::<Vec<_>>();
        let body = serde_json::to_vec(&serde_json::json!({
            "messages": [{"role": "user", "content": blocks}]
        }))
        .unwrap();
        let tokens = input_tokens(&body);
        assert!(tokens < 8 * IMAGE_TOKEN_ALLOWANCE + 1_000, "{tokens}");
        assert!(tokens >= 8 * IMAGE_TOKEN_ALLOWANCE);
        // Eight 1 MiB images would have been priced as about 2.8M tokens.
        assert!((body.len() as u64).div_ceil(4) > 2_000_000);
    }

    #[test]
    fn openai_data_urls_and_google_inline_data_are_recognized() {
        let image = base64(&vec![1u8; 300 * 1024]);
        let body = serde_json::to_vec(&serde_json::json!({
            "messages": [{"content": [{"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{image}")}}]}],
            "contents": [{"parts": [{"inline_data": {"mime_type": "image/png", "data": image}}]}]
        }))
        .unwrap();
        assert!(input_tokens(&body) < 2 * IMAGE_TOKEN_ALLOWANCE + 1_000);
    }

    #[test]
    fn a_pdf_is_charged_per_page_when_pages_can_be_counted() {
        let mut pdf = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 3 >> endobj\n".to_vec();
        for page in 0..3 {
            pdf.extend_from_slice(
                format!("{} 0 obj << /Type /Page >> endobj\n", page + 2).as_bytes(),
            );
        }
        pdf.extend(std::iter::repeat_n(b' ', 2 * 1024 * 1024));
        let body = serde_json::to_vec(&serde_json::json!({
            "content": [{"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": base64(&pdf)}}]
        }))
        .unwrap();
        let tokens = input_tokens(&body);
        assert!(tokens >= 3 * PDF_PAGE_TOKEN_ALLOWANCE, "{tokens}");
        assert!(tokens < 3 * PDF_PAGE_TOKEN_ALLOWANCE + 1_000, "{tokens}");
    }

    #[test]
    fn large_text_and_unreadable_pdfs_keep_the_byte_estimate() {
        let text = "x".repeat(400 * 1024);
        let body =
            serde_json::to_vec(&serde_json::json!({"messages": [{"content": text}]})).unwrap();
        assert_eq!(input_tokens(&body), (body.len() as u64).div_ceil(4));

        let opaque = base64(&vec![9u8; 400 * 1024]);
        let body = serde_json::to_vec(&serde_json::json!({
            "source": {"media_type": "application/pdf", "data": opaque}
        }))
        .unwrap();
        assert_eq!(input_tokens(&body), (body.len() as u64).div_ceil(4));
    }
}
