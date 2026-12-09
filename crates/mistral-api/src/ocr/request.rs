//! Request types for `POST /v1/ocr`.

use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::Nullable;
use crate::chat::ResponseFormat;

/// A request of `POST /v1/ocr`. Serialised key order is `model`,
/// `document`, then the optional fields (`pages`, `include_image_base64`,
/// `table_format`, each omitted when `None`), then the flattened `extra`
/// map last.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OcrRequest {
    /// The model id, e.g. `mistral-ocr-latest`.
    pub model: String,
    /// The document to run OCR on.
    pub document: OcrDocument,
    /// The specific pages to process, when requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages: Option<OcrPages>,
    /// Whether to include image base64 data in the response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_image_base64: Option<bool>,
    /// The table format of the extracted tables.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub table_format: Option<TableFormat>,
    /// The maximum number of images to extract.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub image_limit: Nullable<u32>,
    /// The minimum size of images to extract, in pixels.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub image_min_size: Nullable<u32>,
    /// The response format of the bounding-box annotations.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub bbox_annotation_format: Nullable<ResponseFormat>,
    /// The response format of the document annotations.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub document_annotation_format: Nullable<ResponseFormat>,
    /// The prompt for the document annotations.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub document_annotation_prompt: Nullable<String>,
    /// Whether to extract the header of each page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extract_header: Option<bool>,
    /// Whether to extract the footer of each page.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extract_footer: Option<bool>,
    /// Whether to include the extracted blocks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub include_blocks: Option<bool>,
    /// The granularity of the confidence scores.
    #[serde(default, skip_serializing_if = "Nullable::is_absent")]
    pub confidence_scores_granularity: Nullable<ConfidenceScoresGranularity>,
    /// Extra fields the crate does not model, flattened last. A key that
    /// names a typed field of this request is
    /// `Error::InvalidConfig { field: "extra" }` before any request.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl OcrRequest {
    /// Builds a request for `model` on `document` with every optional field
    /// unset and an empty `extra` map.
    #[must_use]
    pub fn new(model: impl Into<String>, document: OcrDocument) -> Self {
        Self {
            model: model.into(),
            document,
            pages: None,
            include_image_base64: None,
            table_format: None,
            image_limit: Nullable::Absent,
            image_min_size: Nullable::Absent,
            bbox_annotation_format: Nullable::Absent,
            document_annotation_format: Nullable::Absent,
            document_annotation_prompt: Nullable::Absent,
            extract_header: None,
            extract_footer: None,
            include_blocks: None,
            confidence_scores_granularity: Nullable::Absent,
            extra: Map::new(),
        }
    }
}

/// The document to run OCR on, tagged by `type` on the wire.
///
/// Decoding never fails: a value that is not an object, has a missing or
/// non-string `type`, an unknown `type`, or a known `type` with a missing
/// or wrong-typed required field decodes as [`OcrDocument::Unknown`]. A
/// known type with fields beyond those of the variant decodes as the known
/// variant and the extra fields are dropped.
#[derive(Clone, Debug, PartialEq)]
pub enum OcrDocument {
    /// A document URL chunk: `{"type":"document_url","document_url":..,
    /// "document_name":..}`; `document_name` is omitted when `None`.
    DocumentUrl {
        /// The document URL.
        document_url: String,
        /// The document name, when given.
        document_name: Option<String>,
    },
    /// An image URL chunk: `{"type":"image_url","image_url":..}`.
    ImageUrl {
        /// The image URL or data URI.
        image_url: String,
    },
    /// A file chunk: `{"type":"file","file_id":..}`.
    File {
        /// The id of an uploaded file.
        file_id: String,
    },
    /// Any other document, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

impl Serialize for OcrDocument {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::DocumentUrl {
                document_url,
                document_name,
            } => {
                let mut map = serializer.serialize_map(None)?;
                map.serialize_entry("type", "document_url")?;
                map.serialize_entry("document_url", document_url)?;
                if let Some(document_name) = document_name {
                    map.serialize_entry("document_name", document_name)?;
                }
                map.end()
            }
            Self::ImageUrl { image_url } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "image_url")?;
                map.serialize_entry("image_url", image_url)?;
                map.end()
            }
            Self::File { file_id } => {
                let mut map = serializer.serialize_map(Some(2))?;
                map.serialize_entry("type", "file")?;
                map.serialize_entry("file_id", file_id)?;
                map.end()
            }
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for OcrDocument {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let Some(object) = value.as_object() else {
            return Ok(Self::Unknown(value));
        };
        let Some(kind) = object.get("type").and_then(Value::as_str) else {
            return Ok(Self::Unknown(value));
        };
        // A required string field: present and a string, else `Unknown`.
        fn required_string(object: &Map<String, Value>, key: &str) -> Option<String> {
            match object.get(key) {
                Some(Value::String(text)) => Some(text.clone()),
                _ => None,
            }
        }
        match kind {
            "document_url" => match required_string(object, "document_url") {
                Some(document_url) => {
                    let document_name = match object.get("document_name") {
                        None | Some(Value::Null) => None,
                        Some(Value::String(name)) => Some(name.clone()),
                        // A wrong-typed optional field falls back to `Unknown`.
                        Some(_) => return Ok(Self::Unknown(value)),
                    };
                    Ok(Self::DocumentUrl {
                        document_url,
                        document_name,
                    })
                }
                None => Ok(Self::Unknown(value)),
            },
            "image_url" => match required_string(object, "image_url") {
                Some(image_url) => Ok(Self::ImageUrl { image_url }),
                None => Ok(Self::Unknown(value)),
            },
            "file" => match required_string(object, "file_id") {
                Some(file_id) => Ok(Self::File { file_id }),
                None => Ok(Self::Unknown(value)),
            },
            _ => Ok(Self::Unknown(value)),
        }
    }
}

/// The granularity of the confidence scores: an open string enum, any
/// unknown granularity kept verbatim in
/// [`ConfidenceScoresGranularity::Unknown`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfidenceScoresGranularity {
    /// `"word"`.
    Word,
    /// `"page"`.
    Page,
    /// `"block"`.
    Block,
    /// Any other granularity string, serialised verbatim.
    Unknown(String),
}

impl Serialize for ConfidenceScoresGranularity {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Word => serializer.serialize_str("word"),
            Self::Page => serializer.serialize_str("page"),
            Self::Block => serializer.serialize_str("block"),
            Self::Unknown(value) => serializer.serialize_str(value),
        }
    }
}

impl<'de> Deserialize<'de> for ConfidenceScoresGranularity {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "word" => Self::Word,
            "page" => Self::Page,
            "block" => Self::Block,
            _ => Self::Unknown(value),
        })
    }
}

/// The specific pages to process, untagged on the wire: a list of page
/// indexes (`[0, 2]`) or a range string (`"0-3"`). Page numbers start at 0.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum OcrPages {
    /// A list of page indexes.
    List(Vec<u32>),
    /// A range string, e.g. `"0-3"`.
    Range(String),
}

/// The table format of the extracted tables: an open string enum, any
/// unknown format kept verbatim in [`TableFormat::Unknown`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableFormat {
    /// `"markdown"`.
    Markdown,
    /// `"html"`.
    Html,
    /// Any other format string, serialised verbatim.
    Unknown(String),
}

impl TableFormat {
    fn as_str(&self) -> &str {
        match self {
            Self::Markdown => "markdown",
            Self::Html => "html",
            Self::Unknown(value) => value,
        }
    }
}

impl Serialize for TableFormat {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for TableFormat {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "markdown" => Self::Markdown,
            "html" => Self::Html,
            _ => Self::Unknown(value),
        })
    }
}
