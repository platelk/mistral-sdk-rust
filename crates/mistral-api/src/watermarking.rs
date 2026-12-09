//! Watermark detection (`POST /v1/watermarking/detect` with a JSON
//! `{"text": ...}` body or a multipart `file` upload), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: the verdict
//! flags are `"true"`/`"false"`/`null` strings kept as [`Nullable`], and
//! unmodelled keys are kept in `extra` and re-serialised unchanged.

use bytes::Bytes;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{Client, Error, MultipartSpec, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the watermarking API.
const PATH: &str = "/v1/watermarking/detect";

/// The wire names of the typed fields of [`DetectionRequest`].
const DETECT_TYPED_KEYS: [&str; 1] = ["text"];

/// The `content-type` of the uploaded file part.
const FILE_MIME: &str = "application/octet-stream";

impl Client {
    /// Returns the watermarking accessor.
    #[must_use]
    pub fn watermarking(&self) -> Watermarking<'_> {
        Watermarking { client: self }
    }
}

/// The typed accessor of `/v1/watermarking/detect`.
#[derive(Clone, Copy, Debug)]
pub struct Watermarking<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The body of the JSON form of `POST /v1/watermarking/detect`
/// (`DetectionTextRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DetectionRequest {
    /// The text to inspect.
    pub text: String,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v1/watermarking/detect` (`DetectionResponse`);
/// each verdict flag is `"true"` / `"false"` / `null` (not tested).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DetectionResponse {
    /// Whether the content carries a Mistral watermark.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub watermarked: Nullable<String>,
    /// Why the watermark verdict is what it is.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub watermarked_reason: Nullable<String>,
    /// Whether the content metadata is valid.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata_valid: Nullable<String>,
    /// Why the metadata verdict is what it is.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata_reason: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Watermarking<'_> {
    /// Detects a watermark in a text (`POST /v1/watermarking/detect` with
    /// a JSON body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the detection response shape mapped to
    /// [`Error::Decode`].
    pub async fn detect(
        &self,
        req: &DetectionRequest,
        opts: &RequestOptions,
    ) -> Result<DetectionResponse, Error> {
        if req
            .extra
            .keys()
            .any(|key| DETECT_TYPED_KEYS.contains(&key.as_str()))
        {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Detects a watermark in an uploaded file (`POST
    /// /v1/watermarking/detect` with a multipart `file` part).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `file_name` contains `\"`, CR or LF,
    /// before any request; otherwise as in [`Watermarking::detect`].
    pub async fn detect_file(
        &self,
        file_name: &str,
        bytes: Bytes,
        opts: &RequestOptions,
    ) -> Result<DetectionResponse, Error> {
        if file_name.contains(['"', '\r', '\n']) {
            return Err(Error::InvalidConfig { field: "file_name" });
        }
        let spec = MultipartSpec {
            fields: Vec::new(),
            file_field: "file".to_owned(),
            file_name: file_name.to_owned(),
            bytes,
            mime: Some(FILE_MIME.to_owned()),
        };
        let response = self
            .client
            .send(RawRequest::post_multipart(PATH, spec), opts)
            .await?;
        decode(&response.body)
    }
}
