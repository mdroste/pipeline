//! Input-token estimates for cost-limit admission. Base64 media is priced by
//! what providers bill for it, not by the length of its encoding: an image
//! costs a bounded number of tokens however many bytes encode it.

use base64::Engine as _;
use serde::de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor};
use std::borrow::Cow;
use std::collections::HashMap;

/// Upper bound on what one image costs. The largest is a full-page exhibit at
/// 200 DPI, about 4,500 tokens on OpenAI models that read it at full size.
pub(super) const IMAGE_TOKEN_ALLOWANCE: u64 = 5_000;
/// Upper bound on one PDF page: its extracted text plus its page image.
pub(super) const PDF_PAGE_TOKEN_ALLOWANCE: u64 = 3_000;
/// Smaller bodies cannot carry enough media to matter; skip parsing them.
const MEDIA_SCAN_THRESHOLD: usize = 256 * 1024;
/// Base64 strings shorter than this are counted as text.
const MIN_MEDIA_CHARS: usize = 1024;
/// Keys that name the media type beside the payload, in lookup order.
/// Anthropic (`media_type`) and Google (`mime_type`, `mimeType`) name the
/// type beside the payload; OpenAI uses data URLs.
const MIME_KEYS: [&str; 3] = ["media_type", "mime_type", "mimeType"];
/// serde_json's `raw_value` feature, which this crate enables, reads an
/// object whose first key is this as the JSON text of its string value.
/// The scan does the same so that it reads what a parsed `Value` holds.
const RAW_VALUE_TOKEN: &str = "$serde_json::private::RawValue";

#[derive(Default)]
struct Tally {
    encoded_bytes: u64,
    tokens: u64,
}

impl Tally {
    fn add(&mut self, other: &Tally) {
        self.encoded_bytes += other.encoded_bytes;
        self.tokens += other.tokens;
    }
}

/// Estimated input tokens for a serialized request body: text at four bytes
/// per token, and each embedded image or PDF page at its allowance.
pub(super) fn input_tokens(body: &[u8]) -> u64 {
    let text_estimate = (body.len() as u64).div_ceil(4);
    if body.len() < MEDIA_SCAN_THRESHOLD {
        return text_estimate;
    }
    // The scan reads the body as `serde_json::Value` would, with the same
    // parser and limits, but borrows strings instead of copying them.
    let Ok(Body(tally)) = serde_json::from_slice::<Body>(body) else {
        return text_estimate;
    };
    (body.len() as u64)
        .saturating_sub(tally.encoded_bytes)
        .div_ceil(4)
        .saturating_add(tally.tokens)
}

/// The tally of a whole body.
struct Body(Tally);

impl<'de> de::Deserialize<'de> for Body {
    fn deserialize<D: de::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Body(
            match ChildSeed(Keep::Nothing).deserialize(deserializer)? {
                Child::Nested(tally) => tally,
                Child::Text(_) | Child::Other => Tally::default(),
            },
        ))
    }
}

/// What a JSON value means to the object holding it.
enum Child<'a> {
    /// A string the object may price as media or read as a media type.
    Text(Cow<'a, str>),
    /// An object's or array's own tally.
    Nested(Tally),
    /// Anything else, including strings that can be neither.
    Other,
}

impl Child<'_> {
    fn into_owned(self) -> Child<'static> {
        match self {
            Child::Text(text) => Child::Text(Cow::Owned(text.into_owned())),
            Child::Nested(tally) => Child::Nested(tally),
            Child::Other => Child::Other,
        }
    }
}

/// Which strings under a key can matter to the object holding them.
#[derive(Clone, Copy)]
enum Keep {
    /// A media-type key: any string, since it may be read as the type.
    MediaType,
    /// `data`: any string long enough to be media.
    Data,
    /// Other keys: long data URLs.
    DataUrl,
    /// Array items and the body itself: none.
    Nothing,
}

impl Keep {
    fn of(key: &str) -> Self {
        if MIME_KEYS.contains(&key) {
            Keep::MediaType
        } else if key == "data" {
            Keep::Data
        } else {
            Keep::DataUrl
        }
    }

    fn keeps(self, text: &str) -> bool {
        match self {
            Keep::MediaType => true,
            Keep::Data => text.len() >= MIN_MEDIA_CHARS,
            Keep::DataUrl => text.len() >= MIN_MEDIA_CHARS && text.starts_with("data:"),
            Keep::Nothing => false,
        }
    }
}

/// Reads any JSON value as a `Child`, through `deserialize_any` like `Value`.
struct ChildSeed(Keep);

impl<'de> DeserializeSeed<'de> for ChildSeed {
    type Value = Child<'de>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_any(self)
    }
}

impl<'de> Visitor<'de> for ChildSeed {
    type Value = Child<'de>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("any valid JSON value")
    }

    fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
        Ok(Child::Other)
    }

    fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
        Ok(Child::Other)
    }

    fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
        Ok(Child::Other)
    }

    fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
        Ok(Child::Other)
    }

    fn visit_unit<E>(self) -> Result<Self::Value, E> {
        Ok(Child::Other)
    }

    fn visit_none<E>(self) -> Result<Self::Value, E> {
        Ok(Child::Other)
    }

    fn visit_borrowed_str<E>(self, text: &'de str) -> Result<Self::Value, E> {
        Ok(if self.0.keeps(text) {
            Child::Text(Cow::Borrowed(text))
        } else {
            Child::Other
        })
    }

    fn visit_str<E>(self, text: &str) -> Result<Self::Value, E> {
        Ok(if self.0.keeps(text) {
            Child::Text(Cow::Owned(text.to_owned()))
        } else {
            Child::Other
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut items: A) -> Result<Self::Value, A::Error> {
        let mut tally = Tally::default();
        while let Some(item) = items.next_element_seed(ChildSeed(Keep::Nothing))? {
            if let Child::Nested(nested) = item {
                tally.add(&nested);
            }
        }
        Ok(Child::Nested(tally))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let Some(mut key) = map.next_key_seed(StrSeed)? else {
            return Ok(Child::Nested(Tally::default()));
        };
        if key == RAW_VALUE_TOKEN {
            // As `Value` does: the string holds JSON that stands in for the
            // object, read with fresh limits, and the object must end here.
            let json = map.next_value_seed(StrSeed)?;
            let mut nested = serde_json::Deserializer::from_str(&json);
            let child = ChildSeed(self.0)
                .deserialize(&mut nested)
                .and_then(|child| nested.end().map(|()| child))
                .map_err(<A::Error as de::Error>::custom)?;
            return Ok(child.into_owned());
        }
        // A repeated key keeps its last value, as in a parsed `Value`.
        let mut entries = HashMap::new();
        loop {
            let child = map.next_value_seed(ChildSeed(Keep::of(&key)))?;
            entries.insert(key, child);
            match map.next_key_seed(StrSeed)? {
                Some(next) => key = next,
                None => break,
            }
        }
        Ok(Child::Nested(object_tally(&entries)))
    }
}

/// One object's media and its children's tallies.
fn object_tally(entries: &HashMap<Cow<'_, str>, Child<'_>>) -> Tally {
    // A media-type key whose value isn't a string falls through to the next.
    let mime = MIME_KEYS.iter().find_map(|key| match entries.get(*key)? {
        Child::Text(text) => Some(text.as_ref()),
        Child::Nested(_) | Child::Other => None,
    });
    let mut tally = Tally::default();
    for (key, child) in entries {
        match child {
            Child::Text(text) if text.len() >= MIN_MEDIA_CHARS => {
                if let Some((pdf, payload)) = media(key, text, mime) {
                    tally.encoded_bytes += text.len() as u64;
                    tally.tokens += if pdf {
                        pdf_tokens(payload)
                    } else {
                        IMAGE_TOKEN_ALLOWANCE
                    };
                }
            }
            Child::Nested(nested) => tally.add(nested),
            Child::Text(_) | Child::Other => {}
        }
    }
    tally
}

/// Reads a string, borrowing it from the body when it has no escapes.
struct StrSeed;

impl<'de> DeserializeSeed<'de> for StrSeed {
    type Value = Cow<'de, str>;

    fn deserialize<D: de::Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_str(self)
    }
}

impl<'de> Visitor<'de> for StrSeed {
    type Value = Cow<'de, str>;

    fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
        formatter.write_str("a string")
    }

    fn visit_borrowed_str<E>(self, text: &'de str) -> Result<Self::Value, E> {
        Ok(Cow::Borrowed(text))
    }

    fn visit_str<E>(self, text: &str) -> Result<Self::Value, E> {
        Ok(Cow::Owned(text.to_owned()))
    }

    fn visit_string<E>(self, text: String) -> Result<Self::Value, E> {
        Ok(Cow::Owned(text))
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
/// Matches of one pattern don't overlap.
fn page_count(pdf: &[u8]) -> usize {
    let mut count = 0;
    for pattern in [&b"/Type/Page"[..], &b"/Type /Page"[..]] {
        for at in memchr::memmem::find_iter(pdf, pattern) {
            let after = pdf.get(at + pattern.len()).copied();
            if !after.is_some_and(|byte| byte.is_ascii_alphanumeric()) {
                count += 1;
            }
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

    /// The estimate as it was before the borrowing scan: the body parsed into
    /// a `Value` and walked.
    fn reference_input_tokens(body: &[u8]) -> u64 {
        let text_estimate = (body.len() as u64).div_ceil(4);
        if body.len() < MEDIA_SCAN_THRESHOLD {
            return text_estimate;
        }
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
            return text_estimate;
        };
        let mut tally = Tally::default();
        reference_walk(&value, &mut tally);
        (body.len() as u64)
            .saturating_sub(tally.encoded_bytes)
            .div_ceil(4)
            .saturating_add(tally.tokens)
    }

    fn reference_walk(value: &serde_json::Value, tally: &mut Tally) {
        match value {
            serde_json::Value::Object(map) => {
                let mime = ["media_type", "mime_type", "mimeType"]
                    .iter()
                    .find_map(|key| map.get(*key)?.as_str());
                for (key, child) in map {
                    if let serde_json::Value::String(text) = child {
                        if text.len() >= MIN_MEDIA_CHARS {
                            if let Some((pdf, payload)) = media(key, text, mime) {
                                tally.encoded_bytes += text.len() as u64;
                                tally.tokens += if pdf {
                                    reference_pdf_tokens(payload)
                                } else {
                                    IMAGE_TOKEN_ALLOWANCE
                                };
                                continue;
                            }
                        }
                    }
                    reference_walk(child, tally);
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    reference_walk(item, tally);
                }
            }
            _ => {}
        }
    }

    fn reference_pdf_tokens(payload: &str) -> u64 {
        let fallback = (payload.len() as u64).div_ceil(4);
        let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(payload.trim()) else {
            return fallback;
        };
        match reference_page_count(&bytes) {
            0 => fallback,
            pages => (pages as u64)
                .saturating_mul(PDF_PAGE_TOKEN_ALLOWANCE)
                .min(fallback),
        }
    }

    fn reference_page_count(pdf: &[u8]) -> usize {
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

    /// A small uncompressed PDF with `pages` page objects, padded to `pad`
    /// bytes, as base64.
    fn pdf_payload(pages: usize, pad: usize) -> String {
        let mut pdf = b"%PDF-1.4\n1 0 obj << /Type /Pages /Count 3 >> endobj\n".to_vec();
        for page in 0..pages {
            let spacing = if page % 2 == 0 { " " } else { "" };
            pdf.extend_from_slice(
                format!("{} 0 obj << /Type{spacing}/Page >> endobj\n", page + 2).as_bytes(),
            );
        }
        // Near misses: `/Pages`, `/PageLabel` and a pattern at the very end.
        pdf.extend_from_slice(b"/Type/Pages /Type /PageLabel ");
        pdf.extend(std::iter::repeat_n(b' ', pad));
        pdf.extend_from_slice(b"/Type/Page");
        base64(&pdf)
    }

    #[test]
    fn the_borrowing_scan_matches_the_parsed_value_walk() {
        let image = base64(&vec![7u8; 300 * 1024]);
        let small = base64(&[1u8; 600]);
        let pdf = pdf_payload(5, 300 * 1024);
        let opaque_pdf = base64(&vec![9u8; 300 * 1024]);
        let pad = "p".repeat(300 * 1024);
        let mut bodies: Vec<Vec<u8>> = vec![
            // Anthropic images and a document, Google inline data in both
            // spellings, an OpenAI data URL, and an unreadable PDF.
            serde_json::to_vec(&serde_json::json!({
                "messages": [{"role": "user", "content": [
                    {"type": "image", "source": {"type": "base64", "media_type": "image/jpeg", "data": image}},
                    {"type": "document", "source": {"type": "base64", "media_type": "application/pdf", "data": pdf}},
                    {"type": "image_url", "image_url": {"url": format!("data:image/png;base64,{image}")}},
                    {"type": "image_url", "image_url": {"url": format!("data:application/pdf;base64,{pdf}")}},
                    {"type": "document", "source": {"media_type": " Application/PDF ", "data": opaque_pdf}},
                    {"type": "text", "text": pad},
                ]}],
                "contents": [{"parts": [
                    {"inline_data": {"mime_type": "image/png", "data": image}},
                    {"inlineData": {"mimeType": "application/pdf", "data": pdf}},
                    {"inline_data": {"mime_type": "text/plain", "data": image}},
                    {"inline_data": {"mime_type": "image/png", "data": small}},
                ]}],
                "strings": [image, format!("data:image/png;base64,{image}")],
            }))
            .unwrap(),
        ];
        // Hand-written bodies: duplicate keys (last wins, including over a
        // nested object), a media type that isn't a string falling through,
        // escapes in keys and values, data URLs under other keys, and
        // serde_json's raw-value token.
        let raw = serde_json::to_string(&serde_json::json!({
            "source": {"media_type": "image/png", "data": image}
        }))
        .unwrap();
        let raw_string = serde_json::to_string(&image).unwrap();
        // A JSON unicode escape's lead-in, so `{u}0064` reads as `d`.
        let u = format!("{}u", '\\');
        for text in [
            format!(
                r#"{{"source":{{"media_type":"image/png","data":"{image}","data":"{image}"}}}}"#
            ),
            format!(
                r#"{{"source":{{"data":{{"media_type":"image/png","data":"{image}"}},"data":"x"}},"pad":"{pad}"}}"#
            ),
            format!(
                r#"{{"source":{{"data":"x","data":{{"media_type":"image/png","data":"{image}"}}}}}}"#
            ),
            format!(
                r#"{{"source":{{"media_type":"image/png","media_type":"text/plain","data":"{image}"}}}}"#
            ),
            format!(
                r#"{{"source":{{"media_type":"text/plain","media_type":"image/png","data":"{image}"}}}}"#
            ),
            format!(
                r#"{{"source":{{"media_type":"image/png","media_type":7,"mime_type":"application/pdf","data":"{pdf}"}}}}"#
            ),
            format!(
                r#"{{"source":{{"media_type":null,"mimeType":"image/gif","data":"{image}"}}}}"#
            ),
            format!(r#"{{"source":{{"media_type":{{"x":1}},"data":"{image}"}},"pad":"{pad}"}}"#),
            format!(r#"{{"source":{{"me{u}0064ia_type":"image/png","d{u}0061ta":"{image}\n"}}}}"#),
            format!(r#"{{"source":{{"media_type":"image/png","data":"{image}{u}0041"}}}}"#),
            format!(r#"{{"source":{{"media_type":"application/pdf","data":"{pdf}{u}0041"}}}}"#),
            format!(
                r#"{{"source":{{"media_type":"application/pdf","data":"{}"}}}}"#,
                pdf.replace('/', r"\/")
            ),
            format!(
                r#"{{"url":"data:image/png;base64,{image}","other":"data:text/plain;base64,{image}","bad":"data:image/png,{image}"}}"#
            ),
            format!(
                r#"{{"$serde_json::private::RawValue":{},"pad":"{pad}"}}"#,
                serde_json::to_string(&raw).unwrap()
            ),
            format!(
                r#"{{"$serde_json::private::RawValue":{}}}"#,
                serde_json::to_string(&raw).unwrap()
            ),
            format!(
                r#"{{"source":{{"media_type":"image/png","data":{{"$serde_json::private::RawValue":{}}}}}}}"#,
                serde_json::to_string(&raw_string).unwrap()
            ),
            format!(
                r#"{{"list":[{{"$serde_json::private::RawValue":{}}}],"pad":"{pad}"}}"#,
                serde_json::to_string(&raw_string).unwrap()
            ),
            format!(r#"{{"$serde_json::private::RawValue":7,"pad":"{pad}"}}"#),
            format!(r#"{{"$serde_json::private::RawValue":"{{not json","pad":"{pad}"}}"#),
            format!(
                r#"{{"a":1,"$serde_json::private::RawValue":"{{}}","pad":"{pad}","source":{{"media_type":"image/png","data":"{image}"}}}}"#
            ),
            format!(
                r#"["{image}",{{"media_type":"image/png","data":"{image}"}},1e3,-2,true,null]"#
            ),
            format!(r#""{image}""#),
            // Invalid JSON falls back to the text estimate.
            format!(r#"{{"source":{{"media_type":"image/png","data":"{image}"}}"#),
            format!(r#"{{"source":{{"media_type":"image/png","data":"{image}"}}}} trailing"#),
            format!(r#"{{"source":{{"media_type":"image/png","data":"{image}"}},}}"#),
            format!(r#"{{"n":1e400,"source":{{"media_type":"image/png","data":"{image}"}}}}"#),
            format!(r#"{{"bad":"\x","source":{{"media_type":"image/png","data":"{image}"}}}}"#),
            format!(r#"{{7:1,"source":{{"media_type":"image/png","data":"{image}"}}}}"#),
            format!(
                r#"{}{{"media_type":"image/png","data":"{image}"}}{}"#,
                "[".repeat(126),
                "]".repeat(126)
            ),
            format!(
                r#"{}{{"media_type":"image/png","data":"{image}"}}{}"#,
                "[".repeat(127),
                "]".repeat(127)
            ),
        ] {
            bodies.push(text.into_bytes());
        }
        let mut invalid_utf8 =
            format!(r#"{{"source":{{"media_type":"image/png","data":"{image}"}},"x":""#)
                .into_bytes();
        invalid_utf8.extend_from_slice(b"\xff\"}");
        bodies.push(invalid_utf8);
        // Under the scan threshold.
        bodies.push(format!(r#"{{"media_type":"image/png","data":"{small}"}}"#).into_bytes());

        let mut scanned = 0;
        for (index, body) in bodies.iter().enumerate() {
            let expected = reference_input_tokens(body);
            assert_eq!(input_tokens(body), expected, "body {index}");
            if expected != (body.len() as u64).div_ceil(4) {
                scanned += 1;
            }
        }
        // Most bodies hold media that the estimate prices below their bytes.
        assert!(scanned >= 15, "{scanned}");
    }

    #[test]
    fn page_counts_match_the_skip_by_pattern_loop() {
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"/Type/Page".to_vec(),
            b"/Type/Pages/Type /Page/Type/Page1/Type/Page /Type /Page>>".to_vec(),
            b"/Type/Page/Type/Page/Type /Page /Type/PageX".to_vec(),
            b"/Type /Type/Page/Type/Type /Page".repeat(50),
            base64::engine::general_purpose::STANDARD
                .decode(pdf_payload(7, 4096))
                .unwrap(),
        ];
        for (index, pdf) in cases.iter().enumerate() {
            assert_eq!(page_count(pdf), reference_page_count(pdf), "case {index}");
        }
        assert_eq!(page_count(b"/Type/Page/Type /Page /Type/Pages"), 2);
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
