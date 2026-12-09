//! Embeddings (`POST /v1/embeddings`), typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Embeddings::create`] sends one [`EmbeddingRequest`] and decodes the
//! response leniently, entries in wire order. [`Embeddings::embed_all`]
//! embeds many texts in serial chunks of at most 64 inputs and returns the
//! vectors in input order, after per-chunk count and index checks.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value, json};

use crate::{Client, Error, Nullable, RawRequest, RequestOptions, Usage};

/// The endpoint path.
const PATH: &str = "/v1/embeddings";

/// The maximum number of inputs [`Embeddings::embed_all`] sends in one
/// request.
const CHUNK: usize = 64;

/// The wire names of the typed fields of [`EmbeddingRequest`]; a top-level
/// `extra` key reusing one of them is rejected before any request.
const TYPED_KEYS: [&str; 6] = [
    "model",
    "input",
    "metadata",
    "output_dimension",
    "output_dtype",
    "encoding_format",
];

impl Client {
    /// The typed accessor of the embeddings endpoint.
    #[must_use]
    pub fn embeddings(&self) -> Embeddings<'_> {
        Embeddings { client: self }
    }
}

/// The typed accessor of `POST /v1/embeddings`.
#[derive(Clone, Copy, Debug)]
pub struct Embeddings<'a> {
    client: &'a Client,
}

impl Embeddings<'_> {
    /// Sends one [`EmbeddingRequest`] (`POST /v1/embeddings`, safe to
    /// retry) and decodes the response leniently. The `data` entries come
    /// back in wire order; no count or index checks are applied.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request is sent; any [`Error`] from
    /// [`Client::send`](crate::Client::send); [`Error::Decode`] when a 2xx
    /// body is not JSON of the [`EmbeddingResponse`] shape.
    pub async fn create(
        &self,
        req: &EmbeddingRequest,
        opts: &RequestOptions,
    ) -> Result<EmbeddingResponse, Error> {
        for key in TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let raw = RawRequest::post_json(PATH, body);
        let resp = self.client.send(raw, opts).await?;
        serde_json::from_slice(&resp.body).map_err(|source| Error::Decode { source })
    }

    /// Embeds `inputs` with `model`, in serial chunks of at most 64 inputs:
    /// each chunk is one `{"model": model, "input": [chunk]}` request sent
    /// through [`Client::send`](crate::Client::send) with `opts` unchanged,
    /// and the first failing chunk returns its error without sending any
    /// later chunk. An empty `inputs` returns an empty vector without any
    /// request.
    ///
    /// Per chunk the response decodes strictly (`data` required, every entry
    /// with a required `index: u64` and `embedding: Vec<f32>`), then the
    /// count is checked (`data.len() != chunk.len()` ->
    /// [`Error::CountMismatch`]), then the indexes are scanned in response
    /// order (`index >= chunk.len()` or already seen -> [`Error::BadIndex`]
    /// naming that index; after the scan the smallest missing index ->
    /// [`Error::BadIndex`]). The index is chunk-relative; the returned
    /// vectors are in input order.
    ///
    /// # Errors
    ///
    /// Any [`Error`] from [`Client::send`](crate::Client::send), or
    /// [`Error::Decode`], [`Error::CountMismatch`] or [`Error::BadIndex`] as
    /// described above.
    pub async fn embed_all(
        &self,
        model: &str,
        inputs: &[&str],
        opts: &RequestOptions,
    ) -> Result<Vec<Vec<f32>>, Error> {
        if inputs.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity(inputs.len());
        for chunk in inputs.chunks(CHUNK) {
            let body = json!({ "model": model, "input": chunk });
            let raw = RawRequest::post_json(PATH, body);
            let resp = self.client.send(raw, opts).await?;
            let parsed: ChunkResponse =
                serde_json::from_slice(&resp.body).map_err(|source| Error::Decode { source })?;
            let n = chunk.len();
            if parsed.data.len() != n {
                return Err(Error::CountMismatch {
                    expected: n,
                    got: parsed.data.len(),
                });
            }
            // Scan in response order: an index >= n or an already-seen one
            // is a BadIndex naming that index.
            let mut slots: Vec<Option<Vec<f32>>> = vec![None; n];
            for entry in &parsed.data {
                let index = usize::try_from(entry.index).unwrap_or(usize::MAX);
                let taken = index < n && slots.get(index).is_some_and(Option::is_some);
                if index >= n || taken {
                    return Err(Error::BadIndex { index });
                }
                if let Some(slot) = slots.get_mut(index) {
                    *slot = Some(entry.embedding.clone());
                }
            }
            // After the scan, the smallest missing index is a BadIndex.
            for (i, slot) in slots.into_iter().enumerate() {
                match slot {
                    Some(vector) => out.push(vector),
                    None => return Err(Error::BadIndex { index: i }),
                }
            }
        }
        Ok(out)
    }
}

/// One `data` entry of a chunk response, decoded strictly by
/// [`Embeddings::embed_all`]: both fields are required.
#[derive(Deserialize)]
struct ChunkEntry {
    index: u64,
    embedding: Vec<f32>,
}

/// The chunk response envelope, decoded strictly by
/// [`Embeddings::embed_all`]: `data` is required.
#[derive(Deserialize)]
struct ChunkResponse {
    data: Vec<ChunkEntry>,
}

/// The request of `POST /v1/embeddings`. Serialised key order is `model`,
/// `input`, then the optional fields (omitted when `None`), then the
/// flattened `extra` map last.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EmbeddingRequest {
    /// The model id, e.g. `mistral-embed`.
    pub model: String,
    /// The text to embed: one string or a list of strings.
    pub input: EmbeddingInput,
    /// Free-form metadata attached to the request.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub metadata: Nullable<Map<String, Value>>,
    /// The output dimension, when the model supports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_dimension: Option<u32>,
    /// The output dtype.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_dtype: Option<OutputDtype>,
    /// The encoding format of the embeddings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub encoding_format: Option<EncodingFormat>,
    /// Every other field of the request body, flattened last.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl EmbeddingRequest {
    /// Builds a request with no optional fields and an empty `extra` map.
    #[must_use]
    pub fn new(model: impl Into<String>, input: EmbeddingInput) -> Self {
        Self {
            model: model.into(),
            input,
            metadata: Nullable::Absent,
            output_dimension: None,
            output_dtype: None,
            encoding_format: None,
            extra: Map::new(),
        }
    }
}

/// The `input` of an [`EmbeddingRequest`], untagged on the wire: a JSON
/// string for one text, an array of strings for many.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum EmbeddingInput {
    /// A single text.
    One(String),
    /// Many texts.
    Many(Vec<String>),
}

/// The `encoding_format` of an [`EmbeddingRequest`]: an open string enum,
/// any unknown format kept verbatim in [`EncodingFormat::Unknown`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EncodingFormat {
    /// `"float"`.
    Float,
    /// `"base64"`.
    Base64,
    /// Any other format string, serialised verbatim.
    Unknown(String),
}

impl Serialize for EncodingFormat {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Float => serializer.serialize_str("float"),
            Self::Base64 => serializer.serialize_str("base64"),
            Self::Unknown(value) => serializer.serialize_str(value),
        }
    }
}

impl<'de> Deserialize<'de> for EncodingFormat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "float" => Self::Float,
            "base64" => Self::Base64,
            _ => Self::Unknown(value),
        })
    }
}

/// The `output_dtype` of an [`EmbeddingRequest`]: an open string enum, any
/// unknown dtype kept verbatim in [`OutputDtype::Unknown`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputDtype {
    /// `float`.
    Float,
    /// `int8`.
    Int8,
    /// `uint8`.
    Uint8,
    /// `binary`.
    Binary,
    /// `ubinary`.
    Ubinary,
    /// Any other dtype string, serialised verbatim.
    Unknown(String),
}

impl Serialize for OutputDtype {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Float => serializer.serialize_str("float"),
            Self::Int8 => serializer.serialize_str("int8"),
            Self::Uint8 => serializer.serialize_str("uint8"),
            Self::Binary => serializer.serialize_str("binary"),
            Self::Ubinary => serializer.serialize_str("ubinary"),
            Self::Unknown(value) => serializer.serialize_str(value),
        }
    }
}

impl<'de> Deserialize<'de> for OutputDtype {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "float" => Self::Float,
            "int8" => Self::Int8,
            "uint8" => Self::Uint8,
            "binary" => Self::Binary,
            "ubinary" => Self::Ubinary,
            _ => Self::Unknown(value),
        })
    }
}

/// The response of `POST /v1/embeddings`, decoded leniently: a missing or
/// `null` field decodes to its default, a present field of the wrong JSON
/// type fails the decode, and unknown keys are kept in `extra`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EmbeddingResponse {
    /// The response id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The object type (`"list"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The model that produced the embeddings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The token usage.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
    /// The embedding entries, in wire order.
    #[serde(default, deserialize_with = "null_to_default")]
    pub data: Vec<EmbeddingData>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One entry of [`EmbeddingResponse::data`], decoded leniently like the
/// envelope: missing or `null` fields become `None`, wrong-typed fields fail
/// the decode, unknown keys are kept in `extra`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct EmbeddingData {
    /// The entry object type (`"embedding"`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub object: Option<String>,
    /// The embedding vector.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub embedding: Option<Vec<f32>>,
    /// The input index of this entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u64>,
    /// Every other field of the entry.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Decodes a present `null` field as `T::default()` (a missing field already
/// falls back to `#[serde(default)]`).
fn null_to_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}
