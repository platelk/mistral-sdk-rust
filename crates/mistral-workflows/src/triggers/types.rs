//! Wire types of the triggers endpoints (`/v1/triggers*`), mirroring
//! `mistralai/client/triggers.py`. Decoding is lenient: every field is
//! optional and unmodelled keys are kept in `extra` and re-serialised
//! unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

/// Serialises one enum variant as its wire string, keeping unknown values.
macro_rules! wire_string {
    ($name:ident, $($variant:ident => $wire:literal),+ $(,)?) => {
        impl $name {
            /// The wire string of this value.
            #[must_use]
            pub fn as_str(&self) -> &str {
                match self {
                    $(Self::$variant => $wire,)+
                    Self::Unknown(value) => value,
                }
            }
        }

        impl Serialize for $name {
            fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
            where
                S: Serializer,
            {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Ok(match value.as_str() {
                    $($wire => Self::$variant,)+
                    _ => Self::Unknown(value),
                })
            }
        }
    };
}

/// The owner type of a trigger (`TriggersOwnerType`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnerType {
    /// `"workspace"`.
    Workspace,
    /// `"user"`.
    User,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(OwnerType, Workspace => "workspace", User => "user");

/// The state of a trigger (`TriggerState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TriggerState {
    /// `"active"`.
    Active,
    /// `"deactivated_by_user"`.
    DeactivatedByUser,
    /// `"deactivated_after_repeated_failures"`.
    DeactivatedAfterRepeatedFailures,
    /// `"deactivated_by_mistral"`.
    DeactivatedByMistral,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    TriggerState,
    Active => "active",
    DeactivatedByUser => "deactivated_by_user",
    DeactivatedAfterRepeatedFailures => "deactivated_after_repeated_failures",
    DeactivatedByMistral => "deactivated_by_mistral",
);

/// The body of `POST /v1/triggers` (`CreateTrigger`); `action` is
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CreateTrigger {
    /// ID of the event source that fires this trigger.
    pub event_source_id: String,
    /// The handler type of the trigger.
    pub handler: String,
    /// The action the trigger runs.
    pub action: Value,
    /// `JMESPath` expression to filter events.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filters: Nullable<String>,
    /// The owner type of the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<OwnerType>,
    /// Human-readable title of the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One trigger (`Trigger`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trigger {
    /// The id of the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creator's user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    /// The customer id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub customer_id: Option<String>,
    /// The owner type of the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<OwnerType>,
    /// The event source (webhook) that fires the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_source: Option<Value>,
    /// The handler type of the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub handler: Option<String>,
    /// The action the trigger runs.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub action: Option<Value>,
    /// The `JMESPath` event filter.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub filters: Nullable<String>,
    /// The human-readable title.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    /// The state of the trigger.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<TriggerState>,
    /// Every other field of the trigger.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One trigger event (`TriggerEvent`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TriggerEvent {
    /// The event id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_id: Option<String>,
    /// The trigger id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trigger_id: Option<String>,
    /// The source id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// The status of the event.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// When the event was received (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub received_at: Option<String>,
    /// When the event was submitted (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub submitted_at: Nullable<String>,
    /// When the event triggered (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub triggered_at: Nullable<String>,
    /// The detail of the event.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub detail: Nullable<String>,
    /// The url of the event.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub url: Nullable<String>,
    /// Every other field of the event.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/triggers/{trigger_id}/events`
/// (`TriggerEventList`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TriggerEventList {
    /// The events.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<TriggerEvent>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The query of `GET /v1/triggers`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListTriggers {
    /// Filter by handler type.
    pub handler: Nullable<String>,
    /// Filter by primitive ID (workflow, agent, or app).
    pub primitive_id: Nullable<String>,
    /// Filter by event source ID (webhook id).
    pub event_source_id: Nullable<String>,
}

/// The query of `GET /v1/triggers/{trigger_id}/events`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListTriggerEvents {
    /// Maximum number of events to return.
    pub limit: Option<u32>,
}
