//! `init` — a port of `extra/voice_agents/client.py`: creates the remote
//! session through `mistral-api`'s `audio_sessions` and returns it ready to
//! `connect()`.

use std::sync::Arc;

use mistral_api::audio_sessions::CreateSessionRequest;
use mistral_api::{Client, Nullable, RequestOptions};
use serde_json::{Map, Value};

use crate::audio::AudioInterface;
use crate::errors::VoiceAgentError;
use crate::session::{DeleteRemoteSession, SessionHandle, TransportFactory, VoiceAgentSession};
use crate::tools::{FunctionHandler, ToolDeclaration, VoiceAgentTool};

/// One entry of the `tools` list: a declaration or a [`FunctionHandler`]
/// (which submits its declaration and also registers its handler).
#[derive(Clone)]
pub enum ToolInput {
    /// A flat tool declaration.
    Declaration(ToolDeclaration),
    /// A wrapper (declaration + filler + timeout).
    Wrapped(VoiceAgentTool),
    /// A local function handler; its declaration is submitted and its
    /// handler registered.
    Handler(Arc<dyn FunctionHandler>),
}

impl ToolInput {
    fn to_wire(&self) -> Result<Value, VoiceAgentError> {
        match self {
            Self::Declaration(d) => d.to_value(),
            Self::Wrapped(w) => w.to_wire(),
            Self::Handler(h) => h.to_wire(),
        }
    }
}

/// The options of [`init`]. `None` for `tools` inherits the saved agent's
/// declarations; `Some(list)` replaces them (`Some(vec![])` clears).
#[derive(Default)]
pub struct InitOptions {
    /// The LLM config, passthrough JSON.
    pub llm: Option<Value>,
    /// The TTS config, passthrough JSON.
    pub tts: Option<Value>,
    /// The STT config, passthrough JSON.
    pub stt: Option<Value>,
    /// The turn-detection config, passthrough JSON.
    pub turn: Option<Value>,
    /// The session instructions.
    pub instructions: Nullable<String>,
    /// The full remote tool declaration list.
    pub tools: Option<Vec<ToolInput>>,
    /// Local function handlers; never changes the remote configuration.
    pub function_handlers: Vec<Arc<dyn FunctionHandler>>,
    /// The welcome message.
    pub welcome_message: Nullable<String>,
    /// The saved agent id.
    pub agent_id: Nullable<String>,
    /// The saved agent version (requires `agent_id`, must be positive).
    pub agent_version: Nullable<i64>,
    /// The worker name routing the session to a custom worker; `None` keeps
    /// the managed worker.
    pub worker_name: Option<String>,
    /// The local audio interface.
    pub audio_interface: Option<Arc<dyn AudioInterface>>,
    /// Builds the transport for the session (the `livekit` feature plugs its
    /// `LiveKitTransport` in here).
    pub transport_factory: Option<TransportFactory>,
    /// The REST request options for create/close.
    pub request_options: RequestOptions,
}

impl InitOptions {
    /// A bare `init` with no overrides; requires a transport factory to be
    /// set before connecting.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// Creates the remote session and returns it ready to `connect()`.
///
/// The session's room and agent exist from here on: register callbacks, then
/// call `session.connect()` within the session's join window. Call
/// `session.close()` to give it up without connecting.
pub async fn init(
    client: &Client,
    opts: &InitOptions,
) -> Result<VoiceAgentSession, VoiceAgentError> {
    // agent_version requires agent_id and must be positive.
    if let Nullable::Value(version) = &opts.agent_version {
        if matches!(&opts.agent_id, Nullable::Absent | Nullable::Null) {
            return Err(VoiceAgentError::configuration(
                "agent_version requires agent_id",
            ));
        }
        if *version < 1 {
            return Err(VoiceAgentError::configuration(
                "agent_version must be positive",
            ));
        }
    }

    // Merge inline (tools=) and handler-only registrations. Only tools=
    // declarations are sent; function_handlers= never contributes schemas.
    // Conflicting handlers for one name are rejected.
    let mut declarations: Option<Vec<Value>> = None;
    let mut declared_handlers: Vec<Arc<dyn FunctionHandler>> = Vec::new();
    if let Some(tools) = &opts.tools {
        let mut wires = Vec::with_capacity(tools.len());
        for tool in tools {
            wires.push(tool.to_wire()?);
            if let ToolInput::Handler(h) = tool {
                declared_handlers.push(h.clone());
            }
        }
        declarations = Some(wires);
    }
    let mut by_name: Vec<Arc<dyn FunctionHandler>> = Vec::new();
    for handler in declared_handlers
        .iter()
        .chain(opts.function_handlers.iter())
    {
        if let Some(existing) = by_name.iter().find(|h| h.name() == handler.name()) {
            if !Arc::ptr_eq(existing, handler) {
                return Err(VoiceAgentError::configuration(format!(
                    "Different handlers registered for function `{}`",
                    handler.name()
                )));
            }
            continue;
        }
        by_name.push(handler.clone());
    }

    // Fail on a missing microphone or transport extra before allocating a room.
    if let Some(audio) = &opts.audio_interface {
        audio.preflight().await?;
    }
    let Some(transport_factory) = opts.transport_factory.clone() else {
        return Err(VoiceAgentError::dependency(
            "no transport factory: enable the `livekit` feature and pass InitOptions::transport_factory, or supply your own VoiceTransport",
        ));
    };

    let tools = match &declarations {
        None => Nullable::Absent,
        Some(wires) => Nullable::Value(wires.clone()),
    };
    let request = CreateSessionRequest {
        llm: opts.llm.clone(),
        tts: opts.tts.clone(),
        stt: opts.stt.clone(),
        turn: opts.turn.clone(),
        instructions: opts.instructions.clone(),
        tools,
        welcome_message: opts.welcome_message.clone(),
        agent_id: opts.agent_id.clone(),
        agent_version: opts.agent_version.clone(),
        worker_name: match &opts.worker_name {
            Some(name) => Nullable::Value(name.clone()),
            None => Nullable::Absent,
        },
        extra: Map::new(),
    };
    let response = client
        .audio_sessions()
        .create(&request, &opts.request_options)
        .await
        .map_err(|e| VoiceAgentError::rest(&e))?;
    let handle = SessionHandle::from_create_response(&response)?;

    let delete_client = client.clone();
    let delete_opts = opts.request_options.clone();
    let delete_remote_session: DeleteRemoteSession = Arc::new(move |session_id| {
        let client = delete_client.clone();
        let opts = delete_opts.clone();
        Box::pin(async move {
            client
                .audio_sessions()
                .close(&session_id, &opts)
                .await
                .map(|_| ())
        })
    });

    Ok(VoiceAgentSession::new(
        handle,
        delete_remote_session,
        opts.audio_interface.clone(),
        by_name,
        transport_factory,
    ))
}
