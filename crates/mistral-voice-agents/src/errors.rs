//! The `VoiceAgentError` hierarchy — a port of `extra/voice_agents/errors.py`.

use crate::events::ErrorEvent;

/// Why a voice-agent operation failed.
///
/// Mirrors the Python hierarchy `VoiceAgentError` ->
/// `VoiceAgentConnectionError` / `VoiceAgentDependencyError` /
/// `VoiceAgentConfigurationError`, plus a `Rest` variant for failures of the
/// underlying `mistral-api` REST call (Python raises the SDK error directly).
#[non_exhaustive]
#[derive(thiserror::Error, Debug, Clone, PartialEq)]
pub enum VoiceAgentError {
    /// A voice session cannot connect or stream audio
    /// (`VoiceAgentConnectionError`); carries the fatal backend error event
    /// when one was emitted.
    #[error("{message}")]
    Connection {
        /// What failed; never contains the API key or a token.
        message: String,
        /// The fatal `error` event that caused the failure, if any.
        error_event: Option<Box<ErrorEvent>>,
    },
    /// An optional voice dependency is not installed
    /// (`VoiceAgentDependencyError`).
    #[error("{0}")]
    Dependency(String),
    /// Invalid tool overrides or incomplete saved-agent configuration
    /// (`VoiceAgentConfigurationError`).
    #[error("{0}")]
    Configuration(String),
    /// The underlying REST call failed.
    #[error("rest error: {0}")]
    Rest(String),
}

impl VoiceAgentError {
    /// A connection failure with an optional fatal error event.
    #[must_use]
    pub fn connection(message: impl Into<String>, error_event: Option<ErrorEvent>) -> Self {
        Self::Connection {
            message: message.into(),
            error_event: error_event.map(Box::new),
        }
    }

    /// A missing optional dependency.
    #[must_use]
    pub fn dependency(message: impl Into<String>) -> Self {
        Self::Dependency(message.into())
    }

    /// An invalid configuration.
    #[must_use]
    pub fn configuration(message: impl Into<String>) -> Self {
        Self::Configuration(message.into())
    }

    /// Wraps a `mistral-api` error.
    #[must_use]
    pub fn rest(error: &mistral_api::Error) -> Self {
        Self::Rest(error.to_string())
    }

    /// The fatal error event carried by a connection failure, if any.
    #[must_use]
    pub fn error_event(&self) -> Option<&ErrorEvent> {
        match self {
            Self::Connection { error_event, .. } => error_event.as_deref(),
            _ => None,
        }
    }
}

impl From<mistral_api::Error> for VoiceAgentError {
    fn from(error: mistral_api::Error) -> Self {
        Self::rest(&error)
    }
}
