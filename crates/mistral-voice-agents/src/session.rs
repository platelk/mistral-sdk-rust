//! `VoiceAgentSession` — a port of `extra/voice_agents/session.py`: the
//! lifecycle of a created remote session (`connect` -> `wait` -> idempotent
//! `close` deleting the remote session), event subscription, transcript
//! accumulation, the local audio input pump and fatal-error propagation.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, Weak};

use mistral_api::Nullable;
use serde_json::{Map, Value};
use tokio::sync::{OnceCell, watch};
use tokio::task::JoinHandle;

use crate::audio::AudioInterface;
use crate::errors::VoiceAgentError;
use crate::events::{
    ConnectedEvent, DisconnectReason, DisconnectedEvent, ErrorEvent, ErrorSource, TranscriptEvent,
    VoiceEvent, VoiceEventName,
};
use crate::tools::{FunctionHandler, VoiceAgentFunctionTool, check_function_handlers};
use crate::transport::VoiceTransport;

/// A boxed future, the repo's async-port convention.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Delivers one event from a transport to the session.
pub type EventSink =
    Arc<dyn Fn(VoiceEventName, VoiceEvent) -> BoxFuture<'static, ()> + Send + Sync>;

/// A subscriber to one event name.
pub type EventHandler = Arc<dyn Fn(VoiceEvent) -> BoxFuture<'static, ()> + Send + Sync>;

/// Deletes the remote session by id (REST `DELETE /v1/audio/sessions/{id}`).
pub type DeleteRemoteSession =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<(), mistral_api::Error>> + Send + Sync>;

/// Builds the transport for a session: the port the `livekit` feature plugs
/// its `LiveKitTransport` into.
pub type TransportFactory = Arc<
    dyn Fn(&SessionHandle, EventSink, Vec<Arc<dyn FunctionHandler>>) -> Arc<dyn VoiceTransport>
        + Send
        + Sync,
>;

/// The created remote session, as returned by `init()`.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionHandle {
    /// The session id.
    pub id: String,
    /// The participant token used to join the room.
    pub participant_token: String,
    /// The realtime server URL.
    pub server_url: String,
    /// The creation time (ISO 8601), when the backend sent it.
    pub created_at: Option<String>,
    /// The expiry time (ISO 8601), when the backend sent it.
    pub expires_at: Option<String>,
    /// The effective function declarations after saved-agent and session
    /// overrides are merged.
    pub function_tools: Vec<VoiceAgentFunctionTool>,
}

impl SessionHandle {
    /// Builds the handle from a `mistral-api` create-session response; the
    /// `function_tools` are decoded leniently from `extra`.
    pub fn from_create_response(
        response: &mistral_api::audio_sessions::CreateSessionResponse,
    ) -> Result<Self, VoiceAgentError> {
        let required = |value: &Option<String>, field: &str| -> Result<String, VoiceAgentError> {
            value.clone().filter(|s| !s.is_empty()).ok_or_else(|| {
                VoiceAgentError::connection(format!("session response is missing {field}"), None)
            })
        };
        let function_tools = response
            .extra
            .get("function_tools")
            .and_then(|v| serde_json::from_value::<Vec<VoiceAgentFunctionTool>>(v.clone()).ok())
            .unwrap_or_default();
        Ok(Self {
            id: required(&response.id, "id")?,
            participant_token: required(&response.participant_token, "participant_token")?,
            server_url: required(&response.server_url, "server_url")?,
            created_at: response.created_at.clone(),
            expires_at: response.expires_at.clone(),
            function_tools,
        })
    }
}

#[allow(clippy::struct_excessive_bools)]
struct Shared {
    started: bool,
    closing: bool,
    closed: bool,
    fatal_error: Option<VoiceAgentError>,
    input_enabled: bool,
    transcript: Vec<TranscriptEvent>,
    handlers: HashMap<VoiceEventName, Vec<EventHandler>>,
}

/// A created remote session; returned by [`crate::init`].
///
/// Cloneable handle: every method takes `&self`.
pub struct VoiceAgentSession {
    handle: SessionHandle,
    delete_remote_session: DeleteRemoteSession,
    audio_interface: Option<Arc<dyn AudioInterface>>,
    transport_factory: TransportFactory,
    function_handlers: Vec<Arc<dyn FunctionHandler>>,
    transport: Arc<OnceCell<Arc<dyn VoiceTransport>>>,
    shared: Arc<Mutex<Shared>>,
    closed_tx: watch::Sender<bool>,
    closed_rx: watch::Receiver<bool>,
    input_task: Arc<tokio::sync::Mutex<Option<JoinHandle<()>>>>,
}

impl Clone for VoiceAgentSession {
    fn clone(&self) -> Self {
        Self {
            handle: self.handle.clone(),
            delete_remote_session: self.delete_remote_session.clone(),
            audio_interface: self.audio_interface.clone(),
            transport_factory: self.transport_factory.clone(),
            function_handlers: self.function_handlers.clone(),
            transport: self.transport.clone(),
            shared: self.shared.clone(),
            closed_tx: self.closed_tx.clone(),
            closed_rx: self.closed_rx.clone(),
            input_task: self.input_task.clone(),
        }
    }
}

/// The unsubscribe guard returned by [`VoiceAgentSession::on`].
pub struct Unsubscribe {
    shared: Weak<Mutex<Shared>>,
    name: VoiceEventName,
    handler: EventHandler,
}

impl Drop for Unsubscribe {
    fn drop(&mut self) {
        if let Some(shared) = self.shared.upgrade() {
            let mut s = shared
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(v) = s.handlers.get_mut(&self.name) {
                v.retain(|h| !Arc::ptr_eq(h, &self.handler));
            }
        }
    }
}

impl VoiceAgentSession {
    /// Assembles a session from its parts.
    #[must_use]
    pub fn new(
        handle: SessionHandle,
        delete_remote_session: DeleteRemoteSession,
        audio_interface: Option<Arc<dyn AudioInterface>>,
        function_handlers: Vec<Arc<dyn FunctionHandler>>,
        transport_factory: TransportFactory,
    ) -> Self {
        let (closed_tx, closed_rx) = watch::channel(false);
        Self {
            handle,
            delete_remote_session,
            audio_interface,
            transport_factory,
            function_handlers,
            transport: Arc::new(OnceCell::new()),
            shared: Arc::new(Mutex::new(Shared {
                started: false,
                closing: false,
                closed: false,
                fatal_error: None,
                input_enabled: true,
                transcript: Vec::new(),
                handlers: HashMap::new(),
            })),
            closed_tx,
            closed_rx,
            input_task: Arc::new(tokio::sync::Mutex::new(None)),
        }
    }

    fn lock_shared(&self) -> MutexGuard<'_, Shared> {
        self.shared
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// The session id.
    #[must_use]
    pub fn id(&self) -> String {
        self.handle.id.clone()
    }

    /// The created remote session, as returned by `init()`.
    #[must_use]
    pub fn handle(&self) -> &SessionHandle {
        &self.handle
    }

    /// The latest cumulative transcript segments, oldest first, retained
    /// after closure.
    #[must_use]
    pub fn transcript(&self) -> Vec<TranscriptEvent> {
        self.lock_shared().transcript.clone()
    }

    fn is_closing(&self) -> bool {
        self.lock_shared().closing
    }

    fn is_closed(&self) -> bool {
        self.lock_shared().closed
    }

    fn input_enabled(&self) -> bool {
        self.lock_shared().input_enabled
    }

    /// Subscribes to one event name; the returned guard unsubscribes on drop.
    #[must_use]
    pub fn on(&self, name: VoiceEventName, handler: EventHandler) -> Unsubscribe {
        self.lock_shared()
            .handlers
            .entry(name)
            .or_default()
            .push(handler.clone());
        Unsubscribe {
            shared: Arc::downgrade(&self.shared),
            name,
            handler,
        }
    }

    /// Unsubscribes a handler from one event name.
    pub fn off(&self, name: VoiceEventName, handler: &EventHandler) {
        let mut s = self.lock_shared();
        if let Some(v) = s.handlers.get_mut(&name) {
            v.retain(|h| !Arc::ptr_eq(h, handler));
        }
    }

    fn make_sink(&self) -> EventSink {
        let session = self.clone();
        Arc::new(move |name, payload| {
            let session = session.clone();
            Box::pin(async move { session.on_transport_event(name, payload).await })
        })
    }

    fn require_transport(&self) -> Result<Arc<dyn VoiceTransport>, VoiceAgentError> {
        if self.is_closing() || self.is_closed() {
            return Err(VoiceAgentError::connection(
                "Voice session is not running",
                None,
            ));
        }
        self.transport.get().cloned().ok_or_else(|| {
            VoiceAgentError::connection(
                "Voice session is not connected: call connect() first",
                None,
            )
        })
    }

    /// Joins the session's room and starts local audio.
    ///
    /// Handlers whose arguments don't fit their declaration raise
    /// [`VoiceAgentError::Configuration`] and close the session; unpaired
    /// handlers or declarations emit a recoverable
    /// `function_handler_configuration_error`. Failing `connect` closes the
    /// session. A session connects once: after it closes, create a new one.
    pub async fn connect(&self) -> Result<(), VoiceAgentError> {
        {
            let mut s = self.lock_shared();
            if s.closing || s.closed {
                return Err(VoiceAgentError::connection(
                    "Cannot connect a closed voice session, create a new one",
                    None,
                ));
            }
            if s.started {
                return Ok(());
            }
            s.started = true;
        }
        match check_function_handlers(&self.handle.function_tools, &self.function_handlers) {
            Err(e) => {
                let err = e.clone();
                self.fail_start(e, ErrorSource::Transport).await;
                return Err(err);
            }
            Ok(Some(event)) => {
                self.emit(VoiceEventName::Error, VoiceEvent::Error(event))
                    .await;
            }
            Ok(None) => {}
        }
        let sink = self.make_sink();
        let transport =
            (self.transport_factory)(&self.handle, sink, self.function_handlers.clone());
        if let Err(e) = transport.start().await {
            let event = ErrorEvent {
                source: ErrorSource::Transport,
                code: "session_start_failed".to_string(),
                message: format!("Failed to start voice session: {e}"),
                fatal: true,
                event_type: "error".to_string(),
                payload: Nullable::Absent,
                extra: Map::new(),
            };
            self.emit(VoiceEventName::Error, VoiceEvent::Error(event.clone()))
                .await;
            self.close(Some(DisconnectReason::StartFailed)).await;
            return Err(VoiceAgentError::connection(
                format!("Failed to start voice session: {e}"),
                Some(event),
            ));
        }
        let _ = self.transport.set(transport);
        if let Some(audio) = &self.audio_interface {
            if let Err(e) = audio.start().await {
                let event = ErrorEvent {
                    source: ErrorSource::AudioInterface,
                    code: "session_start_failed".to_string(),
                    message: format!("Failed to start voice session: {e}"),
                    fatal: true,
                    event_type: "error".to_string(),
                    payload: Nullable::Absent,
                    extra: Map::new(),
                };
                self.emit(VoiceEventName::Error, VoiceEvent::Error(event.clone()))
                    .await;
                self.close(Some(DisconnectReason::StartFailed)).await;
                return Err(VoiceAgentError::connection(
                    format!("Failed to start voice session: {e}"),
                    Some(event),
                ));
            }
            let session = self.clone();
            let handle = tokio::spawn(async move { session.run_input_pump().await });
            *self.input_task.lock().await = Some(handle);
        }
        self.emit(
            VoiceEventName::Connected,
            VoiceEvent::Connected(ConnectedEvent {
                session_id: self.id(),
            }),
        )
        .await;
        Ok(())
    }

    async fn fail_start(&self, error: VoiceAgentError, source: ErrorSource) {
        let message = error.to_string();
        let event = ErrorEvent {
            source,
            code: "session_start_failed".to_string(),
            message: format!("Failed to start voice session: {message}"),
            fatal: true,
            event_type: "error".to_string(),
            payload: Nullable::Absent,
            extra: Map::new(),
        };
        self.emit(VoiceEventName::Error, VoiceEvent::Error(event))
            .await;
        self.close(Some(DisconnectReason::StartFailed)).await;
    }

    /// Waits for termination, raising the fatal runtime error if one
    /// occurred. Cancelling this waiter does not close the session.
    pub async fn wait(&self) -> Result<(), VoiceAgentError> {
        let mut rx = self.closed_rx.clone();
        loop {
            if *rx.borrow() {
                break;
            }
            if rx.changed().await.is_err() {
                break;
            }
        }
        let s = self.lock_shared();
        if let Some(e) = &s.fatal_error {
            return Err(e.clone());
        }
        Ok(())
    }

    /// Sends one chunk of PCM audio to the remote voice agent.
    pub async fn send_audio(&self, audio: &[u8]) -> Result<(), VoiceAgentError> {
        let transport = self.require_transport()?;
        match transport.send_audio(audio).await {
            Ok(()) => Ok(()),
            Err(e) => {
                self.emit(
                    VoiceEventName::Error,
                    VoiceEvent::Error(ErrorEvent {
                        source: ErrorSource::Transport,
                        code: "audio_send_failed".to_string(),
                        message: format!("Failed to send audio: {e}"),
                        fatal: false,
                        event_type: "error".to_string(),
                        payload: Nullable::Absent,
                        extra: Map::new(),
                    }),
                )
                .await;
                Err(e)
            }
        }
    }

    /// Mutes or unmutes the local audio input.
    pub async fn set_input_enabled(&self, enabled: bool) -> Result<(), VoiceAgentError> {
        let transport = self.require_transport()?;
        match transport.set_input_enabled(enabled).await {
            Ok(()) => {
                self.lock_shared().input_enabled = enabled;
                Ok(())
            }
            Err(e) => {
                self.emit(
                    VoiceEventName::Error,
                    VoiceEvent::Error(ErrorEvent {
                        source: ErrorSource::Transport,
                        code: "audio_input_update_failed".to_string(),
                        message: format!("Failed to update audio input: {e}"),
                        fatal: false,
                        event_type: "error".to_string(),
                        payload: Nullable::Absent,
                        extra: Map::new(),
                    }),
                )
                .await;
                Err(e)
            }
        }
    }

    /// Idempotently closes local resources and deletes the remote session.
    /// Also releases a session that never connected.
    pub async fn close(&self, reason: Option<DisconnectReason>) {
        {
            let mut s = self.lock_shared();
            if s.closing || s.closed {
                return;
            }
            s.closing = true;
        }
        let _ = self.closed_tx.send(true);
        let handle = self.input_task.lock().await.take();
        if let Some(h) = handle {
            h.abort();
            let _ = h.await;
        }
        if let Some(transport) = self.transport.get() {
            if let Err(e) = transport.close().await {
                self.emit_cleanup_error(
                    format!("Failed to close the voice connection: {e}"),
                    "transport_close_failed",
                    ErrorSource::Transport,
                )
                .await;
            }
        }
        if let Some(audio) = &self.audio_interface {
            if let Err(e) = audio.stop().await {
                self.emit_cleanup_error(
                    format!("Failed to stop audio interface: {e}"),
                    "audio_stop_failed",
                    ErrorSource::AudioInterface,
                )
                .await;
            }
        }
        if let Err(e) = (self.delete_remote_session)(self.id()).await {
            self.emit_cleanup_error(
                format!("Failed to delete remote voice session: {e}"),
                "session_delete_failed",
                ErrorSource::Rest,
            )
            .await;
        }
        let had_transport = self.transport.get().is_some();
        if had_transport {
            self.emit(
                VoiceEventName::Disconnected,
                VoiceEvent::Disconnected(DisconnectedEvent {
                    session_id: self.id(),
                    reason,
                }),
            )
            .await;
        }
        {
            let mut s = self.lock_shared();
            s.closed = true;
        }
        let _ = self.closed_tx.send(true);
    }

    async fn run_input_pump(&self) {
        let Some(audio) = self.audio_interface.clone() else {
            return;
        };
        let Some(transport) = self.transport.get().cloned() else {
            return;
        };
        let _ = transport.wait_for_agent().await;
        let mut closed_rx = self.closed_rx.clone();
        loop {
            if self.is_closing() {
                break;
            }
            let next = tokio::select! {
                chunk = audio.next_input() => chunk,
                _ = closed_rx.changed() => break,
            };
            match next {
                Ok(Some(chunk)) => {
                    if !self.input_enabled() {
                        continue;
                    }
                    if let Err(e) = transport.send_audio(&chunk).await {
                        self.emit_fatal_and_close(
                            "audio_input_error",
                            ErrorSource::AudioInterface,
                            e.to_string(),
                            DisconnectReason::AudioInputError,
                        )
                        .await;
                        break;
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    self.emit_fatal_and_close(
                        "audio_input_error",
                        ErrorSource::AudioInterface,
                        e.to_string(),
                        DisconnectReason::AudioInputError,
                    )
                    .await;
                    break;
                }
            }
        }
        let _ = audio.stop().await;
    }

    async fn emit_fatal_and_close(
        &self,
        code: &str,
        source: ErrorSource,
        message: String,
        reason: DisconnectReason,
    ) {
        self.emit(
            VoiceEventName::Error,
            VoiceEvent::Error(ErrorEvent {
                source,
                code: code.to_string(),
                message,
                fatal: true,
                event_type: "error".to_string(),
                payload: Nullable::Absent,
                extra: Map::new(),
            }),
        )
        .await;
        let session = self.clone();
        tokio::spawn(async move { session.close(Some(reason)).await });
    }

    async fn on_transport_event(&self, name: VoiceEventName, payload: VoiceEvent) {
        if name == VoiceEventName::Transcript {
            if let VoiceEvent::Transcript(t) = &payload {
                let mut s = self.lock_shared();
                if let Some(existing) = s.transcript.iter_mut().find(|e| e.id == t.id) {
                    *existing = t.clone();
                } else {
                    s.transcript.push(t.clone());
                }
            }
        }
        if let VoiceEvent::Audio(bytes) = &payload {
            if let Some(audio) = &self.audio_interface {
                if let Err(e) = audio.output_audio(bytes).await {
                    self.emit(
                        VoiceEventName::Error,
                        VoiceEvent::Error(ErrorEvent {
                            source: ErrorSource::AudioInterface,
                            code: "audio_output_error".to_string(),
                            message: format!("Failed to play agent audio: {e}"),
                            fatal: true,
                            event_type: "error".to_string(),
                            payload: Nullable::Absent,
                            extra: Map::new(),
                        }),
                    )
                    .await;
                    let session = self.clone();
                    tokio::spawn(async move {
                        session
                            .close(Some(DisconnectReason::AudioOutputError))
                            .await
                    });
                    return;
                }
            }
        }
        let close_on_error = name == VoiceEventName::Error
            && matches!(&payload, VoiceEvent::Error(e) if e.fatal)
            && !self.is_closing()
            && !self.is_closed();
        self.emit(name, payload).await;
        if close_on_error {
            let session = self.clone();
            tokio::spawn(async move { session.close(Some(DisconnectReason::Error)).await });
        }
    }

    async fn emit(&self, name: VoiceEventName, payload: VoiceEvent) {
        let handlers = {
            let mut s = self.lock_shared();
            if name == VoiceEventName::Error {
                if let VoiceEvent::Error(e) = &payload {
                    if e.fatal && s.fatal_error.is_none() {
                        s.fatal_error = Some(VoiceAgentError::connection(
                            e.message.clone(),
                            Some(e.clone()),
                        ));
                    }
                }
            }
            s.handlers.get(&name).cloned().unwrap_or_default()
        };
        for handler in handlers {
            handler(payload.clone()).await;
        }
    }

    async fn emit_cleanup_error(&self, message: String, code: &str, source: ErrorSource) {
        self.emit(
            VoiceEventName::Error,
            VoiceEvent::Error(ErrorEvent {
                source,
                code: code.to_string(),
                message,
                fatal: false,
                event_type: "error".to_string(),
                payload: Nullable::Absent,
                extra: Map::new(),
            }),
        )
        .await;
    }
}

/// Helper for tests and adapters: builds an [`ErrorEvent`].
#[must_use]
pub fn error_event(
    source: ErrorSource,
    code: impl Into<String>,
    message: impl Into<String>,
    fatal: bool,
) -> ErrorEvent {
    ErrorEvent {
        source,
        code: code.into(),
        message: message.into(),
        fatal,
        event_type: "error".to_string(),
        payload: Nullable::Absent,
        extra: Map::new(),
    }
}

/// Re-export so adapters can name the JSON value type.
pub type JsonMap = Map<String, Value>;
