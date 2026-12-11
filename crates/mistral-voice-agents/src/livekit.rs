//! The LiveKit transport — a port of `extra/voice_agents/transport.py`'s
//! `LiveKitTransport`, feature-gated behind `livekit`.
//!
//! The SDK-side logic that must match the wire contract (the
//! `mistral.function_tool` RPC dispatch, the `voice_agent.events` data-channel
//! parsing, the disconnect-reason mapping, the PCM mixer, the
//! agent-participant tracking and the reconnect confirmation) lives in
//! [`crate::transport`] and is unit-tested there. This module wires it over a
//! [`RoomDriver`]: the room join with the participant token, PCM audio
//! publish/subscribe and the data-channel RPC/events.
//!
//! The native WebRTC room binding (the `livekit` crate / `webrtc-sys`) needs
//! clang 21+ and a multi-GB native build, which neither the headless CI
//! image nor the Blokhus VM can do — that is exactly why the core crate stays
//! free of it. Consumers on a full toolchain implement [`RoomDriver`] with
//! the `livekit` crate (or any other RTC stack); [`livekit_transport_factory`]
//! plugs it into [`crate::init`].

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::errors::VoiceAgentError;
use crate::events::{VoiceEvent, VoiceEventName};
use crate::session::{EventSink, SessionHandle, TransportFactory};
use crate::tools::{BoxFuture, FunctionHandler};
use crate::transport::{
    FUNCTION_TOOL_RPC_METHOD, FunctionCallDispatcher, PcmBuffer, RpcError, VoiceTransport,
    connect_error_message, decode_event_payload, mix_block, mixer_block_samples,
};
use tokio::sync::Notify;

/// An RPC method handler registered on the room's local participant.
pub type RpcHandler =
    Arc<dyn Fn(String) -> BoxFuture<'static, Result<String, RpcError>> + Send + Sync>;

/// The RTC room operations the LiveKit transport needs. Implement this with
/// the `livekit` crate (or another RTC stack) on a host that can build
/// `webrtc-sys`.
pub trait RoomDriver: Send + Sync {
    /// Joins the room at `server_url` with the participant token.
    fn connect(
        &self,
        server_url: &str,
        participant_token: &str,
    ) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Disconnects from the room.
    fn disconnect(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Registers an RPC method on the local participant.
    fn register_rpc_method(&self, method: &str, handler: RpcHandler);

    /// Publishes the local microphone input track.
    fn publish_input_track(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Captures one PCM frame into the published input track.
    fn send_audio_frame(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Mutes or unmutes the input track.
    fn set_input_enabled(&self, enabled: bool) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Waits until the agent participant is present and can hear audio.
    fn wait_for_agent(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Sets the sink receiving room events: data-channel messages on
    /// [`VOICE_AGENT_EVENTS_TOPIC`] are decoded with [`decode_event_payload`],
    /// audio frames arrive as [`VoiceEventName::Audio`], and disconnects as
    /// fatal `error` events.
    fn set_event_sink(&self, sink: EventSink);
}

struct Inner {
    session: SessionHandle,
    driver: Arc<dyn RoomDriver>,
    dispatcher: FunctionCallDispatcher,
    sink: Mutex<Option<EventSink>>,
    input_enabled: Mutex<bool>,
    closed: AtomicBool,
    agent_present: Notify,
    mixer_buffers: Mutex<Vec<PcmBuffer>>,
}

impl Inner {
    fn sink(&self) -> Option<EventSink> {
        self.sink
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// The LiveKit transport: implements [`VoiceTransport`] over a [`RoomDriver`].
pub struct LiveKitTransport {
    inner: Arc<Inner>,
}

impl LiveKitTransport {
    /// Builds the transport for a session.
    #[must_use]
    pub fn new(
        session: SessionHandle,
        driver: Arc<dyn RoomDriver>,
        function_handlers: Vec<Arc<dyn FunctionHandler>>,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                session,
                driver,
                dispatcher: FunctionCallDispatcher::new(function_handlers),
                sink: Mutex::new(None),
                input_enabled: Mutex::new(true),
                closed: AtomicBool::new(false),
                agent_present: Notify::new(),
                mixer_buffers: Mutex::new(Vec::new()),
            }),
        }
    }

    /// Attaches the session event sink (called by the factory).
    pub fn set_sink(&self, sink: EventSink) {
        *self
            .inner
            .sink
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sink);
    }

    /// Feeds one data-channel message on `voice_agent.events` into the event
    /// stream (the `_on_data_received` path).
    pub async fn handle_data(&self, data: &[u8]) {
        let Some(sink) = self.inner.sink() else {
            return;
        };
        let (name, event) = decode_event_payload(data);
        sink(name, event).await;
    }

    /// Feeds one agent audio frame into the mixer and emits the mixed 20 ms
    /// block (the `_read_track_into` + `_pump_mixer` path).
    pub async fn handle_agent_audio(&self, frame: &[i16]) {
        {
            let mut buffers = self
                .inner
                .mixer_buffers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if buffers.is_empty() {
                buffers.push(PcmBuffer::new());
            }
            buffers[0].push(frame);
        }
        let block = mixer_block_samples();
        let mixed = {
            let mut buffers = self
                .inner
                .mixer_buffers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            mix_block(&mut buffers, block)
        };
        if let Some(sink) = self.inner.sink() {
            sink(VoiceEventName::Audio, VoiceEvent::Audio(mixed)).await;
        }
    }

    /// Marks the agent participant present (the `participant_connected` path).
    pub fn set_agent_present(&self) {
        self.inner.agent_present.notify_waiters();
    }
}

impl VoiceTransport for LiveKitTransport {
    fn start(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            let sink = self
                .inner
                .sink()
                .ok_or_else(|| VoiceAgentError::connection("transport has no event sink", None))?;
            self.inner.driver.set_event_sink(sink.clone());
            if let Err(e) = self
                .inner
                .driver
                .connect(
                    &self.inner.session.server_url,
                    &self.inner.session.participant_token,
                )
                .await
            {
                return Err(VoiceAgentError::connection(
                    connect_error_message(&self.inner.session.id, &e.to_string()),
                    None,
                ));
            }
            let inner = self.inner.clone();
            self.inner.driver.register_rpc_method(
                FUNCTION_TOOL_RPC_METHOD,
                Arc::new(move |payload| {
                    let inner = inner.clone();
                    Box::pin(async move {
                        let sink = inner.sink().ok_or_else(|| RpcError {
                            code: crate::transport::FUNCTION_CALL_NO_HANDLER_CODE,
                            message: "transport has no event sink".to_string(),
                        })?;
                        inner.dispatcher.dispatch(&payload, &sink).await
                    })
                }),
            );
            self.inner.driver.publish_input_track().await?;
            Ok(())
        })
    }

    fn wait_for_agent(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            self.inner.driver.wait_for_agent().await?;
            self.inner.agent_present.notified().await;
            Ok(())
        })
    }

    fn send_audio(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        let audio = audio.to_vec();
        Box::pin(async move {
            if self.inner.closed.load(Ordering::SeqCst) {
                return Err(VoiceAgentError::connection(
                    "voice transport is closed",
                    None,
                ));
            }
            self.inner.driver.send_audio_frame(&audio).await
        })
    }

    fn set_input_enabled(&self, enabled: bool) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            *self
                .inner
                .input_enabled
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = enabled;
            self.inner.driver.set_input_enabled(enabled).await
        })
    }

    fn close(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            if self.inner.closed.swap(true, Ordering::SeqCst) {
                return Ok(());
            }
            self.inner.agent_present.notify_waiters();
            self.inner
                .mixer_buffers
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
            self.inner.driver.disconnect().await
        })
    }
}

/// A [`TransportFactory`] building a [`LiveKitTransport`] over `driver`.
#[must_use]
pub fn livekit_transport_factory(driver: Arc<dyn RoomDriver>) -> TransportFactory {
    Arc::new(move |handle, sink, handlers| {
        let transport = LiveKitTransport::new(handle.clone(), driver.clone(), handlers);
        transport.set_sink(sink);
        Arc::new(transport)
    })
}

/// Runs a custom worker authenticated with only a Mistral API key: fetches
/// the registration token, connects the driver and waits for the agent.
/// Port of `run_worker` in `worker.py`.
pub async fn run_worker(
    token_client: &crate::worker::WorkerTokenClient,
    driver: Arc<dyn RoomDriver>,
) -> Result<(), VoiceAgentError> {
    let token = token_client.fetch().await?;
    driver.connect(&token.ws_url, &token.token).await?;
    driver.wait_for_agent().await
}
