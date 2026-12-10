//! The upload endpoints of the Agents API v2, under
//! `{base_url}/v2/agents/uploads` and
//! `{base_url}/v2/agents/sessions/{id}/uploads`: reserve an upload owned by
//! the caller, store its content with a raw-bytes PUT, read its metadata,
//! and stream it back through a session.
//!
//! [`Uploads`] is the typed accessor returned by
//! [`Agents::uploads`](crate::Agents::uploads). The JSON endpoints go through
//! [`Client::send`](mistral_api::Client::send), the content download through
//! [`Client::stream`](mistral_api::Client::stream), so bearer auth, retries
//! and the [`Error`] mapping come from the transport: the GETs are safe and
//! retried on 5xx/429, `request_upload` and `put_content` are unsafe, so a
//! 5xx or a timeout is [`Error::Ambiguous`]. Upload, session and callback
//! ids are inserted as one percent-encoded path segment; an empty, `.` or
//! `..` value is [`Error::InvalidConfig`] before any request.

mod request;
mod response;

pub use request::RequestUpload;
pub use response::{
    OwnedUploadResponse, OwnedUploadStatus, ReadUploadResponse, RequestUploadResponse,
    ResourceLink, UploadContentResponse, UploadScanStatus,
};

use std::pin::Pin;
use std::task::{Context, Poll};

use bytes::Bytes;
use futures_core::Stream;
use mistral_api::{
    Client, Error, Idempotency, RawRequest, RawStream, RequestOptions, StreamOptions,
};

use crate::sessions::id_segment;

/// The uploads path, joined onto the client's base URL.
const UPLOADS_PATH: &str = "/v2/agents/uploads";
/// The sessions path, joined onto the client's base URL.
const SESSIONS_PATH: &str = "/v2/agents/sessions";

/// Validates `value` like a session id and returns its percent-encoded path
/// segment, reporting `field` as the offending config field.
fn segment(value: &str, field: &'static str) -> Result<String, Error> {
    id_segment(value).map_err(|_| Error::InvalidConfig { field })
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The uploads accessor, owning a clone of the [`Client`].
#[derive(Clone, Debug)]
pub struct Uploads {
    client: Client,
}

impl Uploads {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }

    /// Reserves an upload owned by the caller (`POST /v2/agents/uploads`,
    /// 201). Unsafe: a 5xx or a timeout is [`Error::Ambiguous`], one request,
    /// never retried; the body's `idempotency_key` dedups a resubmit.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send), with a
    /// 2xx body that is not JSON, or not an object of the response shape,
    /// as [`Error::Decode`].
    pub async fn request_upload(
        &self,
        req: &RequestUpload,
    ) -> Result<RequestUploadResponse, Error> {
        let request =
            RawRequest::post_json(UPLOADS_PATH, req.body()).idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Reads the caller's own upload (`GET /v2/agents/uploads/{upload_id}`):
    /// its metadata and whether a message may link it. Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` upload id
    /// (`field: "upload_id"`), before any request; otherwise any [`Error`]
    /// of [`Client::send`](mistral_api::Client::send), with a 2xx body that
    /// is not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn get_owned_upload(&self, upload_id: &str) -> Result<OwnedUploadResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!(
                    "{UPLOADS_PATH}/{}",
                    segment(upload_id, "upload_id")?
                )),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Stores the reserved content (`PUT
    /// /v2/agents/uploads/{upload_id}/content`): `bytes` as the whole raw
    /// body, `content_type` as the `Content-Type` header; the client sets
    /// `Content-Length`. Unsafe: a 5xx or a timeout is
    /// [`Error::Ambiguous`], one request, never retried.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` upload id
    /// (`field: "upload_id"`), or a `content_type` that does not parse as a
    /// `type/subtype` essence (`field: "mime"`), before any request;
    /// otherwise any [`Error`] of [`Client::send`](mistral_api::Client::send),
    /// with a 2xx body that is not JSON, or not an object of the response
    /// shape, as [`Error::Decode`].
    pub async fn put_content(
        &self,
        upload_id: &str,
        bytes: Bytes,
        content_type: &str,
    ) -> Result<UploadContentResponse, Error> {
        let request = RawRequest::put_bytes(
            format!(
                "{UPLOADS_PATH}/{}/content",
                segment(upload_id, "upload_id")?
            ),
            bytes,
            content_type,
        )?;
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Reads metadata for an upload attached to a session (`GET
    /// /v2/agents/sessions/{session_id}/uploads/{upload_id}`). Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` session id
    /// (`field: "id"`) or upload id (`field: "upload_id"`), before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn get_session_upload(
        &self,
        session_id: &str,
        upload_id: &str,
    ) -> Result<ReadUploadResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!(
                    "{SESSIONS_PATH}/{}/uploads/{}",
                    id_segment(session_id)?,
                    segment(upload_id, "upload_id")?
                )),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Streams an upload attached to a session (`GET
    /// /v2/agents/sessions/{session_id}/uploads/{upload_id}/content`). This
    /// resolves when the status line arrives: with the [`UploadDownload`] at
    /// a 2xx — its `content-type`, `content-length` and `content-disposition`
    /// headers are in [`UploadDownload::headers`] — or with the [`Error`]
    /// after the bounded error body of a non-2xx. One HTTP request, no
    /// reconnect once the stream has opened.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` session id
    /// (`field: "id"`) or upload id (`field: "upload_id"`), before any
    /// request; otherwise any [`Error`] of
    /// [`Client::stream`](mistral_api::Client::stream) before the status
    /// line.
    pub async fn download_session_upload(
        &self,
        session_id: &str,
        upload_id: &str,
    ) -> Result<UploadDownload, Error> {
        let raw = self
            .client
            .stream(
                RawRequest::get(format!(
                    "{SESSIONS_PATH}/{}/uploads/{}/content",
                    id_segment(session_id)?,
                    segment(upload_id, "upload_id")?
                )),
                &StreamOptions::default(),
            )
            .await?;
        Ok(UploadDownload { raw })
    }
}

/// The streaming body of [`Uploads::download_session_upload`]: the raw
/// response stream, one HTTP request, no reconnect. Transport errors pass
/// through unchanged as `Err` items; the stream ends when the response ends.
#[derive(Debug)]
pub struct UploadDownload {
    raw: RawStream,
}

impl UploadDownload {
    /// The HTTP status code of the response.
    #[must_use]
    pub fn status(&self) -> u16 {
        self.raw.status()
    }

    /// The response headers: names lowercased, values lossy UTF-8,
    /// duplicates kept in arrival order; `content-type`, `content-length`
    /// and `content-disposition` describe the body.
    #[must_use]
    pub fn headers(&self) -> &[(String, String)] {
        self.raw.headers()
    }

    /// The raw stream, for callers that want it directly.
    #[must_use]
    pub fn into_raw(self) -> RawStream {
        self.raw
    }
}

impl Stream for UploadDownload {
    type Item = Result<Bytes, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.raw).poll_next(cx)
    }
}
