//! The session callback endpoints of the Agents API v2, under
//! `{base_url}/v2/agents/sessions/{id}/callbacks`: list the open callbacks
//! of a session and its descendants, stream them over SSE, and submit a
//! result for one callback.
//!
//! [`Callbacks`] is the typed accessor returned by
//! [`Agents::callbacks`](crate::Agents::callbacks). `list` and `submit` go
//! through [`Client::send`](mistral_api::Client::send), `stream` through
//! [`Client::stream`](mistral_api::Client::stream), so bearer auth, retries
//! and the [`Error`] mapping come from the transport: `list` is safe and
//! retried on 5xx/429, `submit` is unsafe, so a 5xx or a timeout is
//! [`Error::Ambiguous`]. Session and callback ids are inserted as one
//! percent-encoded path segment; an empty, `.` or `..` value is
//! [`Error::InvalidConfig`] before any request.

mod request;
mod response;

pub use request::{ApprovalAnswer, ApprovalScope, AuthResult, CallbackResult};
pub use response::{
    ApprovalCallback, AuthCallback, AuthRequest, CallbackAck, CallbackKind, CallbacksTree,
    SessionCallback, TreeCallback,
};

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use mistral_api::{
    Client, Error, Idempotency, RawRequest, RawStream, RequestOptions, StreamOptions,
};

use crate::sessions::id_segment;
use crate::sse::SseDecoder;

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

/// The session callbacks accessor, owning a clone of the [`Client`].
#[allow(clippy::module_name_repetitions)]
#[derive(Clone, Debug)]
pub struct Callbacks {
    client: Client,
}

impl Callbacks {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }

    /// Lists the open callbacks of a session and its descendants (`GET
    /// /v2/agents/sessions/{id}/callbacks`). Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` session id, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn list(&self, session_id: &str) -> Result<CallbacksTree, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!(
                    "{SESSIONS_PATH}/{}/callbacks",
                    id_segment(session_id)?
                )),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Opens the callback stream (`GET
    /// /v2/agents/sessions/{id}/callbacks/stream`, SSE). This resolves when
    /// the status line arrives: with the [`CallbackStream`] at a 2xx, or
    /// with the [`Error`] after the bounded error body of a non-2xx. One
    /// HTTP request — no reconnect once the stream has opened; each SSE
    /// frame carries the full set of open callbacks.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` session id, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::stream`](mistral_api::Client::stream) before the status
    /// line.
    pub async fn stream(&self, session_id: &str) -> Result<CallbackStream, Error> {
        let raw = self
            .client
            .stream(
                RawRequest::get(format!(
                    "{SESSIONS_PATH}/{}/callbacks/stream",
                    id_segment(session_id)?
                )),
                &StreamOptions::default(),
            )
            .await?;
        Ok(CallbackStream::new(raw))
    }

    /// Submits a result for one callback (`POST
    /// /v2/agents/sessions/{id}/callbacks/{callback_id}`). Unsafe: a 5xx or
    /// a timeout is [`Error::Ambiguous`], one request, never retried; the
    /// caller may resubmit. The session id is validated first, then the
    /// callback id.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` session id
    /// (`field: "id"`) or callback id (`field: "callback_id"`), before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn submit(
        &self,
        session_id: &str,
        callback_id: &str,
        result: &CallbackResult,
    ) -> Result<CallbackAck, Error> {
        let session = id_segment(session_id)?;
        let callback = segment(callback_id, "callback_id")?;
        let request = RawRequest::post_json(
            format!("{SESSIONS_PATH}/{session}/callbacks/{callback}"),
            result.body(callback_id),
        )
        .idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }
}

/// The SSE stream of callback trees returned by [`Callbacks::stream`]: one
/// HTTP request, its frames decoded by [`SseDecoder`]. Each item is the full
/// set of open callbacks (one frame per change); the stream ends when the
/// response ends. Transport errors pass through unchanged as `Err` items,
/// and a frame whose `data` is not a JSON object of the tree shape is one
/// [`Error::Stream`] item — the stream continues.
#[derive(Debug)]
pub struct CallbackStream {
    raw: RawStream,
    decoder: SseDecoder<CallbacksTree>,
    pending: VecDeque<Result<CallbacksTree, Error>>,
}

impl CallbackStream {
    pub(crate) fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: SseDecoder::new(),
            pending: VecDeque::new(),
        }
    }
}

impl Stream for CallbackStream {
    type Item = Result<CallbacksTree, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Poll::Ready(Some(item));
            }
            match Pin::new(&mut self.raw).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    let items = self.decoder.push(&chunk);
                    self.pending.extend(items);
                }
                Poll::Ready(Some(Err(error))) => return Poll::Ready(Some(Err(error))),
                Poll::Ready(None) => {
                    let items = self.decoder.finish();
                    self.pending.extend(items);
                    if let Some(item) = self.pending.pop_front() {
                        return Poll::Ready(Some(item));
                    }
                    return Poll::Ready(None);
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
