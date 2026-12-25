//! Read-only file delivery to the webview over the `pipeline-file` scheme, so
//! viewers can use `<img>`, `<video>` and range requests instead of base64 IPC.
//!
//! Stateless mechanics only. Each owner validates its own path and registers a
//! `FileSource`, so this module holds no root and applies no scope policy, and
//! Workspace and Review sources never see each other. A URL carries an
//! unguessable in-memory token, so model-written Markdown cannot reach a file
//! and nothing survives a restart. Live sources reopen per request so sync and
//! rename remain possible on Windows. A captured PDF can retain its verified
//! immutable handle until its reader closes. A changed stamp answers 409.
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::sync::{Arc, LazyLock, Mutex};
use tauri::http::{header, HeaderValue, Method, Request, Response, StatusCode};

pub const SCHEME: &str = "pipeline-file";
/// The most one ranged response holds in memory. Clients continue from where
/// it stops, as they must for any server that answers a shorter range.
const MAX_PART: u64 = 4 * 1024 * 1024;
/// `<img>` and sandboxed frames send no Range header.
const MAX_WHOLE: u64 = 256 * 1024 * 1024;
const MAX_TOKENS: usize = 64;
const BYTES_POLICY: &str = "sandbox; default-src 'none'";
/// A rendered document may style itself. It cannot script, navigate or fetch.
const DOCUMENT_POLICY: &str =
    "sandbox; default-src 'none'; style-src 'unsafe-inline' data:; img-src data:; font-src data:";

pub struct OpenedSource {
    pub file: File,
    pub stamp: String,
    pub size: u64,
}
/// One validated file. `open` repeats the owner's scope checks on every request.
pub trait FileSource: Send + Sync {
    fn open(&self) -> Result<Option<OpenedSource>, String>;
    fn read(&self, file: &mut File, start: u64, length: u64) -> std::io::Result<Vec<u8>> {
        read_part(file, start, length)
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presentation {
    Bytes,
    /// Rendered in a sandboxed frame.
    Document,
}
struct Entry {
    source: Arc<dyn FileSource>,
    mime: &'static str,
    stamp: String,
    size: u64,
    presentation: Presentation,
    used: u64,
    pinned: bool,
}
#[derive(Default)]
struct Registry {
    entries: HashMap<String, Entry>,
    clock: u64,
}
static REGISTRY: LazyLock<Mutex<Registry>> = LazyLock::new(Mutex::default);

fn registry() -> std::sync::MutexGuard<'static, Registry> {
    REGISTRY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
/// Authorize one file for this run of the app. The oldest token gives way at
/// capacity, and its viewer gets a fresh one when it reloads.
pub fn issue(
    source: Arc<dyn FileSource>,
    mime: &'static str,
    stamp: String,
    size: u64,
    presentation: Presentation,
) -> Result<String, String> {
    register(source, mime, stamp, size, presentation, false).map(|(token, _)| token)
}

/// Reserve a few slots for immutable documents held open by a reader.
/// When all reserved slots are taken the caller loads its bytes before an
/// ordinary token can age out. Other viewers retain the rest of the registry.
pub(crate) fn issue_capture(
    source: Arc<dyn FileSource>,
    stamp: String,
    size: u64,
    local: bool,
) -> Result<(String, bool), String> {
    register(
        source,
        "application/pdf",
        stamp,
        size,
        Presentation::Bytes,
        local,
    )
}

fn register(
    source: Arc<dyn FileSource>,
    mime: &'static str,
    stamp: String,
    size: u64,
    presentation: Presentation,
    pin: bool,
) -> Result<(String, bool), String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| error.to_string())?;
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let mut registry = registry();
    let pinned = pin
        && registry
            .entries
            .values()
            .filter(|entry| entry.pinned)
            .count()
            < MAX_TOKENS / 4;
    if registry.entries.len() >= MAX_TOKENS {
        if let Some(oldest) = registry
            .entries
            .iter()
            .filter(|(_, entry)| !entry.pinned)
            .min_by_key(|(_, entry)| entry.used)
            .map(|(token, _)| token.clone())
        {
            registry.entries.remove(&oldest);
        }
    }
    registry.clock += 1;
    let used = registry.clock;
    registry.entries.insert(
        token.clone(),
        Entry {
            source,
            mime,
            stamp,
            size,
            presentation,
            used,
            pinned,
        },
    );
    Ok((token, pinned))
}
/// The main document was replaced. Its JS cleanup may never run.
pub fn release_captures() {
    registry().entries.retain(|_, entry| !entry.pinned);
}
pub fn revoke(token: &str) {
    registry().entries.remove(token);
}

/// Answers the app's own address for file bytes, off the main thread.
pub fn answer(
    context: tauri::UriSchemeContext<'_, tauri::Wry>,
    request: Request<Vec<u8>>,
    responder: tauri::UriSchemeResponder,
) {
    let is_main = context.webview_label() == "main";
    // Honor the configured dev server without allowing arbitrary local origins.
    let dev_origin = context
        .app_handle()
        .config()
        .build
        .dev_url
        .as_ref()
        .map(|url| url.origin().ascii_serialization());
    tauri::async_runtime::spawn(async move {
        let permit = admit(&request, is_main).await;
        let (response, _permit) = tokio::task::spawn_blocking(move || {
            (
                handle(&request, is_main, dev_origin.as_deref()),
                Some(permit),
            )
        })
        .await
        .unwrap_or_else(|_| (status(StatusCode::INTERNAL_SERVER_ERROR), None));
        responder.respond(response);
    });
}

/// Large responses share one maximum whole-file allowance, rounded
/// up to parts. Ranges and small files use just the reader slots. Waiting
/// for bytes happens before taking a reader, leaving room for scrubbing.
pub(crate) async fn admit(request: &Request<Vec<u8>>, main: bool) -> impl Send + use<> {
    static READERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(8);
    static LARGE: tokio::sync::Semaphore =
        tokio::sync::Semaphore::const_new((MAX_WHOLE / MAX_PART) as usize);
    let size = if main && request.method() == Method::GET {
        registry()
            .entries
            .get(request.uri().path().trim_start_matches('/'))
            .map_or(0, |entry| entry.size)
    } else {
        0
    };
    let units = large_units(request, size);
    let bytes = if units == 0 {
        None
    } else {
        Some(
            LARGE
                .acquire_many(units)
                .await
                .expect("file budget stays open"),
        )
    };
    let reader = READERS.acquire().await.expect("file readers stay open");
    (reader, bytes)
}
fn large_units(request: &Request<Vec<u8>>, size: u64) -> u32 {
    if size <= MAX_PART || size > MAX_WHOLE {
        return 0;
    }
    match request
        .headers()
        .get(header::RANGE)
        .and_then(|header| header.to_str().ok())
        .map(|range| parse_range(range, size))
    {
        Some(Ok(Some(_)) | Err(())) => 0,
        _ => size.div_ceil(MAX_PART) as u32,
    }
}
#[test]
fn whole_budget_includes_ignored_range_headers() {
    let request = |range: &str| {
        Request::builder()
            .header(header::RANGE, range)
            .body(Vec::new())
            .unwrap()
    };
    assert_eq!(large_units(&request("bytes=5-"), MAX_WHOLE), 0);
    assert_eq!(large_units(&request("bytes=1-3,5-7"), MAX_WHOLE), 64);
    assert_eq!(large_units(&request("broken"), MAX_PART + 1), 2);
    assert_eq!(large_units(&request("broken"), MAX_PART), 0);
}

/// A single satisfiable range. `Ok(None)` means ignore the header and send the
/// whole file, which is how multi-range and malformed values are answered.
fn parse_range(value: &str, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(spec) = value.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    if spec.contains(',') {
        return Ok(None);
    }
    let Some((start, end)) = spec.split_once('-') else {
        return Ok(None);
    };
    let (start, end) = (start.trim(), end.trim());
    if start.is_empty() {
        let Ok(suffix) = end.parse::<u64>() else {
            return Ok(None);
        };
        if suffix == 0 || size == 0 {
            return Err(());
        }
        return Ok(Some((size.saturating_sub(suffix), size - 1)));
    }
    let Ok(first) = start.parse::<u64>() else {
        return Ok(None);
    };
    if first >= size {
        return Err(());
    }
    if end.is_empty() {
        return Ok(Some((first, size - 1)));
    }
    let Ok(last) = end.parse::<u64>() else {
        return Ok(None);
    };
    if last < first {
        return Ok(None);
    }
    Ok(Some((first, last.min(size - 1))))
}
fn allowed_origin(origin: &str, dev_origin: Option<&str>) -> bool {
    matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) || (cfg!(debug_assertions) && dev_origin == Some(origin))
}
fn status(code: StatusCode) -> Response<Vec<u8>> {
    let mut response = Response::new(Vec::new());
    *response.status_mut() = code;
    response
}
pub(crate) fn read_part(file: &mut File, start: u64, length: u64) -> std::io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(start))?;
    let mut bytes = Vec::with_capacity(length as usize);
    file.take(length).read_to_end(&mut bytes)?;
    Ok(bytes)
}
fn serve(request: &Request<Vec<u8>>, is_main: bool) -> Response<Vec<u8>> {
    if !is_main {
        return status(StatusCode::FORBIDDEN);
    }
    if request.method() == Method::OPTIONS {
        return status(StatusCode::NO_CONTENT);
    }
    if request.method() != Method::GET && request.method() != Method::HEAD {
        return status(StatusCode::METHOD_NOT_ALLOWED);
    }
    let token = request.uri().path().trim_start_matches('/');
    let entry = {
        let mut registry = registry();
        registry.clock += 1;
        let clock = registry.clock;
        registry.entries.get_mut(token).map(|entry| {
            entry.used = clock;
            (
                entry.source.clone(),
                entry.mime,
                entry.stamp.clone(),
                entry.size,
                entry.presentation,
            )
        })
    };
    // Gone, not missing: a viewer holding a released token asks for a new one.
    let Some((source, mime, stamp, issued_size, presentation)) = entry else {
        return status(StatusCode::GONE);
    };
    let opened = match source.open() {
        Ok(Some(opened)) => opened,
        Ok(None) => return status(StatusCode::NOT_FOUND),
        Err(_) => return status(StatusCode::FORBIDDEN),
    };
    if opened.stamp != stamp || opened.size != issued_size {
        return status(StatusCode::CONFLICT);
    }
    let OpenedSource { mut file, size, .. } = opened;
    let range = request
        .headers()
        .get(header::RANGE)
        .and_then(|value| value.to_str().ok())
        .map(|value| parse_range(value, size))
        .transpose();
    let range = match range {
        Ok(range) => range.flatten(),
        Err(()) => {
            let mut response = status(StatusCode::RANGE_NOT_SATISFIABLE);
            if let Ok(value) = HeaderValue::from_str(&format!("bytes */{size}")) {
                response.headers_mut().insert(header::CONTENT_RANGE, value);
            }
            return response;
        }
    };
    let (start, end, partial) = match range {
        Some((start, end)) => (start, end.min(start + MAX_PART - 1), true),
        None if size > MAX_WHOLE => return status(StatusCode::PAYLOAD_TOO_LARGE),
        None => (0, size.saturating_sub(1), false),
    };
    let length = if size == 0 { 0 } else { end - start + 1 };
    let body = if request.method() == Method::HEAD {
        Vec::new()
    } else {
        match source.read(&mut file, start, length) {
            Ok(body) => body,
            Err(_) => return status(StatusCode::INTERNAL_SERVER_ERROR),
        }
    };
    let mut response = Response::new(body);
    if partial {
        *response.status_mut() = StatusCode::PARTIAL_CONTENT;
    }
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    if partial {
        if let Ok(value) = HeaderValue::from_str(&format!("bytes {start}-{end}/{size}")) {
            headers.insert(header::CONTENT_RANGE, value);
        }
    }
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(match presentation {
            Presentation::Bytes => BYTES_POLICY,
            Presentation::Document => DOCUMENT_POLICY,
        }),
    );
    response
}
/// Answer one request. `is_main` is whether it came from the main webview.
pub fn handle(
    request: &Request<Vec<u8>>,
    is_main: bool,
    dev_origin: Option<&str>,
) -> Response<Vec<u8>> {
    let timing = crate::workbench::timing::Timing::start();
    let mut response = serve(request, is_main);
    if request.method() == Method::GET && response.status().is_success() {
        let name = if response.status() == StatusCode::PARTIAL_CONTENT {
            "range_bytes"
        } else {
            "whole_bytes"
        };
        timing.count(name, response.body().len());
        timing.mark("file_read");
    }
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    if let Some(origin) = request
        .headers()
        .get(header::ORIGIN)
        .filter(|origin| {
            origin
                .to_str()
                .is_ok_and(|value| allowed_origin(value, dev_origin))
        })
        .cloned()
    {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_METHODS,
            HeaderValue::from_static("GET, HEAD, OPTIONS"),
        );
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_HEADERS,
            HeaderValue::from_static("range"),
        );
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("content-range, content-length, accept-ranges"),
        );
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    response
}

#[cfg(test)]
mod tests;
