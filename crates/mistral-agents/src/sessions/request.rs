//! The request types of the sessions endpoints.

use serde::Serialize;
use serde_json::{Map, Value, json};

use super::{COMMAND_SOURCE, SESSION_PROTOCOL, new_key};

/// The body of `POST /v2/agents/sessions`: creates a session.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct CreateSession {
    /// The name of the agent the session runs.
    pub agent_name: String,
    /// The idempotency key of the create call, sent as given; when `None`,
    /// one UUID v4 is generated per call and resent identically on every
    /// retry attempt.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotency_key: Option<String>,
    /// The app context of the session; omitted from the body when `None` or
    /// JSON `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_context: Option<Value>,
    /// The session inputs keyed by input id; omitted from the body when
    /// `None` or JSON `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_inputs: Option<Value>,
    /// The permission policy of the session, sent as given; omitted from
    /// the body when `None` or JSON `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub permission_policy: Option<Value>,
    /// The caller-supplied metadata of the session, sent as given; omitted
    /// from the body when `None` or JSON `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Value>,
    /// The agent settings of the session, sent as given; omitted from the
    /// body when `None` or JSON `null`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_settings: Option<Value>,
}

impl CreateSession {
    /// The wire body: `agent_name`, `idempotency_key`, `session_protocol`
    /// `"session_v1"`, then the set optional fields — never a JSON `null`.
    pub(crate) fn body(&self) -> Value {
        let key = self.idempotency_key.clone().unwrap_or_else(new_key);
        let mut body = Map::new();
        body.insert(
            "agent_name".to_owned(),
            Value::String(self.agent_name.clone()),
        );
        body.insert("idempotency_key".to_owned(), Value::String(key));
        body.insert("session_protocol".to_owned(), json!(SESSION_PROTOCOL));
        if let Some(value) = &self.app_context
            && !value.is_null()
        {
            body.insert("app_context".to_owned(), value.clone());
        }
        if let Some(value) = &self.session_inputs
            && !value.is_null()
        {
            body.insert("session_inputs".to_owned(), value.clone());
        }
        if let Some(value) = &self.permission_policy
            && !value.is_null()
        {
            body.insert("permission_policy".to_owned(), value.clone());
        }
        if let Some(value) = &self.metadata
            && !value.is_null()
        {
            body.insert("metadata".to_owned(), value.clone());
        }
        if let Some(value) = &self.agent_settings
            && !value.is_null()
        {
            body.insert("agent_settings".to_owned(), value.clone());
        }
        Value::Object(body)
    }
}

/// The body of `POST /v2/agents/sessions/{id}/metadata`: an RFC 7396 JSON
/// Merge Patch applied to the session's caller-supplied metadata. Listed
/// keys are set (nested objects merge recursively), `null` removes a key,
/// unlisted keys stay unchanged, and `{}` is a no-op.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpdateSessionMetadata {
    /// The merge patch to apply to the session's metadata.
    pub metadata: Value,
}

impl UpdateSessionMetadata {
    /// A new metadata update carrying `metadata` as the merge patch.
    #[must_use]
    pub fn new(metadata: Value) -> Self {
        Self { metadata }
    }

    /// The wire body: `{"metadata": ...}`, the patch sent verbatim.
    pub(crate) fn body(&self) -> Value {
        json!({ "metadata": self.metadata })
    }
}

/// The query of `GET /v2/agents/sessions`: only the set fields are sent.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ListSessions {
    /// The maximum number of sessions in the page.
    pub limit: Option<u32>,
    /// The cursor of the previous page.
    pub cursor: Option<String>,
    /// Whether archived sessions are included (`true`/`false` on the wire).
    pub include_archived: Option<bool>,
}

/// A command submitted to `POST /v2/agents/sessions/{id}/commands`: a
/// message, an interrupt or a cancel. Opaque — build it with
/// [`SessionCommand::message`], [`SessionCommand::interrupt`] or
/// [`SessionCommand::cancel`] and the `command_id`/`expected_turn_id`
/// modifiers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCommand {
    kind: Kind,
    command_id: Option<String>,
    expected_turn_id: Option<String>,
}

/// The command variant.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Kind {
    /// A user message with one text part.
    Message { text: String },
    /// Interrupt the running turn.
    Interrupt,
    /// Cancel the session.
    Cancel,
}

impl SessionCommand {
    /// A `message` command carrying one text part.
    #[must_use]
    pub fn message(text: impl Into<String>) -> Self {
        Self {
            kind: Kind::Message { text: text.into() },
            command_id: None,
            expected_turn_id: None,
        }
    }

    /// An `interrupt_session` command.
    #[must_use]
    pub fn interrupt() -> Self {
        Self {
            kind: Kind::Interrupt,
            command_id: None,
            expected_turn_id: None,
        }
    }

    /// A `cancel_session` command.
    #[must_use]
    pub fn cancel() -> Self {
        Self {
            kind: Kind::Cancel,
            command_id: None,
            expected_turn_id: None,
        }
    }

    /// Sets the caller-owned `command_id`, sent as given; when unset, one
    /// UUID v4 is generated per call and resent identically on every retry
    /// attempt.
    #[must_use]
    pub fn command_id(mut self, id: impl Into<String>) -> Self {
        self.command_id = Some(id.into());
        self
    }

    /// Adds `expected_turn_id` to the command body.
    #[must_use]
    pub fn expected_turn_id(mut self, id: impl Into<String>) -> Self {
        self.expected_turn_id = Some(id.into());
        self
    }

    /// The wire body; the `command_id` is the caller's or a fresh UUID v4.
    /// No value in the body is JSON `null`.
    pub(crate) fn body(&self) -> Value {
        let command_id = self.command_id.clone().unwrap_or_else(new_key);
        let mut body = Map::new();
        match &self.kind {
            Kind::Message { text } => {
                body.insert("type".to_owned(), json!("message"));
                body.insert("command_id".to_owned(), json!(command_id));
                body.insert("source".to_owned(), json!(COMMAND_SOURCE));
                body.insert(
                    "message".to_owned(),
                    json!({
                        "role": "user",
                        "parts": [{ "type": "text", "text": text }],
                    }),
                );
            }
            Kind::Interrupt => {
                body.insert("type".to_owned(), json!("interrupt_session"));
                body.insert("command_id".to_owned(), json!(command_id));
                body.insert("source".to_owned(), json!(COMMAND_SOURCE));
                body.insert("reason".to_owned(), json!("interrupt requested"));
            }
            Kind::Cancel => {
                body.insert("type".to_owned(), json!("cancel_session"));
                body.insert("command_id".to_owned(), json!(command_id));
                body.insert("source".to_owned(), json!(COMMAND_SOURCE));
                body.insert("reason".to_owned(), json!("cancel requested"));
            }
        }
        if let Some(turn) = &self.expected_turn_id {
            body.insert("expected_turn_id".to_owned(), json!(turn));
        }
        Value::Object(body)
    }
}

/// A message sent to `POST /v2/agents/sessions/{id}/message/send`. Opaque —
/// build it with [`SendMessage::text`] and optionally
/// [`SendMessage::idempotency_key`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SendMessage {
    text: String,
    idempotency_key: Option<String>,
}

impl SendMessage {
    /// A text message.
    #[must_use]
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            idempotency_key: None,
        }
    }

    /// Sets the caller-owned idempotency key, sent as given; when unset, one
    /// UUID v4 is generated per call and resent identically on every retry
    /// attempt.
    #[must_use]
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    /// The wire body (`camelCase` on the wire): `message`, `idempotencyKey`,
    /// `source`.
    pub(crate) fn body(&self) -> Value {
        let key = self.idempotency_key.clone().unwrap_or_else(new_key);
        json!({
            "message": [{ "type": "text", "text": self.text }],
            "idempotencyKey": key,
            "source": COMMAND_SOURCE,
        })
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "request tests pin the wire bodies"
)]
mod tests {
    use serde_json::{Value, json};

    use super::{CreateSession, SendMessage, SessionCommand};

    fn is_uuid_v4(s: &str) -> bool {
        let b = s.as_bytes();
        s.len() == 36
            && [8, 13, 18, 23].iter().all(|&i| b[i] == b'-')
            && b[14] == b'4'
            && s.chars()
                .filter(|c| *c != '-')
                .all(|c| c.is_ascii_hexdigit())
    }

    #[test]
    fn create_body_order_and_generated_key() {
        let body = CreateSession {
            agent_name: "a".to_owned(),
            ..CreateSession::default()
        }
        .body();
        let key = body["idempotency_key"].as_str().unwrap();
        assert!(is_uuid_v4(key), "{key}");
        // Key order is not a contract (no preserve_order): same keys, same
        // values, nothing dropped.
        assert_eq!(
            body,
            json!({"agent_name": "a", "idempotency_key": key, "session_protocol": "session_v1"})
        );
        assert_eq!(body["agent_name"], json!("a"));
        assert_eq!(body["session_protocol"], json!("session_v1"));
        assert!(body.as_object().unwrap().values().all(|v| !v.is_null()));
    }

    #[test]
    fn create_body_keeps_the_caller_key_and_omits_null_optionals() {
        let body = CreateSession {
            agent_name: "a".to_owned(),
            idempotency_key: Some("mine".to_owned()),
            app_context: Some(Value::Null),
            session_inputs: Some(json!({"in": 1})),
            ..CreateSession::default()
        }
        .body();
        // Key order is not a contract (no preserve_order): same keys, same
        // values, nothing dropped.
        assert_eq!(
            body,
            json!({
                "agent_name": "a",
                "idempotency_key": "mine",
                "session_protocol": "session_v1",
                "session_inputs": {"in": 1}
            })
        );
        assert_eq!(body["idempotency_key"], json!("mine"));
        assert_eq!(body["session_inputs"], json!({"in": 1}));
    }

    #[test]
    fn message_command_body() {
        let body = SessionCommand::message("hi").command_id("c1").body();
        assert_eq!(
            body,
            json!({
                "type": "message",
                "command_id": "c1",
                "source": "agents_sdk",
                "message": {"role": "user", "parts": [{"type": "text", "text": "hi"}]},
            })
        );
        let body = SessionCommand::message("hi")
            .command_id("c1")
            .expected_turn_id("t9")
            .body();
        assert_eq!(body["expected_turn_id"], json!("t9"));
        assert_eq!(body["type"], json!("message"));
    }

    #[test]
    fn interrupt_and_cancel_command_bodies() {
        let body = SessionCommand::interrupt()
            .command_id("i1")
            .expected_turn_id("t9")
            .body();
        assert_eq!(
            body,
            json!({
                "type": "interrupt_session",
                "command_id": "i1",
                "source": "agents_sdk",
                "reason": "interrupt requested",
                "expected_turn_id": "t9",
            })
        );
        let body = SessionCommand::cancel().body();
        assert_eq!(body["type"], json!("cancel_session"));
        assert_eq!(body["reason"], json!("cancel requested"));
        let key = body["command_id"].as_str().unwrap();
        assert!(is_uuid_v4(key), "{key}");
    }

    #[test]
    fn send_message_body_is_camel_case() {
        let body = SendMessage::text("hi").body();
        let key = body["idempotencyKey"].as_str().unwrap();
        assert!(is_uuid_v4(key), "{key}");
        // Key order is not a contract (no preserve_order): same keys, same
        // values, nothing dropped.
        assert_eq!(
            body,
            json!({
                "message": [{ "type": "text", "text": "hi" }],
                "idempotencyKey": key,
                "source": "agents_sdk"
            })
        );
        assert_eq!(body["message"], json!([{ "type": "text", "text": "hi" }]));
        assert_eq!(body["source"], json!("agents_sdk"));
        let body = SendMessage::text("hi").idempotency_key("k1").body();
        assert_eq!(body["idempotencyKey"], json!("k1"));
    }
}
