//! The MCP JSON-RPC session and its transports: a port of client-python
//! `extra/mcp/base.py` (`MCPClientBase` over an `mcp` `ClientSession`)
//! with the stdio / SSE / streamable-HTTP transports of `extra/mcp/stdio.py`,
//! `sse.py` and `streamable_http.py`.
//!
//! [`McpSession`] speaks JSON-RPC 2.0 over a [`Transport`]: `call` sends a
//! request through the transport's sink and awaits its response (matched by
//! id, dispatched by the reader task owning the source), `notify` sends a
//! notification. Incoming server requests are answered with a
//! method-not-found error, like the Python client.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{Mutex, mpsc, oneshot};

use super::McpError;

/// The MCP protocol version this client offers in `initialize`.
pub const MCP_PROTOCOL_VERSION: &str = "2025-06-18";

/// A boxed future of a transport method.
pub type TransportFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The sending half of a [`Transport`].
pub trait TransportSink: Send {
    /// Sends one JSON-RPC message.
    fn send<'a>(&'a mut self, message: &Value) -> TransportFuture<'a, Result<(), McpError>>;
}

/// The receiving half of a [`Transport`].
pub trait TransportSource: Send {
    /// Receives the next incoming JSON-RPC message, or `None` when the
    /// transport closed.
    fn recv<'a>(&'a mut self) -> TransportFuture<'a, Option<Result<Value, McpError>>>;
}

/// One MCP transport, split into a sink and a source so the session's
/// reader never blocks sends.
pub trait Transport: Send + 'static {
    /// The sending half.
    type Sink: TransportSink;
    /// The receiving half.
    type Source: TransportSource;
    /// Splits the transport.
    fn split(self) -> (Self::Sink, Self::Source);
}

/// A connected JSON-RPC session over a [`Transport`].
pub struct McpSession<T: Transport> {
    sink: Arc<Mutex<T::Sink>>,
    next_id: Arc<AtomicU64>,
    pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, McpError>>>>>,
    /// Responses that arrived before their call registered (possible on
    /// transports where responses travel on a separate channel, like SSE).
    early: Arc<Mutex<HashMap<u64, Result<Value, McpError>>>>,
    reader: Arc<tokio::task::JoinHandle<()>>,
}

impl<T: Transport> Clone for McpSession<T> {
    fn clone(&self) -> Self {
        Self {
            sink: Arc::clone(&self.sink),
            next_id: Arc::clone(&self.next_id),
            pending: Arc::clone(&self.pending),
            early: Arc::clone(&self.early),
            reader: Arc::clone(&self.reader),
        }
    }
}

impl<T: Transport> McpSession<T> {
    /// Connects a transport and spawns the reader task that dispatches
    /// incoming messages to pending calls.
    pub async fn connect(transport: T) -> Result<Self, McpError> {
        let (sink, mut source) = transport.split();
        let sink = Arc::new(Mutex::new(sink));
        let pending: Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, McpError>>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let early: Arc<Mutex<HashMap<u64, Result<Value, McpError>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let reader = {
            let sink = Arc::clone(&sink);
            let pending = Arc::clone(&pending);
            let early = Arc::clone(&early);
            tokio::spawn(async move {
                loop {
                    match source.recv().await {
                        None => break,
                        Some(Err(error)) => {
                            let mut pending = pending.lock().await;
                            for (_, sender) in pending.drain() {
                                let _ = sender.send(Err(clone_error(&error)));
                            }
                            break;
                        }
                        Some(Ok(value)) => dispatch::<T>(value, &sink, &pending, &early).await,
                    }
                }
            })
        };
        Ok(Self {
            sink,
            next_id: Arc::new(AtomicU64::new(1)),
            pending,
            early,
            reader: Arc::new(reader),
        })
    }

    /// Calls a method and awaits its result.
    pub async fn call(&self, method: &str, params: Value) -> Result<Value, McpError> {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (sender, receiver) = oneshot::channel();
        self.pending.lock().await.insert(id, sender);
        let request = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let send_result = {
            let mut guard = self.sink.lock().await;
            guard.send(&request).await
        };
        if let Err(error) = send_result {
            self.pending.lock().await.remove(&id);
            return Err(error);
        }
        // A response may already have arrived on a separate channel.
        if let Some(result) = self.early.lock().await.remove(&id) {
            return result;
        }
        match receiver.await {
            Ok(result) => result,
            Err(_) => Err(McpError::Closed),
        }
    }

    /// Sends a notification (no response expected).
    pub async fn notify(&self, method: &str, params: Value) -> Result<(), McpError> {
        let notification = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let mut guard = self.sink.lock().await;
        guard.send(&notification).await
    }

    /// Closes the session: aborts the reader.
    pub async fn close(&self) {
        self.reader.abort();
    }
}

fn clone_error(error: &McpError) -> McpError {
    match error {
        McpError::Transport(message) => McpError::Transport(message.clone()),
        McpError::Rpc {
            code,
            message,
            data,
        } => McpError::Rpc {
            code: *code,
            message: message.clone(),
            data: data.clone(),
        },
        McpError::Protocol(message) => McpError::Protocol(message.clone()),
        McpError::AuthRequired => McpError::AuthRequired,
        McpError::Auth(message) => McpError::Auth(message.clone()),
        McpError::Closed => McpError::Closed,
    }
}

/// Dispatches one incoming message: responses complete pending calls,
/// server requests get a method-not-found error response, notifications
/// are ignored.
async fn dispatch<T: Transport>(
    value: Value,
    sink: &Arc<Mutex<T::Sink>>,
    pending: &Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, McpError>>>>>,
    early: &Arc<Mutex<HashMap<u64, Result<Value, McpError>>>>,
) {
    let id = value.get("id").cloned();
    let method = value.get("method").and_then(Value::as_str);
    if let (Some(id), Some(method)) = (id.clone(), method) {
        // Server-to-client request: answer method not found.
        let response = json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {"code": -32601, "message": format!("method not found: {method}")},
        });
        let mut guard = sink.lock().await;
        let _ = guard.send(&response).await;
        return;
    }
    if let Some(id) = id {
        let key = id.as_u64().unwrap_or(u64::MAX);
        let result = if let Some(error) = value.get("error") {
            Err(McpError::Rpc {
                code: error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                message: error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error")
                    .to_owned(),
                data: error.get("data").cloned(),
            })
        } else {
            Ok(value.get("result").cloned().unwrap_or(Value::Null))
        };
        let sender = pending.lock().await.remove(&key);
        if let Some(sender) = sender {
            let _ = sender.send(result);
        } else {
            // No call waiting (yet): buffer the response.
            early.lock().await.insert(key, result);
        }
    }
    // Notifications (no id) are ignored.
}

/// Parses SSE frames (`event: x\ndata: y\n\n`) from a byte buffer, returning
/// the complete frames and consuming them from the buffer.
pub(crate) fn parse_sse_frames(buffer: &mut Vec<u8>) -> Vec<(String, String)> {
    let mut frames = Vec::new();
    while let Some(pos) = find_subslice(buffer, b"\n\n") {
        let frame: Vec<u8> = buffer.drain(..pos + 2).collect();
        let mut event = String::new();
        let mut data = String::new();
        for line in String::from_utf8_lossy(&frame).lines() {
            if let Some(value) = line.strip_prefix("event:") {
                event = value.trim().to_owned();
            } else if let Some(value) = line.strip_prefix("data:") {
                if !data.is_empty() {
                    data.push('\n');
                }
                data.push_str(value.trim());
            }
        }
        if !data.is_empty() {
            frames.push((event, data));
        }
    }
    frames
}

fn find_subslice(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

/// The parameters of a stdio MCP server (Python `StdioServerParameters`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StdioServerParams {
    /// The command to spawn.
    pub command: String,
    /// The command arguments.
    pub args: Vec<String>,
    /// Extra environment variables.
    pub env: Vec<(String, String)>,
}

/// The stdio transport: newline-delimited JSON-RPC over a child process
/// (Python `MCPClientSTDIO`).
pub struct StdioTransport {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

/// The sending half of [`StdioTransport`].
pub struct StdioSink {
    stdin: ChildStdin,
}

/// The receiving half of [`StdioTransport`]; dropping it kills the child.
pub struct StdioSource {
    child: Child,
    stdout: BufReader<ChildStdout>,
}

impl StdioTransport {
    /// Spawns the server process.
    pub async fn spawn(params: &StdioServerParams) -> Result<Self, McpError> {
        let mut command = tokio::process::Command::new(&params.command);
        command
            .args(&params.args)
            .envs(params.env.iter().cloned())
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::null())
            .kill_on_drop(true);
        let mut child = command
            .spawn()
            .map_err(|error| McpError::Transport(format!("spawn {}: {error}", params.command)))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| McpError::Protocol("child has no stdin".to_owned()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| McpError::Protocol("child has no stdout".to_owned()))?;
        Ok(Self {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }
}

impl Transport for StdioTransport {
    type Sink = StdioSink;
    type Source = StdioSource;

    fn split(self) -> (Self::Sink, Self::Source) {
        (
            StdioSink { stdin: self.stdin },
            StdioSource {
                child: self.child,
                stdout: self.stdout,
            },
        )
    }
}

impl TransportSink for StdioSink {
    fn send<'a>(&'a mut self, message: &Value) -> TransportFuture<'a, Result<(), McpError>> {
        let message = message.clone();
        Box::pin(async move {
            let mut line = serde_json::to_vec(&message)
                .map_err(|error| McpError::Protocol(error.to_string()))?;
            line.push(b'\n');
            self.stdin
                .write_all(&line)
                .await
                .map_err(|error| McpError::Transport(format!("stdio write: {error}")))?;
            self.stdin
                .flush()
                .await
                .map_err(|error| McpError::Transport(format!("stdio flush: {error}")))
        })
    }
}

impl TransportSource for StdioSource {
    fn recv<'a>(&'a mut self) -> TransportFuture<'a, Option<Result<Value, McpError>>> {
        Box::pin(async move {
            let mut line = String::new();
            match self.stdout.read_line(&mut line).await {
                Ok(0) => None,
                Ok(_) => Some(
                    serde_json::from_str(line.trim())
                        .map_err(|error| McpError::Protocol(format!("stdio frame: {error}"))),
                ),
                Err(error) => Some(Err(McpError::Transport(format!("stdio read: {error}")))),
            }
        })
    }
}

impl Drop for StdioSource {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

/// The parameters of an SSE MCP server (Python `SSEServerParams`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SseServerParams {
    /// The SSE endpoint URL.
    pub url: String,
    /// Extra headers sent with every request.
    pub headers: Vec<(String, String)>,
    /// The connect/POST timeout.
    pub timeout: Duration,
    /// The SSE read timeout.
    pub sse_read_timeout: Duration,
}

/// The SSE transport (Python `MCPClientSSE`): a long-lived GET stream
/// carries the server's messages; the client POSTs its messages to the
/// endpoint the server announces in the first `endpoint` event.
pub struct SseTransport {
    sink: SseSink,
    source: SseSource,
}

/// The sending half of [`SseTransport`]: POSTs to the announced endpoint.
pub struct SseSink {
    post_url: String,
    headers: Vec<(String, String)>,
    client: reqwest::Client,
}

/// The receiving half of [`SseTransport`]: the GET stream's messages.
pub struct SseSource {
    rx: mpsc::UnboundedReceiver<Result<Value, McpError>>,
}

impl SseTransport {
    /// Opens the GET stream and waits for the `endpoint` event.
    pub async fn connect(params: &SseServerParams) -> Result<Self, McpError> {
        let client = reqwest::Client::builder()
            .timeout(params.sse_read_timeout)
            .build()
            .map_err(|error| McpError::Transport(error.to_string()))?;
        let mut request = client
            .get(&params.url)
            .header("accept", "text/event-stream")
            .header("cache-control", "no-cache")
            .timeout(params.sse_read_timeout);
        for (name, value) in &params.headers {
            request = request.header(name, value);
        }
        let response = request
            .send()
            .await
            .map_err(|error| McpError::Transport(format!("sse connect: {error}")))?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(McpError::AuthRequired);
        }
        if !status.is_success() {
            return Err(McpError::Transport(format!("sse connect: HTTP {status}")));
        }
        let (tx, mut rx) = mpsc::unbounded_channel();
        let base = params.url.clone();
        tokio::spawn(async move {
            let mut buffer = Vec::new();
            let mut stream = response.bytes_stream();
            use futures_util::StreamExt as _;
            while let Some(chunk) = stream.next().await {
                match chunk {
                    Ok(bytes) => {
                        buffer.extend_from_slice(&bytes);
                        for (event, data) in parse_sse_frames(&mut buffer) {
                            if event == "endpoint" {
                                let _ =
                                    tx.send(Ok(json!({"__endpoint": resolve_url(&base, &data)})));
                            } else if event == "message" || event.is_empty() {
                                match serde_json::from_str(&data) {
                                    Ok(value) => {
                                        let _ = tx.send(Ok(value));
                                    }
                                    Err(error) => {
                                        let _ = tx.send(Err(McpError::Protocol(error.to_string())));
                                    }
                                }
                            }
                        }
                    }
                    Err(error) => {
                        let _ = tx.send(Err(McpError::Transport(format!("sse read: {error}"))));
                        break;
                    }
                }
            }
        });
        // Wait for the endpoint event.
        let post_url = loop {
            match rx.recv().await {
                Some(Ok(value)) => {
                    if let Some(endpoint) = value.get("__endpoint").and_then(Value::as_str) {
                        break endpoint.to_owned();
                    }
                    return Err(McpError::Protocol(
                        "sse stream sent a message before the endpoint event".to_owned(),
                    ));
                }
                Some(Err(error)) => return Err(error),
                None => return Err(McpError::Closed),
            }
        };
        Ok(Self {
            sink: SseSink {
                post_url,
                headers: params.headers.clone(),
                client,
            },
            source: SseSource { rx },
        })
    }
}

impl Transport for SseTransport {
    type Sink = SseSink;
    type Source = SseSource;

    fn split(self) -> (Self::Sink, Self::Source) {
        (self.sink, self.source)
    }
}

impl TransportSink for SseSink {
    fn send<'a>(&'a mut self, message: &Value) -> TransportFuture<'a, Result<(), McpError>> {
        let message = message.clone();
        Box::pin(async move {
            let mut request = self
                .client
                .post(&self.post_url)
                .header("content-type", "application/json")
                .json(&message);
            for (name, value) in &self.headers {
                request = request.header(name, value);
            }
            let response = request
                .send()
                .await
                .map_err(|error| McpError::Transport(format!("sse post: {error}")))?;
            let status = response.status();
            if status == reqwest::StatusCode::UNAUTHORIZED {
                return Err(McpError::AuthRequired);
            }
            if status.is_success() || status == reqwest::StatusCode::ACCEPTED {
                Ok(())
            } else {
                Err(McpError::Transport(format!("sse post: HTTP {status}")))
            }
        })
    }
}

impl TransportSource for SseSource {
    fn recv<'a>(&'a mut self) -> TransportFuture<'a, Option<Result<Value, McpError>>> {
        Box::pin(async move { self.rx.recv().await })
    }
}

/// The parameters of a streamable-HTTP MCP server (Python
/// `StreamableHTTPServerParams`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StreamableHttpServerParams {
    /// The MCP endpoint URL.
    pub url: String,
    /// Headers sent with every request (e.g. a bearer token).
    pub headers: Vec<(String, String)>,
    /// The request timeout.
    pub timeout: Duration,
    /// The SSE read timeout of response streams.
    pub sse_read_timeout: Duration,
    /// Whether to follow redirects (default false: secret headers would be
    /// resent to the redirect target).
    pub follow_redirects: bool,
}

impl Default for StreamableHttpServerParams {
    fn default() -> Self {
        Self {
            url: String::new(),
            headers: Vec::new(),
            timeout: Duration::from_secs(30),
            sse_read_timeout: Duration::from_secs(300),
            follow_redirects: false,
        }
    }
}

/// The streamable-HTTP transport (Python `MCPClientStreamableHTTP`): every
/// message is a POST; the response is either one JSON-RPC message or an
/// SSE stream of them. The server's `mcp-session-id` response header is
/// sent back on subsequent requests.
pub struct StreamableHttpTransport {
    sink: StreamableHttpSink,
    source: StreamableHttpSource,
}

/// The sending half of [`StreamableHttpTransport`].
pub struct StreamableHttpSink {
    url: String,
    headers: Vec<(String, String)>,
    client: reqwest::Client,
    session_id: Arc<Mutex<Option<String>>>,
    tx: mpsc::UnboundedSender<Result<Value, McpError>>,
}

/// The receiving half of [`StreamableHttpTransport`]: messages parsed from
/// POST response bodies.
pub struct StreamableHttpSource {
    rx: mpsc::UnboundedReceiver<Result<Value, McpError>>,
}

impl StreamableHttpTransport {
    /// Builds the transport (no request yet).
    pub fn new(params: &StreamableHttpServerParams) -> Result<Self, McpError> {
        let client = reqwest::Client::builder()
            .timeout(params.timeout)
            .redirect(if params.follow_redirects {
                reqwest::redirect::Policy::default()
            } else {
                reqwest::redirect::Policy::none()
            })
            .build()
            .map_err(|error| McpError::Transport(error.to_string()))?;
        let (tx, rx) = mpsc::unbounded_channel();
        Ok(Self {
            sink: StreamableHttpSink {
                url: params.url.clone(),
                headers: params.headers.clone(),
                client,
                session_id: Arc::new(Mutex::new(None)),
                tx,
            },
            source: StreamableHttpSource { rx },
        })
    }
}

impl Transport for StreamableHttpTransport {
    type Sink = StreamableHttpSink;
    type Source = StreamableHttpSource;

    fn split(self) -> (Self::Sink, Self::Source) {
        (self.sink, self.source)
    }
}

impl TransportSink for StreamableHttpSink {
    fn send<'a>(&'a mut self, message: &Value) -> TransportFuture<'a, Result<(), McpError>> {
        let message = message.clone();
        Box::pin(async move {
            let mut request = self
                .client
                .post(&self.url)
                .header("content-type", "application/json")
                .header("accept", "application/json, text/event-stream")
                .json(&message);
            for (name, value) in &self.headers {
                request = request.header(name, value);
            }
            let session_id = self.session_id.lock().await.clone();
            if let Some(session_id) = session_id {
                request = request.header("mcp-session-id", session_id);
            }
            let response = request
                .send()
                .await
                .map_err(|error| McpError::Transport(format!("http post: {error}")))?;
            let status = response.status();
            if status == reqwest::StatusCode::UNAUTHORIZED {
                return Err(McpError::AuthRequired);
            }
            if let Some(session_id) = response
                .headers()
                .get("mcp-session-id")
                .and_then(|value| value.to_str().ok())
            {
                *self.session_id.lock().await = Some(session_id.to_owned());
            }
            if !status.is_success() {
                return Err(McpError::Transport(format!("http post: HTTP {status}")));
            }
            let content_type = response
                .headers()
                .get("content-type")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("")
                .to_owned();
            let body = response
                .bytes()
                .await
                .map_err(|error| McpError::Transport(format!("http body: {error}")))?;
            if content_type.contains("text/event-stream") {
                let mut buffer = body.to_vec();
                for (_event, data) in parse_sse_frames(&mut buffer) {
                    match serde_json::from_str(&data) {
                        Ok(value) => {
                            let _ = self.tx.send(Ok(value));
                        }
                        Err(error) => {
                            let _ = self.tx.send(Err(McpError::Protocol(error.to_string())));
                        }
                    }
                }
            } else if !body.is_empty() {
                match serde_json::from_slice(&body) {
                    Ok(value) => {
                        let _ = self.tx.send(Ok(value));
                    }
                    Err(error) => {
                        let _ = self.tx.send(Err(McpError::Protocol(error.to_string())));
                    }
                }
            }
            // 202 Accepted carries no body: the response arrives on the
            // standalone GET stream, which this transport does not open.
            Ok(())
        })
    }
}

impl TransportSource for StreamableHttpSource {
    fn recv<'a>(&'a mut self) -> TransportFuture<'a, Option<Result<Value, McpError>>> {
        Box::pin(async move { self.rx.recv().await })
    }
}

/// Resolves a possibly relative endpoint URL against the SSE base URL.
fn resolve_url(base: &str, endpoint: &str) -> String {
    if endpoint.starts_with("http://") || endpoint.starts_with("https://") {
        return endpoint.to_owned();
    }
    let base = base.trim_end_matches('/');
    if let Some(stripped) = endpoint.strip_prefix('/') {
        let origin = base.split("://").next().map_or_else(
            || base.to_owned(),
            |scheme| {
                let rest = base.split("://").nth(1).unwrap_or("");
                let host = rest.split('/').next().unwrap_or("");
                format!("{scheme}://{host}")
            },
        );
        format!("{origin}/{stripped}")
    } else {
        format!("{base}/{endpoint}")
    }
}
