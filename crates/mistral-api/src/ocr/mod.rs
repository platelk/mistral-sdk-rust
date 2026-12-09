//! OCR (`POST /v1/ocr`), typed on top of
//! [`Client::send`](crate::Client::send).
//!
//! [`Client::ocr`] returns the typed accessor [`Ocr`]: [`Ocr::process`]
//! sends one [`OcrRequest`] and decodes the response leniently as
//! [`OcrResponse`].

mod request;
mod response;

pub use request::{ConfidenceScoresGranularity, OcrDocument, OcrPages, OcrRequest, TableFormat};
pub use response::{
    OcrBlock, OcrImage, OcrPage, OcrResponse, OcrTextBlock, OcrUsage, PageDimensions,
};

use serde_json::Value;

use crate::{Client, Error, RawRequest, RequestOptions};

/// The endpoint path of OCR.
const PATH: &str = "/v1/ocr";

/// The wire names of the typed fields of [`OcrRequest`]; a top-level
/// `extra` key reusing one of them is rejected before any request.
const TYPED_KEYS: [&str; 14] = [
    "model",
    "document",
    "pages",
    "include_image_base64",
    "table_format",
    "image_limit",
    "image_min_size",
    "bbox_annotation_format",
    "document_annotation_format",
    "document_annotation_prompt",
    "extract_header",
    "extract_footer",
    "include_blocks",
    "confidence_scores_granularity",
];

impl Client {
    /// Returns the OCR accessor.
    #[must_use]
    pub fn ocr(&self) -> Ocr<'_> {
        Ocr { client: self }
    }
}

/// The typed OCR accessor, returned by [`Client::ocr`].
#[allow(clippy::module_name_repetitions)]
pub struct Ocr<'a> {
    client: &'a Client,
}

impl Ocr<'_> {
    /// Sends one OCR request (`POST /v1/ocr`, safe to retry) and decodes
    /// the response leniently as [`OcrResponse`].
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] when a top-level `extra` key names a typed
    /// field of the request, before any request is sent; otherwise any
    /// [`Error`] of [`Client::send`](crate::Client::send), with a 2xx body
    /// that is not a JSON object mapped to [`Error::Decode`].
    pub async fn process(
        &self,
        req: &OcrRequest,
        opts: &RequestOptions,
    ) -> Result<OcrResponse, Error> {
        for key in TYPED_KEYS {
            if req.extra.contains_key(key) {
                return Err(Error::InvalidConfig { field: "extra" });
            }
        }
        let body: Value = serde_json::to_value(req).map_err(|source| Error::Decode { source })?;
        let raw = RawRequest::post_json(PATH, body);
        let resp = self.client.send(raw, opts).await?;
        serde_json::from_slice(&resp.body).map_err(|source| Error::Decode { source })
    }
}
