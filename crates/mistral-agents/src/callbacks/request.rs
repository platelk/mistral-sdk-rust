//! The request type of the callback submit endpoint.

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
