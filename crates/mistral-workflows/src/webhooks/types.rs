//! Wire types of the webhooks endpoints (`/v1/webhooks*`), mirroring
//! `mistralai/client/webhooks.py`. Decoding is lenient: every field is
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

/// The owner type of a webhook (`TriggersOwnerType`).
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

/// The third-party provider of a webhook (`WebhookProvider`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WebhookProvider {
    /// `"slack"`.
    Slack,
    /// `"github"`.
    Github,
    /// `"notion"`.
    Notion,
    /// `"lucca"`.
    Lucca,
    /// `"linear"`.
    Linear,
    /// `"microsoft"`.
    Microsoft,
    /// `"ashby"`.
    Ashby,
    /// `"whatsapp"`.
    Whatsapp,
    /// `"rootly"`.
    Rootly,
    /// `"google_pubsub"`.
    GooglePubsub,
    /// `"gitlab"`.
    Gitlab,
    /// `"custom"`.
    Custom,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(
    WebhookProvider,
    Slack => "slack",
    Github => "github",
    Notion => "notion",
    Lucca => "lucca",
    Linear => "linear",
    Microsoft => "microsoft",
    Ashby => "ashby",
    Whatsapp => "whatsapp",
    Rootly => "rootly",
    GooglePubsub => "google_pubsub",
    Gitlab => "gitlab",
    Custom => "custom",
);

/// The hash algorithm of a webhook signature
/// (`WebhookSignatureHashAlgorithm`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureHashAlgorithm {
    /// `"sha256"`.
    Sha256,
    /// `"sha1"`.
    Sha1,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(SignatureHashAlgorithm, Sha256 => "sha256", Sha1 => "sha1");

/// The encoding of a webhook signature (`WebhookSignatureEncoding`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SignatureEncoding {
    /// `"hex"`.
    Hex,
    /// `"base64"`.
    Base64,
    /// Any other value, kept as is.
    Unknown(String),
}

wire_string!(SignatureEncoding, Hex => "hex", Base64 => "base64");

/// The body of `POST /v1/webhooks` (`CreateWebhook`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateWebhook {
    /// The third-party provider of the webhook.
    pub provider: WebhookProvider,
    /// Human-readable name for this webhook.
    pub name: String,
    /// The owner type of the webhook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<OwnerType>,
    /// What this webhook is used for.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Signing secret provided by the third-party provider.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub secret: Nullable<String>,
    /// Encryption key used to decrypt webhook payloads.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub encryption_key: Nullable<String>,
    /// Token the provider echoes back when verifying the URL (required
    /// for `WhatsApp`, forbidden for other providers).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub url_verification_token: Nullable<String>,
    /// When the webhook expires (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expires_at: Nullable<String>,
    /// The hash algorithm of the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_hash_algorithm: Nullable<SignatureHashAlgorithm>,
    /// The header carrying the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_header_name: Nullable<String>,
    /// Maximum allowed drift in seconds between the signed timestamp and
    /// reception time, eg 300.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub validity_period_second: Nullable<i64>,
    /// Regex to extract the signature, eg `sha256=(.*)`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_extractor_regex: Nullable<String>,
    /// Regex to extract the timestamp from the rendered
    /// `timestamp_pattern`, used as `{timestamp}`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timestamp_extractor_regex: Nullable<String>,
    /// Pattern for the timestamp used as `{timestamp}`, with
    /// `{body.<path>}` and `{headers.<Header-Name>}` placeholders.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timestamp_pattern: Nullable<String>,
    /// Pattern for the signature payload, eg `{body}` or
    /// `{timestamp}.{body}`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_payload_pattern: Nullable<String>,
    /// The encoding of the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_encoding: Nullable<SignatureEncoding>,
    /// HTTP status code returned for accepted deliveries, eg 200.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub success_status_code: Nullable<i64>,
    /// Pattern for the event type, with `{body.<path>}` and
    /// `{headers.<Header-Name>}` placeholders.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub event_type_pattern: Nullable<String>,
    /// Pattern for a unique event identifier used to deduplicate
    /// deliveries.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub event_id_pattern: Nullable<String>,
    /// Every other field of the body.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One webhook (`Webhook`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Webhook {
    /// The id of the webhook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creator's user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The organization id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub organization_id: Option<String>,
    /// The workspace id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub workspace_id: Option<String>,
    /// The owner type of the webhook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner_type: Option<OwnerType>,
    /// The third-party provider of the webhook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provider: Option<WebhookProvider>,
    /// Human-readable name of the webhook.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The URL the provider posts events to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The HTTP method used for deliveries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http_method: Option<String>,
    /// Whether the URL was verified by the provider.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub url_verified: Nullable<bool>,
    /// The hash algorithm of the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_hash_algorithm: Nullable<SignatureHashAlgorithm>,
    /// The header carrying the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_header_name: Nullable<String>,
    /// Maximum allowed drift in seconds between the signed timestamp and
    /// reception time.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub validity_period_second: Nullable<i64>,
    /// Regex to extract the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_extractor_regex: Nullable<String>,
    /// Regex to extract the timestamp.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timestamp_extractor_regex: Nullable<String>,
    /// Pattern for the signature payload.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_payload_pattern: Nullable<String>,
    /// The encoding of the signature.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub signature_encoding: Nullable<SignatureEncoding>,
    /// HTTP status code returned for accepted deliveries.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub success_status_code: Nullable<i64>,
    /// When the webhook expires (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub expires_at: Nullable<String>,
    /// When the webhook was created (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// When the webhook was last updated (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// What the webhook is used for.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Token the provider echoes back when verifying the URL.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub url_verification_token: Nullable<String>,
    /// Deprecated event type path.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub event_type_path: Nullable<String>,
    /// Pattern for the event type.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub event_type_pattern: Nullable<String>,
    /// Pattern for the event id used to deduplicate deliveries.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub event_id_pattern: Nullable<String>,
    /// Pattern for the timestamp used as `{timestamp}`.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub timestamp_pattern: Nullable<String>,
    /// Every other field of the webhook.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/webhooks/{webhook_id}/signing-secret`
/// (`WebhookSigningSecret`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WebhookSigningSecret {
    /// Signing secret for a Notion webhook, returned to complete URL
    /// verification.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub signing_secret: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
