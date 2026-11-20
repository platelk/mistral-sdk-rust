//! Response types for `POST /v1/ocr`.
//!
//! Decoding is lenient: every field is optional or defaulted, a missing or
//! `null` field never fails decoding, and unmodelled keys are kept in
//! `extra`. A present field of the wrong JSON type fails decoding with
//! [`crate::Error::Decode`]. The never-fail enums
//! ([`OcrDocument`](super::OcrDocument), [`OcrBlock`]) fall back to their
//! `Unknown` variant instead.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

/// The response of `POST /v1/ocr`, decoded leniently: a missing or `null`
/// field decodes to its default, a present field of the wrong JSON type
/// fails the decode, and unknown keys are kept in `extra`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OcrResponse {
    /// The extracted pages.
    #[serde(
        default,
        deserialize_with = "null_to_default",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub pages: Vec<OcrPage>,
    /// The model that produced the response.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// The usage information.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage_info: Option<OcrUsage>,
    /// The document annotation, when one was requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub document_annotation: Option<String>,
    /// Every other field of the response.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The usage information of an [`OcrResponse`], decoded leniently like the
/// envelope.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OcrUsage {
    /// How many pages were processed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pages_processed: Option<u32>,
    /// The document size in bytes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_size_bytes: Option<u64>,
    /// Every other field of the usage object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One page of an [`OcrResponse`], decoded leniently like the envelope.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OcrPage {
    /// The page index, starting at 0.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub index: Option<u32>,
    /// The page content in markdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub markdown: Option<String>,
    /// The images extracted from the page.
    #[serde(
        default,
        deserialize_with = "null_to_default",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub images: Vec<OcrImage>,
    /// The page dimensions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<PageDimensions>,
    /// The content blocks of the page, when blocks were requested.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocks: Option<Vec<OcrBlock>>,
    /// Every other field of the page (for example `tables`, `hyperlinks`,
    /// `header`, `footer`, `confidence_scores`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// The dimensions of an [`OcrPage`], decoded leniently like the envelope.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PageDimensions {
    /// The resolution in dots per inch.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dpi: Option<u32>,
    /// The page height in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    /// The page width in pixels.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    /// Every other field of the dimensions object.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One image extracted from an [`OcrPage`], decoded leniently like the
/// envelope.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OcrImage {
    /// The image id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The x coordinate of the top-left corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_left_x: Option<i64>,
    /// The y coordinate of the top-left corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_left_y: Option<i64>,
    /// The x coordinate of the bottom-right corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_right_x: Option<i64>,
    /// The y coordinate of the bottom-right corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_right_y: Option<i64>,
    /// The base64 data of the image, when `include_image_base64` was set.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub image_base64: Option<String>,
    /// Every other field of the image (for example `image_annotation`).
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// One content block of an [`OcrPage`].
///
/// Decoding never fails: a block whose `type` is one of the known kinds
/// decodes as [`OcrBlock::Known`]; any other value — a missing or
/// non-string `type`, an unknown `type`, or a known `type` with a
/// wrong-typed field — decodes as [`OcrBlock::Unknown`] holding the whole
/// object, re-serialised unchanged.
#[derive(Clone, Debug, PartialEq)]
pub enum OcrBlock {
    /// A block of a known kind.
    Known(OcrTextBlock),
    /// Any other block, kept as the whole JSON value and re-serialised
    /// unchanged.
    Unknown(Value),
}

/// The wire `type` values that decode as [`OcrBlock::Known`].
const KNOWN_BLOCK_KINDS: [&str; 13] = [
    "aside_text",
    "caption",
    "code",
    "equation",
    "footer",
    "header",
    "image",
    "list",
    "references",
    "signature",
    "table",
    "text",
    "title",
];

impl Serialize for OcrBlock {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        match self {
            Self::Known(block) => block.serialize(serializer),
            Self::Unknown(value) => value.serialize(serializer),
        }
    }
}

impl<'de> Deserialize<'de> for OcrBlock {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = Value::deserialize(deserializer)?;
        let known = value
            .as_object()
            .and_then(|object| object.get("type"))
            .and_then(Value::as_str)
            .is_some_and(|kind| KNOWN_BLOCK_KINDS.contains(&kind));
        if known {
            match OcrTextBlock::deserialize(value.clone()) {
                Ok(block) => Ok(Self::Known(block)),
                Err(_) => Ok(Self::Unknown(value)),
            }
        } else {
            Ok(Self::Unknown(value))
        }
    }
}

/// A block of a known kind: `kind` is the wire `type` string. A known block
/// re-serialises to the same JSON it was decoded from, except that explicit
/// `null` fields are dropped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OcrTextBlock {
    /// The block kind (the wire `type`).
    #[serde(rename = "type")]
    pub kind: String,
    /// The text content of the block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content: Option<String>,
    /// The x coordinate of the top-left corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_left_x: Option<i64>,
    /// The y coordinate of the top-left corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_left_y: Option<i64>,
    /// The x coordinate of the bottom-right corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_right_x: Option<i64>,
    /// The y coordinate of the bottom-right corner.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bottom_right_y: Option<i64>,
    /// Every other field of the block (for example `confidence_scores`).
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
