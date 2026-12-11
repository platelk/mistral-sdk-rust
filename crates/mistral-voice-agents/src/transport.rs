//! The pluggable voice transport port — a port of
//! `extra/voice_agents/transport.py`'s `Transport` ABC plus the SDK-side
//! logic that must not drift from the wire contract: the
//! `mistral.function_tool` RPC dispatch with its error codes, the
//! LiveKit disconnect-reason mapping, the connect-error explanations and
//! the PCM mixer. The `livekit` feature wires this over a
//! [`crate::livekit::RoomDriver`].

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde_json::Value;

use crate::audio::{BYTES_PER_SAMPLE, CHANNELS, SAMPLE_RATE};
use crate::errors::VoiceAgentError;
use crate::events::{
    TransportDisconnectReason, UnhandledToolEvent, VoiceEvent, VoiceEventName,
    parse_voice_agent_event,
};
use crate::session::EventSink;
use crate::tools::FunctionHandler;

/// A boxed future, the repo's async-port convention.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The RPC method the agent calls to invoke a local function tool.
pub const FUNCTION_TOOL_RPC_METHOD: &str = "mistral.function_tool";
/// RPC error code: the function-call payload was malformed.
pub const FUNCTION_CALL_INVALID_PAYLOAD_CODE: u16 = 2400;
/// RPC error code: no local handler for the function.
pub const FUNCTION_CALL_NO_HANDLER_CODE: u16 = 2404;
/// RPC error code: the local handler failed.
pub const FUNCTION_CALL_HANDLER_FAILED_CODE: u16 = 1;
/// The data-channel topic carrying `voice_agent.events` JSON messages.
pub const VOICE_AGENT_EVENTS_TOPIC: &str = "voice_agent.events";

/// An RPC error: a code and a message, mirroring LiveKit's `RpcError`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RpcError {
    /// The RPC error code.
    pub code: u16,
    /// The error message.
    pub message: String,
}

/// The pluggable transport to the remote voice agent. Implementations use
/// interior mutability; the session calls these concurrently.
pub trait VoiceTransport: Send + Sync {
    /// Connects to the remote voice agent.
    fn start(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Waits until the agent can hear audio sent to it.
    fn wait_for_agent(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async { Ok(()) })
    }

    /// Sends one chunk of PCM audio to the remote voice agent.
    fn send_audio(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Mutes or unmutes the local audio input track.
    fn set_input_enabled(&self, enabled: bool) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Disconnects from the remote voice agent.
    fn close(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;
}

/// One function call received over RPC (`_FunctionCall` in `transport.py`).
#[derive(Clone, Debug, PartialEq, serde::Deserialize)]
pub struct FunctionCall {
    /// The function name.
    pub name: String,
    /// The arguments: an object or a raw string.
    #[serde(default)]
    pub arguments: Option<Value>,
}

/// Dispatches `mistral.function_tool` RPC calls to the local handlers.
pub struct FunctionCallDispatcher {
    handlers: HashMap<String, Arc<dyn FunctionHandler>>,
}

impl FunctionCallDispatcher {
    /// Builds a dispatcher from the registered handlers.
    #[must_use]
    pub fn new(handlers: Vec<Arc<dyn FunctionHandler>>) -> Self {
        Self {
            handlers: handlers
                .into_iter()
                .map(|h| (h.name().to_string(), h))
                .collect(),
        }
    }

    /// Handles one RPC payload: parses it, emits `unhandled_tool` and fails
    /// with [`FUNCTION_CALL_NO_HANDLER_CODE`] when no handler is registered,
    /// and maps handler failures to [`FUNCTION_CALL_HANDLER_FAILED_CODE`].
    pub async fn dispatch(&self, payload: &str, sink: &EventSink) -> Result<String, RpcError> {
        let decoded: Value = serde_json::from_str(payload).map_err(|e| RpcError {
            code: FUNCTION_CALL_INVALID_PAYLOAD_CODE,
            message: format!("Malformed function call payload: {e}"),
        })?;
        let call: FunctionCall = serde_json::from_value(decoded).map_err(|e| RpcError {
            code: FUNCTION_CALL_INVALID_PAYLOAD_CODE,
            message: format!("Malformed function call payload: {e}"),
        })?;
        let Some(handler) = self.handlers.get(&call.name) else {
            sink(
                VoiceEventName::UnhandledTool,
                VoiceEvent::UnhandledTool(UnhandledToolEvent {
                    name: call.name.clone(),
                    arguments: call.arguments.clone(),
                }),
            )
            .await;
            return Err(RpcError {
                code: FUNCTION_CALL_NO_HANDLER_CODE,
                message: format!("No handler for function `{}`", call.name),
            });
        };
        let raw = match &call.arguments {
            Some(Value::Object(map)) => serde_json::to_string(map).ok(),
            Some(Value::String(s)) => Some(s.clone()),
            _ => None,
        };
        handler.invoke(raw.as_deref()).await.map_err(|e| RpcError {
            code: FUNCTION_CALL_HANDLER_FAILED_CODE,
            message: format!("function `{}` failed: {e}", handler.name()),
        })
    }
}

/// Maps a LiveKit `DisconnectReason` name to our closed
/// [`TransportDisconnectReason`] (`_TRANSPORT_DISCONNECT_REASONS`).
#[must_use]
pub fn map_disconnect_reason(name: &str) -> TransportDisconnectReason {
    match name.to_ascii_uppercase().as_str() {
        "CLIENT_INITIATED" | "USER_REJECTED" => TransportDisconnectReason::ClientClosed,
        "SERVER_SHUTDOWN" | "PARTICIPANT_REMOVED" | "DUPLICATE_IDENTITY" | "MIGRATION" => {
            TransportDisconnectReason::ServerClosed
        }
        "ROOM_DELETED" | "ROOM_CLOSED" => TransportDisconnectReason::SessionEnded,
        "AGENT_ERROR" => TransportDisconnectReason::AgentError,
        "CONNECTION_TIMEOUT" | "USER_UNAVAILABLE" => TransportDisconnectReason::Timeout,
        "SIGNAL_CLOSE" | "MEDIA_FAILURE" | "SIP_TRUNK_FAILURE" | "JOIN_FAILURE"
        | "STATE_MISMATCH" => TransportDisconnectReason::NetworkFailure,
        _ => TransportDisconnectReason::Unknown,
    }
}

/// Extracts the `client error: <status>` code from a LiveKit connect error
/// detail, when present.
#[must_use]
pub fn client_error_status(detail: &str) -> Option<u16> {
    let marker = "client error: ";
    let start = detail.find(marker)? + marker.len();
    let digits: String = detail[start..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok()
}

/// Explains a rejected room join from the status the signal server
/// returned (`_connect_error_message`).
#[must_use]
pub fn connect_error_message(session_id: &str, detail: &str) -> String {
    match client_error_status(detail) {
        Some(401) if detail.contains("expired") => format!(
            "Voice session {session_id} can no longer be joined: its participant token expired. Create a new session and connect before its expires_at."
        ),
        Some(404) => format!(
            "Voice session {session_id} has ended: its room was closed, timed out or deleted. Create a new session."
        ),
        Some(401) => format!("Voice session {session_id} rejected its participant token: {detail}"),
        _ => format!("Failed to connect to voice session {session_id}: {detail}"),
    }
}

/// A per-track PCM ring buffer. The reader appends frames; the mixer takes
/// fixed blocks. Capped at ~1s so a stalled reader cannot grow unbounded
/// (`_PcmBuffer`).
#[derive(Clone, Debug)]
pub struct PcmBuffer {
    buf: Vec<i16>,
    max: usize,
}

impl Default for PcmBuffer {
    fn default() -> Self {
        Self::new()
    }
}

impl PcmBuffer {
    /// A buffer capped at ~1s of samples.
    #[must_use]
    pub fn new() -> Self {
        Self {
            buf: Vec::new(),
            max: SAMPLE_RATE as usize * CHANNELS,
        }
    }

    /// Appends samples, keeping at most the last ~1s.
    pub fn push(&mut self, samples: &[i16]) {
        self.buf.extend_from_slice(samples);
        if self.buf.len() > self.max {
            self.buf.drain(..self.buf.len() - self.max);
        }
    }

    /// Takes `n` samples, zero-padding when the buffer is short.
    #[must_use]
    pub fn take(&mut self, n: usize) -> Vec<i16> {
        let head: Vec<i16> = self.buf.drain(..n.min(self.buf.len())).collect();
        let mut out = head;
        out.resize(n, 0);
        out
    }
}

/// The 20 ms mixer block size in samples per channel.
#[must_use]
pub fn mixer_block_samples() -> usize {
    (SAMPLE_RATE as usize / 50) * CHANNELS
}

/// Mixes one block from every track buffer, clipping to i16, and returns it
/// as little-endian bytes (`_pump_mixer`).
#[must_use]
pub fn mix_block(buffers: &mut [PcmBuffer], block: usize) -> Vec<u8> {
    let mut acc = vec![0i32; block];
    for buf in buffers.iter_mut() {
        let taken = buf.take(block);
        for (acc, sample) in acc.iter_mut().zip(taken.iter()) {
            *acc += i32::from(*sample);
        }
    }
    let mut out = Vec::with_capacity(block * BYTES_PER_SAMPLE);
    for sample in acc {
        let clipped = sample.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16;
        out.extend_from_slice(&clipped.to_le_bytes());
    }
    out
}

/// Decodes a data-channel payload (bytes or JSON text) and parses it as a
/// voice agent event (`_on_data_received` + `_decode_json_payload`).
#[must_use]
pub fn decode_event_payload(data: &[u8]) -> (VoiceEventName, VoiceEvent) {
    let text = String::from_utf8_lossy(data);
    let value: Value = serde_json::from_str(&text).unwrap_or(Value::String(text.into_owned()));
    parse_voice_agent_event(&value)
}
