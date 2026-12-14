//! Managed search indexes (`/v1/context/search-indexes*`): create/list/get/
//! update/delete of indexes, document ingest/delete, `search`/`navigate`/
//! `read`/`grep` chunk retrieval, chunk fetch, and the per-language summary
//! field (get / NDJSON-stream generate / set). Typed on top of
//! [`Client::send`](crate::Client::send) and
//! [`Client::stream`](crate::Client::stream). Decoding is lenient: response
//! fields are optional and unmodelled keys are kept in `extra` and
//! re-serialised unchanged. The `config`, `schema`, `retriever`, ingest
//! `results` and chunk payloads are passthrough JSON.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::stream::RawStream;
use crate::{Client, Error, Nullable, RawRequest, RequestOptions, StreamOptions};

/// The `/v1/context/search-indexes` path prefix.
const PATH: &str = "/v1/context/search-indexes";

/// The wire names of the typed fields of [`CreateIndexRequest`].
const CREATE_TYPED_KEYS: [&str; 3] = ["name", "config", "schema"];

/// The wire names of the typed fields of [`UpdateIndexRequest`].
const UPDATE_TYPED_KEYS: [&str; 1] = ["schema"];

/// The wire names of the typed fields of [`IngestDocumentsRequest`].
const INGEST_TYPED_KEYS: [&str; 1] = ["documents"];

/// The wire names of the typed fields of [`DeleteDocumentsRequest`].
const DELETE_DOCS_TYPED_KEYS: [&str; 1] = ["document_ids"];

/// The wire names of the typed fields of [`SearchIndexRequest`].
const SEARCH_TYPED_KEYS: [&str; 1] = ["retriever"];

/// The wire names of the typed fields of [`NavigateRequest`].
const NAVIGATE_TYPED_KEYS: [&str; 6] = [
    "source_id",
    "start_offset",
    "end_offset",
    "direction",
    "top_k",
    "content_type",
];

/// The wire names of the typed fields of [`ReadRequest`].
const READ_TYPED_KEYS: [&str; 5] = [
    "source_id",
    "start_offset",
    "end_offset",
    "top_k",
    "content_type",
];

/// The wire names of the typed fields of [`GrepRequest`].
const GREP_TYPED_KEYS: [&str; 5] = ["source_id", "pattern", "mode", "top_k", "content_type"];

/// The wire names of the typed fields of [`SetSummaryRequest`].
const SET_SUMMARY_TYPED_KEYS: [&str; 3] = ["content", "status", "translated"];

impl Client {
    /// Returns the search-indexes accessor.
    #[must_use]
    pub fn search_indexes(&self) -> SearchIndexes<'_> {
        SearchIndexes { client: self }
    }
}

/// The typed accessor of `/v1/context/search-indexes*`.
#[derive(Clone, Copy, Debug)]
pub struct SearchIndexes<'a> {
    client: &'a Client,
}

/// Decodes a successful response body as `T`; an empty body decodes as the
/// default.
fn decode<T: serde::de::DeserializeOwned + Default>(body: &[u8]) -> Result<T, Error> {
    if body.iter().all(u8::is_ascii_whitespace) {
        return Ok(T::default());
    }
    serde_json::from_slice(body).map_err(|source| Error::Decode { source })
}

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

/// A string enum with an `Unknown` fallback, serialised as its wire string.
macro_rules! wire_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $wire:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub enum $name {
            $(#[doc = concat!("`", $wire, "`.")] $variant,)+
            /// Any other value, kept as is.
            Unknown(String),
        }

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

wire_enum! {
    /// The status of a managed index (`ManagedIndexStatus`).
    ManagedIndexStatus {
        Provisioning => "provisioning",
        Ready => "ready",
        Failed => "failed",
        Deleting => "deleting",
    }
}

wire_enum! {
    /// The navigation direction (`NavigationDirection`): `next` fetches
    /// chunks at or after the end offset, `previous` before the start.
    NavigationDirection {
        Next => "next",
        Previous => "previous",
    }
}

wire_enum! {
    /// The grep match mode (`GrepMode`).
    GrepMode {
        Phrase => "phrase",
        Term => "term",
    }
}

wire_enum! {
    /// The status of a stored summary (`SummaryStatus`).
    SummaryStatus {
        Handwritten => "handwritten",
        Generated => "generated",
        GeneratedConfirmed => "generated_confirmed",
    }
}

wire_enum! {
    /// The status accepted when setting a summary
    /// (`UpdateSummaryRequestSummaryStatus`).
    SetSummaryStatus {
        Handwritten => "handwritten",
        GeneratedConfirmed => "generated_confirmed",
    }
}

wire_enum! {
    /// A summary language (`en`, `fr`, `es`, `de`, `it`, `pt_br`, `pl`,
    /// `ar`, `nl`).
    SummaryLanguage {
        En => "en",
        Fr => "fr",
        Es => "es",
        De => "de",
        It => "it",
        PtBr => "pt_br",
        Pl => "pl",
        Ar => "ar",
        Nl => "nl",
    }
}

/// The body of `POST /v1/context/search-indexes`
/// (`CreateManagedIndexRequest`); `config` and `schema` are passthrough
/// JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CreateIndexRequest {
    /// The index name.
    pub name: String,
    /// The index configuration, passthrough JSON.
    pub config: Value,
    /// The index field schema (wire key `schema`), passthrough JSON.
    #[serde(
        rename = "schema",
        default,
        skip_serializing_if = "Nullable::is_absent"
    )]
    pub schema: Nullable<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl CreateIndexRequest {
    /// Builds a create request with `name` and `config`.
    #[must_use]
    pub fn new(name: impl Into<String>, config: Value) -> Self {
        Self {
            name: name.into(),
            config,
            schema: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The query of `GET /v1/context/search-indexes`
/// (`ListIndexesV1ContextSearchIndexesGetRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListIndexesQuery {
    /// Maximum number of indexes to return.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    /// Cursor returned as `next_page_token` by the previous page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub page_token: Nullable<String>,
    /// Case-insensitive substring to match against index names.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub name: Nullable<String>,
    /// Status to match.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status: Nullable<ManagedIndexStatus>,
    /// Creator id to match.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub creator_id: Nullable<String>,
}

/// The body of `PUT /v1/context/search-indexes/{index_name}`
/// (`UpdateManagedIndexRequest`); `schema` is passthrough JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct UpdateIndexRequest {
    /// The new index field schema (wire key `schema`), passthrough JSON.
    #[serde(rename = "schema")]
    pub schema: Value,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl UpdateIndexRequest {
    /// Builds an update request with `schema`.
    #[must_use]
    pub fn new(schema: Value) -> Self {
        Self {
            schema,
            extra: Map::new(),
        }
    }
}

/// The body of `POST .../documents` (`IngestDocumentsRequest`); each
/// document is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct IngestDocumentsRequest {
    /// The documents to validate and persist.
    pub documents: Vec<Value>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `DELETE .../documents` (`DeleteDocumentsRequest`).
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct DeleteDocumentsRequest {
    /// The ids of the documents to delete.
    pub document_ids: Vec<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST .../search` (`SearchRequest`); the retriever is
/// passthrough JSON.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SearchIndexRequest {
    /// The retriever configuration, passthrough JSON.
    pub retriever: Value,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SearchIndexRequest {
    /// Builds a search request with `retriever`.
    #[must_use]
    pub fn new(retriever: Value) -> Self {
        Self {
            retriever,
            extra: Map::new(),
        }
    }
}

/// The body of `POST .../navigate` (`NavigateRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NavigateRequest {
    /// The source to navigate within.
    pub source_id: String,
    /// The start offset of the position.
    pub start_offset: i64,
    /// The end offset of the position.
    pub end_offset: i64,
    /// The direction to fetch chunks in.
    pub direction: NavigationDirection,
    /// How many chunks to return (default 1 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<u32>,
    /// The content type to return (default `"content"` upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST .../read` (`ReadRequest`); either offset bound may be
/// absent to leave that side open.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ReadRequest {
    /// The source to read from.
    pub source_id: String,
    /// The start offset of the span (open when absent).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start_offset: Nullable<i64>,
    /// The end offset of the span (open when absent).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_offset: Nullable<i64>,
    /// How many chunks to return (default 20 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<u32>,
    /// The content type to return (default `"content"` upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `POST .../grep` (`GrepRequest`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct GrepRequest {
    /// The source to grep within.
    pub source_id: String,
    /// The pattern to match.
    pub pattern: String,
    /// The match mode.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub mode: Nullable<GrepMode>,
    /// How many chunks to return (default 5 upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_k: Option<u32>,
    /// The content type to return (default `"content"` upstream).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The body of `PUT .../summary_field/{language}`
/// (`UpdateSummaryRequestSummary`).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SetSummaryRequest {
    /// The summary content.
    pub content: String,
    /// The summary status.
    pub status: SetSummaryStatus,
    /// Whether the summary is a translation.
    pub translated: bool,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field is `Error::InvalidConfig { field: "extra" }`
    /// before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One managed index (`ManagedIndexResponse`); `schema` and `config` are
/// passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ManagedIndex {
    /// The index id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The index name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The creator id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub creator_id: Option<String>,
    /// The index status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ManagedIndexStatus>,
    /// The field schema (wire key `schema`), passthrough JSON.
    #[serde(
        rename = "schema",
        default,
        skip_serializing_if = "Nullable::is_absent"
    )]
    pub schema: Nullable<Value>,
    /// The index configuration, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub config: Option<Value>,
    /// The status message.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub status_message: Nullable<String>,
    /// The creation time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub created_at: Nullable<String>,
    /// The modification time (ISO 8601).
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub modified_at: Nullable<String>,
    /// Every other field of the index.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The `result` payload of `GET /v1/context/search-indexes`
/// (`ListManagedIndexesResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListManagedIndexes {
    /// The indexes of this page.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub data: Vec<ManagedIndex>,
    /// The cursor of the next page.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub next_page_token: Nullable<String>,
    /// Every other field of the page.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET /v1/context/search-indexes`
/// (`ListIndexesV1ContextSearchIndexesGetResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ListIndexesResponse {
    /// The pagination cursor, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next: Option<Value>,
    /// The page of indexes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<ListManagedIndexes>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `DELETE /v1/context/search-indexes/{index_name}`
/// (`DeleteManagedIndexResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteIndexResponse {
    /// The index id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The index name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The index status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ManagedIndexStatus>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../documents` (`IngestDocumentsResponse`); each
/// per-document result is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IngestDocumentsResponse {
    /// How many documents were accepted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accepted: Option<i64>,
    /// How many documents were rejected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rejected: Option<i64>,
    /// The per-document results, passthrough JSON.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub results: Vec<Value>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `DELETE .../documents` (`DeleteDocumentsResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteDocumentsResponse {
    /// The ids of the deleted documents.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted_document_ids: Vec<String>,
    /// The ids that were not found.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One search hit (`SearchHitResponse`); the chunk is passthrough JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    /// The matched chunk, passthrough JSON.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk: Option<Value>,
    /// The relevance score.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    /// The index name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index_name: Option<String>,
    /// The distance.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub distance: Nullable<f64>,
    /// Every other field of the hit.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../search` (`SearchResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SearchResponse {
    /// The hits.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hits: Vec<SearchHit>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One navigation chunk (`NavigationChunkResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NavigationChunk {
    /// The chunk id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The source id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    /// The locator within the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locator: Option<String>,
    /// The start offset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub start_offset: Nullable<i64>,
    /// The end offset.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub end_offset: Nullable<i64>,
    /// The chunk type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_type: Option<String>,
    /// The chunk content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The parent reference.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub parent_ref: Nullable<String>,
    /// The chunk metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Map<String, Value>>,
    /// Every other field of the chunk.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST .../navigate`, `POST .../read`, `POST .../grep`
/// and `GET .../chunks/{chunk_id}` (`NavigationResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NavigationResponse {
    /// The chunks.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chunks: Vec<NavigationChunk>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `GET .../summary_field/{language}`
/// (`GetSummaryResponseSummary`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct IndexSummary {
    /// The summary content.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The summary status.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<SummaryStatus>,
    /// Whether the summary is a translation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub translated: Option<bool>,
    /// Every other field of the summary.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The NDJSON stream of `POST .../summary_field/{language}`
/// (`application/x-ndjson`): one passthrough JSON value per line. The
/// first line carries the summary metadata, the following lines the
/// content chunks. Transport errors pass through unchanged as `Err` items
/// (one item, then the stream ends); malformed lines are
/// [`Error::Stream`] items and decoding continues with the next line.
#[derive(Debug)]
pub struct SummaryStream {
    raw: RawStream,
    buf: Vec<u8>,
    pending: VecDeque<Result<Value, Error>>,
    done: bool,
}

impl SummaryStream {
    pub(crate) fn new(raw: RawStream) -> Self {
        Self {
            raw,
            buf: Vec::new(),
            pending: VecDeque::new(),
            done: false,
        }
    }

    /// Splits the buffer into complete lines and decodes each as JSON.
    fn push_chunk(&mut self, chunk: &[u8]) {
        self.buf.extend_from_slice(chunk);
        while let Some(pos) = self.buf.iter().position(|byte| *byte == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=pos).collect();
            let line = &line[..line.len() - 1];
            if line.iter().all(u8::is_ascii_whitespace) {
                continue;
            }
            match serde_json::from_slice::<Value>(line) {
                Ok(value) => self.pending.push_back(Ok(value)),
                Err(source) => self.pending.push_back(Err(Error::Stream {
                    reason: format!("ndjson line does not decode: {source}"),
                })),
            }
        }
    }
}

impl Stream for SummaryStream {
    type Item = Result<Value, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Poll::Ready(Some(item));
            }
            if self.done {
                return Poll::Ready(None);
            }
            match Pin::new(&mut self.raw).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => self.push_chunk(&chunk),
                Poll::Ready(Some(Err(err))) => {
                    self.done = true;
                    return Poll::Ready(Some(Err(err)));
                }
                Poll::Ready(None) => {
                    if !self.buf.iter().all(u8::is_ascii_whitespace) {
                        let line = std::mem::take(&mut self.buf);
                        match serde_json::from_slice::<Value>(&line) {
                            Ok(value) => self.pending.push_back(Ok(value)),
                            Err(source) => self.pending.push_back(Err(Error::Stream {
                                reason: format!("ndjson line does not decode: {source}"),
                            })),
                        }
                    }
                    self.done = true;
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}

impl SearchIndexes<'_> {
    /// Creates a managed index (`POST /v1/context/search-indexes`, `202`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when an `extra` key of `req` names a typed
    /// field, before any request; otherwise any [`Error`] of
    /// [`Client::send`](crate::Client::send), with a 2xx body that is not a
    /// JSON object of the index shape mapped to [`Error::Decode`].
    pub async fn create(
        &self,
        req: &CreateIndexRequest,
        opts: &RequestOptions,
    ) -> Result<ManagedIndex, Error> {
        let body = build_body(req, &req.extra, &CREATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(RawRequest::post_json(PATH, body), opts)
            .await?;
        decode(&response.body)
    }

    /// Lists the managed indexes (`GET /v1/context/search-indexes`).
    ///
    /// # Errors
    ///
    /// Any [`Error`] of [`Client::send`](crate::Client::send), with a 2xx
    /// body that is not a JSON object of the list shape mapped to
    /// [`Error::Decode`].
    pub async fn list(
        &self,
        query: &ListIndexesQuery,
        opts: &RequestOptions,
    ) -> Result<ListIndexesResponse, Error> {
        let mut request = RawRequest::get(PATH);
        if let Some(page_size) = query.page_size {
            request = request.query("page_size", page_size.to_string());
        }
        if let Nullable::Value(token) = &query.page_token {
            request = request.query("page_token", token.clone());
        }
        if query.page_token == Nullable::Null {
            request = request.query("page_token", String::new());
        }
        if let Nullable::Value(name) = &query.name {
            request = request.query("name", name.clone());
        }
        if query.name == Nullable::Null {
            request = request.query("name", String::new());
        }
        if let Nullable::Value(status) = &query.status {
            request = request.query("status", status.as_str().to_owned());
        }
        if query.status == Nullable::Null {
            request = request.query("status", String::new());
        }
        if let Nullable::Value(creator_id) = &query.creator_id {
            request = request.query("creator_id", creator_id.clone());
        }
        if query.creator_id == Nullable::Null {
            request = request.query("creator_id", String::new());
        }
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Gets one managed index (`GET
    /// /v1/context/search-indexes/{index_name}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `index_name` is empty/`.`/`..`, before
    /// any request; otherwise as in [`SearchIndexes::list`].
    pub async fn get(
        &self,
        index_name: &str,
        opts: &RequestOptions,
    ) -> Result<ManagedIndex, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let response = self
            .client
            .send(RawRequest::get(format!("{PATH}/{name}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Updates one managed index (`PUT
    /// /v1/context/search-indexes/{index_name}`, `202`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::create`], with the update typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `index_name`.
    pub async fn update(
        &self,
        index_name: &str,
        req: &UpdateIndexRequest,
        opts: &RequestOptions,
    ) -> Result<ManagedIndex, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &UPDATE_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{name}"));
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Deletes one managed index (`DELETE
    /// /v1/context/search-indexes/{index_name}`, `202`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::get`].
    pub async fn delete(
        &self,
        index_name: &str,
        opts: &RequestOptions,
    ) -> Result<DeleteIndexResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let response = self
            .client
            .send(RawRequest::delete(format!("{PATH}/{name}")), opts)
            .await?;
        decode(&response.body)
    }

    /// Ingests documents into one index (`POST
    /// /v1/context/search-indexes/{index_name}/documents`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::create`], with the ingest typed keys, plus
    /// [`Error::InvalidConfig`] for an empty/`.`/`..` `index_name`.
    pub async fn ingest_documents(
        &self,
        index_name: &str,
        req: &IngestDocumentsRequest,
        opts: &RequestOptions,
    ) -> Result<IngestDocumentsResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &INGEST_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{name}/documents"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Deletes documents from one index (`DELETE
    /// /v1/context/search-indexes/{index_name}/documents`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::ingest_documents`], with the delete-documents
    /// typed keys.
    pub async fn delete_documents(
        &self,
        index_name: &str,
        req: &DeleteDocumentsRequest,
        opts: &RequestOptions,
    ) -> Result<DeleteDocumentsResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &DELETE_DOCS_TYPED_KEYS)?;
        let mut request = RawRequest::delete(format!("{PATH}/{name}/documents"));
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        decode(&response.body)
    }

    /// Searches one index (`POST
    /// /v1/context/search-indexes/{index_name}/search`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::ingest_documents`], with the search typed
    /// keys.
    pub async fn search(
        &self,
        index_name: &str,
        req: &SearchIndexRequest,
        opts: &RequestOptions,
    ) -> Result<SearchResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &SEARCH_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{name}/search"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Navigates to the chunks adjacent to a position (`POST
    /// /v1/context/search-indexes/{index_name}/navigate`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::ingest_documents`], with the navigate typed
    /// keys.
    pub async fn navigate(
        &self,
        index_name: &str,
        req: &NavigateRequest,
        opts: &RequestOptions,
    ) -> Result<NavigationResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &NAVIGATE_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{name}/navigate"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Reads the chunks of a source within a span (`POST
    /// /v1/context/search-indexes/{index_name}/read`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::ingest_documents`], with the read typed keys.
    pub async fn read(
        &self,
        index_name: &str,
        req: &ReadRequest,
        opts: &RequestOptions,
    ) -> Result<NavigationResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &READ_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{name}/read"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Greps for a pattern within a source (`POST
    /// /v1/context/search-indexes/{index_name}/grep`).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::ingest_documents`], with the grep typed keys.
    pub async fn grep(
        &self,
        index_name: &str,
        req: &GrepRequest,
        opts: &RequestOptions,
    ) -> Result<NavigationResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = build_body(req, &req.extra, &GREP_TYPED_KEYS)?;
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{name}/grep"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets one chunk (`GET
    /// /v1/context/search-indexes/{index_name}/chunks/{chunk_id}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `index_name` or `chunk_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`SearchIndexes::list`].
    pub async fn get_chunk(
        &self,
        index_name: &str,
        chunk_id: &str,
        opts: &RequestOptions,
    ) -> Result<NavigationResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let chunk = encode_segment(chunk_id, "chunk_id")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{name}/chunks/{chunk}")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Gets the stored summary of one index in one language (`GET
    /// /v1/context/search-indexes/{index_name}/summary_field/{language}`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `index_name` is empty/`.`/`..`, before
    /// any request; otherwise as in [`SearchIndexes::list`].
    pub async fn get_index_summary(
        &self,
        index_name: &str,
        language: &SummaryLanguage,
        opts: &RequestOptions,
    ) -> Result<IndexSummary, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let lang = encode_segment(language.as_str(), "language")?;
        let response = self
            .client
            .send(
                RawRequest::get(format!("{PATH}/{name}/summary_field/{lang}")),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Generates the summary of one index in one language, streamed as
    /// NDJSON (`POST
    /// /v1/context/search-indexes/{index_name}/summary_field/{language}`,
    /// `200 application/x-ndjson`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `index_name` is empty/`.`/`..`, before
    /// any request; otherwise any [`Error`] of
    /// [`Client::stream`](crate::Client::stream).
    pub async fn generate_index_summary(
        &self,
        index_name: &str,
        language: &SummaryLanguage,
        force: bool,
        opts: &StreamOptions,
    ) -> Result<SummaryStream, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let lang = encode_segment(language.as_str(), "language")?;
        let request = RawRequest {
            method: reqwest::Method::POST,
            path: format!("{PATH}/{name}/summary_field/{lang}"),
            query: vec![("force".to_owned(), force.to_string())],
            headers: Vec::new(),
            body: crate::RawBody::Empty,
            idempotency: crate::Idempotency::Unsafe,
        };
        let raw = self.client.stream(request, opts).await?;
        Ok(SummaryStream::new(raw))
    }

    /// Sets the summary of one index in one language (`PUT
    /// /v1/context/search-indexes/{index_name}/summary_field/{language}`);
    /// the `200` body is returned as passthrough JSON (`null` when empty).
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::create`], with the set-summary typed keys,
    /// plus [`Error::InvalidConfig`] for an empty/`.`/`..` `index_name`.
    pub async fn set_index_summary(
        &self,
        index_name: &str,
        language: &SummaryLanguage,
        req: &SetSummaryRequest,
        opts: &RequestOptions,
    ) -> Result<Value, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let lang = encode_segment(language.as_str(), "language")?;
        let body = build_body(req, &req.extra, &SET_SUMMARY_TYPED_KEYS)?;
        let mut request = RawRequest::put(format!("{PATH}/{name}/summary_field/{lang}"));
        request.body = crate::RawBody::Json(body);
        let response = self.client.send(request, opts).await?;
        if response.body.iter().all(u8::is_ascii_whitespace) {
            return Ok(Value::Null);
        }
        serde_json::from_slice(&response.body).map_err(|source| Error::Decode { source })
    }
}

/// The response of `PATCH
/// /v1/context/search-indexes/{index_name}/documents/{document_id}`
/// (`UpdateDocumentResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UpdateDocumentResponse {
    /// The updated document id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    /// How many chunks the document now has.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_count: Option<i64>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The response of `POST
/// /v1/context/search-indexes/{index_name}/documents/delete`
/// (`DeleteDocumentsByFilterResponse`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DeleteDocumentsByFilterResponse {
    /// How many documents matched the filter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matched: Option<i64>,
    /// The ids of the deleted documents.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deleted_document_ids: Option<Vec<String>>,
    /// Whether more documents match beyond this page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub has_more: Option<bool>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl SearchIndexes<'_> {
    /// Updates one document of one index (`PATCH
    /// /v1/context/search-indexes/{index_name}/documents/{document_id}`);
    /// the body is passthrough JSON.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when `index_name` or `document_id` is
    /// empty/`.`/`..`, before any request; otherwise as in
    /// [`SearchIndexes::ingest_documents`], with a 2xx body that is not a
    /// JSON object of the update shape mapped to [`Error::Decode`].
    pub async fn update_document(
        &self,
        index_name: &str,
        document_id: &str,
        body: Value,
        opts: &RequestOptions,
    ) -> Result<UpdateDocumentResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let doc = encode_segment(document_id, "document_id")?;
        let response = self
            .client
            .send(
                RawRequest::patch_json(format!("{PATH}/{name}/documents/{doc}"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }

    /// Deletes the documents of one index matching a filter (`POST
    /// /v1/context/search-indexes/{index_name}/documents/delete`); the
    /// filter is passthrough JSON sent as `{"filter": ...}`.
    ///
    /// # Errors
    ///
    /// As in [`SearchIndexes::update_document`].
    pub async fn delete_documents_by_filter(
        &self,
        index_name: &str,
        filter: Value,
        opts: &RequestOptions,
    ) -> Result<DeleteDocumentsByFilterResponse, Error> {
        let name = encode_segment(index_name, "index_name")?;
        let body = serde_json::json!({ "filter": filter });
        let response = self
            .client
            .send(
                RawRequest::post_json(format!("{PATH}/{name}/documents/delete"), body),
                opts,
            )
            .await?;
        decode(&response.body)
    }
}
