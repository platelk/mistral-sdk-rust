//! Voice agent session & worker runtime — a port of
//! `mistralai/client-python` `extra/voice_agents/` (`audio.py`,
//! `client.py`, `errors.py`, `events.py`, `session.py`, `tools.py`,
//! `transport.py`, `utils.py`, `worker.py`).
//!
//! The crate is layered so `cargo test --workspace` stays fast and portable
//! with zero native audio/WebRTC dependencies:
//!
//! - Core (default features): the typed [`VoiceAgentError`] hierarchy, the
//!   backend + SDK-local [`events`], the [`tools`] declarations and local
//!   [`FunctionHandler`]s, the pluggable [`AudioInterface`] and
//!   [`VoiceTransport`] ports, the [`VoiceAgentSession`] lifecycle
//!   (`init` -> `connect` -> `wait` -> idempotent `close` deleting the
//!   remote session, tool-call dispatch and the worker loop), the
//!   [`WorkerTokenClient`] registration-token REST client, and [`init`]
//!   which creates the remote session through `mistral-api`'s
//!   `audio_sessions`.
//! - Feature `livekit`: [`livekit::LiveKitTransport`] implementing
//!   [`VoiceTransport`] over a [`livekit::RoomDriver`] (room join with the
//!   participant token, PCM audio publish/subscribe, data-channel RPC and
//!   `voice_agent.events` events matching `transport.py`) plus the
//!   `run_worker` entrypoint.
//! - Feature `audio-device`: [`audio_device::DefaultAudioInterface`]
//!   backed by `cpal`.
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_voice_agents::VoiceAgentError> {
//! use mistral_api::Client;
//! use mistral_voice_agents::{init, InitOptions};
//!
//! let client = Client::from_env().map_err(|e| mistral_voice_agents::VoiceAgentError::rest(&e))?;
//! let session = init(&client, &InitOptions::default()).await?;
//! session.connect().await?;
//! session.wait().await?;
//! # Ok(())
//! # }
//! ```

// W3-6 port of client-python extra/voice_agents: the port surface is large,
// so the pedantic lints that fire on it are relaxed crate-wide (the same
// approach mistral-conversations takes for its `run`/`mcp` port).
#![allow(
    clippy::missing_errors_doc,
    clippy::doc_markdown,
    clippy::needless_lifetimes,
    clippy::elidable_lifetime_names,
    clippy::assigning_clones,
    clippy::type_complexity,
    clippy::unused_async,
    clippy::collapsible_if,
    clippy::redundant_clone,
    clippy::format_push_string,
    clippy::large_enum_variant,
    clippy::field_reassign_with_default,
    clippy::semicolon_if_nothing_returned,
    clippy::never_loop,
    clippy::must_use_candidate,
    clippy::module_name_repetitions,
    clippy::cast_possible_truncation,
    clippy::cast_lossless,
    clippy::struct_field_names,
    clippy::too_many_lines,
    clippy::option_if_let_else,
    clippy::single_match_else,
    clippy::manual_let_else,
    clippy::map_unwrap_or,
    clippy::default_trait_access
)]

pub mod audio;
#[cfg(feature = "audio-device")]
pub mod audio_device;
mod client;
pub mod errors;
pub mod events;
#[cfg(feature = "livekit")]
pub mod livekit;
pub mod session;
pub mod tools;
pub mod transport;
pub mod worker;

pub use audio::{AudioInterface, BYTES_PER_SAMPLE, CHANNELS, FRAME_DURATION_MS, SAMPLE_RATE};
#[cfg(feature = "audio-device")]
pub use audio_device::DefaultAudioInterface;
pub use client::{InitOptions, ToolInput, init};
pub use errors::VoiceAgentError;
pub use events::{
    AgentState, ConnectedEvent, DisconnectReason, DisconnectedEvent, ErrorEvent, ErrorSource,
    StateChangedEvent, ToolCallEndedEvent, ToolCallStartedEvent, ToolCallStatus, TranscriptEvent,
    TranscriptRole, TransportDisconnectReason, UnhandledToolEvent, UnknownVoiceAgentEvent,
    VoiceEvent, VoiceEventName, parse_voice_agent_event,
};
/// The typed voice-agent configuration wire models of `mistral-api`
/// (w10-6 timeout tree, answer `answer:w10-6-voice-agent-timeout-tree`,
/// plus the w10-6 tool-union wire models, answer
/// `answer:w10-6-tool-union-placement` seq 94242), re-exported so the
/// `mistral-api <- mistral-voice-agents` DAG is preserved. Only the
/// collision-free names are re-exported at the crate root; the existing
/// `tools` port types stay untouched.
pub use mistral_api::audio_config::{
    AudioInactivityConfig, AudioSessionSttUpdate, AudioSessionTurnUpdate, AudioSttConfig,
    AudioTurnConfig, AudioTurnDetectionConfig, FunctionRequest, VoiceAgentCustomConnector,
    VoiceAgentDocumentLibraryTool, VoiceAgentFunctionToolRequest, VoiceAgentWebSearchTool,
};
pub use session::{
    DeleteRemoteSession, EventHandler, EventSink, SessionHandle, TransportFactory,
    VoiceAgentSession,
};
pub use tools::{
    AmazonConnectDestination, ConnectorAuthorization, CustomConnector, Destination,
    DocumentLibraryTool, Function, FunctionHandler, FunctionHandlerFn, FunctionTool,
    GeneratedToolFiller, HangUpTool, PhoneDestination, SipDestination, StaticToolFiller,
    ToolConfiguration, ToolDeclaration, ToolFiller, TransferCallTool, TransferTarget,
    VoiceAgentFunctionTool, VoiceAgentTool, WebSearchTool, check_function_handlers, function_tool,
};
pub use transport::{
    FUNCTION_CALL_HANDLER_FAILED_CODE, FUNCTION_CALL_INVALID_PAYLOAD_CODE,
    FUNCTION_CALL_NO_HANDLER_CODE, FUNCTION_TOOL_RPC_METHOD, FunctionCall, FunctionCallDispatcher,
    PcmBuffer, RpcError, VOICE_AGENT_EVENTS_TOPIC, VoiceTransport,
};
pub use worker::{WorkerToken, WorkerTokenClient, is_loopback_host, require_secure_url};
