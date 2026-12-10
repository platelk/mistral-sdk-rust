//! The request types of the callback submit endpoint: the opaque
//! [`CallbackResult`] and the typed answers of approval and auth callbacks.

use serde::Serialize;
use serde_json::{Map, Value, json};

/// A result submitted for one callback with
/// [`Callbacks::submit`](super::Callbacks::submit). Opaque — build it with
/// [`CallbackResult::completed`], [`CallbackResult::failed`] or
/// [`CallbackResult::raw`], and set the input with
/// [`CallbackResult::input`].
#[derive(Clone, Debug, PartialEq)]
pub struct CallbackResult {
    kind: Kind,
}

/// The result variant.
#[derive(Clone, Debug, PartialEq)]
enum Kind {
    /// A completed result carrying `value` and the `input`.
    Completed { value: Value, input: Value },
    /// A failed result carrying the `error` and the `input`.
    Failed { error: String, input: Value },
    /// A raw result, sent verbatim.
    Raw(Value),
}

impl CallbackResult {
    /// A completed result carrying `value`; `Value::Null` is sent as `{}`.
    #[must_use]
    pub fn completed(value: Value) -> Self {
        Self {
            kind: Kind::Completed {
                value,
                input: Value::Object(Map::new()),
            },
        }
    }

    /// A failed result carrying `error`.
    #[must_use]
    pub fn failed(error: impl Into<String>) -> Self {
        Self {
            kind: Kind::Failed {
                error: error.into(),
                input: Value::Object(Map::new()),
            },
        }
    }

    /// Sets the `input` of a completed or failed result; the last call wins.
    /// Ignored by [`CallbackResult::raw`].
    #[must_use]
    pub fn input(mut self, input: Value) -> Self {
        match &mut self.kind {
            Kind::Completed { input: slot, .. } | Kind::Failed { input: slot, .. } => {
                *slot = input;
            }
            Kind::Raw(_) => {}
        }
        self
    }

    /// A raw result, sent as `{"result": result}` verbatim.
    #[must_use]
    pub fn raw(result: Value) -> Self {
        Self {
            kind: Kind::Raw(result),
        }
    }

    /// A completed result answering an approval callback with `answer`:
    /// the answer is the result's `output.value`.
    #[must_use]
    pub fn approval(answer: &ApprovalAnswer) -> Self {
        Self::completed(serde_json::to_value(answer).unwrap_or(Value::Null))
    }

    /// A completed result answering an auth callback with `result`: the
    /// result is the callback answer's `output.value`.
    #[must_use]
    pub fn auth(result: &AuthResult) -> Self {
        Self::completed(serde_json::to_value(result).unwrap_or(Value::Null))
    }

    /// The wire body; `callback_id` is the id as given, not encoded.
    pub(crate) fn body(&self, callback_id: &str) -> Value {
        match &self.kind {
            Kind::Completed { value, input } => json!({
                "result": {
                    "type": "task_result",
                    "payload": {
                        "task_id": callback_id,
                        "result": {
                            "id": callback_id,
                            "input": input,
                            "output": {
                                "status": "completed",
                                "value": if value.is_null() { json!({}) } else { value.clone() },
                            },
                            "history": [],
                        },
                    },
                },
            }),
            Kind::Failed { error, input } => json!({
                "result": {
                    "type": "task_result",
                    "payload": {
                        "task_id": callback_id,
                        "result": {
                            "id": callback_id,
                            "input": input,
                            "output": {
                                "status": "failed",
                                "value": {},
                                "error": error,
                            },
                            "history": [],
                        },
                    },
                },
            }),
            Kind::Raw(result) => json!({ "result": result }),
        }
    }
}

/// The scope of an [`ApprovalAnswer::Allow`], `snake_case` on the wire.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalScope {
    /// `"once"`: this call only.
    #[default]
    Once,
    /// `"session"`: also matching calls — same tool, same input — for the
    /// rest of the session.
    Session,
}

/// The answer to an approval callback, tagged by `decision` on the wire:
/// `{"decision": "allow", "scope": "once" | "session"}` or
/// `{"decision": "deny", "reason": ...}` with `reason` omitted when `None`.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum ApprovalAnswer {
    /// Allow the call; `scope` is `"once"` unless set to
    /// [`ApprovalScope::Session`].
    Allow {
        /// The scope of the allow.
        scope: ApprovalScope,
    },
    /// Deny the call; `reason` is the text the model reads as the denied
    /// call's result, omitted when `None`.
    Deny {
        /// The deny reason.
        #[serde(skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
}

impl ApprovalAnswer {
    /// Allow this call once.
    #[must_use]
    pub fn allow() -> Self {
        Self::Allow {
            scope: ApprovalScope::Once,
        }
    }

    /// Allow this call and matching calls for the rest of the session.
    #[must_use]
    pub fn allow_session() -> Self {
        Self::Allow {
            scope: ApprovalScope::Session,
        }
    }

    /// Deny the call with `reason`.
    #[must_use]
    pub fn deny(reason: impl Into<String>) -> Self {
        Self::Deny {
            reason: Some(reason.into()),
        }
    }

    /// Deny the call without a reason.
    #[must_use]
    pub fn deny_without_reason() -> Self {
        Self::Deny { reason: None }
    }
}

/// The answer to an auth callback: the request ids the user connected or
/// denied, plus an optional instruction for the model. `next_steps` is
/// omitted from the wire when empty.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct AuthResult {
    /// The request ids the user connected.
    pub connected: Vec<String>,
    /// The request ids the user denied.
    pub denied: Vec<String>,
    /// Optional instruction for the model on how to continue.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub next_steps: String,
}

impl AuthResult {
    /// An empty answer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Marks the request `id` as connected.
    #[must_use]
    pub fn connect(mut self, id: impl Into<String>) -> Self {
        self.connected.push(id.into());
        self
    }

    /// Marks the request `id` as denied.
    #[must_use]
    pub fn deny(mut self, id: impl Into<String>) -> Self {
        self.denied.push(id.into());
        self
    }

    /// Sets the instruction for the model on how to continue.
    #[must_use]
    pub fn next_steps(mut self, steps: impl Into<String>) -> Self {
        self.next_steps = steps.into();
        self
    }
}
