//! The webhooks endpoints, mirroring `mistralai/client/webhooks.py`:
//! `GET/POST /v1/webhooks`, `GET/DELETE /v1/webhooks/{webhook_id}` and
//! `GET /v1/webhooks/{webhook_id}/signing-secret`. The methods hang off
//! [`Workflows`](crate::control_plane::Workflows) and go through
//! [`mistral_api::Client::send`].

pub mod types;
pub mod verify;

use mistral_api::{Error, RawRequest, RequestOptions};
use serde::Serialize;
use serde_json::{Map, Value};

use crate::control_plane::Workflows;

pub use types::{
    CreateWebhook, OwnerType, SignatureEncoding, SignatureHashAlgorithm, Webhook, WebhookProvider,
    WebhookSigningSecret,
};
pub use verify::{VerifyError, WebhookVerifier};

/// The `/v1/webhooks` path prefix.
const PATH: &str = "/v1/webhooks";

const CREATE_TYPED_KEYS: [&str; 19] = [
    "provider",
    "name",
    "owner_type",
    "description",
    "secret",
    "encryption_key",
    "url_verification_token",
    "expires_at",
    "signature_hash_algorithm",
    "signature_header_name",
    "validity_period_second",
    "signature_extractor_regex",
    "timestamp_extractor_regex",
    "timestamp_pattern",
    "signature_payload_pattern",
    "signature_encoding",
    "success_status_code",
    "event_type_pattern",
    "event_id_pattern",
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

impl Workflows {
    /// Lists webhooks (`GET /v1/webhooks`), decoded as a JSON array of
    /// [`Webhook`]s.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with a 2xx body
    /// that is not a JSON array of the webhook shape mapped to
    /// [`Error::Decode`].
    pub async fn list_webhooks(&self, opts: &RequestOptions) -> Result<Vec<Webhook>, Error> {
        let response = self.client().send(RawRequest::get(PATH), opts).await?;
        decode(&response.body)
    }

    /// Creates one webhook (`POST /v1/webhooks`, 201).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`mistral_api::Client::send`], with the create
    /// typed keys and a 2xx body that is not a JSON object of the webhook
    /// shape mapped to [`Error::Decode`].
    pub async fn create_webhook(
        &self,
        req: &CreateWebhook,
        opts: &RequestOptions,
    ) -> Result<Webhook, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client()
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one webhook (`GET /v1/webhooks/{webhook_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `webhook_id` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Workflows::create_webhook`].
    pub async fn get_webhook(
        &self,
        webhook_id: &str,
        opts: &RequestOptions,
    ) -> Result<Webhook, Error> {
        let id = encode_segment(webhook_id, "webhook_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one webhook (`DELETE /v1/webhooks/{webhook_id}`, 204).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_webhook`].
    pub async fn delete_webhook(
        &self,
        webhook_id: &str,
        opts: &RequestOptions,
    ) -> Result<(), Error> {
        let id = encode_segment(webhook_id, "webhook_id")?;
        self.client()
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        Ok(())
    }

    /// Gets the signing secret of one webhook (`GET
    /// /v1/webhooks/{webhook_id}/signing-secret`).
    ///
    /// # Errors
    ///
    /// As in [`Workflows::get_webhook`], with a 2xx body that is not a
    /// JSON object of the signing secret shape mapped to
    /// [`Error::Decode`].
    pub async fn get_webhook_signing_secret(
        &self,
        webhook_id: &str,
        opts: &RequestOptions,
    ) -> Result<WebhookSigningSecret, Error> {
        let id = encode_segment(webhook_id, "webhook_id")?;
        let response = self
            .client()
            .send(RawRequest::get(format!("{PATH}/{id}/signing-secret")), opts)
            .await?;
        decode(&response.body)
    }
}
