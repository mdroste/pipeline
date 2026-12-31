//! Bounded host-tool execution for direct API providers.

use super::{
    await_or_cancel, read_bytes_limited, read_file_for_tool_limited, read_image_for_tool,
    read_pdf_for_tool, slice_text_range, text_line_bounds, validate_tool_path, verbose_log,
    write_file_for_tool, MediaPolicy, ToolAccess, ToolImage, ToolResult,
    DEFAULT_BATCH_TEXT_ITEM_BYTES, MAX_BATCH_ASSET_RAW_BYTES, MAX_BATCH_ASSET_REQUESTS,
    MAX_BATCH_TEXT_BYTES, MAX_BATCH_TEXT_ITEM_BYTES, MAX_BATCH_TEXT_REQUESTS, MAX_IMAGE_SIZE,
    MAX_READ_SIZE, MAX_TOOL_ARGUMENT_BYTES, MAX_TOOL_ARGUMENT_BYTES_TOTAL, MAX_TOOL_PDF_SIZE,
    MAX_TOOL_READ_BYTES, OPENAI_MEDIA_POLICY, OTHER_TOOL_ALLOWANCE,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct ToolBudget {
    read_limit: Option<usize>,
    pub(super) read_calls: usize,
    pub(super) read_bytes: usize,
    tool_calls: usize,
    argument_bytes: usize,
    pub(super) encoded_media_bytes: usize,
    /// PDFs already copied for page rendering in this invocation, keyed by
    /// path, size and modification time, so paging copies each file once.
    staged_pdfs: std::collections::HashMap<StagedPdfKey, std::sync::Arc<StagedPdf>>,
}

type StagedPdfKey = (std::path::PathBuf, u64, Option<std::time::SystemTime>);
/// A private copy of a PDF the model is paging through.
struct StagedPdf {
    _dir: tempfile::TempDir,
    path: std::path::PathBuf,
    /// The copy's page count, read once on the first page view.
    page_count: std::sync::OnceLock<u32>,
}
/// Distinct PDFs kept staged per invocation; others are copied per page.
const MAX_STAGED_PDFS: usize = 4;
/// Largest rendered page image returned to the model.
const MAX_PDF_PAGE_IMAGE_BYTES: usize = 4 * 1024 * 1024;

impl ToolBudget {
    pub(crate) fn for_access(access: &ToolAccess) -> Self {
        Self {
            read_limit: access.read_limit,
            ..Self::default()
        }
    }

    fn max_reads(&self) -> usize {
        self.read_limit
            .unwrap_or(crate::settings::Settings::DEFAULT_REVIEW_READS as usize)
    }

    pub(crate) fn max_calls(&self) -> usize {
        (self.max_reads() + OTHER_TOOL_ALLOWANCE).max(64)
    }

    pub(super) fn reader_spent(&self) -> bool {
        self.read_calls >= self.max_reads() || self.read_bytes >= MAX_TOOL_READ_BYTES
    }

    /// [`Self::reserve_tool_call`] for a provider tool loop: a used-up call
    /// count or cumulative argument budget returns `Ok(false)` so the loop can
    /// ask for a final answer. An oversized single call stays an error.
    pub(super) fn reserve_loop_tool_call(&mut self, argument_bytes: usize) -> Result<bool, String> {
        if argument_bytes > MAX_TOOL_ARGUMENT_BYTES {
            return self.reserve_tool_call(argument_bytes).map(|()| true);
        }
        Ok(self.reserve_tool_call(argument_bytes).is_ok())
    }

    pub(super) fn reserve_tool_call(&mut self, argument_bytes: usize) -> Result<(), String> {
        if argument_bytes > MAX_TOOL_ARGUMENT_BYTES {
            return Err(format!(
                "Tool-call arguments exceeded the {} MB per-call safety limit",
                MAX_TOOL_ARGUMENT_BYTES / 1024 / 1024
            ));
        }
        let next_calls = self
            .tool_calls
            .checked_add(1)
            .ok_or("Tool-call count overflowed")?;
        let max_calls = self.max_calls();
        if next_calls > max_calls {
            return Err(format!(
                "Tool-call count exceeded the {max_calls}-call safety limit. Stop using tools and submit your final answer now. Flag unresolved checks for manual review."
            ));
        }
        let next_bytes = self
            .argument_bytes
            .checked_add(argument_bytes)
            .ok_or("Tool-call argument byte count overflowed")?;
        if next_bytes > MAX_TOOL_ARGUMENT_BYTES_TOTAL {
            return Err(format!(
                "Tool-call arguments exceeded the {} MB cumulative safety limit",
                MAX_TOOL_ARGUMENT_BYTES_TOTAL / 1024 / 1024
            ));
        }
        self.tool_calls = next_calls;
        self.argument_bytes = next_bytes;
        Ok(())
    }

    fn reserve_read(&mut self) -> Result<usize, String> {
        let limit = self.max_reads();
        if self.read_calls >= limit {
            return Err(format!(
                "Read limit reached ({limit} reads per model invocation). Stop reading. Finish without asking the user. Flag findings that still require visual verification for manual review."
            ));
        }
        let remaining = MAX_TOOL_READ_BYTES.saturating_sub(self.read_bytes);
        if remaining == 0 {
            return Err(format!(
                "Read byte budget reached ({} MB per model invocation). Stop reading and finish without asking the user.",
                MAX_TOOL_READ_BYTES / 1024 / 1024
            ));
        }
        self.read_calls += 1;
        Ok(remaining)
    }

    fn record_read_bytes(&mut self, bytes: usize) {
        self.read_bytes = self
            .read_bytes
            .saturating_add(bytes)
            .min(MAX_TOOL_READ_BYTES);
    }
}

/// Base64-encoded image/PDF bytes this tool result would add to the request.
fn encoded_media_bytes(result: &ToolResult) -> usize {
    match result {
        ToolResult::PdfBase64(data) => data.len(),
        ToolResult::ImageBase64 { data, .. } => data.len(),
        ToolResult::ImageBatch { images, .. } => images.iter().map(|image| image.data.len()).sum(),
        ToolResult::Text(_) | ToolResult::Error(_) => 0,
    }
}

/// Below this much encoded room, the media budget is described as used up.
const MEDIA_BUDGET_USED_UP_FLOOR: usize = 256 * 1024;
/// Most text one `Read` call returns. Larger files continue through
/// `ReadTextBatch`, so one result cannot fill the model's context window.
pub(super) const READ_RESULT_BYTES: usize = 256 * 1024;

/// Raw bytes that still fit in the provider's per-request media budget after
/// `pending_encoded` bytes not yet charged to it. Base64 turns every 3 raw
/// bytes into 4, so a read capped here always fits once encoded.
fn media_raw_left(budget: &ToolBudget, media: &MediaPolicy, pending_encoded: usize) -> usize {
    let encoded_left = media
        .encoded_media_budget
        .saturating_sub(budget.encoded_media_bytes)
        .saturating_sub(pending_encoded);
    (encoded_left / 4) * 3
}

const MEDIA_BUDGET_USED_UP: &str =
    "The image/PDF budget for this request is used up. Use the images already provided. Flag any remaining visual checks for manual review without asking the user.";

/// Point an oversized media read at the request's media budget when that,
/// rather than the file-size or read limits, is what refused it.
fn explain_media_cap(error: String, media_limited: bool, media_raw_left: usize) -> String {
    if media_limited && error.starts_with("File too large") {
        format!(
            "{error}. The image/PDF budget for this request has room for {:.1} MB more; request fewer or smaller images.",
            media_raw_left as f64 / 1024.0 / 1024.0
        )
    } else {
        error
    }
}

/// Replace a media-bearing result with a tool error once its payload would
/// push the conversation past the provider's per-request media budget. The
/// read tools cap their reads to the remaining budget first, so this is a
/// backstop.
pub(super) fn enforce_media_budget(
    result: ToolResult,
    budget: &mut ToolBudget,
    media: &MediaPolicy,
) -> ToolResult {
    let encoded = encoded_media_bytes(&result);
    if encoded == 0 {
        return result;
    }
    let next = budget.encoded_media_bytes.saturating_add(encoded);
    if next > media.encoded_media_budget {
        let left = media
            .encoded_media_budget
            .saturating_sub(budget.encoded_media_bytes);
        if left < MEDIA_BUDGET_USED_UP_FLOOR {
            return ToolResult::Error(MEDIA_BUDGET_USED_UP.into());
        }
        let mb = |bytes: usize| bytes as f64 / 1024.0 / 1024.0;
        return ToolResult::Error(format!(
            "This result needs {:.1} MB encoded, but only {:.1} MB of the {:.0} MB image/PDF budget for this request remains; request fewer or smaller images",
            mb(encoded),
            mb(left),
            mb(media.encoded_media_budget)
        ));
    }
    budget.encoded_media_bytes = next;
    result
}

const TOOL_IO_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
type TextBatchRequestKey = (String, Option<usize>, Option<usize>, Option<usize>, usize);

async fn run_blocking_tool<T, F>(operation: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    let pass_key = crate::pipeline::logging::current_pass();
    let task = crate::run_scope::spawn_blocking(operation);
    match tokio::time::timeout(TOOL_IO_TIMEOUT, await_or_cancel(task, pass_key.as_deref())).await {
        Ok(Ok(joined)) => joined.map_err(|e| format!("File tool task failed: {e}"))?,
        Ok(Err(cancelled)) => Err(cancelled),
        Err(_) => Err(format!(
            "File tool operation exceeded the {} second limit",
            TOOL_IO_TIMEOUT.as_secs()
        )),
    }
}

pub(super) async fn execute_read_text_batch(
    input: &serde_json::Value,
    budget: &mut ToolBudget,
    access: &ToolAccess,
) -> ToolResult {
    let Some(requests) = input.get("requests").and_then(serde_json::Value::as_array) else {
        return ToolResult::Error("ReadTextBatch requires a requests array".to_string());
    };
    if requests.is_empty() || requests.len() > MAX_BATCH_TEXT_REQUESTS {
        return ToolResult::Error(format!(
            "ReadTextBatch accepts 1 to {MAX_BATCH_TEXT_REQUESTS} requests"
        ));
    }

    let mut items = Vec::with_capacity(requests.len());
    let mut seen: std::collections::HashMap<TextBatchRequestKey, usize> =
        std::collections::HashMap::new();
    // Cache both successful loads and validation/read errors. Distinct ranges
    // from one paper file therefore perform one filesystem read, while every
    // non-duplicate evidence range still consumes the existing read-call and
    // returned-byte budgets.
    let mut loaded_files: std::collections::HashMap<String, Result<String, String>> =
        std::collections::HashMap::new();
    let mut returned_bytes = 0usize;

    for (index, request) in requests.iter().enumerate() {
        let path = request
            .get("file_path")
            .or_else(|| request.get("path"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let offset = match request.get("offset") {
            Some(value) => match value.as_u64().and_then(|value| usize::try_from(value).ok()) {
                Some(value) => Some(value),
                None => {
                    items.push(serde_json::json!({
                        "index": index,
                        "error": "offset must be a non-negative integer"
                    }));
                    continue;
                }
            },
            None => None,
        };
        let start_line = match request.get("start_line") {
            Some(value) => match value.as_u64().and_then(|value| usize::try_from(value).ok()) {
                Some(value) if value > 0 => Some(value),
                _ => {
                    items.push(serde_json::json!({
                        "index": index,
                        "error": "start_line must be a positive 1-based integer"
                    }));
                    continue;
                }
            },
            None => None,
        };
        let end_line = match request.get("end_line") {
            Some(value) => match value.as_u64().and_then(|value| usize::try_from(value).ok()) {
                Some(value) if value > 0 => Some(value),
                _ => {
                    items.push(serde_json::json!({
                        "index": index,
                        "error": "end_line must be a positive 1-based integer"
                    }));
                    continue;
                }
            },
            None => None,
        };
        let max_bytes = match request.get("max_bytes") {
            Some(value) => match value.as_u64().and_then(|value| usize::try_from(value).ok()) {
                Some(value) if (1..=MAX_BATCH_TEXT_ITEM_BYTES).contains(&value) => value,
                _ => {
                    items.push(serde_json::json!({
                        "index": index,
                        "error": format!(
                            "max_bytes must be between 1 and {MAX_BATCH_TEXT_ITEM_BYTES}"
                        )
                    }));
                    continue;
                }
            },
            None => DEFAULT_BATCH_TEXT_ITEM_BYTES,
        };
        if path.is_empty() {
            items.push(serde_json::json!({
                "index": index,
                "error": "file_path is required"
            }));
            continue;
        }
        if offset.is_some() && (start_line.is_some() || end_line.is_some()) {
            items.push(serde_json::json!({
                "index": index,
                "error": "offset is mutually exclusive with start_line/end_line"
            }));
            continue;
        }
        if start_line
            .zip(end_line)
            .is_some_and(|(start, end)| end < start)
        {
            items.push(serde_json::json!({
                "index": index,
                "error": "end_line must be greater than or equal to start_line"
            }));
            continue;
        }

        let key = (path.to_string(), offset, start_line, end_line, max_bytes);
        if let Some(original) = seen.get(&key) {
            items.push(serde_json::json!({
                "index": index,
                "duplicate_of": original
            }));
            continue;
        }
        seen.insert(key, index);

        let batch_limit = access
            .text_result_limit
            .map_or(MAX_BATCH_TEXT_BYTES, |limit| {
                limit.min(MAX_BATCH_TEXT_BYTES)
            });
        let batch_remaining = batch_limit.saturating_sub(returned_bytes);
        if batch_remaining == 0 {
            items.push(serde_json::json!({
                "index": index,
                "error": format!(
                    "ReadTextBatch reached its {batch_limit}-byte response budget; ask for this range in another call"
                )
            }));
            continue;
        }
        let global_remaining = match budget.reserve_read() {
            Ok(remaining) => remaining,
            Err(error) => {
                items.push(serde_json::json!({ "index": index, "error": error }));
                continue;
            }
        };
        let limit = max_bytes.min(batch_remaining).min(global_remaining);
        if !loaded_files.contains_key(path) {
            let owned_path = path.to_string();
            let access = access.clone();
            let loaded = run_blocking_tool(move || {
                if owned_path.to_ascii_lowercase().ends_with(".pdf") {
                    return Err(
                        "Cannot read PDF as text. Use rendered page assets instead.".to_string()
                    );
                }
                read_file_for_tool_limited(&access, &owned_path, MAX_READ_SIZE)
            })
            .await;
            loaded_files.insert(path.to_string(), loaded);
        }
        let range = match loaded_files.get(path).expect("batch file cache populated") {
            Ok(text) => {
                let bounds = if start_line.is_some() || end_line.is_some() {
                    text_line_bounds(text, start_line, end_line)
                } else {
                    Ok((offset.unwrap_or(0), text.len()))
                };
                bounds.and_then(|(start, end)| slice_text_range(text, start, end, limit))
            }
            Err(error) => Err(error.clone()),
        };
        match range {
            Ok(range) => {
                let bytes = range.content.len();
                returned_bytes = returned_bytes.saturating_add(bytes);
                budget.record_read_bytes(bytes);
                items.push(serde_json::json!({
                    "index": index,
                    "start_offset": range.start_offset,
                    "end_offset": range.end_offset,
                    "requested_start_line": start_line,
                    "requested_end_line": end_line,
                    "next_offset": range.next_offset,
                    "truncated": range.next_offset.is_some(),
                    "content": range.content
                }));
            }
            Err(error) => items.push(serde_json::json!({ "index": index, "error": error })),
        }
    }

    match serde_json::to_string(&serde_json::json!({ "items": items })) {
        Ok(content) => ToolResult::Text(content),
        Err(error) => ToolResult::Error(format!("Failed to encode ReadTextBatch result: {error}")),
    }
}

pub(super) async fn execute_read_assets_batch(
    input: &serde_json::Value,
    budget: &mut ToolBudget,
    access: &ToolAccess,
    media: &MediaPolicy,
) -> ToolResult {
    let Some(paths) = input
        .get("file_paths")
        .or_else(|| input.get("paths"))
        .and_then(serde_json::Value::as_array)
    else {
        return ToolResult::Error(
            "ReadDocumentAssetsBatch requires a file_paths array".to_string(),
        );
    };
    if paths.is_empty() || paths.len() > MAX_BATCH_ASSET_REQUESTS {
        return ToolResult::Error(format!(
            "ReadDocumentAssetsBatch accepts 1 to {MAX_BATCH_ASSET_REQUESTS} paths"
        ));
    }

    let mut items = Vec::with_capacity(paths.len());
    let mut images = Vec::new();
    let mut seen: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut returned_raw_bytes = 0usize;
    // Encoded bytes of this batch's images, charged to the media budget only
    // when the whole result is returned.
    let mut batch_encoded = 0usize;

    for (index, value) in paths.iter().enumerate() {
        let Some(path) = value.as_str().filter(|path| !path.is_empty()) else {
            items.push(serde_json::json!({
                "index": index,
                "error": "Every file_paths item must be a non-empty string"
            }));
            continue;
        };
        if let Some(original) = seen.get(path) {
            items.push(serde_json::json!({
                "index": index,
                "duplicate_of": original
            }));
            continue;
        }
        seen.insert(path.to_string(), index);

        // Checked before reserving a read, so a skipped item costs nothing.
        let media_left = media_raw_left(budget, media, batch_encoded);
        if media_left == 0 {
            items.push(serde_json::json!({ "index": index, "error": MEDIA_BUDGET_USED_UP }));
            continue;
        }
        let global_remaining = match budget.reserve_read() {
            Ok(remaining) => remaining,
            Err(error) => {
                items.push(serde_json::json!({ "index": index, "error": error }));
                continue;
            }
        };
        let batch_remaining = MAX_BATCH_ASSET_RAW_BYTES.saturating_sub(returned_raw_bytes);
        if batch_remaining == 0 {
            items.push(serde_json::json!({
                "index": index,
                "error": format!(
                    "ReadDocumentAssetsBatch reached its {} MiB raw-image budget",
                    MAX_BATCH_ASSET_RAW_BYTES / 1024 / 1024
                )
            }));
            continue;
        }
        let remaining = global_remaining.min(batch_remaining).min(media_left);
        let media_limited = media_left < global_remaining.min(batch_remaining);
        let owned_path = path.to_string();
        let access = access.clone();
        match run_blocking_tool(move || read_image_for_tool(&access, &owned_path, remaining)).await
        {
            Ok((data, media_type, raw_bytes)) => {
                returned_raw_bytes = returned_raw_bytes.saturating_add(raw_bytes);
                batch_encoded = batch_encoded.saturating_add(data.len());
                budget.record_read_bytes(raw_bytes);
                let media_index = images.len();
                items.push(serde_json::json!({
                    "index": index,
                    "media_index": media_index,
                    "media_type": media_type
                }));
                images.push(ToolImage { data, media_type });
            }
            Err(error) => items.push(serde_json::json!({
                "index": index,
                "error": explain_media_cap(error, media_limited, media_left)
            })),
        }
    }

    let metadata = match serde_json::to_string(&serde_json::json!({ "items": items })) {
        Ok(metadata) => metadata,
        Err(error) => {
            return ToolResult::Error(format!(
                "Failed to encode ReadDocumentAssetsBatch result: {error}"
            ))
        }
    };
    if images.is_empty() {
        ToolResult::Text(metadata)
    } else {
        ToolResult::ImageBatch { metadata, images }
    }
}

pub(super) struct BoundedRead {
    pub(super) content: String,
    pub(super) returned_bytes: usize,
}

/// Cap a whole-file `Read` at `limit` bytes on a character boundary, with a
/// note telling the model where `ReadTextBatch` continues.
pub(super) fn bounded_read_text(content: String, limit: usize) -> BoundedRead {
    if content.len() <= limit {
        let returned_bytes = content.len();
        return BoundedRead {
            content,
            returned_bytes,
        };
    }
    let end = content.floor_char_boundary(limit);
    let total = content.len();
    let mut text = content;
    text.truncate(end);
    text.push_str(&format!(
        "\n\n[Read stopped after {end} of {total} bytes. Continue with ReadTextBatch using offset={end}.]"
    ));
    BoundedRead {
        content: text,
        returned_bytes: end,
    }
}

/// Execute a tool call. Filesystem work runs on the blocking pool so a slow
/// or hostile filesystem entry cannot stall the async API loop.
#[allow(clippy::too_many_arguments)]
pub(super) async fn execute_tool(
    app: &crate::emit::EventBus,
    name: &str,
    input: &serde_json::Value,
    label: &str,
    iteration: usize,
    budget: &mut ToolBudget,
    access: &ToolAccess,
    media: &MediaPolicy,
) -> ToolResult {
    let result = match name {
        "Read" => {
            let path = input
                .get("file_path")
                .or_else(|| input.get("path"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            verbose_log(
                app,
                format!("[api] {label}: Read tool call #{} -> {path}", iteration + 1),
            );
            let is_pdf = path.to_lowercase().ends_with(".pdf");
            if is_pdf && !media.pdf_reads {
                // Reject before reading so the read budget is not charged for
                // bytes the tool-result converter would discard anyway.
                return ToolResult::Error(
                    "This provider cannot accept PDF content from Read. Use the extracted document text or rendered page assets instead.".to_string(),
                );
            }
            let media_left = media_raw_left(budget, media, 0);
            if is_pdf && media_left == 0 {
                return ToolResult::Error(MEDIA_BUDGET_USED_UP.into());
            }
            let remaining = match budget.reserve_read() {
                Ok(remaining) => remaining,
                Err(error) => return ToolResult::Error(error),
            };
            if is_pdf {
                let owned_path = path.to_string();
                let access = access.clone();
                let limit = remaining.min(media_left);
                let media_limited = media_left < remaining.min(MAX_TOOL_PDF_SIZE);
                match run_blocking_tool(move || read_pdf_for_tool(&access, &owned_path, limit))
                    .await
                {
                    Ok(data) => {
                        budget.record_read_bytes(data.len().saturating_mul(3) / 4);
                        ToolResult::PdfBase64(data)
                    }
                    Err(e) => ToolResult::Error(explain_media_cap(e, media_limited, media_left)),
                }
            } else {
                let owned_path = path.to_string();
                let limit = access
                    .text_result_limit
                    .map_or(READ_RESULT_BYTES, |limit| limit.min(READ_RESULT_BYTES));
                let access = access.clone();
                match run_blocking_tool(move || {
                    read_file_for_tool_limited(&access, &owned_path, remaining)
                })
                .await
                {
                    Ok(content) => {
                        let text = bounded_read_text(content, limit);
                        budget.record_read_bytes(text.returned_bytes);
                        ToolResult::Text(text.content)
                    }
                    Err(e) => ToolResult::Error(e),
                }
            }
        }
        "ReadTextBatch" => {
            verbose_log(
                app,
                format!("[api] {label}: ReadTextBatch tool call #{}", iteration + 1),
            );
            execute_read_text_batch(input, budget, access).await
        }
        "ReadDocumentAsset" => {
            let path = input
                .get("file_path")
                .or_else(|| input.get("path"))
                .and_then(|value| value.as_str())
                .unwrap_or("");
            verbose_log(
                app,
                format!(
                    "[api] {label}: ReadDocumentAsset tool call #{} -> {path}",
                    iteration + 1
                ),
            );
            let media_left = media_raw_left(budget, media, 0);
            if media_left == 0 {
                return ToolResult::Error(MEDIA_BUDGET_USED_UP.into());
            }
            let remaining = match budget.reserve_read() {
                Ok(remaining) => remaining,
                Err(error) => return ToolResult::Error(error),
            };
            let owned_path = path.to_string();
            let access = access.clone();
            let limit = remaining.min(media_left);
            let media_limited = media_left < remaining.min(MAX_IMAGE_SIZE);
            match run_blocking_tool(move || read_image_for_tool(&access, &owned_path, limit)).await
            {
                Ok((data, media_type, raw_bytes)) => {
                    budget.record_read_bytes(raw_bytes);
                    ToolResult::ImageBase64 { data, media_type }
                }
                Err(error) => {
                    ToolResult::Error(explain_media_cap(error, media_limited, media_left))
                }
            }
        }
        "ReadDocumentAssetsBatch" => {
            verbose_log(
                app,
                format!(
                    "[api] {label}: ReadDocumentAssetsBatch tool call #{}",
                    iteration + 1
                ),
            );
            execute_read_assets_batch(input, budget, access, media).await
        }
        "Write" => {
            let path = input
                .get("file_path")
                .or_else(|| input.get("path"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let Some(content) = input.get("content").and_then(|v| v.as_str()) else {
                return ToolResult::Error("Write requires string content".into());
            };
            verbose_log(
                app,
                format!(
                    "[api] {label}: Write tool call #{} -> {path} ({} bytes)",
                    iteration + 1,
                    content.len()
                ),
            );
            // The bounded atomic write must settle before this future can be dropped.
            // A detached blocking task could otherwise commit after run finalization.
            match write_file_for_tool(access, path, content) {
                Ok(msg) => ToolResult::Text(msg),
                Err(e) => ToolResult::Error(e),
            }
        }
        _ => {
            verbose_log(
                app,
                format!("[api] {label}: unknown tool '{name}', skipping"),
            );
            ToolResult::Error(format!("Tool '{name}' is not available"))
        }
    };
    enforce_media_budget(result, budget, media)
}

/// Bounded host tool execution used by native provider bridges. Authority is
/// supplied by the host invocation, never by model-provided identifiers.
pub(crate) async fn execute_native_tool(
    app: &crate::emit::EventBus,
    name: &str,
    input: &serde_json::Value,
    budget: &mut ToolBudget,
    access: &ToolAccess,
) -> ToolResult {
    let bytes = match serde_json::to_vec(input) {
        Ok(bytes) => bytes.len(),
        Err(error) => return ToolResult::Error(error.to_string()),
    };
    if let Err(error) = budget.reserve_tool_call(bytes) {
        return ToolResult::Error(error);
    }
    // Writes are bounded and atomic. Complete them in this poll so dropping
    // the invocation cannot leave a detached mutation racing artifact ingest.
    if name == "Write" {
        let path = input
            .get("file_path")
            .or_else(|| input.get("path"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let Some(content) = input.get("content").and_then(serde_json::Value::as_str) else {
            return ToolResult::Error("Write requires string content".into());
        };
        return match write_file_for_tool(access, path, content) {
            Ok(message) => ToolResult::Text(message),
            Err(error) => ToolResult::Error(error),
        };
    }
    let path = input
        .get("file_path")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    if name == "ReadPdfPage" || (name == "Read" && path.to_ascii_lowercase().ends_with(".pdf")) {
        let page = input
            .get("page")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(1);
        if page == 0 || page > crate::pipeline::extract::MAX_RENDERED_PDF_PAGES as u64 {
            return ToolResult::Error("PDF page is outside the supported range".into());
        }
        let large = input["large"] == true;
        // The read budget counts what reaches the model, one page image per
        // call, not the whole PDF behind it.
        let remaining = match budget.reserve_read() {
            Ok(n) => n,
            Err(e) => return ToolResult::Error(e),
        };
        let access = access.clone();
        let path = path.to_string();
        let key = match run_blocking_tool(move || {
            let canonical = validate_tool_path(&access, &path, MAX_TOOL_PDF_SIZE)?;
            let metadata = std::fs::metadata(&canonical).map_err(|e| e.to_string())?;
            Ok((canonical, metadata.len(), metadata.modified().ok()))
        })
        .await
        {
            Ok(key) => key,
            Err(error) => return ToolResult::Error(error),
        };
        let cached = budget.staged_pdfs.get(&key).cloned();
        let source = key.0.clone();
        let result = run_blocking_tool(move || {
            let staged = match cached {
                Some(staged) => staged,
                None => {
                    let pdf = read_bytes_limited(&source, MAX_TOOL_PDF_SIZE)?;
                    let dir = crate::private_temp::dir("pipeline-pdf-input-")
                        .map_err(|e| e.to_string())?;
                    let path = dir.path().join("input.pdf");
                    std::fs::write(&path, &pdf).map_err(|e| e.to_string())?;
                    std::sync::Arc::new(StagedPdf {
                        _dir: dir,
                        path,
                        page_count: std::sync::OnceLock::new(),
                    })
                }
            };
            let pages =
                crate::private_temp::dir("pipeline-pages-").map_err(|e| e.to_string())?;
            let output = pages.path().join("pages");
            let count = staged
                .page_count
                .get()
                .copied()
                .or_else(|| crate::pipeline::extract::pdf_page_count(&staged.path));
            if let Some(count) = count {
                let _ = staged.page_count.set(count);
            }
            let (image, has_next) =
                render_page_view(&staged.path, &output, page as u32, large, count)?;
            let bytes = read_bytes_limited(&image, MAX_PDF_PAGE_IMAGE_BYTES)?;
            Ok((staged, bytes.len(), ToolResult::ImageBatch {
                metadata: serde_json::json!({"page":page,"has_next":has_next,"next_page":has_next.then_some(page+1),"instruction":"Call ReadPdfPage with file_path and page to inspect another page."}).to_string(),
                images: vec![ToolImage { data: STANDARD.encode(bytes), media_type: "image/jpeg".into() }],
            }))
        }).await;
        return match result {
            Ok((staged, bytes, result)) => {
                if budget.staged_pdfs.len() < MAX_STAGED_PDFS
                    || budget.staged_pdfs.contains_key(&key)
                {
                    budget.staged_pdfs.insert(key, staged);
                }
                if bytes > remaining {
                    return ToolResult::Error(format!(
                        "PDF page read budget exhausted for this invocation ({} MB of page images). Flag unchecked pages for manual review and finish without asking the user.",
                        MAX_TOOL_READ_BYTES / 1024 / 1024
                    ));
                }
                budget.record_read_bytes(bytes);
                enforce_media_budget(result, budget, &OPENAI_MEDIA_POLICY)
            }
            Err(error) => ToolResult::Error(error),
        };
    }
    execute_tool(
        app,
        name,
        input,
        "App Server",
        budget.tool_calls,
        budget,
        access,
        &OPENAI_MEDIA_POLICY,
    )
    .await
}

/// One page for a model to look at, and whether another follows it. A page has
/// the size of a run's own page images, which costs a model about a third of the
/// viewer's. Only a page with tiny print needs the large one.
///
/// Without `count`, only the next page itself shows that there is one.
fn render_page_view(
    pdf: &Path,
    out_dir: &Path,
    page: u32,
    large: bool,
    count: Option<u32>,
) -> Result<(PathBuf, bool), String> {
    use crate::pipeline::extract::{
        render_pdf_page_span, render_retained_pdf_page, PreviewSpan, MAX_RENDERED_PDF_PAGES,
    };
    if count.is_some_and(|count| page > count) {
        return Err(format!("PDF page {page} is not available"));
    }
    if large {
        let preview = render_pdf_page_span(pdf, out_dir, page, PreviewSpan::Single, count)?;
        return Ok((out_dir.join(&preview.name), preview.has_next));
    }
    let image = render_retained_pdf_page(pdf, out_dir, page)?;
    let has_next = page < MAX_RENDERED_PDF_PAGES
        && match count {
            Some(count) => page < count,
            None => render_retained_pdf_page(pdf, &out_dir.join("next"), page + 1).is_ok(),
        };
    Ok((image, has_next))
}

#[cfg(test)]
mod media_budget_tests;
#[cfg(test)]
mod pdf_page_tests;
#[cfg(test)]
mod write_ownership_tests;
