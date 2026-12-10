//! The request types of the uploads endpoints.

use serde_json::{Map, Value};

use crate::sessions::new_key;

/// The body of `POST /v2/agents/uploads`: reserves an upload owned by the
/// caller. The reserved `mime_type` and `size_bytes` are sent again as the
/// content PUT's `Content-Type` and `Content-Length`.
#[derive(Clone, Debug, PartialEq)]
pub struct RequestUpload {
    /// The file name.
    pub name: String,
    /// The MIME type of the content.
    pub mime_type: String,
    /// The exact byte length of the content.
    pub size_bytes: u64,
    /// The idempotency key of the reservation, sent as given; when `None`,
    /// one UUID v4 is generated per call.
    pub idempotency_key: Option<String>,
}

impl RequestUpload {
    /// A reservation for `name` of `size_bytes` bytes of `mime_type`; the
    /// idempotency key is generated per call.
    #[must_use]
    pub fn new(name: impl Into<String>, mime_type: impl Into<String>, size_bytes: u64) -> Self {
        Self {
            name: name.into(),
            mime_type: mime_type.into(),
            size_bytes,
            idempotency_key: None,
        }
    }

    /// Sets the caller-owned idempotency key, sent as given; when unset, one
    /// UUID v4 is generated per call.
    #[must_use]
    pub fn idempotency_key(mut self, key: impl Into<String>) -> Self {
        self.idempotency_key = Some(key.into());
        self
    }

    /// The wire body: `name`, `mime_type`, `size_bytes`, `idempotency_key`.
    pub(crate) fn body(&self) -> Value {
        let key = self.idempotency_key.clone().unwrap_or_else(new_key);
        let mut body = Map::new();
        body.insert("name".to_owned(), Value::String(self.name.clone()));
        body.insert(
            "mime_type".to_owned(),
            Value::String(self.mime_type.clone()),
        );
        body.insert("size_bytes".to_owned(), Value::from(self.size_bytes));
        body.insert("idempotency_key".to_owned(), Value::String(key));
        Value::Object(body)
    }
}
