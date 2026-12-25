//! Bounded concurrent JSONL transport for one Codex App Server connection.
//! Request sinks are lossless, so a Review's tool calls and a
//! Conversation's approvals survive event-queue lag; ordinary events may lag
//! and must be reconciled, unless their thread registers for its own.

use super::thread_events::{ThreadEventHub, ThreadEvents};
use super::wire::{normalize_notification, parse_frame, IncomingFrame, InitializeResult};
use crate::agent_runtime::events::NormalizedEvent;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot, watch};

const FRAME_LIMIT: usize = 8 * 1024 * 1024;
/// Inbound frames may be larger than what Pipeline sends: one turn read back
/// with its items carries every page image a tool returned in that turn.
/// Memory stays bounded because a longer line is cut off at this size.
const INBOUND_FRAME_LIMIT: usize = 64 * 1024 * 1024;
/// The code of a request whose response exceeded the inbound frame limit.
/// Only that request fails; the connection stays open.
pub const FRAME_TOO_LARGE: &str = "app_server_frame_too_large";
const OUTBOUND_QUEUE_CAPACITY: usize = 64;
// Workspace coalesces streams, and a Review call may be inside a host tool
// while sibling threads stream deltas; keep enough headroom that an
// ordinary burst never lags a subscriber.
const EVENT_QUEUE_CAPACITY: usize = 4096;
const REQUEST_SINK_CAPACITY: usize = 256;
/// The `request_sinks` key for requests no thread's own sink takes. Thread ids
/// are never empty.
const ANY_THREAD: &str = "";
const WRITE_QUEUE_TIMEOUT: Duration = Duration::from_secs(2);
pub const DEFAULT_REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

type PendingReply = oneshot::Sender<Result<Value, RequestError>>;

// Also runs when the caller drops a request future while queued or waiting.
struct PendingGuard<'a> {
    pending: &'a Mutex<HashMap<u64, PendingReply>>,
    id: u64,
}
impl Drop for PendingGuard<'_> {
    fn drop(&mut self) {
        self.pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}

/// Code for a request refused because ChatGPT couldn't be reached.
pub(crate) const CHATGPT_UNREACHABLE: &str = "chatgpt_unreachable";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RequestError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
    pub rpc_code: Option<i64>,
    pub data: Option<Value>,
}

impl RequestError {
    fn transport(message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: "app_server_transport".to_string(),
            message: message.into(),
            retryable,
            rpc_code: None,
            data: None,
        }
    }

    fn timeout(method: &str) -> Self {
        Self {
            code: "app_server_timeout".to_string(),
            message: format!("Codex App Server request {method} timed out"),
            retryable: true,
            rpc_code: None,
            data: None,
        }
    }

    fn remote(value: Value) -> Self {
        let rpc_code = value.get("code").and_then(Value::as_i64);
        let message = value
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Codex App Server request failed")
            .to_string();
        let retryable = rpc_code == Some(-32001);
        let data = value.get("data").cloned();
        Self {
            code: "app_server_request".to_string(),
            message,
            retryable,
            rpc_code,
            data,
        }
    }
}

impl fmt::Display for RequestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for RequestError {}

enum Outbound {
    Frame(Vec<u8>),
    Close(oneshot::Sender<()>),
}

struct Shared {
    epoch: u64,
    pending: Mutex<HashMap<u64, PendingReply>>,
    events: broadcast::Sender<NormalizedEvent>,
    /// Events sent to `events` so far, which places a sink's request among them.
    emitted: AtomicU64,
    /// Lossless delivery of server requests for threads whose owner
    /// registered a sink; the broadcast queue may drop them under lag.
    request_sinks: Mutex<HashMap<String, mpsc::Sender<PlacedRequest>>>,
    /// The same guarantee for the notifications of threads that ask for it.
    thread_events: ThreadEventHub,
    closed: AtomicBool,
    close_reason: Mutex<Option<RequestError>>,
    close_signal: watch::Sender<Option<RequestError>>,
}

impl Shared {
    fn close(&self, error: RequestError) {
        if self.closed.swap(true, Ordering::AcqRel) {
            return;
        }
        *self.close_reason.lock().unwrap_or_else(|e| e.into_inner()) = Some(error.clone());
        self.close_signal.send_replace(Some(error.clone()));
        let pending = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()));
        for (_, sender) in pending {
            let _ = sender.send(Err(error.clone()));
        }
        self.emit(NormalizedEvent::ConnectionClosed {
            epoch: self.epoch,
            reason: error.message,
            retryable: error.retryable,
        });
    }

    fn closed_error(&self) -> Option<RequestError> {
        self.close_reason
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn emit(&self, event: NormalizedEvent) {
        self.emitted.fetch_add(1, Ordering::AcqRel);
        self.thread_events.publish(&event);
        let _ = self.events.send(event);
    }

    /// Deliver a server request to its thread's registered sink. Returns the
    /// event back when no sink takes it, so it falls through to broadcast.
    fn route_server_request(&self, event: NormalizedEvent) -> Option<NormalizedEvent> {
        let NormalizedEvent::ServerRequest { params, .. } = &event else {
            return Some(event);
        };
        let sender = {
            let sinks = self.request_sinks.lock().unwrap_or_else(|e| e.into_inner());
            params
                .get("threadId")
                .and_then(Value::as_str)
                .and_then(|thread_id| sinks.get(thread_id))
                .or_else(|| sinks.get(ANY_THREAD))
                .cloned()
        };
        let Some(sender) = sender else {
            return Some(event);
        };
        let placed = PlacedRequest {
            after: self.emitted.load(Ordering::Acquire),
            event,
        };
        match sender.try_send(placed) {
            Ok(()) => None,
            Err(mpsc::error::TrySendError::Full(placed))
            | Err(mpsc::error::TrySendError::Closed(placed)) => Some(placed.event),
        }
    }
}

/// A server request and where it fell in the connection's event stream: the
/// number of broadcast events the server sent before it.
#[derive(Debug)]
pub struct PlacedRequest {
    pub after: u64,
    pub event: NormalizedEvent,
}

/// Server requests for one thread or a whole connection, delivered in order and
/// never dropped by event-queue lag. Dropping the sink returns those requests to
/// broadcast delivery.
pub struct ServerRequestSink {
    shared: Arc<Shared>,
    thread_id: String,
    receiver: mpsc::Receiver<PlacedRequest>,
}

impl ServerRequestSink {
    /// The next server request for this thread; `None` only after the
    /// transport is gone.
    pub async fn recv(&mut self) -> Option<NormalizedEvent> {
        self.recv_placed().await.map(|placed| placed.event)
    }

    /// As `recv`, keeping the request's place for an owner that also reads
    /// broadcast events and has to show the two in the server's order.
    pub async fn recv_placed(&mut self) -> Option<PlacedRequest> {
        self.receiver.recv().await
    }

    /// Events sent so far. Read after subscribing, this is at or past the
    /// subscription's first event, so a count kept from it can't wait for
    /// an event the subscriber will never receive.
    pub fn emitted(&self) -> u64 {
        self.shared.emitted.load(Ordering::Acquire)
    }
}

impl Drop for ServerRequestSink {
    fn drop(&mut self) {
        self.shared
            .request_sinks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.thread_id);
    }
}

#[derive(Clone)]
pub struct AppServerClient {
    epoch: u64,
    next_id: Arc<AtomicU64>,
    outbound: mpsc::Sender<Outbound>,
    shared: Arc<Shared>,
}

impl AppServerClient {
    pub(crate) fn from_io<R, W>(epoch: u64, reader: R, writer: W) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::from_io_with_limit(epoch, reader, writer, INBOUND_FRAME_LIMIT)
    }

    pub(crate) fn from_io_with_limit<R, W>(
        epoch: u64,
        reader: R,
        writer: W,
        frame_limit: usize,
    ) -> Self
    where
        R: AsyncRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (outbound, outbound_rx) = mpsc::channel(OUTBOUND_QUEUE_CAPACITY);
        let (events, _) = broadcast::channel(EVENT_QUEUE_CAPACITY);
        let (close_signal, _) = watch::channel(None);
        let shared = Arc::new(Shared {
            epoch,
            pending: Mutex::new(HashMap::new()),
            events,
            emitted: AtomicU64::new(0),
            request_sinks: Mutex::new(HashMap::new()),
            thread_events: ThreadEventHub::default(),
            closed: AtomicBool::new(false),
            close_reason: Mutex::new(None),
            close_signal,
        });
        tokio::spawn(writer_loop(writer, outbound_rx, shared.clone()));
        tokio::spawn(reader_loop(
            BufReader::new(reader),
            shared.clone(),
            frame_limit,
        ));
        Self {
            epoch,
            next_id: Arc::new(AtomicU64::new(1)),
            outbound,
            shared,
        }
    }

    pub(crate) fn same_connection(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.shared, &other.shared)
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn subscribe(&self) -> broadcast::Receiver<NormalizedEvent> {
        self.shared.events.subscribe()
    }

    /// Register for this thread's own notifications, for an owner that could
    /// not read back what broadcast lag dropped. Register before starting the
    /// turn. Other subscribers still see the same events.
    pub fn thread_events(&self, thread_id: &str) -> ThreadEvents {
        self.shared.thread_events.register(thread_id)
    }

    /// Register for lossless, ordered delivery of this thread's server
    /// requests (tool calls, approvals). While the sink lives those requests
    /// bypass the broadcast queue; the owner must still respond exactly once.
    pub fn server_request_sink(&self, thread_id: &str) -> ServerRequestSink {
        let (sender, receiver) = mpsc::channel(REQUEST_SINK_CAPACITY);
        self.shared
            .request_sinks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(thread_id.to_string(), sender);
        ServerRequestSink {
            shared: self.shared.clone(),
            thread_id: thread_id.to_string(),
            receiver,
        }
    }

    /// Lossless delivery of every server request no thread's own sink takes,
    /// for one owner that answers all of this connection's requests. The same
    /// terms as `server_request_sink` apply.
    pub fn connection_request_sink(&self) -> ServerRequestSink {
        self.server_request_sink(ANY_THREAD)
    }

    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::Acquire)
    }

    #[cfg(test)]
    pub async fn initialize(&self) -> Result<InitializeResult, RequestError> {
        self.initialize_as("pipeline_workbench", "Pipeline Workbench", &[])
            .await
    }

    /// `quiet` names notifications this connection never wants sent.
    pub async fn initialize_as(
        &self,
        name: &str,
        title: &str,
        quiet: &[&str],
    ) -> Result<InitializeResult, RequestError> {
        let result = self
            .request(
                "initialize",
                json!({
                    "clientInfo": {
                        "name": name,
                        "title": title,
                        "version": env!("CARGO_PKG_VERSION")
                    },
                    "capabilities": {
                        "experimentalApi": true,
                        "optOutNotificationMethods": quiet
                    }
                }),
                DEFAULT_REQUEST_TIMEOUT,
            )
            .await?;
        let initialize: InitializeResult = serde_json::from_value(result).map_err(|error| {
            RequestError::transport(
                format!("Invalid App Server initialize response: {error}"),
                false,
            )
        })?;
        self.notify("initialized", json!({})).await?;
        self.shared.emit(NormalizedEvent::ConnectionReady {
            epoch: self.epoch,
            initialize: initialize.clone(),
        });
        Ok(initialize)
    }

    pub async fn request(
        &self,
        method: &str,
        params: Value,
        deadline: Duration,
    ) -> Result<Value, RequestError> {
        validate_method(method)?;
        if let Some(error) = self.shared.closed_error() {
            return Err(error);
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let bytes = encode_frame(&json!({"id": id, "method": method, "params": params}))?;
        let (sender, receiver) = oneshot::channel();
        self.shared
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id, sender);
        let _pending = PendingGuard {
            pending: &self.shared.pending,
            id,
        };
        if tokio::time::timeout(
            WRITE_QUEUE_TIMEOUT,
            self.outbound.send(Outbound::Frame(bytes)),
        )
        .await
        .map_err(|_| RequestError::transport("App Server write queue is backpressured", true))?
        .is_err()
        {
            self.shared
                .pending
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Err(self
                .shared
                .closed_error()
                .unwrap_or_else(|| RequestError::transport("App Server writer stopped", true)));
        }
        match tokio::time::timeout(deadline, receiver).await {
            Ok(Ok(response)) => response,
            Ok(Err(_)) => Err(self.shared.closed_error().unwrap_or_else(|| {
                RequestError::transport("App Server response channel closed", true)
            })),
            Err(_) => {
                self.shared
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                Err(RequestError::timeout(method))
            }
        }
    }

    pub async fn notify(&self, method: &str, params: Value) -> Result<(), RequestError> {
        validate_method(method)?;
        if let Some(error) = self.shared.closed_error() {
            return Err(error);
        }
        let bytes = encode_frame(&json!({"method": method, "params": params}))?;
        tokio::time::timeout(
            WRITE_QUEUE_TIMEOUT,
            self.outbound.send(Outbound::Frame(bytes)),
        )
        .await
        .map_err(|_| RequestError::transport("App Server write queue is backpressured", true))?
        .map_err(|_| RequestError::transport("App Server writer stopped", true))
    }

    pub async fn respond_to_server_request(
        &self,
        request_id: Value,
        result: Result<Value, RequestError>,
    ) -> Result<(), RequestError> {
        self.respond_after_claim(request_id, result, || Ok(()))
            .await
    }

    /// Encode and reserve a writer slot before the owner consumes a pending
    /// decision. Once claimed, publication is synchronous and cannot time out.
    pub(crate) async fn respond_after_claim(
        &self,
        request_id: Value,
        result: Result<Value, RequestError>,
        claim: impl FnOnce() -> Result<(), RequestError>,
    ) -> Result<(), RequestError> {
        if !request_id.is_string() && !request_id.is_number() {
            return Err(RequestError::transport(
                "Server request id must be a string or number",
                false,
            ));
        }
        let value = match result {
            Ok(result) => json!({"id": request_id, "result": result}),
            Err(error) => json!({
                "id": request_id,
                "error": {
                    "code": error.rpc_code.unwrap_or(-32000),
                    "message": error.message,
                    "data": error.data
                }
            }),
        };
        let bytes = encode_frame(&value)?;
        let permit = tokio::time::timeout(WRITE_QUEUE_TIMEOUT, self.outbound.reserve())
            .await
            .map_err(|_| RequestError::transport("App Server write queue is backpressured", true))?
            .map_err(|_| RequestError::transport("App Server writer stopped", true))?;
        claim()?;
        permit.send(Outbound::Frame(bytes));
        Ok(())
    }

    pub async fn close_writer(&self) -> Result<(), RequestError> {
        if self.is_closed() {
            return Ok(());
        }
        let (sender, receiver) = oneshot::channel();
        tokio::time::timeout(WRITE_QUEUE_TIMEOUT, async {
            self.outbound
                .send(Outbound::Close(sender))
                .await
                .map_err(|_| RequestError::transport("App Server writer stopped", true))?;
            receiver.await.map_err(|_| {
                RequestError::transport("App Server close acknowledgement dropped", true)
            })
        })
        .await
        .map_err(|_| RequestError::transport("Timed out closing App Server stdin", true))?
    }

    #[cfg(test)]
    pub async fn wait_closed(&self) -> RequestError {
        if let Some(error) = self.shared.closed_error() {
            return error;
        }
        let mut signal = self.shared.close_signal.subscribe();
        loop {
            if let Some(error) = signal.borrow().clone() {
                return error;
            }
            if signal.changed().await.is_err() {
                return RequestError::transport("App Server close signal stopped", true);
            }
        }
    }

    pub(crate) fn fail(&self, message: impl Into<String>, retryable: bool) {
        self.shared
            .close(RequestError::transport(message, retryable));
    }

    pub(crate) fn warn(&self, message: impl Into<String>) {
        self.shared.emit(NormalizedEvent::ProtocolWarning {
            epoch: self.epoch,
            message: message.into(),
        });
    }

    #[cfg(test)]
    fn pending_count(&self) -> usize {
        self.shared
            .pending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .len()
    }
}

fn validate_method(method: &str) -> Result<(), RequestError> {
    if method.is_empty()
        || method.len() > 160
        || method
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        return Err(RequestError::transport("Invalid App Server method", false));
    }
    Ok(())
}

fn encode_frame(value: &Value) -> Result<Vec<u8>, RequestError> {
    let mut bytes = serde_json::to_vec(value).map_err(|error| {
        RequestError::transport(format!("Cannot encode App Server frame: {error}"), false)
    })?;
    if bytes.len() > FRAME_LIMIT {
        return Err(RequestError::transport(
            "Outbound App Server frame exceeds 8 MiB",
            false,
        ));
    }
    bytes.push(b'\n');
    Ok(bytes)
}

async fn writer_loop<W>(mut writer: W, mut outbound: mpsc::Receiver<Outbound>, shared: Arc<Shared>)
where
    W: AsyncWrite + Unpin,
{
    while let Some(message) = outbound.recv().await {
        match message {
            Outbound::Frame(bytes) => {
                if let Err(error) = writer.write_all(&bytes).await {
                    shared.close(RequestError::transport(
                        format!("Failed writing to App Server: {error}"),
                        true,
                    ));
                    return;
                }
                if let Err(error) = writer.flush().await {
                    shared.close(RequestError::transport(
                        format!("Failed flushing App Server request: {error}"),
                        true,
                    ));
                    return;
                }
            }
            Outbound::Close(acknowledge) => {
                let result = writer.shutdown().await;
                let _ = acknowledge.send(());
                if let Err(error) = result {
                    shared.close(RequestError::transport(
                        format!("Failed closing App Server stdin: {error}"),
                        true,
                    ));
                }
                return;
            }
        }
    }
    let _ = writer.shutdown().await;
}

async fn reader_loop<R>(mut reader: BufReader<R>, shared: Arc<Shared>, frame_limit: usize)
where
    R: AsyncRead + Unpin,
{
    loop {
        let record =
            match crate::agent_runtime::io::next_bounded_line(&mut reader, frame_limit).await {
                Ok(Some(record)) => record,
                Ok(None) => {
                    shared.close(RequestError::transport(
                        "Codex App Server closed stdout",
                        true,
                    ));
                    return;
                }
                Err(error) => {
                    shared.close(RequestError::transport(
                        format!("Failed reading Codex App Server: {error}"),
                        true,
                    ));
                    return;
                }
            };
        if record.truncated {
            if let Some(id) = truncated_response_id(&record.text) {
                let sender = shared
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                match sender {
                    Some(sender) => {
                        let _ = sender.send(Err(RequestError {
                            code: FRAME_TOO_LARGE.to_string(),
                            message: format!(
                                "Codex App Server response exceeded {frame_limit} bytes"
                            ),
                            retryable: false,
                            rpc_code: None,
                            data: None,
                        }));
                    }
                    None => shared.emit(NormalizedEvent::ProtocolWarning {
                        epoch: shared.epoch,
                        message: format!(
                            "Ignored an oversized response for unknown or expired request {id}"
                        ),
                    }),
                }
                continue;
            }
            shared.close(RequestError::transport(
                format!("Codex App Server frame exceeded {frame_limit} bytes"),
                false,
            ));
            return;
        }
        let value: Value = match serde_json::from_str(&record.text) {
            Ok(value) => value,
            Err(error) => {
                shared.close(RequestError::transport(
                    format!("Codex App Server emitted invalid JSON: {error}"),
                    false,
                ));
                return;
            }
        };
        match parse_frame(value) {
            Ok(IncomingFrame::Response { id, result, error }) => {
                let sender = shared
                    .pending
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(&id);
                if let Some(sender) = sender {
                    let response = match (result, error) {
                        (Some(result), None) => Ok(result),
                        (None, Some(error)) => Err(RequestError::remote(error)),
                        _ => unreachable!("parse_frame enforces response shape"),
                    };
                    let _ = sender.send(response);
                } else {
                    shared.emit(NormalizedEvent::ProtocolWarning {
                        epoch: shared.epoch,
                        message: format!("Ignored response for unknown or expired request {id}"),
                    });
                }
            }
            Ok(IncomingFrame::Notification { method, params }) => {
                match normalize_notification(shared.epoch, method, params) {
                    Ok(event) => shared.emit(event),
                    Err(error) => {
                        shared.close(RequestError::transport(
                            format!("Invalid known App Server notification: {error}"),
                            false,
                        ));
                        return;
                    }
                }
            }
            Ok(IncomingFrame::ServerRequest { id, method, params }) => {
                let request = NormalizedEvent::ServerRequest {
                    epoch: shared.epoch,
                    request_id: id,
                    method,
                    params,
                };
                if let Some(request) = shared.route_server_request(request) {
                    shared.emit(request);
                }
            }
            Err(error) => {
                shared.close(RequestError::transport(
                    format!("Invalid App Server frame: {error}"),
                    false,
                ));
                return;
            }
        }
    }
}

/// The request id of a response cut off at the frame limit. Codex writes a
/// response's id before its result, so the kept prefix still names the
/// request. Anything else, including a server request, has no such id.
fn truncated_response_id(text: &str) -> Option<u64> {
    let rest = text.strip_prefix("{\"id\":")?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let id = rest[..digits].parse().ok()?;
    let rest = &rest[digits..];
    (rest.starts_with(",\"result\":") || rest.starts_with(",\"error\":")).then_some(id)
}

impl RequestError {
    pub(crate) fn invalid(message: impl Into<String>) -> Self {
        Self {
            code: "invalid_input".to_string(),
            message: message.into(),
            retryable: false,
            rpc_code: None,
            data: None,
        }
    }

    /// What the ChatGPT account refused with. An outage has its own code: it
    /// passes by itself, unlike a sign-in or a permission.
    pub(crate) fn account(message: String) -> Self {
        let unreachable = message == super::chatgpt::UNREACHABLE;
        let mut error = Self::unavailable(message);
        if unreachable {
            error.code = CHATGPT_UNREACHABLE.into();
        }
        error
    }

    pub(crate) fn unavailable(message: impl Into<String>) -> Self {
        Self {
            code: "app_server_unavailable".to_string(),
            message: message.into(),
            retryable: true,
            rpc_code: None,
            data: None,
        }
    }
}

#[cfg(test)]
mod backpressure_tests;
#[cfg(test)]
mod frame_limit_tests;
#[cfg(test)]
mod tests;
