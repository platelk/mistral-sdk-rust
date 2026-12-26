//! Scorers (`GET/POST /v1/observability/scorers`, `GET/PATCH/DELETE
//! /v1/observability/scorers/{scorer_slug}`), typed on top of
//! [`Client::send`](crate::Client::send). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The scorer `config` is passthrough JSON.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions};

/// The endpoint path of the scorers collection.
const PATH: &str = "/v1/observability/scorers";

/// The wire names of the typed fields of [`CreateScorerRequest`]: a
/// top-level `extra` key reusing one of them is rejected before any request.
const CREATE_TYPED_KEYS: [&str; 4] = ["name", "kind", "config", "description"];

/// The wire names of the typed fields of [`EditScorerRequest`].
const EDIT_TYPED_KEYS: [&str; 3] = ["name", "description", "config"];

impl Client {
    /// Returns the scorers accessor.
    #[must_use]
    pub fn scorers(&self) -> Scorers<'_> {
        Scorers { client: self }
    }
}

/// The typed accessor of `/v1/observability/scorers*`.
#[derive(Clone, Copy, Debug)]
pub struct Scorers<'a> {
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
        return Err(Error::InvalidConfig {
            field: "scorer_slug",
        });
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

/// The scorer kind (`ScorerKind`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ScorerKind {
    /// `"llm_judge"`.
    LlmJudge,
    /// Any other kind, kept as is.
    Unknown(String),
}

impl ScorerKind {
    /// The wire string of this kind.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::LlmJudge => "llm_judge",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for ScorerKind {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScorerKind {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "llm_judge" => Self::LlmJudge,
            _ => Self::Unknown(value),
        })
    }
}

/// The query of `GET /v1/observability/scorers`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ListScorers {
    /// Only return scorers created by the current user.
    pub created_by_me: Option<bool>,
    /// Only return out-of-the-box scorers.
    pub ootb: Option<bool>,
    /// Case-insensitive filter on scorer slug, name, or description.
    pub q: Nullable<String>,
    /// Maximum number of scorers to return.
    pub page_size: Option<u32>,
    /// The page number.
    pub page: Option<u32>,
}

/// The body of `POST /v1/observability/scorers` (`CreateScorerRequest`).
/// `config` is passthrough JSON (an `LlmJudgeConfig` on the wire).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CreateScorerRequest {
    /// The scorer name.
    pub name: String,
    /// The scorer kind.
    pub kind: ScorerKind,
    /// The scorer configuration, passthrough JSON.
    pub config: Value,
    /// The scorer description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateScorerRequest {
    /// Builds a create request for `name` and `kind` with `config` and every
    /// optional field absent.
    #[must_use]
    pub fn new(name: impl Into<String>, kind: ScorerKind, config: Value) -> Self {
        Self {
            name: name.into(),
            kind,
            config,
            description: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The body of `PATCH /v1/observability/scorers/{scorer_slug}`
/// (`EditScorerRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EditScorerRequest {
    /// The new scorer name.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// The new scorer description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The new scorer configuration, passthrough JSON.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub config: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One scorer version (`ScorerVersion`); `config` is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScorerVersion {
    /// The version number.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<i64>,
    /// The version's configuration, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
    /// The template variables of the version.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variables: Vec<String>,
    /// The creator's user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The creator type (`"user"` or `"workspace"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_type: Option<String>,
    /// Every other field of the version.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One scorer (`Scorer`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scorer {
    /// The scorer slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The scorer name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The scorer description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The scorer kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ScorerKind>,
    /// The latest version of the scorer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest_version: Option<ScorerVersion>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// Every other field of the scorer.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One scorer summary of a scorers page (`ScorerSummary`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScorerSummary {
    /// The scorer slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The scorer name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The scorer description.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub description: Nullable<String>,
    /// The scorer kind.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<ScorerKind>,
    /// Whether the scorer is out-of-the-box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_ootb: Option<bool>,
    /// The creator's user id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The creation time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    /// The last update time (ISO 8601).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    /// The creator type (`"user"` or `"workspace"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_type: Option<String>,
    /// Every other field of the summary.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of scorer summaries (`PaginatedResultScorerSummary`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScorerSummaryPage {
    /// The number of results on this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<i64>,
    /// The summaries of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<ScorerSummary>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next: Nullable<String>,
    /// The cursor of the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub previous: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/scorers` (`ListScorersResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListScorersResponse {
    /// The page of scorer summaries.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scorers: Option<ScorerSummaryPage>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Scorers<'_> {
    /// Lists scorers (`GET /v1/observability/scorers`) with the query
    /// params of `query`.
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListScorers,
        opts: &RequestOptions,
    ) -> Result<ListScorersResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(created_by_me) = query.created_by_me {
            request = request.query("created_by_me", created_by_me.to_string());
        }
        if let Some(ootb) = query.ootb {
            request = request.query("ootb", ootb.to_string());
        }
        if let Nullable::Value(q) = &query.q {
            request = request.query("q", q);
        }
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Some(page) = query.page {
            request = request.query("page", page.to_string());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Creates one scorer (`POST /v1/observability/scorers`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise as in [`Scorers::list`], with
    /// a 2xx body that is not a JSON object of the scorer shape mapped to
    /// [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateScorerRequest,
        opts: &RequestOptions,
    ) -> Result<Scorer, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one scorer (`GET /v1/observability/scorers/{scorer_slug}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `scorer_slug` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Scorers::create`].
    pub async fn get(&self, scorer_slug: &str, opts: &RequestOptions) -> Result<Scorer, Error> {
        let path = format!("{PATH}/{}", encode_segment(scorer_slug)?);
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Updates one scorer (`PATCH /v1/observability/scorers/{scorer_slug}`,
    /// unsafe).
    ///
    /// # Errors
    ///
    /// As in [`Scorers::get`], with an `extra` key of `req` naming a typed
    /// field rejected before any request.
    pub async fn update(
        &self,
        scorer_slug: &str,
        req: &EditScorerRequest,
        opts: &RequestOptions,
    ) -> Result<Scorer, Error> {
        let path = format!("{PATH}/{}", encode_segment(scorer_slug)?);
        let body = build_body(req, &req.extra, &EDIT_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::patch_json(path, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Deletes one scorer (`DELETE /v1/observability/scorers/{scorer_slug}`,
    /// `204` with an empty body).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `scorer_slug` is empty/`.`/`..`,
    /// before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send).
    pub async fn delete(&self, scorer_slug: &str, opts: &RequestOptions) -> Result<(), Error> {
        let path = format!("{PATH}/{}", encode_segment(scorer_slug)?);
        self.client.send(RawRequest::delete(path), opts).await?;
        Ok(())
    }
}

/// The endpoint path of the scorer-templates collection.
const TEMPLATES_PATH: &str = "/v1/observability/scorer-templates";

/// One variable of a scorer template (`ScorerTemplateVariable`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScorerTemplateVariable {
    /// The variable name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The variable description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Every other field of the variable.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One scorer template (`ScorerTemplate`); the `config` is passthrough
/// JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ScorerTemplate {
    /// The template slug.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slug: Option<String>,
    /// The template name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The template description.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The template judge config.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
    /// The template variables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variables: Option<Vec<ScorerTemplateVariable>>,
    /// The selector hint.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub selector_hint: Nullable<String>,
    /// Every other field of the template.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/observability/scorer-templates`
/// (`ListScorerTemplatesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListScorerTemplatesResponse {
    /// The templates of the page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Vec<ScorerTemplate>>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Scorers<'_> {
    /// Lists the scorer templates (`GET
    /// /v1/observability/scorer-templates`).
    ///
    /// # Errors
    ///
    /// As in [`Scorers::list`].
    pub async fn list_templates(
        &self,
        opts: &RequestOptions,
    ) -> Result<ListScorerTemplatesResponse, Error> {
        let response = self
            .client
            .send(RawRequest::get(TEMPLATES_PATH), opts)
            .await?;
        decode(&response.body)
    }

    /// Gets one scorer template (`GET
    /// /v1/observability/scorer-templates/{slug}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `slug` is empty/`.`/`..`, before any
    /// request; otherwise as in [`Scorers::list`].
    pub async fn get_template(
        &self,
        slug: &str,
        opts: &RequestOptions,
    ) -> Result<ScorerTemplate, Error> {
        let path = format!("{TEMPLATES_PATH}/{}", encode_segment(slug)?);
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }

    /// Gets one version of a scorer (`GET
    /// /v1/observability/scorers/{scorer_slug}/versions/{version}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `scorer_slug` is empty/`.`/`..`,
    /// before any request; otherwise as in [`Scorers::list`].
    pub async fn get_version(
        &self,
        scorer_slug: &str,
        version: i64,
        opts: &RequestOptions,
    ) -> Result<ScorerVersion, Error> {
        let slug = encode_segment(scorer_slug)?;
        let path = format!("{PATH}/{slug}/versions/{version}");
        let response = self.client.send(RawRequest::get(path), opts).await?;
        decode(&response.body)
    }
}
