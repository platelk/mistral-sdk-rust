//! The `json/wf_v1` payload codec of Mistral Workflows.
//!
//! The encoding metadata value and the plain-JSON `data`, no wrapper: the
//! scheduler's `execute` sends the plain JSON input.
//!
//! `decode` turns an incoming [`Payload`] into a [`serde_json::Value`],
//! `encode` turns a [`serde_json::Value`] back into a [`Payload`].

use serde_json::Value;

pub use temporalio_common::protos::temporal::api::common::v1::Payload;

/// The `encoding` metadata value of a `json/wf_v1` payload.
pub const WF_V1_ENCODING: &str = "json/wf_v1";
/// The `json/plain` encoding: also plain JSON in `data`.
const JSON_PLAIN_ENCODING: &str = "json/plain";

/// Why a payload could not be decoded.
#[derive(Debug, thiserror::Error)]
pub enum WfV1Error {
    /// The `encoding` metadata is neither `json/wf_v1` nor `json/plain`
    /// (or absent); the string is the lossy-UTF-8 encoding value, `""`
    /// when the metadata entry is absent.
    #[error("unsupported payload encoding '{0}'")]
    Encoding(String),
    /// The `encoding` was accepted but `data` is not JSON.
    #[error("payload is not JSON: {0}")]
    Json(String),
}

/// Decode a payload: the `encoding` metadata must be `json/wf_v1` or
/// `json/plain`, and `data` must be a JSON document.
///
/// # Errors
///
/// - [`WfV1Error::Encoding`] for any other (or absent) encoding,
/// - [`WfV1Error::Json`] when `data` does not parse as JSON.
pub fn decode(payload: &Payload) -> Result<Value, WfV1Error> {
    let encoding = payload
        .metadata
        .get("encoding")
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default();
    match encoding.as_str() {
        WF_V1_ENCODING | JSON_PLAIN_ENCODING => {
            serde_json::from_slice(&payload.data).map_err(|e| WfV1Error::Json(e.to_string()))
        }
        _ => Err(WfV1Error::Encoding(encoding)),
    }
}

/// Encode a value as a `json/wf_v1` payload: `data` is the plain JSON
/// bytes, no wrapper.
#[must_use]
pub fn encode(value: &Value) -> Payload {
    let data = serde_json::to_vec(value).unwrap_or_else(|_| b"null".to_vec());
    let mut payload = Payload::default();
    payload
        .metadata
        .insert("encoding".to_owned(), WF_V1_ENCODING.as_bytes().to_vec());
    payload.data = data;
    payload
}
