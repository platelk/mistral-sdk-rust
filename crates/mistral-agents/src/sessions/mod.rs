//! The sessions endpoints of the Agents API v2, under
//! `{base_url}/v2/agents/sessions`.
//!
//! [`Sessions`] is the typed accessor returned by
//! [`Agents::sessions`](crate::Agents::sessions). Every method goes through
//! [`Client::send`](mistral_api::Client::send) or
//! [`Client::stream`](mistral_api::Client::stream), so bearer auth, retries
//! and the [`Error`] mapping come from the transport. Session ids are
//! inserted as one percent-encoded path segment; an empty, `.` or `..` id is
//! [`Error::InvalidConfig`] before any request.

mod request;
mod response;

pub use request::{
    CreateSession, ListSessions, SendMessage, SessionCommand, UpdateSessionMetadata,
};
pub use response::{
    CommandAck, CreateSessionResponse, EventPage, MessageSendResponse, Session, SessionEvent,
    SessionPage, SessionStatus, TurnRef,
};

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use mistral_api::{
    Client, Error, Idempotency, Nullable, RawRequest, RawStream, RequestOptions, StreamOptions,
};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::sse::SseDecoder;

/// The sessions path, joined onto the client's base URL.
const PATH: &str = "/v2/agents/sessions";
/// The `session_protocol` sent when a session is created.
const SESSION_PROTOCOL: &str = "session_v1";
/// The `source` of the commands and messages this crate sends.
const COMMAND_SOURCE: &str = "agents_sdk";

/// Percent-encodes one path segment: every byte except the RFC 3986
/// unreserved characters (`A-Z a-z 0-9 - . _ ~`) is encoded.
const ID_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// One fresh idempotency key: a hyphenated UUID v4 (36 characters).
pub(crate) fn new_key() -> String {
    uuid::Uuid::new_v4().to_string()
}

/// Validates a session id and returns its percent-encoded path segment.
pub(crate) fn id_segment(id: &str) -> Result<String, Error> {
    if id.is_empty() || id == "." || id == ".." {
        return Err(Error::InvalidConfig { field: "id" });
    }
    Ok(utf8_percent_encode(id, ID_SET).to_string())
}

/// The path of a session-scoped endpoint.
fn session_path(id: &str, suffix: &str) -> Result<String, Error> {
    Ok(format!("{PATH}/{}/{suffix}", id_segment(id)?))
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// The sessions accessor, owning a clone of the [`Client`].
#[allow(clippy::module_name_repetitions)]
#[derive(Clone, Debug)]
pub struct Sessions {
    client: Client,
}

impl Sessions {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }

    /// Creates a session (`POST /v2/agents/sessions`). Safe and keyed: one
    /// UUID v4 idempotency key per call when the request gives none, sent
    /// identically on every retry attempt.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not JSON, or not an object of the response shape, is
    /// [`Error::Decode`].
    pub async fn create(&self, req: &CreateSession) -> Result<CreateSessionResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_json(PATH, req.body()),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Lists sessions (`GET /v2/agents/sessions?limit&cursor&include_archived`);
    /// only the set query fields are sent, `include_archived` as `true` or
    /// `false`.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not JSON, or not an object of the response shape, is
    /// [`Error::Decode`].
    pub async fn list(&self, query: &ListSessions) -> Result<SessionPage, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        if let Some(cursor) = &query.cursor {
            request = request.query("cursor", cursor.as_str());
        }
        if let Some(include_archived) = query.include_archived {
            request = request.query(
                "include_archived",
                if include_archived { "true" } else { "false" },
            );
        }
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Gets one session (`GET /v2/agents/sessions/{id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn get(&self, id: &str) -> Result<Session, Error> {
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{}", id_segment(id)?)),
                &RequestOptions::default(),
            )
            .await?;
        decode(&response.body)
    }

    /// Renames a session (`POST /v2/agents/sessions/{id}/rename`). Unsafe: a
    /// 5xx or timeout is [`Error::Ambiguous`], never retried. The body is
    /// `{"title": t}` for `Nullable::Value(t)`, `{"title": null}` for
    /// `Nullable::Null` and `{}` for `Nullable::Absent`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    #[allow(clippy::needless_pass_by_value)]
    pub async fn rename(&self, id: &str, title: Nullable<String>) -> Result<Session, Error> {
        let body = match &title {
            Nullable::Value(value) => serde_json::json!({ "title": value }),
            Nullable::Null => serde_json::json!({ "title": null }),
            Nullable::Absent => serde_json::json!({}),
        };
        let request = RawRequest::post_json(session_path(id, "rename")?, body)
            .idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Archives or unarchives a session (`POST
    /// /v2/agents/sessions/{id}/archive` with `{"archived": bool}`).
    /// Unsafe: a 5xx or timeout is [`Error::Ambiguous`], never retried.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn archive(&self, id: &str, archived: bool) -> Result<Session, Error> {
        let request = RawRequest::post_json(
            session_path(id, "archive")?,
            serde_json::json!({ "archived": archived }),
        )
        .idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Applies an RFC 7396 JSON Merge Patch to a session's caller-supplied
    /// metadata (`POST /v2/agents/sessions/{id}/metadata`). Unsafe: a 5xx
    /// or a timeout is [`Error::Ambiguous`], never retried. The response is
    /// the updated session; the change emits no event on `/events`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn update_metadata(
        &self,
        id: &str,
        req: &UpdateSessionMetadata,
    ) -> Result<Session, Error> {
        let request = RawRequest::post_json(session_path(id, "metadata")?, req.body())
            .idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Terminates a root session and its subagents' sessions at once (`POST
    /// /v2/agents/sessions/{id}/terminate`, empty body). Unlike `cancel`,
    /// nothing runs in the session's workflow: its executions are
    /// terminated. A session that already ended is answered as it is.
    /// Unsafe: a 5xx or a timeout is [`Error::Ambiguous`], never retried.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn terminate(&self, id: &str) -> Result<Session, Error> {
        let request = RawRequest::post_json(session_path(id, "terminate")?, serde_json::json!({}))
            .idempotency(Idempotency::Unsafe);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Sends a command (`POST /v2/agents/sessions/{id}/commands`). Safe and
    /// keyed: the `command_id` of the body is resent identically on every
    /// retry attempt.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn send_command(
        &self,
        id: &str,
        command: &SessionCommand,
    ) -> Result<CommandAck, Error> {
        let request = RawRequest::post_json(session_path(id, "commands")?, command.body());
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Sends a message (`POST /v2/agents/sessions/{id}/message/send`, body
    /// in `camelCase`). Safe and keyed: the `idempotencyKey` of the body is
    /// resent identically on every retry attempt.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn send_message(
        &self,
        id: &str,
        message: &SendMessage,
    ) -> Result<MessageSendResponse, Error> {
        let request = RawRequest::post_json(session_path(id, "message/send")?, message.body());
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Reads the event history (`GET
    /// /v2/agents/sessions/{id}/events/history?limit&cursor`); `limit` is
    /// always sent, `cursor` only when given.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn history(
        &self,
        id: &str,
        limit: u32,
        cursor: Option<&str>,
    ) -> Result<EventPage, Error> {
        let mut request =
            RawRequest::get(session_path(id, "events/history")?).query("limit", limit.to_string());
        if let Some(cursor) = cursor {
            request = request.query("cursor", cursor);
        }
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Opens the event stream (`GET /v2/agents/sessions/{id}/events?cursor`,
    /// SSE). This resolves when the status line arrives: with the
    /// [`EventStream`] at a 2xx, or with the [`Error`] after the bounded
    /// error body of a non-2xx. One HTTP request — no reconnect, no dedup:
    /// resume with `events(id, Some(last.sequence))`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::stream`](mistral_api::Client::stream) before the status
    /// line.
    pub async fn events(&self, id: &str, cursor: Option<&str>) -> Result<EventStream, Error> {
        let mut request = RawRequest::get(session_path(id, "events")?);
        if let Some(cursor) = cursor {
            request = request.query("cursor", cursor);
        }
        let raw = self
            .client
            .stream(request, &StreamOptions::default())
            .await?;
        Ok(EventStream::new(raw))
    }
}

/// The SSE stream of session events returned by [`Sessions::events`]: one
/// HTTP request, its frames decoded by [`SseDecoder`]. The stream ends when
/// the response ends; transport errors pass through unchanged as `Err`
/// items, SSE framing errors are [`Error::Stream`] items.
#[derive(Debug)]
pub struct EventStream {
    raw: RawStream,
    decoder: SseDecoder<SessionEvent>,
    pending: VecDeque<Result<SessionEvent, Error>>,
}

impl EventStream {
    pub(crate) fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: SseDecoder::new(),
            pending: VecDeque::new(),
        }
    }
}

impl Stream for EventStream {
    type Item = Result<SessionEvent, Error>;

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

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "path tests pin the id validation and encoding"
)]
mod tests {
    use mistral_api::Error;

    use super::id_segment;

    #[test]
    fn empty_dot_and_dotdot_ids_are_rejected() {
        for id in ["", ".", ".."] {
            assert!(
                matches!(id_segment(id), Err(Error::InvalidConfig { field: "id" })),
                "{id}"
            );
        }
    }

    #[test]
    fn ids_are_percent_encoded_as_one_segment() {
        assert_eq!(id_segment("a b/c").unwrap(), "a%20b%2Fc");
        assert_eq!(id_segment("a:b@c").unwrap(), "a%3Ab%40c");
        assert_eq!(id_segment("a~b.c-d_e9").unwrap(), "a~b.c-d_e9");
        assert_eq!(id_segment("é").unwrap(), "%C3%A9");
        assert_eq!(id_segment("%2E").unwrap(), "%252E");
        // Every ASCII byte but the unreserved ones is encoded; a lone `.`
        // is rejected as an id before encoding.
        for byte in 1_u8..=127 {
            let id = (byte as char).to_string();
            if byte == b'.' {
                assert!(
                    matches!(id_segment(&id), Err(Error::InvalidConfig { field: "id" })),
                    "byte {byte:#04x}"
                );
                continue;
            }
            let encoded = id_segment(&id).unwrap();
            if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
                assert_eq!(encoded, id, "byte {byte:#04x} must stay raw");
            } else {
                assert!(
                    encoded.bytes().all(|b| b.is_ascii_hexdigit() || b == b'%'),
                    "byte {byte:#04x} left raw in {encoded}"
                );
            }
        }
    }
}
