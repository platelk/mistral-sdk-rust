//! The custom-worker registration-token client — a port of
//! `extra/voice_agents/worker.py`'s `WorkerTokenClient`: fetches worker
//! registration tokens from the control plane
//! (`POST /v1/audio/workers/registration-token`) authenticated with only the
//! Mistral API key, plus the https-unless-loopback URL guard both the
//! `base_url` (carries the API key) and the server-returned `ws_url`
//! (carries the minted `agent=True` token) go through.

use std::net::IpAddr;
use std::str::FromStr;
use std::time::Duration;

use mistral_api::{ApiKey, Client, RawRequest, RequestOptions};
use serde_json::{Map, Value};

use crate::errors::VoiceAgentError;

/// The endpoint path of the worker registration-token API.
pub const REGISTRATION_TOKEN_PATH: &str = "/v1/audio/workers/registration-token";

/// True for `localhost` or any loopback IP (127.0.0.0/8, ::1).
#[must_use]
pub fn is_loopback_host(host: &str) -> bool {
    if host.is_empty() {
        return false;
    }
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    IpAddr::from_str(host)
        .map(|ip| ip.is_loopback())
        .unwrap_or(false)
}

/// Splits `scheme://host[:port]/...` into (scheme, host).
fn split_url(url: &str) -> Option<(String, String)> {
    let (scheme, rest) = url.split_once("://")?;
    if scheme.is_empty() {
        return None;
    }
    let host = rest.split(['/', '?', '#']).next()?.to_string();
    let host = host.split('@').next_back()?.split(':').next()?.to_string();
    if host.is_empty() {
        return None;
    }
    Some((scheme.to_ascii_lowercase(), host))
}

/// Returns `url` if it is safe to carry a credential, else raises.
///
/// `base_url` carries the Mistral API key and the server-returned `ws_url`
/// carries the minted registration token, so both must be encrypted: a config
/// typo must not send either over cleartext or to an unintended
/// scheme/host. The `insecure` scheme (`http`/`ws`) is tolerated only for a
/// loopback host, for local dev against a gateway on localhost.
pub fn require_secure_url(
    url: &str,
    secure: &str,
    insecure: &str,
    what: &str,
) -> Result<String, VoiceAgentError> {
    let Some((scheme, host)) = split_url(url) else {
        return Err(VoiceAgentError::configuration(format!(
            "{what} must be an absolute {secure}:// URL, got: {url:?}"
        )));
    };
    if scheme == secure {
        return Ok(url.to_string());
    }
    if scheme == insecure && is_loopback_host(&host) {
        return Ok(url.to_string());
    }
    Err(VoiceAgentError::configuration(format!(
        "refusing insecure {what} (use {secure}://): {url} — {insecure}:// is only allowed for localhost."
    )))
}

/// A worker registration token plus the stable `ws_url` / `agent_name`
/// (`WorkerToken` in `worker.py`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkerToken {
    /// The LiveKit server URL (`wss://…`).
    pub ws_url: String,
    /// The agent (worker) name the session joins.
    pub agent_name: String,
    /// The minted `agent=True` registration token.
    pub token: String,
    /// The token expiry (ISO 8601), when the backend sent it.
    pub expires_at: Option<String>,
}

/// Fetches worker registration tokens from the control plane.
///
/// Auth is the Mistral API key only — the LiveKit secret never reaches the
/// client. `ws_url` and `agent_name` are stable for a client, so callers
/// typically fetch once for setup and then call [`WorkerTokenClient::fetch_token`]
/// per connect.
pub struct WorkerTokenClient {
    client: Client,
    worker_name: Option<String>,
}

impl WorkerTokenClient {
    /// Builds the client; `base_url` must be `https` (`http` only for
    /// localhost) since it carries the API key.
    pub fn new(
        api_key: &str,
        base_url: &str,
        worker_name: Option<String>,
        timeout: Duration,
    ) -> Result<Self, VoiceAgentError> {
        if api_key.is_empty() {
            return Err(VoiceAgentError::configuration(
                "api_key is required (set MISTRAL_API_KEY)",
            ));
        }
        if base_url.is_empty() {
            return Err(VoiceAgentError::configuration(
                "base_url is required (the audio control-plane URL)",
            ));
        }
        let base = require_secure_url(base_url.trim_end_matches('/'), "https", "http", "base_url")?;
        let client = Client::builder(ApiKey::new(api_key.to_string()))
            .base_url(base)
            .timeout(timeout)
            .build()
            .map_err(|e| VoiceAgentError::rest(&e))?;
        Ok(Self {
            client,
            worker_name,
        })
    }

    /// Fetches a fresh registration token plus `ws_url` / `agent_name`.
    pub async fn fetch(&self) -> Result<WorkerToken, VoiceAgentError> {
        let mut body = Map::new();
        if let Some(name) = &self.worker_name {
            body.insert("worker_name".to_string(), Value::String(name.clone()));
        }
        let response = self
            .client
            .send_raw(
                RawRequest::post_json(REGISTRATION_TOKEN_PATH, Value::Object(body)),
                &RequestOptions::default(),
            )
            .await
            .map_err(|e| VoiceAgentError::rest(&e))?;
        if !(200..300).contains(&response.status) {
            return Err(VoiceAgentError::connection(
                format!(
                    "registration-token endpoint answered HTTP {}",
                    response.status
                ),
                None,
            ));
        }
        let data: Value = serde_json::from_slice(&response.body).map_err(|e| {
            VoiceAgentError::connection(format!("undecodable registration-token body: {e}"), None)
        })?;
        let get_str = |key: &str| -> Result<String, VoiceAgentError> {
            data.get(key)
                .and_then(Value::as_str)
                .map(str::to_string)
                .ok_or_else(|| {
                    VoiceAgentError::connection(
                        format!("registration-token response is missing {key}"),
                        None,
                    )
                })
        };
        let ws_url = require_secure_url(&get_str("ws_url")?, "wss", "ws", "ws_url")?;
        let expires_at = data
            .get("expires_at")
            .and_then(Value::as_str)
            .map(str::to_string);
        Ok(WorkerToken {
            ws_url,
            agent_name: get_str("agent_name")?,
            token: get_str("token")?,
            expires_at,
        })
    }

    /// Fetches just the registration token (used as the per-connect
    /// provider).
    pub async fn fetch_token(&self) -> Result<String, VoiceAgentError> {
        Ok(self.fetch().await?.token)
    }
}
