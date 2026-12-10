//! The session protocol routes of the Agents API v2, under
//! `{base_url}/v2/agents/sessions/{agent_session_id}/...`: the HTTP form of
//! the harness session procedures — fork, instructions, plugins, tool
//! calls, turns, cancel and callback results. `message/send` stays on
//! [`Sessions`](crate::sessions::Sessions).
//!
//! [`SessionProtocol`] is the typed accessor returned by
//! [`Agents::session_protocol`](crate::Agents::session_protocol). Every
//! method goes through [`Client::send`](mistral_api::Client::send), so
//! bearer auth, retries and the [`Error`] mapping come from the transport.
//! Session ids are inserted as one percent-encoded path segment; an empty,
//! `.` or `..` id is [`Error::InvalidConfig`] before any request. Request
//! bodies are `camelCase` on the wire; every procedure is keyed, so the
//! `idempotencyKey` of the body is resent identically on every retry
//! attempt (one UUID v4 is generated per call when the request gives
//! none).

use mistral_api::{Client, Error, RawRequest, RequestOptions};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::sessions::{id_segment, new_key};

/// The sessions path, joined onto the client's base URL.
const PATH: &str = "/v2/agents/sessions";
/// The `source` of the protocol commands this crate sends.
const SOURCE: &str = "agents_sdk";

/// The path of a session-scoped protocol endpoint.
fn protocol_path(id: &str, suffix: &str) -> Result<String, Error> {
    if id.is_empty() || id == "." || id == ".." {
        return Err(Error::InvalidConfig { field: "id" });
    }
    Ok(format!("{PATH}/{}/{suffix}", id_segment(id)?))
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Appends the `extra` entries to `body`, rejecting a key that names a
/// typed field of the request (`typed` holds the wire names).
fn finish(
    body: &mut Map<String, Value>,
    extra: &Map<String, Value>,
    typed: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    for (key, value) in extra {
        body.insert(key.clone(), value.clone());
    }
    Ok(Value::Object(std::mem::take(body)))
}

/// Inserts `value` under the camelCase `key` when it is `Some` and not a
/// JSON `null`.
fn put_optional(body: &mut Map<String, Value>, key: &str, value: Option<&Value>) {
    if let Some(value) = value
        && !value.is_null()
    {
        body.insert(key.to_owned(), value.clone());
    }
}

/// The session protocol accessor, owning a clone of the [`Client`].
#[derive(Clone, Debug)]
pub struct SessionProtocol {
    client: Client,
}

impl SessionProtocol {
    pub(crate) fn new(client: Client) -> Self {
        Self { client }
    }

    /// Forks a session (`POST /v2/agents/sessions/{id}/fork`, answered
    /// 201). Safe and keyed: the `idempotencyKey` of the body is resent
    /// identically on every retry attempt.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn fork(&self, id: &str, req: &ForkSession) -> Result<ForkedSession, Error> {
        let request = RawRequest::post_json(protocol_path(id, "fork")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Sets the instructions held under a key (`POST
    /// /v2/agents/sessions/{id}/instructions/upsert`). Safe and keyed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn upsert_instructions(
        &self,
        id: &str,
        req: &InstructionsUpsert,
    ) -> Result<Accepted, Error> {
        let request = RawRequest::post_json(protocol_path(id, "instructions/upsert")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Removes the instructions held under a key (`POST
    /// /v2/agents/sessions/{id}/instructions/delete`). Safe and keyed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn delete_instructions(
        &self,
        id: &str,
        req: &InstructionsDelete,
    ) -> Result<Accepted, Error> {
        let request = RawRequest::post_json(protocol_path(id, "instructions/delete")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Replaces the session's plugins (`POST
    /// /v2/agents/sessions/{id}/plugins/set`). Safe and keyed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn set_plugins(&self, id: &str, req: &PluginsSet) -> Result<PluginsSetResult, Error> {
        let request = RawRequest::post_json(protocol_path(id, "plugins/set")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Calls one plugin tool outside the model's turns (`POST
    /// /v2/agents/sessions/{id}/tool/call`). Safe and keyed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn call_tool(&self, id: &str, req: &ToolCall) -> Result<ToolCallResult, Error> {
        let request = RawRequest::post_json(protocol_path(id, "tool/call")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Starts a turn (`POST /v2/agents/sessions/{id}/turn/start`). Safe and
    /// keyed: the `idempotencyKey` of the body is resent identically on
    /// every retry attempt.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn start_turn(&self, id: &str, req: &TurnStart) -> Result<TurnStartResult, Error> {
        let request = RawRequest::post_json(protocol_path(id, "turn/start")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Steers the running turn (`POST /v2/agents/sessions/{id}/turn/steer`).
    /// Safe and keyed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn steer_turn(&self, id: &str, req: &TurnSteer) -> Result<AcceptedWithEvent, Error> {
        let request = RawRequest::post_json(protocol_path(id, "turn/steer")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Interrupts a turn (`POST /v2/agents/sessions/{id}/turn/interrupt`).
    /// Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn interrupt_turn(
        &self,
        id: &str,
        req: &TurnInterrupt,
    ) -> Result<AcceptedWithEvent, Error> {
        let request = RawRequest::post_json(protocol_path(id, "turn/interrupt")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Cancels the session (`POST /v2/agents/sessions/{id}/cancel`). Safe
    /// and keyed.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn cancel(&self, id: &str, req: &SessionCancel) -> Result<Accepted, Error> {
        let request = RawRequest::post_json(protocol_path(id, "cancel")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }

    /// Answers a callback (`POST /v2/agents/sessions/{id}/callback/result`).
    /// Safe.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] for an empty, `.` or `..` id or an `extra`
    /// collision, before any request; otherwise any [`Error`] of
    /// [`Client::send`](mistral_api::Client::send), with a 2xx body that is
    /// not JSON, or not an object of the response shape, as
    /// [`Error::Decode`].
    pub async fn callback_result(
        &self,
        id: &str,
        req: &CallbackResult,
    ) -> Result<AcceptedWithEvent, Error> {
        let request = RawRequest::post_json(protocol_path(id, "callback/result")?, req.body()?);
        let response = self
            .client
            .send(request, &RequestOptions::default())
            .await?;
        decode(&response.body)
    }
}

/// The body of `POST /v2/agents/sessions/{id}/fork`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ForkSession {
    /// The idempotency key of the fork; a repeat with the same key returns
    /// the first answer.
    pub idempotency_key: String,
    /// The turn to fork after.
    pub after_turn_id: Option<String>,
    /// The agent configuration patch of the fork, sent as given.
    pub agent_config: Option<Value>,
    /// The caller-supplied metadata of the fork, sent verbatim when `Some`
    /// (`null` included: it copies the source session's metadata).
    pub metadata: Option<Value>,
    /// Extra fields, flattened last in the body; a key that names a typed
    /// field of this struct is rejected before sending.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ForkSession {
    /// A new fork with the given idempotency key and no other field set.
    #[must_use]
    pub fn new(idempotency_key: impl Into<String>) -> Self {
        Self {
            idempotency_key: idempotency_key.into(),
            after_turn_id: None,
            agent_config: None,
            metadata: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`): `idempotencyKey`, then the set optional
    /// fields, `extra` last.
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(self.idempotency_key));
        if let Some(turn) = &self.after_turn_id {
            body.insert("afterTurnId".to_owned(), json!(turn));
        }
        put_optional(&mut body, "agentConfig", self.agent_config.as_ref());
        if let Some(metadata) = &self.metadata {
            body.insert("metadata".to_owned(), metadata.clone());
        }
        finish(
            &mut body,
            &self.extra,
            &["idempotencyKey", "afterTurnId", "agentConfig", "metadata"],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/instructions/upsert`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InstructionsUpsert {
    /// The idempotency key of the change.
    pub idempotency_key: String,
    /// The instructions key to set.
    pub key: String,
    /// The instructions content, sent as given.
    pub content: Value,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl InstructionsUpsert {
    /// A new upsert of `content` under `key`.
    #[must_use]
    pub fn new(idempotency_key: impl Into<String>, key: impl Into<String>, content: Value) -> Self {
        Self {
            idempotency_key: idempotency_key.into(),
            key: key.into(),
            content,
            source: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(self.idempotency_key));
        body.insert("key".to_owned(), json!(self.key));
        body.insert("content".to_owned(), self.content.clone());
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        finish(
            &mut body,
            &self.extra,
            &["idempotencyKey", "key", "content", "source"],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/instructions/delete`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct InstructionsDelete {
    /// The idempotency key of the change.
    pub idempotency_key: String,
    /// The instructions key to remove.
    pub key: String,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl InstructionsDelete {
    /// A new delete of `key`.
    #[must_use]
    pub fn new(idempotency_key: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            idempotency_key: idempotency_key.into(),
            key: key.into(),
            source: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(self.idempotency_key));
        body.insert("key".to_owned(), json!(self.key));
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        finish(&mut body, &self.extra, &["idempotencyKey", "key", "source"])
    }
}

/// The body of `POST /v2/agents/sessions/{id}/plugins/set`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PluginsSet {
    /// The idempotency key of the change.
    pub idempotency_key: String,
    /// The session's plugins from now on, replacing the ones it has.
    pub plugins: Vec<Value>,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl PluginsSet {
    /// A new plugin set with the given idempotency key.
    #[must_use]
    pub fn new(idempotency_key: impl Into<String>, plugins: Vec<Value>) -> Self {
        Self {
            idempotency_key: idempotency_key.into(),
            plugins,
            source: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(self.idempotency_key));
        body.insert("plugins".to_owned(), Value::Array(self.plugins.clone()));
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        finish(
            &mut body,
            &self.extra,
            &["idempotencyKey", "plugins", "source"],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/tool/call`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ToolCall {
    /// Names the call; a retry sends the same one.
    pub call_id: String,
    /// The tool's group, as the model calls it.
    pub tool_group: String,
    /// The tool's name in its group.
    pub tool_name: String,
    /// The call arguments; `{}` when empty.
    pub arguments: Value,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl ToolCall {
    /// A new tool call.
    #[must_use]
    pub fn new(
        call_id: impl Into<String>,
        tool_group: impl Into<String>,
        tool_name: impl Into<String>,
    ) -> Self {
        Self {
            call_id: call_id.into(),
            tool_group: tool_group.into(),
            tool_name: tool_name.into(),
            arguments: json!({}),
            source: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("callId".to_owned(), json!(self.call_id));
        body.insert("toolGroup".to_owned(), json!(self.tool_group));
        body.insert("toolName".to_owned(), json!(self.tool_name));
        body.insert("arguments".to_owned(), self.arguments.clone());
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        finish(
            &mut body,
            &self.extra,
            &["callId", "toolGroup", "toolName", "arguments", "source"],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/turn/start`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TurnStart {
    /// The idempotency key of the turn; when `None`, one UUID v4 is
    /// generated per call and resent identically on every retry attempt.
    pub idempotency_key: Option<String>,
    /// The user message, sent as given.
    pub message: Option<Value>,
    /// The context messages, sent as given.
    pub context_messages: Option<Value>,
    /// The history entry id of the message.
    pub message_entry_id: Option<String>,
    /// The output format every model call of the turn must answer with,
    /// sent as given.
    pub output_type: Option<Value>,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl TurnStart {
    /// The wire body (`camelCase`): `idempotencyKey`, `source`, then the set
    /// optional fields, `extra` last.
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let key = self.idempotency_key.clone().unwrap_or_else(new_key);
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(key));
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        put_optional(&mut body, "message", self.message.as_ref());
        put_optional(&mut body, "contextMessages", self.context_messages.as_ref());
        if let Some(entry) = &self.message_entry_id {
            body.insert("messageEntryId".to_owned(), json!(entry));
        }
        put_optional(&mut body, "outputType", self.output_type.as_ref());
        finish(
            &mut body,
            &self.extra,
            &[
                "idempotencyKey",
                "source",
                "message",
                "contextMessages",
                "messageEntryId",
                "outputType",
            ],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/turn/steer`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnSteer {
    /// The idempotency key of the steer; when `None`, one UUID v4 is
    /// generated per call and resent identically on every retry attempt.
    pub idempotency_key: Option<String>,
    /// The running turn to steer.
    pub expected_turn_id: String,
    /// The user message, sent as given.
    pub message: Option<Value>,
    /// The context messages, sent as given.
    pub context_messages: Option<Value>,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl TurnSteer {
    /// A new steer of `expected_turn_id`.
    #[must_use]
    pub fn new(expected_turn_id: impl Into<String>) -> Self {
        Self {
            idempotency_key: None,
            expected_turn_id: expected_turn_id.into(),
            message: None,
            context_messages: None,
            source: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let key = self.idempotency_key.clone().unwrap_or_else(new_key);
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(key));
        body.insert("expectedTurnId".to_owned(), json!(self.expected_turn_id));
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        put_optional(&mut body, "message", self.message.as_ref());
        put_optional(&mut body, "contextMessages", self.context_messages.as_ref());
        finish(
            &mut body,
            &self.extra,
            &[
                "idempotencyKey",
                "expectedTurnId",
                "source",
                "message",
                "contextMessages",
            ],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/turn/interrupt`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct TurnInterrupt {
    /// The turn to interrupt.
    pub expected_turn_id: String,
    /// The interrupt reason.
    pub reason: Option<String>,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl TurnInterrupt {
    /// A new interrupt of `expected_turn_id`.
    #[must_use]
    pub fn new(expected_turn_id: impl Into<String>) -> Self {
        Self {
            expected_turn_id: expected_turn_id.into(),
            reason: None,
            source: None,
            extra: Map::new(),
        }
    }

    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("expectedTurnId".to_owned(), json!(self.expected_turn_id));
        if let Some(reason) = &self.reason {
            body.insert("reason".to_owned(), json!(reason));
        }
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        finish(
            &mut body,
            &self.extra,
            &["expectedTurnId", "reason", "source"],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/cancel`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SessionCancel {
    /// The idempotency key of the cancel; when `None`, one UUID v4 is
    /// generated per call and resent identically on every retry attempt.
    pub idempotency_key: Option<String>,
    /// The cancel reason.
    pub reason: Option<String>,
    /// The command source; defaults to `"agents_sdk"` when `None`.
    pub source: Option<String>,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SessionCancel {
    /// The wire body (`camelCase`).
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let key = self.idempotency_key.clone().unwrap_or_else(new_key);
        let mut body = Map::new();
        body.insert("idempotencyKey".to_owned(), json!(key));
        if let Some(reason) = &self.reason {
            body.insert("reason".to_owned(), json!(reason));
        }
        body.insert(
            "source".to_owned(),
            json!(self.source.as_deref().unwrap_or(SOURCE)),
        );
        finish(
            &mut body,
            &self.extra,
            &["idempotencyKey", "reason", "source"],
        )
    }
}

/// The body of `POST /v2/agents/sessions/{id}/callback/result`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CallbackResult {
    /// The callback result, sent as given.
    pub result: Value,
    /// Extra fields, flattened last in the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CallbackResult {
    /// A new callback result.
    #[must_use]
    pub fn new(result: Value) -> Self {
        Self {
            result,
            extra: Map::new(),
        }
    }

    /// The wire body: `{"result": ...}`, `extra` last.
    pub(crate) fn body(&self) -> Result<Value, Error> {
        let mut body = Map::new();
        body.insert("result".to_owned(), self.result.clone());
        finish(&mut body, &self.extra, &["result"])
    }
}

/// The response of `POST /v2/agents/sessions/{id}/fork`: the fork's id.
/// Lenient: unknown fields are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct ForkedSession {
    /// The fork's session id; the wire sends `sessionId`.
    #[serde(alias = "sessionId")]
    pub session_id: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of the `accepted: true` procedures (instructions
/// upsert/delete, cancel). Lenient.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct Accepted {
    /// Whether the change was accepted.
    pub accepted: Option<bool>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of the `accepted: true` procedures that also name the last
/// event (turn steer/interrupt, callback result). Lenient.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct AcceptedWithEvent {
    /// Whether the change was accepted.
    pub accepted: Option<bool>,
    /// The last event id; the wire sends `lastEventId`.
    #[serde(alias = "lastEventId")]
    pub last_event_id: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v2/agents/sessions/{id}/turn/start`. Lenient.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct TurnStartResult {
    /// The started turn, as given.
    pub turn: Option<Value>,
    /// The last event id; the wire sends `lastEventId`.
    #[serde(alias = "lastEventId")]
    pub last_event_id: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v2/agents/sessions/{id}/tool/call`: what the
/// tool returned, its error included. Lenient.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct ToolCallResult {
    /// The MCP content blocks of the result.
    pub content: Option<Vec<Value>>,
    /// The structured content; the wire sends `structuredContent`.
    #[serde(alias = "structuredContent")]
    pub structured_content: Option<Value>,
    /// Whether the result is an error; the wire sends `isError`.
    #[serde(alias = "isError")]
    pub is_error: Option<bool>,
    /// The error message; the wire sends `errorMessage`.
    #[serde(alias = "errorMessage")]
    pub error_message: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v2/agents/sessions/{id}/plugins/set`: the
/// session took the change (an empty object). Lenient.
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
pub struct PluginsSetResult {
    /// Every field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
