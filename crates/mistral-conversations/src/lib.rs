//! Typed client for the Mistral Conversations API v1 (`/v1/conversations*`),
//! built on [`mistral_api::Client`].
//!
//! ```no_run
//! # async fn demo() -> Result<(), mistral_api::Error> {
//! use mistral_api::Client;
//! use mistral_conversations::{Conversations, ConversationInputs, StartConversation};
//!
//! let conversations = Conversations::new(Client::from_env()?);
//! let created = conversations
//!     .start(
//!         &StartConversation::new(ConversationInputs::text("Hello")),
//!         &Default::default(),
//!     )
//!     .await?;
//! println!("{}", created.conversation_id.as_deref().unwrap_or(""));
//! # Ok(())
//! # }
//! ```
//!
//! Every endpoint path is `{client.base_url()}/v1/conversations...`; requests
//! go through `Client::send` / `Client::stream`, so bearer auth, retries and
//! the error mapping come from the transport. The three streaming endpoints
//! (`start_stream`, `append_stream`, `restart_stream`) are the same paths as
//! their non-streaming counterparts with `"stream": true` injected into the
//! body and `Accept: text/event-stream`; they return a
//! [`ConversationStream`] of [`ConversationEvent`]s. See [`entries`] for the
//! entry types shared by inputs, history, messages and outputs, [`events`]
//! for the stream event types, [`request`] for the request types and
//! [`response`] for the response types. [`agents_v1`] covers the v1 agent
//! completions (`POST /v1/agents/completions` + stream), which reuse the
//! chat response and chunk types; [`agents_crud`] covers the v1 agent
//! entity CRUD (`/v1/agents*`: create, list, get, update, delete, versions
//! and aliases).

pub mod agents_crud;
pub mod agents_v1;
pub mod entries;
pub mod events;
mod request;
mod response;
// W3-5 port of client-python extra/run + extra/mcp: the port surface is
// large, so the pedantic lints that fire on it are relaxed at the module
// (mistral-api does the same crate-wide for items_after_statements).
#[cfg(feature = "run")]
#[allow(
    clippy::missing_errors_doc,
    clippy::doc_markdown,
    clippy::needless_lifetimes,
    clippy::elidable_lifetime_names,
    clippy::assigning_clones,
    clippy::type_complexity,
    clippy::unused_async,
    clippy::collapsible_if,
    clippy::redundant_clone,
    clippy::format_push_string,
    clippy::large_enum_variant,
    clippy::field_reassign_with_default,
    clippy::semicolon_if_nothing_returned,
    clippy::never_loop,
    clippy::missing_fields_in_debug,
    clippy::default_trait_access,
    clippy::map_unwrap_or,
    clippy::duration_suboptimal_units,
    clippy::items_after_statements,
    reason = "W3-5 port of client-python extra/run + extra/mcp"
)]
pub mod run;
mod stream;

pub use agents_crud::{
    Agent, AgentAliasResponse, AgentListFilter, AgentListPage, CreateAgentRequest, GetAgentQuery,
    ListAgentVersionsQuery, ListAgents, ListAgentsPages, RequestSource, UpdateAgentRequest,
};
pub use agents_v1::{AgentCompletionRequest, AgentsV1};
pub use entries::{
    AgentHandoffEntry, ContentChunk, Entry, FunctionCallEntry, FunctionResultEntry, MessageContent,
    MessageInputEntry, MessageOutputEntry, ToolExecutionEntry,
};
pub use events::{
    AgentHandoffDoneEvent, AgentHandoffStartedEvent, ConversationEvent, ConversationEventData,
    FunctionCallEvent, MessageOutputEvent, ResponseDoneEvent, ResponseErrorEvent,
    ResponseStartedEvent, ToolExecutionDeltaEvent, ToolExecutionDoneEvent,
    ToolExecutionStartedEvent,
};
pub use request::{
    AgentVersion, AppendConversation, BuiltinTool, CompletionArgs, Confirmation,
    ConversationInputs, ConversationTool, CustomConnectorTool, DocumentLibraryTool,
    HandoffExecution, ListConversations, RestartConversation, StartConversation, Stop,
    ToolCallConfirmation,
};
pub use response::{
    AgentConversation, Conversation, ConversationHistory, ConversationMessages,
    ConversationResponse, ConversationUsageInfo, ModelConversation,
};
pub use stream::ConversationStream;

use mistral_api::{Client, Error, RawRequest, RequestOptions, StreamOptions};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;
use serde_json::Value;

/// The conversations path, joined onto the client's base URL.
const PATH: &str = "/v1/conversations";

/// Percent-encodes one path segment: every byte except the RFC 3986
/// unreserved characters (`A-Z a-z 0-9 - . _ ~`) is encoded.
const ID_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// Validates a conversation id and returns its percent-encoded path segment.
fn id_segment(id: &str) -> Result<String, Error> {
    if id.is_empty() || id == "." || id == ".." {
        return Err(Error::InvalidConfig { field: "id" });
    }
    Ok(utf8_percent_encode(id, ID_SET).to_string())
}

/// The path of a conversation-scoped endpoint.
fn conversation_path(id: &str, suffix: &str) -> Result<String, Error> {
    Ok(format!("{PATH}/{}/{suffix}", id_segment(id)?))
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Serialises a request to the wire body, rejecting an `extra` key that
/// names a typed field of the request.
fn build_body<T: Serialize>(
    req: &T,
    extra: &serde_json::Map<String, Value>,
    typed_fields: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed_fields.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// The entry point of the Conversations API v1 client.
#[derive(Clone, Debug)]
pub struct Conversations {
    client: Client,
}

impl Conversations {
    /// Wraps a configured [`Client`].
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self { client }
    }

    /// Creates a conversation and appends entries to it (`POST
    /// /v1/conversations`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn start(
        &self,
        req: &StartConversation,
        opts: &RequestOptions,
    ) -> Result<ConversationResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_json(PATH, build_body(req, &req.extra, &START_FIELDS)?),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Creates a conversation and streams its events (`POST
    /// /v1/conversations` with `"stream": true`, `Accept:
    /// text/event-stream`). This resolves when the status line arrives: with
    /// the [`ConversationStream`] at a 2xx, or with the [`Error`] after the
    /// bounded error body of a non-2xx. The stream ends when the response
    /// ends.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Conversations::start`], otherwise
    /// any [`Error`] of [`Client::stream`](mistral_api::Client::stream)
    /// before the status line.
    pub async fn start_stream(
        &self,
        req: &StartConversation,
        opts: &StreamOptions,
    ) -> Result<ConversationStream, Error> {
        let mut body = build_body(req, &req.extra, &START_FIELDS)?;
        if let Some(object) = body.as_object_mut() {
            object.insert("stream".to_owned(), Value::Bool(true));
        }
        let request = RawRequest::post_json(PATH, body).header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(ConversationStream::new(raw))
    }

    /// Lists all created conversations (`GET
    /// /v1/conversations?page&page_size&metadata`); only the set query
    /// fields are sent, `metadata` as a JSON-encoded query value.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](mistral_api::Client::send); a 2xx
    /// body that is not a JSON array of conversations is [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListConversations,
        opts: &RequestOptions,
    ) -> Result<Vec<Conversation>, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(metadata) = &query.metadata {
            let json =
                serde_json::to_string(metadata).map_err(|source| Error::Decode { source })?;
            request = request.query("metadata", json);
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Retrieves one conversation (`GET /v1/conversations/{id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn get(&self, id: &str, opts: &RequestOptions) -> Result<Conversation, Error> {
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{}", id_segment(id)?)), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes a conversation (`DELETE /v1/conversations/{id}`, answered
    /// `204 No Content`). Unsafe: a 5xx or timeout is [`Error::Ambiguous`],
    /// never retried.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send).
    pub async fn delete(&self, id: &str, opts: &RequestOptions) -> Result<(), Error> {
        self.client
            .send(
                RawRequest::delete(format!("{PATH}/{}", id_segment(id)?)),
                opts,
            )
            .await?;
        Ok(())
    }

    /// Appends new entries to an existing conversation (`POST
    /// /v1/conversations/{id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, or an `extra`
    /// key of `req` naming a typed field, before any request; otherwise any
    /// [`Error`] of [`Client::send`](mistral_api::Client::send), with a 2xx
    /// body that is not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn append(
        &self,
        id: &str,
        req: &AppendConversation,
        opts: &RequestOptions,
    ) -> Result<ConversationResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_json(
                    format!("{PATH}/{}", id_segment(id)?),
                    build_body(req, &req.extra, &APPEND_FIELDS)?,
                ),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Appends new entries to an existing conversation, streaming the events
    /// (`POST /v1/conversations/{id}` with `"stream": true`, `Accept:
    /// text/event-stream`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Conversations::append`], otherwise
    /// any [`Error`] of [`Client::stream`](mistral_api::Client::stream)
    /// before the status line.
    pub async fn append_stream(
        &self,
        id: &str,
        req: &AppendConversation,
        opts: &StreamOptions,
    ) -> Result<ConversationStream, Error> {
        let mut body = build_body(req, &req.extra, &APPEND_FIELDS)?;
        if let Some(object) = body.as_object_mut() {
            object.insert("stream".to_owned(), Value::Bool(true));
        }
        let request = RawRequest::post_json(format!("{PATH}/{}", id_segment(id)?), body)
            .header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(ConversationStream::new(raw))
    }

    /// Reads the entry history of a conversation (`GET
    /// /v1/conversations/{id}/history`).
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
        opts: &RequestOptions,
    ) -> Result<ConversationHistory, Error> {
        let response = self
            .client
            .send(RawRequest::get(conversation_path(id, "history")?), opts)
            .await?;
        decode(&response.body)
    }

    /// Reads the messages of a conversation (`GET
    /// /v1/conversations/{id}/messages`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, before any
    /// request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn messages(
        &self,
        id: &str,
        opts: &RequestOptions,
    ) -> Result<ConversationMessages, Error> {
        let response = self
            .client
            .send(RawRequest::get(conversation_path(id, "messages")?), opts)
            .await?;
        decode(&response.body)
    }

    /// Restarts a conversation from one of its entries (`POST
    /// /v1/conversations/{id}/restart`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id, or an `extra`
    /// key of `req` naming a typed field, before any request; otherwise any
    /// [`Error`] of [`Client::send`](mistral_api::Client::send), with a 2xx
    /// body that is not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn restart(
        &self,
        id: &str,
        req: &RestartConversation,
        opts: &RequestOptions,
    ) -> Result<ConversationResponse, Error> {
        let response = self
            .client
            .send(
                RawRequest::post_json(
                    conversation_path(id, "restart")?,
                    build_body(req, &req.extra, &RESTART_FIELDS)?,
                ),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Restarts a conversation from one of its entries, streaming the events
    /// (`POST /v1/conversations/{id}/restart` with `"stream": true`,
    /// `Accept: text/event-stream`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] as in [`Conversations::restart`], otherwise
    /// any [`Error`] of [`Client::stream`](mistral_api::Client::stream)
    /// before the status line.
    pub async fn restart_stream(
        &self,
        id: &str,
        req: &RestartConversation,
        opts: &StreamOptions,
    ) -> Result<ConversationStream, Error> {
        let mut body = build_body(req, &req.extra, &RESTART_FIELDS)?;
        if let Some(object) = body.as_object_mut() {
            object.insert("stream".to_owned(), Value::Bool(true));
        }
        let request = RawRequest::post_json(conversation_path(id, "restart")?, body)
            .header("accept", "text/event-stream");
        let raw = self.client.stream(request, opts).await?;
        Ok(ConversationStream::new(raw))
    }
}

/// The typed field names of [`StartConversation`]; an `extra` key naming one
/// of them collides with a typed field.
const START_FIELDS: [&str; 13] = [
    "inputs",
    "store",
    "handoff_execution",
    "instructions",
    "tools",
    "completion_args",
    "guardrails",
    "name",
    "description",
    "metadata",
    "agent_id",
    "agent_version",
    "model",
];

/// The typed field names of [`AppendConversation`].
const APPEND_FIELDS: [&str; 5] = [
    "inputs",
    "store",
    "handoff_execution",
    "completion_args",
    "tool_confirmations",
];

/// The typed field names of [`RestartConversation`].
const RESTART_FIELDS: [&str; 8] = [
    "from_entry_id",
    "inputs",
    "store",
    "handoff_execution",
    "completion_args",
    "guardrails",
    "metadata",
    "agent_version",
];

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
        assert_eq!(id_segment("conv:123").unwrap(), "conv%3A123");
        assert_eq!(id_segment("a~b.c-d_e9").unwrap(), "a~b.c-d_e9");
    }
}
