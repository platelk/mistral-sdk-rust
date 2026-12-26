//! Voice-agent configuration wire models (`/v1/audio/agents*` `configuration`
//! and `/v1/audio/sessions*` update bodies): the timeout tree upstream types
//! as `AudioTurnConfig` / `AudioInactivityConfig` / `AudioSTTConfig` /
//! `AudioTurnDetectionConfig` and the session update twins
//! `AudioSessionSTTUpdate` / `AudioSessionTurnUpdate` (client-python
//! `client/models/audio*config.py`, `audiosession*update.py` @ `b53a00c8`).
//!
//! Additive typed view over the passthrough JSON fields
//! (`AudioAgentResponse::configuration`, `CreateSessionRequest::stt` / `turn`,
//! `UpdateSessionRequest::stt` / `turn` stay `Value`-typed so no downstream
//! crate breaks). Decoding is lenient: every upstream-optional field is
//! optional here, unmodelled keys are kept in `extra` and re-serialised
//! unchanged. Upstream-required fields (`AudioInactivityConfig::timeout_ms`,
//! `max_reminders`) stay required, like every construct-and-serialize model
//! of this workspace; response-side decode-on-demand accessors
//! (`AudioAgentResponse::stt_config` / `turn_config`) swallow decode errors
//! into `None`, the house lenient pattern.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::Nullable;

/// Decodes one field of a passthrough `configuration` object as `T`;
/// returns `None` when the configuration is absent/null, is not a JSON
/// object, lacks the key, or the field fails to decode (house lenient
/// decode-on-demand, as `AudioAgentSessionSummary::amazon_connect_contact`).
pub(crate) fn decode_configuration_field<T: serde::de::DeserializeOwned>(
    configuration: &Nullable<Value>,
    key: &str,
) -> Option<T> {
    match configuration {
        Nullable::Value(value) => match value.as_object().and_then(|obj| obj.get(key)) {
            Some(field) => serde_json::from_value(field.clone()).ok(),
            None => None,
        },
        Nullable::Absent | Nullable::Null => None,
    }
}

/// `AudioTurnDetectionConfig` — the STT turn-detection thresholds. Every
/// field is `OptionalNullable` upstream, so each is [`Nullable`] here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioTurnDetectionConfig {
    /// Speech-start threshold.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start_threshold: Nullable<f64>,
    /// Eager end-of-turn threshold.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub eager_end_threshold: Nullable<f64>,
    /// End-of-turn threshold.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_threshold: Nullable<f64>,
    /// Minimum silence before end-of-turn, in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub min_silence_ms: Nullable<i64>,
    /// End-of-turn timeout, in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_timeout_ms: Nullable<i64>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioInactivityConfig` — the inactivity reminder tree of
/// [`AudioTurnConfig`]. `timeout_ms` and `max_reminders` are required
/// upstream and stay required here; `messages` is a plain upstream
/// `Optional`, so an absent key and a JSON `null` both decode as `None`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AudioInactivityConfig {
    /// Inactivity timeout, in milliseconds (required upstream).
    pub timeout_ms: i64,
    /// Maximum number of reminders (required upstream).
    pub max_reminders: i64,
    /// The reminder messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub messages: Option<Vec<String>>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioTurnConfig` — the turn pipeline config (`configuration.turn`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioTurnConfig {
    /// Whether the caller can interrupt the agent (plain upstream
    /// `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_interruptions: Option<bool>,
    /// The inactivity reminder tree.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub inactivity: Nullable<AudioInactivityConfig>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioSTTConfig` — the STT pipeline config (`configuration.stt`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSttConfig {
    /// The STT model id (plain upstream `Optional`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The transcription language.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub language: Nullable<String>,
    /// Context-bias phrases.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub context_bias: Nullable<Vec<String>>,
    /// Target streaming delay, in milliseconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub target_streaming_delay_ms: Nullable<i64>,
    /// The turn-detection thresholds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub turn_detection: Nullable<AudioTurnDetectionConfig>,
    /// Every other field of the config.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioSessionSTTUpdate` — the STT half of the `PATCH
/// /v1/audio/sessions/{session_id}` update twins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSessionSttUpdate {
    /// The new turn-detection thresholds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub turn_detection: Nullable<AudioTurnDetectionConfig>,
    /// Every other field of the update.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// `AudioSessionTurnUpdate` — the turn half of the `PATCH
/// /v1/audio/sessions/{session_id}` update twins.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AudioSessionTurnUpdate {
    /// Whether the caller can interrupt the agent.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub allow_interruptions: Nullable<bool>,
    /// Every other field of the update.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
