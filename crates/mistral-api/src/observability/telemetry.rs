//! Opt-in telemetry configuration: the Rust port of the config/resolution
//! layer of client-python `extra/observability/telemetry.py`.
//!
//! This module covers the pure parts of the Python module: telemetry mode
//! resolution (setting values and the `MISTRAL_SDK_TELEMETRY` env var),
//! the OTLP traces endpoint resolution (`MISTRAL_OTLP_TRACES_ENDPOINT`
//! override, else `{server_url}/telemetry/v1/traces`), and bearer-token
//! formatting. The provider/exporter lifecycle (SDK-owned OTLP exporter,
//! hook attachment, shutdown finalizers) has no Rust counterpart here yet:
//! behind the `otel` feature, attaching a provider is
//! [`super::otel::Tracing::new`] / [`super::otel::Tracing::global`].
//!
//! The Rust client has a single base URL, so the Python nuance that the
//! named regional servers (`eu`/`us`) do not serve the telemetry route
//! does not apply: only an explicit `server_url` moves the endpoint.

use std::fmt;

/// Env var selecting the telemetry provider mode
/// (`"dedicated"` | `"global"` | `"false"`).
pub const MISTRAL_SDK_TELEMETRY_ENV: &str = "MISTRAL_SDK_TELEMETRY";
/// Standard-style env var overriding the OTLP traces endpoint.
pub const MISTRAL_OTLP_TRACES_ENDPOINT_ENV: &str = "MISTRAL_OTLP_TRACES_ENDPOINT";
/// Path of the Mistral telemetry route on the API server.
pub const MISTRAL_TELEMETRY_PATH: &str = "/telemetry/v1/traces";
/// The global API server, used when no explicit `server_url` is set
/// (Python `SERVERS[SERVER_GLOBAL]`).
pub const DEFAULT_TELEMETRY_SERVER: &str = "https://api.mistral.ai";
/// `service.name` resource attribute of SDK telemetry spans
/// (Python `OTEL_SERVICE_NAME`).
pub const OTEL_SERVICE_NAME: &str = "mistralai_sdk";

/// Raised when opt-in telemetry cannot be configured
/// (Python `TelemetryConfigurationError`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryConfigurationError(pub String);

impl fmt::Display for TelemetryConfigurationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for TelemetryConfigurationError {}

/// The telemetry provider mode (Python `TelemetryProviderMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TelemetryMode {
    /// SDK-owned provider exporting to the Mistral telemetry endpoint.
    Dedicated,
    /// The process-global OpenTelemetry provider.
    Global,
}

/// A telemetry setting as accepted by Python's `_resolve_telemetry_mode`:
/// either a bool (`True` -> dedicated, `False` -> disabled) or a string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TelemetrySetting {
    /// Python `bool` setting.
    Bool(bool),
    /// Python `str` setting.
    Text(String),
}

impl TelemetrySetting {
    /// A bool setting (`True` -> dedicated, `False` -> disabled).
    #[must_use]
    pub fn from_bool(value: bool) -> Self {
        Self::Bool(value)
    }

    /// A string setting.
    #[must_use]
    pub fn text(value: &str) -> Self {
        Self::Text(value.to_string())
    }
}

/// Accepted setting values, sorted like Python's
/// `", ".join(sorted(_PROVIDER_VALUES | {_DISABLED_VALUE}))`.
const ACCEPTED_SETTINGS: &str = "dedicated, false, global";
/// Accepted provider values, sorted like Python's
/// `", ".join(sorted(_PROVIDER_VALUES))`.
const ACCEPTED_PROVIDERS: &str = "dedicated, global";

/// Resolves a telemetry setting to a provider mode, or `None` when
/// telemetry is disabled (Python `_resolve_telemetry_mode`).
///
/// `Bool(true)` maps to dedicated, `Bool(false)` to disabled; the strings
/// `"dedicated"`, `"global"` and `"false"` (trimmed, case-insensitive) map
/// likewise.
///
/// # Errors
///
/// Returns a [`TelemetryConfigurationError`] for any other string value.
pub fn resolve_telemetry_mode(
    setting: &TelemetrySetting,
) -> Result<Option<TelemetryMode>, TelemetryConfigurationError> {
    match setting {
        TelemetrySetting::Bool(true) => Ok(Some(TelemetryMode::Dedicated)),
        TelemetrySetting::Bool(false) => Ok(None),
        TelemetrySetting::Text(value) => match value.trim().to_lowercase().as_str() {
            "dedicated" => Ok(Some(TelemetryMode::Dedicated)),
            "global" => Ok(Some(TelemetryMode::Global)),
            "false" => Ok(None),
            _ => Err(TelemetryConfigurationError(format!(
                "Invalid telemetry setting '{value}'. Expected one of: {ACCEPTED_SETTINGS}."
            ))),
        },
    }
}

/// Resolves an explicit provider name to a provider mode
/// (Python `_resolve_provider_mode`): `"dedicated"` or `"global"`
/// (trimmed, case-insensitive).
///
/// # Errors
///
/// Returns a [`TelemetryConfigurationError`] for any other value.
pub fn resolve_provider_mode(value: &str) -> Result<TelemetryMode, TelemetryConfigurationError> {
    match value.trim().to_lowercase().as_str() {
        "dedicated" => Ok(TelemetryMode::Dedicated),
        "global" => Ok(TelemetryMode::Global),
        _ => Err(TelemetryConfigurationError(format!(
            "Invalid telemetry provider '{value}'. Expected one of: {ACCEPTED_PROVIDERS}."
        ))),
    }
}

/// Resolves the `MISTRAL_SDK_TELEMETRY` env var to a provider mode
/// (Python `_resolve_mistral_telemetry_env`), reading through `get`.
///
/// Unset or empty disables telemetry (`None`).
///
/// # Errors
///
/// Returns a [`TelemetryConfigurationError`] naming the env var when its
/// value is invalid.
pub fn resolve_telemetry_env_with(
    get: impl Fn(&str) -> Option<String>,
) -> Result<Option<TelemetryMode>, TelemetryConfigurationError> {
    let Some(value) = get(MISTRAL_SDK_TELEMETRY_ENV) else {
        return Ok(None);
    };
    if value.is_empty() {
        return Ok(None);
    }
    resolve_telemetry_mode(&TelemetrySetting::Text(value.clone())).map_err(|_| {
        TelemetryConfigurationError(format!(
            "Invalid {MISTRAL_SDK_TELEMETRY_ENV}='{value}'. Expected one of: {ACCEPTED_SETTINGS}."
        ))
    })
}

/// Resolves the `MISTRAL_SDK_TELEMETRY` process env var
/// (see [`resolve_telemetry_env_with`]).
///
/// # Errors
///
/// Returns a [`TelemetryConfigurationError`] when the env var holds an
/// invalid value.
pub fn resolve_telemetry_env() -> Result<Option<TelemetryMode>, TelemetryConfigurationError> {
    resolve_telemetry_env_with(|key| std::env::var(key).ok())
}

/// Resolves the OTLP traces endpoint for a client base URL
/// (Python `_resolve_mistral_telemetry_endpoint`), reading the override
/// through `get`.
///
/// A non-blank `MISTRAL_OTLP_TRACES_ENDPOINT` (trimmed) wins; otherwise the
/// telemetry path is appended to `server_url` with trailing slashes
/// stripped. An empty `server_url` falls back to
/// [`DEFAULT_TELEMETRY_SERVER`].
#[must_use]
pub fn resolve_telemetry_endpoint_with(
    server_url: &str,
    get: impl Fn(&str) -> Option<String>,
) -> String {
    if let Some(override_value) = get(MISTRAL_OTLP_TRACES_ENDPOINT_ENV) {
        let trimmed = override_value.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    let base = if server_url.is_empty() {
        DEFAULT_TELEMETRY_SERVER
    } else {
        server_url
    };
    format!("{}{MISTRAL_TELEMETRY_PATH}", base.trim_end_matches('/'))
}

/// Resolves the OTLP traces endpoint for a client base URL, reading the
/// `MISTRAL_OTLP_TRACES_ENDPOINT` process env var
/// (see [`resolve_telemetry_endpoint_with`]).
#[must_use]
pub fn resolve_telemetry_endpoint(server_url: &str) -> String {
    resolve_telemetry_endpoint_with(server_url, |key| std::env::var(key).ok())
}

/// Formats an API key as an `Authorization` bearer value
/// (Python `_as_bearer_token`): values already starting with `bearer `
/// (case-insensitive) are kept as-is.
#[must_use]
pub fn as_bearer_token(api_key: &str) -> String {
    if api_key.to_lowercase().starts_with("bearer ") {
        api_key.to_string()
    } else {
        format!("Bearer {api_key}")
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "telemetry config tests pin the Python resolution rules"
)]
mod tests {
    use std::collections::HashMap;

    use super::{
        TelemetryMode, TelemetrySetting, as_bearer_token, resolve_provider_mode,
        resolve_telemetry_endpoint_with, resolve_telemetry_env_with, resolve_telemetry_mode,
    };

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let map: HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        move |key| map.get(key).cloned()
    }

    // -- resolve_telemetry_mode -------------------------------------------------

    #[test]
    fn mode_bool_true_is_dedicated_false_is_disabled() {
        assert_eq!(
            resolve_telemetry_mode(&TelemetrySetting::from_bool(true)).unwrap(),
            Some(TelemetryMode::Dedicated)
        );
        assert_eq!(
            resolve_telemetry_mode(&TelemetrySetting::from_bool(false)).unwrap(),
            None
        );
    }

    #[test]
    fn mode_text_values() {
        for value in ["dedicated", "DEDICATED", "  dedicated  "] {
            assert_eq!(
                resolve_telemetry_mode(&TelemetrySetting::text(value)).unwrap(),
                Some(TelemetryMode::Dedicated)
            );
        }
        for value in ["global", " Global "] {
            assert_eq!(
                resolve_telemetry_mode(&TelemetrySetting::text(value)).unwrap(),
                Some(TelemetryMode::Global)
            );
        }
        for value in ["false", "False", "  FALSE "] {
            assert_eq!(
                resolve_telemetry_mode(&TelemetrySetting::text(value)).unwrap(),
                None
            );
        }
    }

    #[test]
    fn mode_invalid_text_values_raise() {
        for value in ["1", "true", "yes", "on", "0", "no", "off", "maybe"] {
            let err = resolve_telemetry_mode(&TelemetrySetting::text(value)).unwrap_err();
            assert!(
                err.0.contains("dedicated") && err.0.contains("global"),
                "error should list accepted values: {}",
                err.0
            );
            assert_eq!(
                err.0,
                format!(
                    "Invalid telemetry setting '{value}'. Expected one of: dedicated, false, global."
                )
            );
        }
    }

    // -- resolve_provider_mode ---------------------------------------------------

    #[test]
    fn provider_mode_values() {
        assert_eq!(
            resolve_provider_mode("dedicated").unwrap(),
            TelemetryMode::Dedicated
        );
        assert_eq!(
            resolve_provider_mode("  GLOBAL ").unwrap(),
            TelemetryMode::Global
        );
        let err = resolve_provider_mode("maybe").unwrap_err();
        assert_eq!(
            err.0,
            "Invalid telemetry provider 'maybe'. Expected one of: dedicated, global."
        );
    }

    // -- resolve_telemetry_env ---------------------------------------------------

    #[test]
    fn env_unset_or_empty_disables() {
        assert_eq!(resolve_telemetry_env_with(env_of(&[])).unwrap(), None);
        assert_eq!(
            resolve_telemetry_env_with(env_of(&[("MISTRAL_SDK_TELEMETRY", "")])).unwrap(),
            None
        );
    }

    #[test]
    fn env_dedicated_and_false() {
        assert_eq!(
            resolve_telemetry_env_with(env_of(&[("MISTRAL_SDK_TELEMETRY", "dedicated")])).unwrap(),
            Some(TelemetryMode::Dedicated)
        );
        assert_eq!(
            resolve_telemetry_env_with(env_of(&[("MISTRAL_SDK_TELEMETRY", "false")])).unwrap(),
            None
        );
    }

    #[test]
    fn env_invalid_value_names_the_env_var() {
        let err =
            resolve_telemetry_env_with(env_of(&[("MISTRAL_SDK_TELEMETRY", "1")])).unwrap_err();
        assert_eq!(
            err.0,
            "Invalid MISTRAL_SDK_TELEMETRY='1'. Expected one of: dedicated, false, global."
        );
    }

    #[test]
    fn standard_otel_endpoint_env_does_not_enable_telemetry() {
        for name in [
            "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
            "OTEL_EXPORTER_OTLP_ENDPOINT",
        ] {
            assert_eq!(
                resolve_telemetry_env_with(env_of(&[(name, "http://collector:4318/v1/traces")]))
                    .unwrap(),
                None
            );
        }
    }

    // -- resolve_telemetry_endpoint ----------------------------------------------

    #[test]
    fn endpoint_appends_telemetry_path_to_server_url() {
        let cases = [
            (
                "https://api.mistral.ai",
                "https://api.mistral.ai/telemetry/v1/traces",
            ),
            (
                "https://mistral.example.com",
                "https://mistral.example.com/telemetry/v1/traces",
            ),
            (
                "https://llm.acme-corp.io/",
                "https://llm.acme-corp.io/telemetry/v1/traces",
            ),
            (
                "https://gateway.internal.net/mistral/",
                "https://gateway.internal.net/mistral/telemetry/v1/traces",
            ),
            (
                "http://localhost:8080",
                "http://localhost:8080/telemetry/v1/traces",
            ),
        ];
        for (server_url, expected) in cases {
            assert_eq!(
                resolve_telemetry_endpoint_with(server_url, env_of(&[])),
                expected
            );
        }
    }

    #[test]
    fn endpoint_empty_server_url_uses_global_server() {
        assert_eq!(
            resolve_telemetry_endpoint_with("", env_of(&[])),
            "https://api.mistral.ai/telemetry/v1/traces"
        );
    }

    #[test]
    fn endpoint_blank_override_falls_back_to_server_url() {
        for override_value in ["", "  "] {
            assert_eq!(
                resolve_telemetry_endpoint_with(
                    "https://inference.foobar.ai",
                    env_of(&[("MISTRAL_OTLP_TRACES_ENDPOINT", override_value)])
                ),
                "https://inference.foobar.ai/telemetry/v1/traces"
            );
        }
    }

    #[test]
    fn endpoint_override_takes_precedence_trimmed() {
        assert_eq!(
            resolve_telemetry_endpoint_with(
                "https://proxy.widgets.org",
                env_of(&[(
                    "MISTRAL_OTLP_TRACES_ENDPOINT",
                    "  https://collector.example.com/v1/traces  "
                )])
            ),
            "https://collector.example.com/v1/traces"
        );
    }

    // -- as_bearer_token ----------------------------------------------------------

    #[test]
    fn bearer_token_formatting() {
        assert_eq!(as_bearer_token("test-key"), "Bearer test-key");
        assert_eq!(as_bearer_token("Bearer abc"), "Bearer abc");
        assert_eq!(as_bearer_token("bearer abc"), "bearer abc");
    }
}
