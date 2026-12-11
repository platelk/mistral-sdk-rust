//! Deferred tool calls: a port of client-python `extra/run/deferred.py` and
//! the `Deferred*` types of `extra/exceptions.py`.
//!
//! When a tool call needs confirmation (client-side
//! [`DeferralReason::ConfirmationRequired`]) or was deferred server-side
//! ([`DeferralReason::ServerSideConfirmationRequired`], `confirmation_status:
//! "pending"`), the run stops with [`RunError::Deferred`]. The caller
//! answers with [`DeferredToolCallResponse`]s passed back as run inputs;
//! [`process_deferred_responses`] turns them into function results
//! (confirmations execute the tool, rejections become result entries) and
//! server-side confirmations (`allow`/`deny`).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use mistral_api::Nullable;

use crate::{Confirmation, Entry, FunctionCallEntry, FunctionResultEntry, ToolCallConfirmation};

use super::context::RunContext;
use super::error::RunError;

/// Why a tool call was deferred (Python `DeferralReason`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeferralReason {
    /// Client-side confirmation required: `"confirmation_required"`.
    ConfirmationRequired,
    /// Server-side confirmation required:
    /// `"server_side_confirmation_required"`.
    ServerSideConfirmationRequired,
    /// Any other value, kept as is.
    Unknown(String),
}

impl DeferralReason {
    fn as_str(&self) -> &str {
        match self {
            Self::ConfirmationRequired => "confirmation_required",
            Self::ServerSideConfirmationRequired => "server_side_confirmation_required",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for DeferralReason {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for DeferralReason {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "confirmation_required" => Self::ConfirmationRequired,
            "server_side_confirmation_required" => Self::ServerSideConfirmationRequired,
            _ => Self::Unknown(value),
        })
    }
}

/// A confirmation of a deferred tool call (Python
/// `DeferredToolCallConfirmation`): execute the tool, optionally with
/// overridden arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredToolCallConfirmation {
    /// The id of the tool call being confirmed.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The original function call.
    pub function_call: FunctionCallEntry,
    /// Arguments merged over the original ones, if any.
    pub override_args: Option<Map<String, Value>>,
    /// Why the call was deferred; defaults to client-side confirmation.
    pub deferral_reason: Option<DeferralReason>,
}

/// A rejection of a deferred tool call (Python
/// `DeferredToolCallRejection`): the tool is not executed.
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredToolCallRejection {
    /// The id of the tool call being rejected.
    pub tool_call_id: String,
    /// The rejection message, sent back as the function result.
    pub message: String,
    /// Why the call was deferred.
    pub deferral_reason: Option<DeferralReason>,
}

/// An answer to a deferred tool call, passed back as a run input (Python
/// `DeferredToolCallResponse`).
#[derive(Clone, Debug, PartialEq)]
pub enum DeferredToolCallResponse {
    /// Confirm (execute) the call.
    Confirmation(DeferredToolCallConfirmation),
    /// Reject the call.
    Rejection(DeferredToolCallRejection),
}

/// A tool call that is waiting for confirmation (Python
/// `DeferredToolCallEntry`), carried by [`RunError::Deferred`].
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredToolCallEntry {
    /// The id of the tool call.
    pub tool_call_id: String,
    /// The tool name.
    pub tool_name: String,
    /// The call arguments.
    pub arguments: Value,
    /// Why the call was deferred.
    pub reason: DeferralReason,
    /// Free-form metadata.
    pub metadata: Map<String, Value>,
    /// The original function call.
    pub function_call: FunctionCallEntry,
}

impl DeferredToolCallEntry {
    /// Builds the entry of a deferred function call (Python
    /// `DeferredToolCallEntry(function_call, reason=...)`).
    #[must_use]
    pub fn new(function_call: FunctionCallEntry, reason: DeferralReason) -> Self {
        Self {
            tool_call_id: function_call.tool_call_id.clone().unwrap_or_default(),
            tool_name: function_call.name.clone().unwrap_or_default(),
            arguments: function_call.arguments.clone().unwrap_or(Value::Null),
            reason,
            metadata: Map::new(),
            function_call,
        }
    }
}

/// The payload of [`RunError::Deferred`] (Python
/// `DeferredToolCallsException`): the deferred calls plus everything the
/// run produced so far.
#[derive(Clone, Debug, PartialEq)]
pub struct DeferredToolCalls {
    /// The conversation the run is in.
    pub conversation_id: Option<String>,
    /// The calls waiting for confirmation.
    pub deferred: Vec<DeferredToolCallEntry>,
    /// The output entries produced before the deferral.
    pub output_entries: Vec<Entry>,
    /// The results of the calls that were executed before the deferral.
    pub executed_results: Vec<FunctionResultEntry>,
}

/// Whether a function call was deferred server-side (Python
/// `_is_server_deferred`): `confirmation_status == "pending"`.
#[must_use]
pub fn is_server_deferred(function_call: &FunctionCallEntry) -> bool {
    matches!(
        &function_call.confirmation_status,
        Nullable::Value(status) if status == "pending"
    )
}

/// Processes deferred responses passed back as run inputs (Python
/// `_process_deferred_responses`): confirmations of client-side deferrals
/// execute the tool through the context, rejections become function result
/// entries, and server-side deferrals become `allow`/`deny`
/// [`ToolCallConfirmation`]s sent with the next append.
///
/// # Errors
///
/// [`RunError::ToolNotRegistered`] when a confirmed tool is not registered
/// in the context, or any [`RunError`] of tool execution.
pub async fn process_deferred_responses(
    run_ctx: &RunContext,
    responses: &[DeferredToolCallResponse],
) -> Result<(Vec<Entry>, Option<Vec<ToolCallConfirmation>>), RunError> {
    let mut results: Vec<Entry> = Vec::new();
    let mut tool_confirmations: Vec<ToolCallConfirmation> = Vec::new();
    let mut confirmation_tasks: Vec<(String, String, FunctionCallEntry)> = Vec::new();

    for response in responses {
        match response {
            DeferredToolCallResponse::Confirmation(confirmation) => {
                let reason = confirmation
                    .deferral_reason
                    .clone()
                    .unwrap_or(DeferralReason::ConfirmationRequired);
                if reason == DeferralReason::ServerSideConfirmationRequired {
                    tool_confirmations.push(ToolCallConfirmation {
                        tool_call_id: confirmation.tool_call_id.clone(),
                        confirmation: Confirmation::Allow,
                        extra: Map::new(),
                    });
                } else {
                    let mut function_call = confirmation.function_call.clone();
                    if let Some(override_args) = &confirmation.override_args {
                        let original = match &function_call.arguments {
                            Some(Value::String(raw)) => {
                                serde_json::from_str::<Map<String, Value>>(raw)
                                    .unwrap_or_else(|_| Map::new())
                            }
                            Some(Value::Object(map)) => map.clone(),
                            _ => Map::new(),
                        };
                        let mut merged = original;
                        for (key, value) in override_args {
                            merged.insert(key.clone(), value.clone());
                        }
                        function_call.arguments = Some(Value::String(
                            serde_json::to_string(&merged).unwrap_or_default(),
                        ));
                    }
                    confirmation_tasks.push((
                        confirmation.tool_call_id.clone(),
                        confirmation.tool_name.clone(),
                        function_call,
                    ));
                }
            }
            DeferredToolCallResponse::Rejection(rejection) => {
                let reason = rejection
                    .deferral_reason
                    .clone()
                    .unwrap_or(DeferralReason::ConfirmationRequired);
                if reason == DeferralReason::ServerSideConfirmationRequired {
                    tool_confirmations.push(ToolCallConfirmation {
                        tool_call_id: rejection.tool_call_id.clone(),
                        confirmation: Confirmation::Deny,
                        extra: Map::new(),
                    });
                } else {
                    results.push(Entry::FunctionResult(FunctionResultEntry {
                        tool_call_id: Some(rejection.tool_call_id.clone()),
                        result: Some(rejection.message.clone()),
                        ..Default::default()
                    }));
                }
            }
        }
    }

    for (tool_call_id, tool_name, function_call) in confirmation_tasks {
        let task_results = run_ctx.execute_function_calls(&[function_call]).await?;
        match task_results.into_iter().next() {
            Some(result) => results.push(Entry::FunctionResult(result)),
            None => return Err(RunError::ToolNotRegistered { name: tool_name }),
        }
        let _ = tool_call_id;
    }

    let confirmations = if tool_confirmations.is_empty() {
        None
    } else {
        Some(tool_confirmations)
    };
    Ok((results, confirmations))
}
