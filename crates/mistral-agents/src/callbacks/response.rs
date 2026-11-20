//! The response types of the callback endpoints. All are lenient: the ids
//! are `String`s that decode to an empty string when missing or `null`,
//! every other field is an `Option` or a container with a default, so a
//! missing or `null` field never fails decoding while a present field of
//! the wrong type is a decode error; unknown fields are kept in `extra`.
//! The tree types also serialise, omitting the `None` fields and flattening
//! `extra`, so a decoded object without explicit `null`s re-serialises
//! equal to the input.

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

/// The open callbacks of a session and its descendants: the body of `GET
/// /v2/agents/sessions/{id}/callbacks` and the `data` of each
/// `/callbacks/stream` frame.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CallbacksTree {
    /// The session id; decodes to an empty string when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub session_id: String,
    /// The open callbacks; empty when missing or `null`.
    #[serde(default, deserialize_with = "null_to_default")]
    pub callbacks: Vec<TreeCallback>,
    /// Every other field of the tree object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One open callback of a [`CallbacksTree`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TreeCallback {
    /// The session the callback belongs to; decodes to an empty string when
    /// missing or `null`, and is always serialised.
    #[serde(default, deserialize_with = "null_to_default")]
    pub session_id: String,
    /// The parent session, when the callback belongs to a subagent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_session_id: Option<String>,
    /// The path of the agent within the session.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_path: Option<String>,
    /// The callback itself.
    #[serde(default, deserialize_with = "null_to_default")]
    pub callback: SessionCallback,
    /// Every other field of the callback entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The callback itself: a flat lenient struct with an open `kind`; every
/// kind-specific field stays in `extra`, so the whole object re-serialises
/// unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionCallback {
    /// The callback id; decodes to an empty string when missing or `null`,
    /// and is always serialised.
    #[serde(default, deserialize_with = "null_to_default")]
    pub id: String,
    /// The kind of the callback.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<CallbackKind>,
    /// The turn the callback belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<String>,
    /// Every kind-specific field of the callback.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The kind of a [`SessionCallback`], `snake_case` on the wire. An open
/// enum: a kind this crate does not know decodes as [`CallbackKind::Unknown`]
/// carrying the wire string, and round-trips unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallbackKind {
    /// `"approval"`.
    Approval,
    /// `"user_input"`.
    UserInput,
    /// `"auth"`.
    Auth,
    /// `"client_tool"`.
    ClientTool,
    /// `"client_hook"`.
    ClientHook,
    /// `"execute_code"`.
    ExecuteCode,
    /// `"start_subagent"`.
    StartSubagent,
    /// Any other kind string.
    Unknown(String),
}

impl CallbackKind {
    /// The wire string of this kind.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Approval => "approval",
            Self::UserInput => "user_input",
            Self::Auth => "auth",
            Self::ClientTool => "client_tool",
            Self::ClientHook => "client_hook",
            Self::ExecuteCode => "execute_code",
            Self::StartSubagent => "start_subagent",
            Self::Unknown(text) => text,
        }
    }
}

impl<'de> Deserialize<'de> for CallbackKind {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "approval" => Self::Approval,
            "user_input" => Self::UserInput,
            "auth" => Self::Auth,
            "client_tool" => Self::ClientTool,
            "client_hook" => Self::ClientHook,
            "execute_code" => Self::ExecuteCode,
            "start_subagent" => Self::StartSubagent,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

impl Serialize for CallbackKind {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The acknowledgement of `POST /v2/agents/sessions/{id}/callbacks/{callback_id}`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct CallbackAck {
    /// The session the callback belonged to.
    pub agent_session_id: Option<String>,
    /// The callback that was answered.
    pub callback_id: Option<String>,
    /// Every other field of the acknowledgement object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
