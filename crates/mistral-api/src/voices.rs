//! Voices (`GET/POST /v1/audio/voices`, `GET/PATCH/DELETE
//! /v1/audio/voices/{voice_id}`, `GET /v1/audio/voices/{voice_id}/sample`,
//! `GET /v2/audio/voices`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the voices collection.
const PATH: &str = "/v1/audio/voices";

/// The endpoint path of the v2 voices collection.
const PATH_V2: &str = "/v2/audio/voices";

/// The wire names of the typed fields of [`VoiceCreateRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const CREATE_TYPED_KEYS: [&str; 10] = [
    "name",
    "languages",
    "gender",
    "age",
    "tags",
    "color",
    "description",
    "retention_notice",
    "sample_audio",
    "sample_filename",
];

/// The wire names of the typed fields of [`VoiceUpdateRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const UPDATE_TYPED_KEYS: [&str; 7] = [
    "name",
    "languages",
    "gender",
    "age",
    "tags",
    "description",
    "retention_notice",
];

impl Client {
    /// Returns the voices accessor.
    #[must_use]
    pub fn voices(&self) -> Voices<'_> {
        Voices { client: self }
    }
}

/// The typed accessor of `/v1/audio/voices*`.
#[derive(Clone, Copy, Debug)]
pub struct Voices<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`.
fn decode<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

/// Percent-encodes one path segment; empty, `.` and `..` are rejected.
fn encode_segment(segment: &str) -> Result<String, Error> {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(Error::InvalidConfig { field: "voice_id" });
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

/// Appends a nullable query pair: `Value` sends the value, `Null` sends an
/// empty value, `Absent` sends nothing.
fn nullable_query<T: ToString>(request: RawRequest, key: &str, value: &Nullable<T>) -> RawRequest {
    match value {
        Nullable::Value(value) => request.query(key, value.to_string()),
        Nullable::Null => request.query(key, String::new()),
        Nullable::Absent => request,
    }
}

/// The voice kind (`VoiceKind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceKind {
    /// `"ivc"` (instant voice cloning).
    Ivc,
    /// `"pvc"` (professional voice cloning).
    Pvc,
    /// Any other kind, kept as is.
    Unknown(String),
}

impl VoiceKind {
    /// The wire string of this kind.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Ivc => "ivc",
            Self::Pvc => "pvc",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for VoiceKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for VoiceKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "ivc" => Self::Ivc,
            "pvc" => Self::Pvc,
            _ => Self::Unknown(value),
        })
    }
}

/// The voice gender (`VoiceGender`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceGender {
    /// `"female"`.
    Female,
    /// `"male"`.
    Male,
    /// `"neutral"`.
    Neutral,
    /// Any other value, kept as is.
    Unknown(String),
}

impl VoiceGender {
    /// The wire string of this gender.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Female => "female",
            Self::Male => "male",
            Self::Neutral => "neutral",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for VoiceGender {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for VoiceGender {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "female" => Self::Female,
            "male" => Self::Male,
            "neutral" => Self::Neutral,
            _ => Self::Unknown(value),
        })
    }
}

/// The `type` filter of `GET /v1/audio/voices`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceTypeFilter {
    /// `"all"`.
    All,
    /// `"custom"`.
    Custom,
    /// `"preset"`.
    Preset,
    /// Any other value, kept as is.
    Unknown(String),
}

impl VoiceTypeFilter {
    /// The wire string of this filter.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::All => "all",
            Self::Custom => "custom",
            Self::Preset => "preset",
            Self::Unknown(value) => value,
        }
    }
}

/// The query of `GET /v1/audio/voices`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListVoices {
    /// Maximum number of voices to return.
    pub limit: Option<u32>,
    /// Offset for pagination.
    pub offset: Option<u32>,
    /// Filter between custom and preset voices.
    pub type_filter: Option<VoiceTypeFilter>,
}

/// The body of `POST /v1/audio/voices` (`VoiceCreateRequest`). `None`/
/// `Absent` fields are omitted from the wire body; `extra` is flattened
/// last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VoiceCreateRequest {
    /// The voice name.
    pub name: String,
    /// The languages the voice speaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// The voice gender.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub gender: Nullable<VoiceGender>,
    /// The apparent age of the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub age: Nullable<i64>,
    /// Tags for the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tags: Nullable<Vec<String>>,
    /// The display color of the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub color: Nullable<String>,
    /// The voice description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The retention notice in days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retention_notice: Option<i64>,
    /// Base64-encoded sample audio file.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub sample_audio: Nullable<String>,
    /// Original filename for extension detection.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub sample_filename: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl VoiceCreateRequest {
    /// Builds a create request for `name` with every optional field absent.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            languages: None,
            gender: Nullable::Absent,
            age: Nullable::Absent,
            tags: Nullable::Absent,
            color: Nullable::Absent,
            description: Nullable::Absent,
            retention_notice: None,
            sample_audio: Nullable::Absent,
            sample_filename: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// One voice (`VoiceResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceResponse {
    /// The voice name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The voice id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The owner user id.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub user_id: Nullable<String>,
    /// The voice type (`"preset"` or `"custom"`).
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub voice_type: Option<String>,
    /// The voice slug.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub slug: Nullable<String>,
    /// The languages the voice speaks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub languages: Option<Vec<String>>,
    /// The voice gender.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub gender: Nullable<VoiceGender>,
    /// The apparent age of the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub age: Nullable<i64>,
    /// Tags for the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tags: Nullable<Vec<String>>,
    /// The display color of the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub color: Nullable<String>,
    /// The voice description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The retention notice in days.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retention_notice: Option<i64>,
    /// The trimmed sample seconds.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub trimmed_seconds: Nullable<f64>,
    /// The voice kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<VoiceKind>,
    /// Every other field of the voice.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/audio/voices` (`VoiceListResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceListResponse {
    /// The voices of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<VoiceResponse>,
    /// The total number of voices.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total: Option<i64>,
    /// The current page number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<i64>,
    /// The page size.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<i64>,
    /// The total number of pages.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub total_pages: Option<i64>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PATCH /v1/audio/voices/{voice_id}` (`VoiceUpdateRequest`).
/// `Absent` fields are omitted from the wire body; `extra` is flattened
/// last.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct VoiceUpdateRequest {
    /// The new voice name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The languages the voice speaks.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub languages: Nullable<Vec<String>>,
    /// The voice gender.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub gender: Nullable<VoiceGender>,
    /// The apparent age of the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub age: Nullable<i64>,
    /// Tags for the voice.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub tags: Nullable<Vec<String>>,
    /// The voice description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The retention notice in days.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub retention_notice: Nullable<i64>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl VoiceUpdateRequest {
    /// Builds an empty update request with every field absent.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

/// The query of `GET /v2/audio/voices` (`AudioV2VoicesListRequest`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListVoicesV2 {
    /// Maximum number of voices to return.
    pub page_size: Option<u32>,
    /// Cursor returned as `next_page_token` by the previous page.
    pub page_token: Nullable<String>,
    /// Filter between custom and preset voices.
    pub type_filter: Option<VoiceTypeFilter>,
    /// Keep voices matching any of these genders (exploded query).
    pub gender: Nullable<Vec<VoiceGender>>,
    /// Keep voices supporting any of these languages (exploded query).
    pub language: Nullable<Vec<String>>,
    /// Case-insensitive match on voice name.
    pub query: Nullable<String>,
    /// Keep voices cloned with this technology.
    pub kind: Nullable<VoiceKind>,
}

/// The response of `GET /v2/audio/voices` (`VoiceListPage`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VoiceListPage {
    /// The voices of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<VoiceResponse>,
    /// The cursor of the next page, `null` on the last page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Voices<'_> {
    /// Lists voices (`GET /v1/audio/voices`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListVoices,
        opts: &RequestOptions,
    ) -> Result<VoiceListResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(limit) = query.limit {
            request = request.query("limit", limit.to_string());
        }
        if let Some(offset) = query.offset {
            request = request.query("offset", offset.to_string());
        }
        if let Some(type_filter) = &query.type_filter {
            request = request.query("type", type_filter.as_str());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates a custom voice (`POST /v1/audio/voices`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Voices::list`].
    pub async fn create(
        &self,
        req: &VoiceCreateRequest,
        opts: &RequestOptions,
    ) -> Result<VoiceResponse, Error> {
        if req
            .extra
            .keys()
            .any(|key| CREATE_TYPED_KEYS.contains(&key.as_str()))
        {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one voice (`DELETE /v1/audio/voices/{voice_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `voice_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Voices::list`].
    pub async fn delete(
        &self,
        voice_id: &str,
        opts: &RequestOptions,
    ) -> Result<VoiceResponse, Error> {
        let id = encode_segment(voice_id)?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one voice (`GET /v1/audio/voices/{voice_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `voice_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Voices::list`].
    pub async fn get(&self, voice_id: &str, opts: &RequestOptions) -> Result<VoiceResponse, Error> {
        let id = encode_segment(voice_id)?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{id}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates voice metadata (`PATCH /v1/audio/voices/{voice_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field or `voice_id` is empty/`.`/`..`, before any request;
    /// otherwise as in [`Voices::list`].
    pub async fn update(
        &self,
        voice_id: &str,
        req: &VoiceUpdateRequest,
        opts: &RequestOptions,
    ) -> Result<VoiceResponse, Error> {
        if req
            .extra
            .keys()
            .any(|key| UPDATE_TYPED_KEYS.contains(&key.as_str()))
        {
            return Err(Error::InvalidConfig { field: "extra" });
        }
        let id = encode_segment(voice_id)?;
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let response = self
            .client
            .send(RawRequest::patch_json(format!("{PATH}/{id}"), body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets the audio sample of one voice (`GET
    /// /v1/audio/voices/{voice_id}/sample`, `Accept: audio/wav`) and
    /// returns the raw bytes.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `voice_id` is empty/`.`/`..`, before
    /// any request; otherwise as in [`Voices::list`].
    pub async fn get_sample(
        &self,
        voice_id: &str,
        opts: &RequestOptions,
    ) -> Result<bytes::Bytes, Error> {
        let id = encode_segment(voice_id)?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{id}/sample")).header("accept", "audio/wav"),
                opts,
            )
            .await?;
        Ok(response.body)
    }

    /// Lists voices, cursor-paginated (`GET /v2/audio/voices`).
    ///
    /// # Errors
    ///
    /// As in [`Voices::list`].
    pub async fn list_v2(
        &self,
        query: &ListVoicesV2,
        opts: &RequestOptions,
    ) -> Result<VoiceListPage, Error> {
        let mut request = RawRequest::get(PATH_V2);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        request = nullable_query(request, "page_token", &query.page_token);
        if let Some(type_filter) = &query.type_filter {
            request = request.query("type", type_filter.as_str());
        }
        if let Nullable::Value(genders) = &query.gender {
            for gender in genders {
                request = request.query("gender", gender.as_str());
            }
        } else if matches!(query.gender, Nullable::Null) {
            request = request.query("gender", String::new());
        }
        if let Nullable::Value(languages) = &query.language {
            for language in languages {
                request = request.query("language", language);
            }
        } else if matches!(query.language, Nullable::Null) {
            request = request.query("language", String::new());
        }
        request = nullable_query(request, "query", &query.query);
        if let Nullable::Value(kind) = &query.kind {
            request = request.query("kind", kind.as_str());
        } else if matches!(query.kind, Nullable::Null) {
            request = request.query("kind", String::new());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }
}
