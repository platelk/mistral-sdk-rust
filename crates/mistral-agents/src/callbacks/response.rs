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

/// Takes `key` out of `extra` as a string, when present and a string.
fn take_str(extra: &mut Map<String, Value>, key: &str) -> Option<String> {
    extra
        .remove(key)
        .and_then(|value| value.as_str().map(str::to_owned))
}

/// Takes `key` out of `extra` as a JSON value, when present and not `null`.
fn take_value(extra: &mut Map<String, Value>, key: &str) -> Option<Value> {
    extra.remove(key).filter(|value| !value.is_null())
}

impl SessionCallback {
    /// The typed view of this callback when its kind is `approval`;
    /// `None` for any other kind. The typed fields are taken out of
    /// [`SessionCallback::extra`], the rest stays there.
    #[must_use]
    pub fn as_approval(&self) -> Option<ApprovalCallback> {
        if self.kind != Some(CallbackKind::Approval) {
            return None;
        }
        let mut extra = self.extra.clone();
        Some(ApprovalCallback {
            id: self.id.clone(),
            turn_id: self.turn_id.clone(),
            tool_call_id: take_str(&mut extra, "tool_call_id"),
            tool_id: take_str(&mut extra, "tool_id"),
            name: take_str(&mut extra, "name"),
            tool_kind: take_str(&mut extra, "tool_kind"),
            title: take_str(&mut extra, "title"),
            description: take_str(&mut extra, "description"),
            input: take_value(&mut extra, "input"),
            extra,
        })
    }

    /// The typed view of this callback when its kind is `auth`; `None` for
    /// any other kind. The typed fields are taken out of
    /// [`SessionCallback::extra`], the rest stays there.
    #[must_use]
    pub fn as_auth(&self) -> Option<AuthCallback> {
        if self.kind != Some(CallbackKind::Auth) {
            return None;
        }
        let mut extra = self.extra.clone();
        let requests = extra
            .remove("requests")
            .and_then(|value| value.as_array().cloned())
            .unwrap_or_default()
            .into_iter()
            .map(AuthRequest::from_value)
            .collect();
        Some(AuthCallback {
            id: self.id.clone(),
            turn_id: self.turn_id.clone(),
            tool_call_id: take_str(&mut extra, "tool_call_id"),
            requests,
            reason: take_str(&mut extra, "reason"),
            extra,
        })
    }
}

/// The typed view of an `approval` [`SessionCallback`]: a tool call the
/// agent asks the user to approve. Answer it with
/// [`CallbackResult::approval`](super::CallbackResult::approval).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ApprovalCallback {
    /// The callback id.
    pub id: String,
    /// The turn the callback belongs to.
    pub turn_id: Option<String>,
    /// The model's tool call that asked for the approval.
    pub tool_call_id: Option<String>,
    /// The stable permission tool identity, when known.
    pub tool_id: Option<String>,
    /// The model-visible tool name, when known.
    pub name: Option<String>,
    /// Where the tool comes from, when known.
    pub tool_kind: Option<String>,
    /// The human-facing title of the approval.
    pub title: Option<String>,
    /// The human-facing description of the approval.
    pub description: Option<String>,
    /// The tool input the model wants to run.
    pub input: Option<Value>,
    /// Every other field of the callback (`tool_description`,
    /// `input_schema`, `output_schema`, `tool_annotations`,
    /// `tool_definition`, `tool_source`, `hook`, ...).
    pub extra: Map<String, Value>,
}

/// The typed view of an `auth` [`SessionCallback`]: the agent asks the user
/// to sign in to one or more sources. Answer it with
/// [`CallbackResult::auth`](super::CallbackResult::auth).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthCallback {
    /// The callback id.
    pub id: String,
    /// The turn the callback belongs to.
    pub turn_id: Option<String>,
    /// The model's tool call that asked for the sign-in.
    pub tool_call_id: Option<String>,
    /// The sources the user is asked to sign in to.
    pub requests: Vec<AuthRequest>,
    /// Why the agent needs the sign-in, when it says.
    pub reason: Option<String>,
    /// Every other field of the callback.
    pub extra: Map<String, Value>,
}

/// One source an [`AuthCallback`] asks the user to sign in to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AuthRequest {
    /// `"connector"` or `"mcp"`, when known.
    pub source: Option<String>,
    /// The connector id, or the MCP source name.
    pub id: Option<String>,
    /// The display name; the id when the opener does not know a name.
    pub name: Option<String>,
    /// `"connect"`, or `"reconnect"` to sign in again.
    pub mode: Option<String>,
    /// Every other field of the request.
    pub extra: Map<String, Value>,
}

impl AuthRequest {
    /// The typed view of one `requests` entry of an [`AuthCallback`].
    fn from_value(value: Value) -> Self {
        let mut extra = match value {
            Value::Object(map) => map,
            other => {
                let mut map = Map::new();
                map.insert("value".to_owned(), other);
                return Self {
                    extra: map,
                    ..Self::default()
                };
            }
        };
        Self {
            source: take_str(&mut extra, "source"),
            id: take_str(&mut extra, "id"),
            name: take_str(&mut extra, "name"),
            mode: take_str(&mut extra, "mode"),
            extra,
        }
    }
}
