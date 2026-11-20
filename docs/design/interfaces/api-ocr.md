# Unit `api-ocr`: interface decisions (binding)

Test: `checks/mistral-sdk/api-ocr/ocr.rs`, copied to `crates/mistral-api/tests/ocr.rs`.
Example: `crates/mistral-api/examples/ocr.rs` (compiles; uses `Client::from_env`).

## Accessor (`src/ocr/**`)

- `Client::ocr(&self) -> Ocr<'_>` (`mistral_api::ocr::Ocr`).
- `Ocr::process(&self, req: &OcrRequest, opts: &RequestOptions) -> Result<OcrResponse, Error>`:
  `POST /v1/ocr`, `Idempotency::Safe`; non-JSON 2xx body -> `Error::Decode`.

## Request types (`Clone + Debug + Serialize`; enums also `Deserialize + PartialEq`)

- `OcrRequest::new(model: impl Into<String>, document: OcrDocument)`; pub
  fields `model: String`, `document: OcrDocument`, `pages: Option<OcrPages>`,
  `include_image_base64: Option<bool>`, `table_format: Option<TableFormat>`,
  `extra: Map<String, Value>` (flattened last). Key order `model`, `document`,
  then optionals; `None` omitted.
- `OcrDocument` tagged by `type`: `DocumentUrl{document_url: String,
  document_name: Option<String>}` ("document_url"), `ImageUrl{image_url: String}`
  ("image_url"), `File{file_id: String}` ("file"), `Unknown(Value)` (whole
  object, re-serialised unchanged).
- `OcrPages::{List(Vec<u32>), Range(String)}` (untagged: `[0,2]` or `"0-3"`).
- `TableFormat` open string enum: `Markdown`, `Html`, `Unknown(String)`.

## Response types (`Clone + Debug + Deserialize + Serialize`, lenient)

Every field `Option` or defaulted `Vec`; unmodelled keys (e.g. `tables`,
`hyperlinks`, `header`, `footer`, `confidence_scores`) go to `extra`.

- `OcrResponse{pages: Vec<OcrPage>, model: Option<String>,
  usage_info: Option<OcrUsage>, document_annotation: Option<String>, extra}`.
- `OcrUsage{pages_processed: Option<u32>, doc_size_bytes: Option<u64>, extra}`.
- `OcrPage{index: Option<u32>, markdown: Option<String>, images: Vec<OcrImage>,
  dimensions: Option<PageDimensions>, blocks: Option<Vec<OcrBlock>>, extra}`.
- `PageDimensions{dpi: Option<u32>, height: Option<u32>, width: Option<u32>}` (`Clone`).
- `OcrImage{id: Option<String>, top_left_x, top_left_y, bottom_right_x,
  bottom_right_y: Option<i64>, image_base64: Option<String>, extra}`.
- `OcrBlock::{Known(OcrTextBlock), Unknown(Value)}` (`PartialEq`): `Known`
  when `type` is one of `aside_text, caption, code, equation, footer, header,
  image, list, references, signature, table, text, title`; any other (or
  missing) `type` -> `Unknown` holding the whole object, re-serialised unchanged.
- `OcrTextBlock{kind: String (wire "type"), content: Option<String>,
  top_left_x, top_left_y, bottom_right_x, bottom_right_y: Option<i64>, extra}`;
  a known block re-serialises to the same JSON it was decoded from.
