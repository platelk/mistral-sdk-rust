# Unit `api-files-models`: interface decisions (binding)

Test: `checks/mistral-sdk/api-files-models/files_models.rs`, copied to `crates/mistral-api/tests/files_models.rs`.
Examples: `crates/mistral-api/examples/files.rs` and `crates/mistral-api/examples/models.rs`
(compile; use `Client::from_env`).

## Path segments

Ids are percent-encoded as one path segment: every byte outside the RFC 3986
unreserved set (`A-Z a-z 0-9 - . _ ~`) is encoded, except that `:` and `@`
may stay literal (`a/b c` -> `a%2Fb%20c`).

## Files (`src/files/**`)

- `Client::files(&self) -> Files<'_>` (`mistral_api::files::Files`).
- `upload(&self, file: UploadFile, opts: &RequestOptions) -> Result<FileObject, Error>`:
  `POST /v1/files`, `RawRequest::post_multipart` (`Idempotency::Unsafe`: 5xx
  or timeout -> `Error::Ambiguous`, never retried). Multipart text fields
  first (`purpose` when set), then the file part named `file` with
  `filename=<file_name>`.
- `list(&self, query: &ListFiles, opts: &RequestOptions) -> Result<FileList, Error>`:
  `GET /v1/files`; query params in order `page`, `page_size`, `purpose`, each
  only when `Some` (no `?` when all `None`).
- `get(&self, file_id: &str, opts: &RequestOptions) -> Result<FileObject, Error>`: `GET /v1/files/{id}`.
- `delete(&self, file_id: &str, opts: &RequestOptions) -> Result<DeletedFile, Error>`:
  `DELETE /v1/files/{id}`, `Idempotency::Unsafe`.
- `download(&self, file_id: &str, opts: &StreamOptions) -> Result<RawStream, Error>`:
  `GET /v1/files/{id}/content` via `Client::stream`.
- `UploadFile::new(file_name: impl Into<String>, bytes: impl Into<bytes::Bytes>)`
  (accepts `Vec<u8>`); pub fields `file_name: String`, `bytes: Bytes`,
  `purpose: Option<FilePurpose>`.
- `ListFiles{page: Option<u32>, page_size: Option<u32>, purpose: Option<FilePurpose>}`, `Default`.
- `FilePurpose` open string enum: `FineTune`="fine-tune", `Batch`="batch",
  `Ocr`="ocr", `Unknown(String)`; `Clone + Debug + PartialEq + Serialize + Deserialize`.
- Lenient `FileObject{id: Option<String>, object: Option<String>,
  bytes: Option<u64>, created_at: Option<i64>, filename: Option<String>,
  purpose: Option<FilePurpose>, sample_type: Option<String>,
  source: Option<String>, num_lines: Option<u64>, mimetype: Option<String>, extra}`
  (`signature`, `visibility`, `expires_at` are not modelled: they land in `extra`).
- Lenient `FileList{data: Vec<FileObject>, object: Option<String>, total: Option<u64>, extra}`.
- Lenient `DeletedFile{id: Option<String>, object: Option<String>, deleted: Option<bool>, extra}`.

## Models (`src/models/**`)

- `Client::models(&self) -> Models<'_>` (`mistral_api::models::Models`).
- `list(&self, opts: &RequestOptions) -> Result<ModelList, Error>`: `GET /v1/models`.
- `get(&self, model_id: &str, opts: &RequestOptions) -> Result<ModelCard, Error>`: `GET /v1/models/{id}`.
- Lenient `ModelList{object: Option<String>, data: Vec<ModelCard>, extra}`.
- `ModelCard::{Base(BaseModelCard), FineTuned(FineTunedModelCard), Unknown(Value)}`
  (`Clone + Debug + PartialEq + Serialize + Deserialize`), chosen by `type`
  (`"base"`, `"fine-tuned"`); any other or missing `type` -> `Unknown` with
  the whole object, re-serialised unchanged. Known cards serialise with their
  `type` tag and decode back equal. `ModelCard::id(&self) -> Option<&str>`
  (for `Unknown`, its `id` string if any).
- Lenient `BaseModelCard{id, object: Option<String>, created: Option<i64>,
  owned_by: Option<String>, capabilities: Option<ModelCapabilities>,
  name, description: Option<String>, max_context_length: Option<u64>,
  aliases: Vec<String>, deprecation, deprecation_replacement_model: Option<String>,
  default_model_temperature: Option<f64>, extra}`.
- `FineTunedModelCard`: the same fields plus `job: Option<String>`,
  `root: Option<String>`, `archived: Option<bool>`.
- Lenient `ModelCapabilities{completion_chat, function_calling, completion_fim,
  fine_tuning, vision, ocr, classification, moderation, audio, reasoning:
  Option<bool>, extra}`.

## Errors

422 -> `Error::Validation`; other 4xx -> `Error::Api{status, body}`.
