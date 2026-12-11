//! The pluggable audio port — a port of `extra/voice_agents/audio.py`'s
//! `AudioInterface` ABC. The default build has zero native audio deps; the
//! `audio-device` feature adds a cpal-backed
//! [`DefaultAudioInterface`](crate::DefaultAudioInterface).

use std::future::Future;
use std::pin::Pin;

use crate::errors::VoiceAgentError;

/// A boxed future, the repo's async-port convention.
pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Channels of the voice PCM stream.
pub const CHANNELS: usize = 1;
/// Sample rate of the voice PCM stream, Hz.
pub const SAMPLE_RATE: u32 = 48_000;
/// Duration of one audio frame, milliseconds.
pub const FRAME_DURATION_MS: u32 = 20;
/// Bytes per PCM sample (i16 LE).
pub const BYTES_PER_SAMPLE: usize = 2;

/// The local audio port of a voice session: microphone input and speaker
/// output. Implementations use interior mutability so the session can pump
/// input and play output concurrently.
pub trait AudioInterface: Send + Sync {
    /// Checks local preconditions for `start` before the session is created.
    fn preflight(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async { Ok(()) })
    }

    /// Opens local devices, sockets, or other audio resources.
    fn start(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Pulls the next chunk of user audio to send to the voice agent;
    /// `Ok(None)` ends the input stream.
    fn next_input(&self) -> BoxFuture<'_, Result<Option<Vec<u8>>, VoiceAgentError>>;

    /// Plays (or forwards) one chunk of agent audio.
    fn output_audio(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>>;

    /// Closes local devices, sockets, or other audio resources.
    fn stop(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>>;
}
