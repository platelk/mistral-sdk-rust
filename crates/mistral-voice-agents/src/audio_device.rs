//! `DefaultAudioInterface` — a cpal-backed [`AudioInterface`], feature-gated
//! behind `audio-device`. Port of `extra/voice_agents/audio.py`'s
//! `DefaultAudioInterface` (PyAudio there, cpal here): 48 kHz mono i16 PCM,
//! 20 ms frames, a bounded output buffer.
//!
//! Off by default in headless CI: cpal needs ALSA/CoreAudio system libs.
//! Verify with `cargo check -p mistral-voice-agents --features audio-device`
//! on a host with the system headers.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

use crate::audio::{
    AudioInterface, BYTES_PER_SAMPLE, BoxFuture, CHANNELS, FRAME_DURATION_MS, SAMPLE_RATE,
};
use crate::errors::VoiceAgentError;

/// The default output buffer size, milliseconds.
pub const DEFAULT_OUTPUT_BUFFER_MS: u32 = 300;

struct Inner {
    running: bool,
    input: VecDeque<Vec<u8>>,
    output: VecDeque<u8>,
    streams: Vec<cpal::Stream>,
}

/// The cpal-backed microphone and speaker interface.
pub struct DefaultAudioInterface {
    frames_per_buffer: usize,
    output_max_bytes: usize,
    inner: Arc<Mutex<Inner>>,
}

impl DefaultAudioInterface {
    /// Builds the interface; `frames_per_buffer` defaults to one 20 ms frame.
    #[must_use]
    pub fn new(frames_per_buffer: Option<usize>) -> Self {
        let frames =
            frames_per_buffer.unwrap_or(SAMPLE_RATE as usize * FRAME_DURATION_MS as usize / 1000);
        let frame_width = CHANNELS * BYTES_PER_SAMPLE;
        let raw = SAMPLE_RATE as usize * frame_width * DEFAULT_OUTPUT_BUFFER_MS as usize / 1000;
        let output_max_bytes = raw.max(frame_width).div_ceil(frame_width) * frame_width;
        Self {
            frames_per_buffer: frames,
            output_max_bytes,
            inner: Arc::new(Mutex::new(Inner {
                running: false,
                input: VecDeque::new(),
                output: VecDeque::new(),
                streams: Vec::new(),
            })),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Default for DefaultAudioInterface {
    fn default() -> Self {
        Self::new(None)
    }
}

impl AudioInterface for DefaultAudioInterface {
    fn preflight(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            let host = cpal::default_host();
            if host.default_input_device().is_none() && host.default_output_device().is_none() {
                return Err(VoiceAgentError::dependency(
                    "no default audio device is available — connect one and retry",
                ));
            }
            Ok(())
        })
    }

    fn start(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            {
                let mut s = self.lock();
                if s.running {
                    return Err(VoiceAgentError::connection(
                        "Default audio interface is already running",
                        None,
                    ));
                }
                s.running = true;
            }
            let host = cpal::default_host();
            let mut streams: Vec<cpal::Stream> = Vec::new();
            if let Some(device) = host.default_input_device() {
                let config = device.default_input_config().map_err(|e| {
                    VoiceAgentError::connection(format!("no default input config: {e}"), None)
                })?;
                let inner = self.inner.clone();
                let stream = device
                    .build_input_stream(
                        config.config(),
                        move |data: &[i16], _| {
                            let bytes: Vec<u8> =
                                data.iter().flat_map(|s| s.to_le_bytes()).collect();
                            inner
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner)
                                .input
                                .push_back(bytes);
                        },
                        |err| {
                            let _ = err;
                        },
                        None,
                    )
                    .map_err(|e| {
                        VoiceAgentError::connection(
                            format!("failed to open the microphone: {e}"),
                            None,
                        )
                    })?;
                stream.play().map_err(|e| {
                    VoiceAgentError::connection(format!("failed to start audio input: {e}"), None)
                })?;
                streams.push(stream);
            }
            if let Some(device) = host.default_output_device() {
                let config = device.default_output_config().map_err(|e| {
                    VoiceAgentError::connection(format!("no default output config: {e}"), None)
                })?;
                let inner = self.inner.clone();
                let stream = device
                    .build_output_stream(
                        config.config(),
                        move |data: &mut [i16], _| {
                            let mut s = inner
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner);
                            for sample in data.iter_mut() {
                                let lo = s.output.pop_front().unwrap_or(0);
                                let hi = s.output.pop_front().unwrap_or(0);
                                *sample = i16::from_le_bytes([lo, hi]);
                            }
                        },
                        |err| {
                            let _ = err;
                        },
                        None,
                    )
                    .map_err(|e| {
                        VoiceAgentError::connection(
                            format!("failed to open the speaker: {e}"),
                            None,
                        )
                    })?;
                stream.play().map_err(|e| {
                    VoiceAgentError::connection(format!("failed to start audio output: {e}"), None)
                })?;
                streams.push(stream);
            }
            self.lock().streams = streams;
            Ok(())
        })
    }

    fn next_input(&self) -> BoxFuture<'_, Result<Option<Vec<u8>>, VoiceAgentError>> {
        Box::pin(async move {
            let mut s = self.lock();
            if !s.running {
                return Ok(None);
            }
            Ok(s.input.pop_front())
        })
    }

    fn output_audio(&self, audio: &[u8]) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        let audio = audio.to_vec();
        Box::pin(async move {
            let mut s = self.lock();
            if !s.running {
                return Ok(());
            }
            let frame_width = CHANNELS * BYTES_PER_SAMPLE;
            s.output.extend(audio.iter().copied());
            let overflow = s.output.len().saturating_sub(self.output_max_bytes);
            if overflow > 0 {
                let aligned = overflow.div_ceil(frame_width) * frame_width;
                let len = s.output.len();
                s.output.drain(..aligned.min(len));
            }
            Ok(())
        })
    }

    fn stop(&self) -> BoxFuture<'_, Result<(), VoiceAgentError>> {
        Box::pin(async move {
            let mut s = self.lock();
            s.running = false;
            s.input.clear();
            s.output.clear();
            s.streams.clear();
            Ok(())
        })
    }
}
