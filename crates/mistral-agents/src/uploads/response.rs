//! The response types of the uploads endpoints. All are lenient: the ids
//! are `String`s that decode to an empty string when missing or `null`,
//! every other field is an `Option` or a container with a default, so a
//! missing or `null` field never fails decoding while a present field of
//! the wrong type is a decode error; unknown fields are kept in `extra`.
//! The types also serialise, omitting the `None` fields and flattening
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

/// The body of `POST /v2/agents/uploads` (201): the reserved upload draft.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RequestUploadResponse {
    /// The reserved upload id; decodes to an empty string when missing or
    /// `null`, and is always serialised.
    #[serde(default, deserialize_with = "null_to_default")]
    pub upload_id: String,
    /// When the unattached draft expires, as an RFC 3339 timestamp.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `GET /v2/agents/uploads/{upload_id}`: the owner's view of an
/// upload, before or after attachment.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OwnedUploadResponse {
    /// The upload id; decodes to an empty string when missing or `null`,
    /// and is always serialised.
    #[serde(default, deserialize_with = "null_to_default")]
    pub upload_id: String,
    /// The file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The MIME type of the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The exact byte length of the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Whether a message may link the upload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<OwnedUploadStatus>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `GET /v2/agents/sessions/{id}/uploads/{upload_id}`: metadata
/// of an upload attached to a session tree.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ReadUploadResponse {
    /// The upload id; decodes to an empty string when missing or `null`,
    /// and is always serialised.
    #[serde(default, deserialize_with = "null_to_default")]
    pub upload_id: String,
    /// The file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The MIME type of the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    /// The exact byte length of the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size_bytes: Option<u64>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PUT /v2/agents/uploads/{upload_id}/content`: the completed
/// content upload's resource link and scan state.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UploadContentResponse {
    /// The upload id; decodes to an empty string when missing or `null`,
    /// and is always serialised.
    #[serde(default, deserialize_with = "null_to_default")]
    pub upload_id: String,
    /// The scan status of the confirmed upload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scan_status: Option<UploadScanStatus>,
    /// The resource link a message uses to attach the upload.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resource_link: Option<ResourceLink>,
    /// Every other field of the response object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A `resource_link` content block: the wire shape of the link a message
/// uses to attach an upload. The `type` field (`"resource_link"`) stays in
/// `extra` and round-trips unchanged.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ResourceLink {
    /// The link URI, `upload://{upload_id}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// The file name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The MIME type of the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub media_type: Option<String>,
    /// The exact byte length of the content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// Every other field of the block, `type` included.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The public `scan_status` of a confirmed upload, `snake_case` on the
/// wire. An open enum: a status this crate does not know decodes as
/// [`UploadScanStatus::Unknown`] carrying the wire string, and round-trips
/// unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadScanStatus {
    /// `"pending"`.
    Pending,
    /// `"cleared"`.
    Cleared,
    /// `"flagged"`.
    Flagged,
    /// `"error"`.
    Error,
    /// `"not_applicable"`.
    NotApplicable,
    /// Any other status string.
    Unknown(String),
}

impl UploadScanStatus {
    /// The wire string of this status.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Pending => "pending",
            Self::Cleared => "cleared",
            Self::Flagged => "flagged",
            Self::Error => "error",
            Self::NotApplicable => "not_applicable",
            Self::Unknown(text) => text,
        }
    }
}

impl<'de> Deserialize<'de> for UploadScanStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "pending" => Self::Pending,
            "cleared" => Self::Cleared,
            "flagged" => Self::Flagged,
            "error" => Self::Error,
            "not_applicable" => Self::NotApplicable,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

impl Serialize for UploadScanStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

/// The public, coarse `status` of an upload its owner reads: can a message
/// link it? `snake_case` on the wire. An open enum: a status this crate does
/// not know decodes as [`OwnedUploadStatus::Unknown`] carrying the wire
/// string, and round-trips unchanged.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OwnedUploadStatus {
    /// `"awaiting_content"`: reserved, the content PUT has not stored the
    /// bytes yet.
    AwaitingContent,
    /// `"attachable"`: message admission accepts a link to it.
    Attachable,
    /// `"rejected"`: permanently unusable.
    Rejected,
    /// Any other status string.
    Unknown(String),
}

impl OwnedUploadStatus {
    /// The wire string of this status.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::AwaitingContent => "awaiting_content",
            Self::Attachable => "attachable",
            Self::Rejected => "rejected",
            Self::Unknown(text) => text,
        }
    }
}

impl<'de> Deserialize<'de> for OwnedUploadStatus {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Ok(match text.as_str() {
            "awaiting_content" => Self::AwaitingContent,
            "attachable" => Self::Attachable,
            "rejected" => Self::Rejected,
            other => Self::Unknown(other.to_owned()),
        })
    }
}

impl Serialize for OwnedUploadStatus {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}
