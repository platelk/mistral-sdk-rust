//! The `GET /v1/workflows/workers/whoami` call of the Mistral Workflows
//! worker handshake: parse its response, and fetch it through the shared
//! [`mistral_api::Client`] (Bearer API key, the client's retries).

use serde::Deserialize;

/// The fields of the whoami response a worker needs.
///
/// Unknown fields are ignored by serde's default behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkerInfo {
    /// `host:port` of the workflow scheduler this worker should connect to.
    pub scheduler_url: String,
    /// The scheduler namespace to bind the client to.
    pub namespace: String,
    /// Whether the scheduler connection uses TLS.
    pub tls: bool,
}

/// Why a whoami call failed.
#[derive(Debug, thiserror::Error)]
pub enum WhoamiError {
    /// The server answered, but not with a 2xx: the status code and the raw
    /// response body.
    #[error("whoami HTTP status {status}: {body}")]
    Status {
        /// The HTTP status code.
        status: u16,
        /// The response body.
        body: String,
    },
    /// The request never completed: DNS, TCP, TLS or another client-side
    /// transport error.
    #[error("whoami transport error: {0}")]
    Transport(String),
    /// The 2xx body was not the expected JSON.
    #[error("whoami parse error: {0}")]
    Parse(String),
}

/// Parse a whoami response body. Missing or wrongly typed required fields
/// are [`WhoamiError::Parse`]; unknown fields are ignored.
///
/// # Errors
///
/// Returns [`WhoamiError::Parse`] when the body is not a JSON object with
/// `scheduler_url: string`, `namespace: string` and `tls: bool`.
pub fn parse_worker_info(body: &[u8]) -> Result<WorkerInfo, WhoamiError> {
    serde_json::from_slice(body).map_err(|e| WhoamiError::Parse(e.to_string()))
}

/// Fetch the worker info: `GET /v1/workflows/workers/whoami` through the
/// given client, with default per-call options (bearer auth and retries
/// come from the client).
///
/// # Errors
///
/// - [`WhoamiError::Status`] on a non-2xx answer (status + body; a 422
///   validation answer keeps status 422),
/// - [`WhoamiError::Transport`] when the request itself fails,
/// - [`WhoamiError::Parse`] when a 2xx body is not valid whoami JSON.
pub async fn fetch_worker_info(client: &mistral_api::Client) -> Result<WorkerInfo, WhoamiError> {
    let response = client
        .send(
            mistral_api::RawRequest::get("/v1/workflows/workers/whoami"),
            &mistral_api::RequestOptions::default(),
        )
        .await
        .map_err(|err| match err {
            mistral_api::Error::Api { status, body } => WhoamiError::Status { status, body },
            mistral_api::Error::Validation { body, .. } => {
                WhoamiError::Status { status: 422, body }
            }
            other => WhoamiError::Transport(other.to_string()),
        })?;
    parse_worker_info(&response.body)
}
