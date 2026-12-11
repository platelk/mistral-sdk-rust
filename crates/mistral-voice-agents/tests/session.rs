//! Fake-transport integration tests for the `VoiceAgentSession` lifecycle:
//! connect -> events -> tool dispatch -> wait/close idempotency -> remote
//! session deletion. Deterministic: no sleeps, no real network.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use mistral_voice_agents::session::{SessionHandle, TransportFactory, VoiceAgentSession};
use mistral_voice_agents::tools::{BoxFuture, FunctionHandler};
use mistral_voice_agents::transport::{FunctionCallDispatcher, VoiceTransport};
use mistral_voice_agents::{
    DisconnectReason, ErrorSource, VoiceAgentError, VoiceEvent, VoiceEventName,
    parse_voice_agent_event,
};
use serde_json::{Value, json};
use tokio::sync::mpsc;

// ── fakes ────────────────────────────────────────────────────────────────

struct FakeTransport {
    started: AtomicUsize,
    closed: AtomicUsize,
    sent: Mutex<Vec<Vec<u8>>>,
    input_enabled: Mutex<bool>,
    sink: Mutex<Option<mistral_voice_agents::EventSink>>,
    fail_start: bool,
}

impl FakeTransport {
    fn new(fail_start: bool) -> Self {
        Self {
            started: AtomicUsize::new(0),
            closed: AtomicUsize::new(0),
            sent: Mutex::new(Vec::new()),
            input_enabled: Mutex::new(true),
            sink: Mutex::new(None),
            fail_start,
        }
    }

    async fn emit(&self, name: VoiceEventName, event: VoiceEvent) {
        let sink = self
            .sink
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone();
        if let Some(sink) = sink {
            sink(name, event).await;
        }
    }
}

impl VoiceTransport for FakeTransport {
    fn start(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            self.started.fetch_add(1, Ordering::SeqCst);
            if self.fail_start {
                return Err(VoiceAgentError::connection("boom", None));
            }
            Ok(())
        })
    }

    fn send_audio(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        let audio = audio.to_vec();
        Box::pin(async move {
            self.sent
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(audio);
            Ok(())
        })
    }

    fn set_input_enabled(&self, enabled: bool) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            *self
                .input_enabled
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = enabled;
            Ok(())
        })
    }

    fn close(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            self.closed.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

struct FakeAudio {
    started: AtomicUsize,
    stopped: AtomicUsize,
    input: Mutex<VecDeque<Vec<u8>>>,
    played: Mutex<Vec<Vec<u8>>>,
}

impl FakeAudio {
    fn new(chunks: Vec<Vec<u8>>) -> Self {
        Self {
            started: AtomicUsize::new(0),
            stopped: AtomicUsize::new(0),
            input: Mutex::new(chunks.into()),
            played: Mutex::new(Vec::new()),
        }
    }
}

impl mistral_voice_agents::AudioInterface for FakeAudio {
    fn start(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            self.started.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }

    fn next_input(&self) -> BoxFuture<'_, Result<Option<Vec<u8>>, VoiceAgentError>> {
        Box::pin(async move {
            Ok(self
                .input
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .pop_front())
        })
    }

    fn output_audio(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        let audio = audio.to_vec();
        Box::pin(async move {
            self.played
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push(audio);
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            self.stopped.fetch_add(1, Ordering::SeqCst);
            Ok(())
        })
    }
}

// ── helpers ──────────────────────────────────────────────────────────────

fn handle() -> SessionHandle {
    SessionHandle {
        id: "sess-1".to_string(),
        participant_token: "tok".to_string(),
        server_url: "wss://livekit.example".to_string(),
        created_at: None,
        expires_at: None,
        function_tools: Vec::new(),
    }
}

fn make_session(
    transport: &Arc<FakeTransport>,
    audio: Option<Arc<FakeAudio>>,
    deletes: &Arc<AtomicUsize>,
) -> VoiceAgentSession {
    let audio: Option<Arc<dyn mistral_voice_agents::AudioInterface>> =
        audio.map(|a| a as Arc<dyn mistral_voice_agents::AudioInterface>);
    let factory: TransportFactory = {
        let transport = transport.clone();
        Arc::new(move |_handle, sink, _handlers| {
            *transport
                .sink
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sink);
            transport.clone()
        })
    };
    let delete: mistral_voice_agents::session::DeleteRemoteSession = {
        let deletes = deletes.clone();
        Arc::new(
            move |_id: String| -> BoxFuture<'static, Result<(), mistral_api::Error>> {
                let deletes = deletes.clone();
                Box::pin(async move {
                    deletes.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                })
            },
        )
    };
    VoiceAgentSession::new(handle(), delete, audio, Vec::new(), factory)
}

type EventLog = Arc<Mutex<Vec<(VoiceEventName, VoiceEvent)>>>;

fn event_sink_collector() -> (mistral_voice_agents::EventSink, EventLog) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink_log = log.clone();
    let sink: mistral_voice_agents::EventSink = Arc::new(move |name, event| {
        let log = sink_log.clone();
        Box::pin(async move {
            log.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((name, event));
        })
    });
    (sink, log)
}

// ── tests ────────────────────────────────────────────────────────────────

#[tokio::test]
async fn connect_emits_connected_and_close_is_idempotent_and_deletes_remote() {
    let transport = Arc::new(FakeTransport::new(false));
    let deletes = Arc::new(AtomicUsize::new(0));
    let session = make_session(&transport, None, &deletes);

    let (_sink, log) = event_sink_collector();
    let handler_log = log.clone();
    let _guard = session.on(VoiceEventName::Connected, {
        Arc::new(move |event: VoiceEvent| {
            let log = handler_log.clone();
            Box::pin(async move {
                log.lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .push((event.name(), event));
            }) as BoxFuture<'static, ()>
        }) as mistral_voice_agents::EventHandler
    });

    session
        .connect()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(transport.started.load(Ordering::SeqCst), 1);
    // connected event reached the handler
    tokio::task::yield_now().await;
    assert!(
        log.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|(n, _)| *n == VoiceEventName::Connected)
    );

    // connect once: second call is a no-op
    session
        .connect()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(transport.started.load(Ordering::SeqCst), 1);

    session.close(None).await;
    session.close(Some(DisconnectReason::UserInterrupt)).await;
    assert_eq!(
        transport.closed.load(Ordering::SeqCst),
        1,
        "transport closed once"
    );
    assert_eq!(
        deletes.load(Ordering::SeqCst),
        1,
        "remote session deleted once"
    );

    // connecting a closed session fails
    let err = session
        .connect()
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert!(matches!(err, VoiceAgentError::Connection { .. }));
    assert!(err.to_string().contains("closed"));

    // wait returns Ok (no fatal error)
    session
        .wait()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
}

#[tokio::test]
async fn close_before_connect_releases_remote_session_without_disconnected_event() {
    let transport = Arc::new(FakeTransport::new(false));
    let deletes = Arc::new(AtomicUsize::new(0));
    let session = make_session(&transport, None, &deletes);
    session.close(None).await;
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
    assert_eq!(
        transport.closed.load(Ordering::SeqCst),
        0,
        "never-started transport is not closed"
    );
    session
        .wait()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
}

#[tokio::test]
async fn fatal_error_event_closes_session_and_wait_raises() {
    let transport = Arc::new(FakeTransport::new(false));
    let deletes = Arc::new(AtomicUsize::new(0));
    let session = make_session(&transport, None, &deletes);
    session
        .connect()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));

    let err_event = json!({
        "type": "error", "source": "agent", "code": "agent_disconnected",
        "message": "Voice agent disconnected unexpectedly: server_closed", "fatal": true,
        "payload": {"reason": "server_closed"}
    });
    let (name, event) = parse_voice_agent_event(&err_event);
    assert_eq!(name, VoiceEventName::Error);
    transport.emit(name, event).await;

    // the session spawns close(reason=error); wait must observe it
    let result = session.wait().await;
    let Err(err) = result else {
        panic!("fatal error must surface in wait()")
    };
    assert!(err.to_string().contains("disconnected unexpectedly"));
    assert!(err.error_event().is_some());
    assert_eq!(deletes.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn send_audio_and_input_toggle_reach_transport() {
    let transport = Arc::new(FakeTransport::new(false));
    let deletes = Arc::new(AtomicUsize::new(0));
    let session = make_session(&transport, None, &deletes);
    session
        .connect()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));

    session
        .send_audio(&[1, 2, 3, 4])
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(
        transport
            .sent
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
        vec![vec![1, 2, 3, 4]]
    );

    session
        .set_input_enabled(false)
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert!(
        !*transport
            .input_enabled
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    );

    // send_audio before connect fails
    let transport2 = Arc::new(FakeTransport::new(false));
    let session2 = make_session(&transport2, None, &Arc::new(AtomicUsize::new(0)));
    let err = session2
        .send_audio(&[0])
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert!(err.to_string().contains("connect() first"));
}

#[tokio::test]
async fn input_pump_forwards_audio_chunks_and_plays_agent_audio() {
    let transport = Arc::new(FakeTransport::new(false));
    let audio = Arc::new(FakeAudio::new(vec![vec![9, 9], vec![8, 8]]));
    let deletes = Arc::new(AtomicUsize::new(0));
    let session = make_session(&transport, Some(audio.clone()), &deletes);
    session
        .connect()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));

    // agent audio event is played through the audio interface
    transport
        .emit(VoiceEventName::Audio, VoiceEvent::Audio(vec![1, 2, 3]))
        .await;
    tokio::task::yield_now().await;
    assert_eq!(
        audio
            .played
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone(),
        vec![vec![1, 2, 3]]
    );

    // let the pump drain the two input chunks
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    let sent = transport
        .sent
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert!(
        sent.contains(&vec![9, 9]) && sent.contains(&vec![8, 8]),
        "pump forwarded chunks: {sent:?}"
    );

    session.close(None).await;
    assert!(
        audio.stopped.load(Ordering::SeqCst) >= 1,
        "audio stopped on close"
    );
}

#[tokio::test]
async fn transcript_events_accumulate_and_replace_by_id() {
    let transport = Arc::new(FakeTransport::new(false));
    let session = make_session(&transport, None, &Arc::new(AtomicUsize::new(0)));
    session
        .connect()
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));

    let seg = |id: &str, content: &str| {
        parse_voice_agent_event(&json!({
            "type": "transcription.segment", "id": id, "role": "user",
            "content": content, "final": true, "ts": 1.0
        }))
        .1
    };
    transport
        .emit(VoiceEventName::Transcript, seg("a", "hello"))
        .await;
    transport
        .emit(VoiceEventName::Transcript, seg("a", "hello world"))
        .await;
    transport
        .emit(VoiceEventName::Transcript, seg("b", "hi"))
        .await;

    let transcript = session.transcript();
    assert_eq!(transcript.len(), 2);
    assert_eq!(transcript[0].content, "hello world", "same id replaces");
    assert_eq!(transcript[1].id, "b");
    session.close(None).await;
}

#[tokio::test]
async fn function_call_dispatch_codes() {
    let handler = mistral_voice_agents::function_tool(
        "add",
        Some("Add two numbers.".to_string()),
        json!({"type": "object", "properties": {"a": {"type": "number"}, "b": {"type": "number"}}}),
        |args| async move {
            let a = args.get("a").and_then(Value::as_i64).unwrap_or(0);
            let b = args.get("b").and_then(Value::as_i64).unwrap_or(0);
            Ok::<_, String>(json!(a + b))
        },
    );
    let handler: Arc<dyn FunctionHandler> = Arc::new(handler);
    let dispatcher = FunctionCallDispatcher::new(vec![handler.clone()]);
    let (_sink, log) = event_sink_collector();
    let sink_log = log.clone();
    let sink: mistral_voice_agents::EventSink = Arc::new(move |name, event| {
        let log = sink_log.clone();
        Box::pin(async move {
            log.lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .push((name, event));
        })
    });

    // ok
    let out = dispatcher
        .dispatch(r#"{"name":"add","arguments":{"a":1,"b":2}}"#, &sink)
        .await
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(out, "3");

    // no handler -> 2404 + unhandled_tool event
    let err = dispatcher
        .dispatch(r#"{"name":"nope","arguments":{}}"#, &sink)
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert_eq!(
        err.code,
        mistral_voice_agents::FUNCTION_CALL_NO_HANDLER_CODE
    );
    assert!(
        log.lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .any(|(n, _)| *n == VoiceEventName::UnhandledTool)
    );

    // malformed -> 2400
    let err = dispatcher
        .dispatch("not json", &sink)
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert_eq!(
        err.code,
        mistral_voice_agents::FUNCTION_CALL_INVALID_PAYLOAD_CODE
    );

    // handler failure -> 1
    let failing: Arc<dyn FunctionHandler> = Arc::new(mistral_voice_agents::function_tool(
        "fail",
        None,
        json!({"type": "object"}),
        |_args| async move { Err::<Value, _>("kaput".to_string()) },
    ));
    let dispatcher = FunctionCallDispatcher::new(vec![failing]);
    let err = dispatcher
        .dispatch(r#"{"name":"fail","arguments":{}}"#, &sink)
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert_eq!(
        err.code,
        mistral_voice_agents::FUNCTION_CALL_HANDLER_FAILED_CODE
    );
    assert!(err.message.contains("kaput"));

    // handler wire declaration
    let wire = handler
        .to_wire()
        .map_err(|e| format!("{e:?}"))
        .unwrap_or_else(|e: String| panic!("{e}"));
    assert_eq!(wire["type"], "function");
    assert_eq!(wire["function"]["name"], "add");
    assert_eq!(wire["timeout_ms"], 15000);
}

#[tokio::test]
async fn start_failure_closes_session_and_raises() {
    let transport = Arc::new(FakeTransport::new(true));
    let deletes = Arc::new(AtomicUsize::new(0));
    let session = make_session(&transport, None, &deletes);
    let err = session
        .connect()
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert!(err.to_string().contains("Failed to start voice session"));
    assert!(err.error_event().is_some());
    assert_eq!(
        deletes.load(Ordering::SeqCst),
        1,
        "failed start still releases the remote session"
    );
    // closed now
    let err = session
        .connect()
        .await
        .err()
        .unwrap_or_else(|| panic!("expected Err"));
    assert!(err.to_string().contains("closed"));
}

#[tokio::test]
async fn mpsc_sink_smoke() {
    // EventSink plumbing smoke test through a channel.
    let (tx, mut rx) = mpsc::channel(4);
    let sink: mistral_voice_agents::EventSink = Arc::new(move |name, event| {
        let tx = tx.clone();
        Box::pin(async move {
            let _ = tx.send((name, event)).await;
        })
    });
    sink(
        VoiceEventName::Connected,
        VoiceEvent::Connected(mistral_voice_agents::ConnectedEvent {
            session_id: "s".into(),
        }),
    )
    .await;
    let (name, _) = rx
        .recv()
        .await
        .unwrap_or_else(|| panic!("event channel closed"));
    assert_eq!(name, VoiceEventName::Connected);
}

#[test]
fn error_source_roundtrip() {
    let event = json!({
        "type": "error", "source": "audio_interface", "code": "audio_output_error",
        "message": "x", "fatal": false
    });
    let (name, parsed) = parse_voice_agent_event(&event);
    assert_eq!(name, VoiceEventName::Error);
    let VoiceEvent::Error(e) = parsed else {
        panic!("expected error event")
    };
    assert_eq!(e.source, ErrorSource::AudioInterface);
    assert!(!e.fatal);
}
