//! The triggers endpoints, mirroring `mistralai/client/triggers.py`:
//! `POST /v1/triggers`, `GET /v1/triggers`, `GET/DELETE
//! /v1/triggers/{trigger_id}` and `GET
//! /v1/triggers/{trigger_id}/events`. The methods hang off
//! [`Workflows`](crate::control_plane::Workflows) and go through
//! [`mistral_api::Client::send`].

pub mod types;

use mistral_api::{Error, Nullable, RawRequest, RequestOptions};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::control_plane::Workflows;

pub use types::{
    CreateTrigger, ListTriggerEvents, ListTriggers, OwnerType, Trigger, TriggerEvent,
    TriggerEventList, TriggerState,
};

/// The `/v1/triggers` path prefix.
const PATH: &str = "/v1/triggers";

const CREATE_TYPED_KEYS: [&str; 6] = [
    "event_source_id",
    "handler",
    "action",
    "filters",
    "owner_type",
    "title",
];

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str, field: &'static str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig { field });
    }
    let mut out = String::with_capacity(segment.len());
    for byte in segment.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push('%');
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0F)]));
        }
    }
    Ok(out)
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Serialises a request body, rejecting an `extra` key that names a typed
/// field of the request.
fn build_body<T: Serialize>(
    req: &T,
    extra: &Map<String, Value>,
    typed: &[&str],
) -> Result<Value, Error> {
    if extra.keys().any(|key| typed.contains(&key.as_str())) {
        return Err(Error::InvalidConfig { field: "extra" });
    }
    serde_json::to_value(req).map_err(|source| Error::Decode { source })
}

/// Appends the `Nullable` query pair when it carries a value.
fn nullable_query(request: RawRequest, key: &str, value: &Nullable<String>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value),
        Nullable::Absent | Nullable::Null => request,
    }
}

impl Workflows {
    /// Creates one trigger (`POST /v1/triggers`, 201).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with the create
    /// typed keys and a 2xx body that is not a JSON object of the trigger
    /// shape mapped to [`Error::Decode`].
    pub async fn create_trigger(
        &self,
        req: &CreateTrigger,
        opts: &RequestOptions,
    ) -> Result<Trigger, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists triggers (`GET /v1/triggers`), decoded as a JSON array of
    /// [`Trigger`]s.
    ///
    /// # Errors
    ///
    /// As in [`Workflows::create_trigger`], without the typed keys.
    pub async fn list_triggers(
        &self,
        query: &ListTriggers,
        opts: &RequestOptions,
    ) -> Result<Vec<Trigger>, Error> {
        let mut request = RawRequest::get(PATH);
        request = nullable_query(request, "handler", &query.handler);
        request = nullable_query(request, "primitive_id", &query.primitive_id);
        request = nullable_query(request, "event_source_id", &query.event_source_id);
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one trigger (`GET /v1/triggers/{trigger_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `trigger_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Workflows::create_trigger`].
    pub async fn get_trigger(
        &self,
        trigger_id: &str,
        opts: &RequestOptions,
    ) -> Result<Trigger, Error> {
        let id = encode_segment(trigger_id, "trigger_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one trigger (`DELETE /v1/triggers/{trigger_id}`, 204).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_trigger`].
    pub async fn delete_trigger(
        &self,
        trigger_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(trigger_id, "trigger_id")?;
        self.client()
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        Ok(())
    }

    /// Lists the events of one trigger (`GET
    /// /v1/triggers/{trigger_id}/events`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_trigger`].
    pub async fn list_trigger_events(
        &self,
        trigger_id: &str,
        query: &ListTriggerEvents,
        opts: &RequestOptions,
    ) -> Result<TriggerEventList, Error> {
        let id = encode_segment(trigger_id, "trigger_id")?;
        let mut request = RawRequest::get(format!("{PATH}/{id}/events"));
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }
}

impl Workflows {
    /// Activates one trigger (`POST /v1/triggers/{trigger_id}/activate`,
    /// no body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `trigger_id` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`mistral_api::Client::send`], with a 2xx body that is not a JSON
    /// object of the trigger shape mapped to [`Error::Decode`].
    pub async fn activate_trigger(
        &self,
        trigger_id: &str,
        opts: &RequestOptions,
    ) -> Result<Trigger, Error> {
        let id = encode_segment(trigger_id, "trigger_id")?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/activate"), Value::Null);
        request.body = mistral_api::RawBody::Empty;
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }

    /// Deactivates one trigger (`POST
    /// /v1/triggers/{trigger_id}/deactivate`, no body).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::activate_trigger`].
    pub async fn deactivate_trigger(
        &self,
        trigger_id: &str,
        opts: &RequestOptions,
    ) -> Result<Trigger, Error> {
        let id = encode_segment(trigger_id, "trigger_id")?;
        let mut request = RawRequest::post_json(format!("{PATH}/{id}/deactivate"), Value::Null);
        request.body = mistral_api::RawBody::Empty;
        let response = self.client().send(request, opts).await?;
        decode(&response.body)
    }
}
