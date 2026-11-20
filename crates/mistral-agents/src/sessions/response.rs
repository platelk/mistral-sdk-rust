//! The response types of the sessions endpoints. All are lenient: every
//! field but the id is an `Option` (or `#[serde(default)]` for the id, the
//! `items`/`events`/`event` containers), so a missing field never fails
//! decoding, and unknown fields are kept in `extra`.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// Deserializes a `#[serde(default)]` field, mapping a JSON `null` to the
/// default as well: a missing field is handled by `#[serde(default)]`
/// itself, a present `null` becomes `None` here and so the default.
fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

/// A session as the API reports it.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Session {
    /// The session id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub agent_session_id: String,
    /// The name of the agent the session runs.
    pub agent_name: Option<String>,
    /// The caller-set title.
    pub title: Option<String>,
    /// The server-generated title.
    pub generated_title: Option<String>,
    /// The product status of the session.
    pub status: Option<SessionStatus>,
    /// When the session was archived, as an ISO 8601 string.
    pub archived_at: Option<String>,
    /// The sequence of the last inserted event.
    pub last_event_insert_seq: Option<i64>,
    /// When the session was created, as an ISO 8601 string.
    pub created_at: Option<String>,
    /// When the session was last updated, as an ISO 8601 string.
    pub updated_at: Option<String>,
    /// Every other field of the session object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The product status of a session, `snake_case` on the wire. An open enum:
/// a status this crate does not know decodes as [`SessionStatus::Unknown`]
/// carrying the wire string, and round-trips unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SessionStatus {
    /// `"starting"`.
    Starting,
    /// `"running"`.
    Running,
    /// `"waiting"`.
    Waiting,
    /// `"completed"`.
    Completed,
    /// `"failed"`.
    Failed,
    /// `"terminated"`.
    Terminated,
    /// Any other status string.
    Unknown(String),
}

impl SessionStatus {
    /// The wire string of this status.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Waiting => "waiting",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Terminated => "terminated",
            Self::Unknown(text) => text,
        }
    }
}

impl<'de> Deserialize<'de> for SessionStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "starting" => Self::Starting,
            "running" => Self::Running,
            "waiting" => Self::Waiting,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "terminated" => Self::Terminated,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

impl Serialize for SessionStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The response of `POST /v2/agents/sessions`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CreateSessionResponse {
    /// The created session.
    #[serde(default, deserialize_with = "null_to_default")]
    pub agent_session: Session,
    /// The initial turn, present only when the create carried one.
    pub initial_turn: Option<TurnRef>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A reference to a turn, only its id.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct TurnRef {
    /// The turn id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub id: String,
    /// Every other field of the turn object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of `GET /v2/agents/sessions`; the wire cursor field is `next`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SessionPage {
    /// The sessions of the page.
    #[serde(default, deserialize_with = "null_to_default")]
    pub items: Vec<Session>,
    /// The cursor of the next page, `null` or missing when there is none.
    #[serde(rename = "next")]
    pub next: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The acknowledgement of `POST /v2/agents/sessions/{id}/commands`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CommandAck {
    /// The session the command was applied to.
    pub agent_session_id: Option<String>,
    /// The id of the applied command.
    pub command_id: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST /v2/agents/sessions/{id}/message/send`;
/// `camelCase` on the wire.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct MessageSendResponse {
    /// The history entry id of the user message (`messageEntryId`).
    #[serde(rename = "messageEntryId")]
    pub message_entry_id: Option<String>,
    /// The id of the turn the message started or steered (`turnId`).
    #[serde(rename = "turnId")]
    pub turn_id: Option<String>,
    /// Whether the message steered the running turn.
    pub steered: Option<bool>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One observed controller event, in the history and in the SSE stream.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct SessionEvent {
    /// The event sequence, as a string; decodes to an empty string when
    /// missing or `null`. Resume the stream with `events(id, Some(sequence))`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub sequence: String,
    /// The event payload; decodes to JSON `null` when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub event: Value,
    /// Every other field of the event object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of `GET /v2/agents/sessions/{id}/events/history`; the wire
/// cursor field is `nextCursor`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct EventPage {
    /// The events of the page.
    #[serde(default, deserialize_with = "null_to_default")]
    pub events: Vec<SessionEvent>,
    /// The cursor of the next page (`nextCursor`), `null` or missing when
    /// there is none.
    #[serde(rename = "nextCursor")]
    pub next_cursor: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "response tests pin the lenient decoding rules"
)]
mod tests {
    use serde_json::{Value, json};

    use super::{EventPage, MessageSendResponse, Session, SessionStatus};

    #[test]
    fn session_status_round_trips() {
        for (wire, status) in [
            ("starting", SessionStatus::Starting),
            ("running", SessionStatus::Running),
            ("waiting", SessionStatus::Waiting),
            ("completed", SessionStatus::Completed),
            ("failed", SessionStatus::Failed),
            ("terminated", SessionStatus::Terminated),
            ("weird", SessionStatus::Unknown("weird".to_owned())),
        ] {
            let decoded: SessionStatus = serde_json::from_str(&json!(wire).to_string()).unwrap();
            assert_eq!(decoded, status);
            assert_eq!(
                serde_json::to_string(&status).unwrap(),
                json!(wire).to_string()
            );
        }
    }

    #[test]
    fn a_missing_id_decodes_empty_and_unknown_fields_are_kept() {
        let session: Session = serde_json::from_value(json!({
            "agent_name": "a",
            "principal": {"kind": "user"},
        }))
        .unwrap();
        assert_eq!(session.agent_session_id, "");
        assert_eq!(session.agent_name.as_deref(), Some("a"));
        assert_eq!(
            session.extra.get("principal"),
            Some(&json!({"kind": "user"}))
        );
    }

    #[test]
    fn a_wrong_typed_field_fails_decoding() {
        assert!(serde_json::from_value::<Session>(json!({"agent_session_id": 5})).is_err());
        assert!(serde_json::from_value::<Session>(json!({"last_event_insert_seq": "7"})).is_err());
        assert!(serde_json::from_value::<Session>(json!({"status": 3})).is_err());
        // A missing or null field decodes to the default.
        let session: Session =
            serde_json::from_value(json!({"agent_session_id": null, "title": null})).unwrap();
        assert_eq!(session.agent_session_id, "");
        assert!(session.title.is_none());
    }

    #[test]
    fn camel_case_and_next_cursor_wire_names() {
        let response: MessageSendResponse = serde_json::from_value(
            json!({"messageEntryId": "m1", "turnId": "t1", "steered": false, "x": 1}),
        )
        .unwrap();
        assert_eq!(response.message_entry_id.as_deref(), Some("m1"));
        assert_eq!(response.turn_id.as_deref(), Some("t1"));
        assert_eq!(response.steered, Some(false));
        assert_eq!(response.extra.get("x"), Some(&json!(1)));

        let page: EventPage = serde_json::from_value(json!({
            "events": [{"sequence": "9", "x": true}],
            "nextCursor": "9",
        }))
        .unwrap();
        assert_eq!(page.events[0].sequence, "9");
        assert_eq!(page.events[0].event, Value::Null);
        assert_eq!(page.events[0].extra.get("x"), Some(&json!(true)));
        assert_eq!(page.next_cursor.as_deref(), Some("9"));
    }
}
