# Unit `api-embeddings`: interface decisions (binding)

Test: `checks/mistral-sdk/api-embeddings/embeddings.rs`, copied to `crates/mistral-api/tests/embeddings.rs`.
Example: `crates/mistral-api/examples/embeddings.rs` (compiles; uses `Client::from_env`).

## Accessor (`src/embeddings/**`)

- `Client::embeddings(&self) -> Embeddings<'_>` (`mistral_api::embeddings::Embeddings`).
- `Embeddings::create(&self, req: &EmbeddingRequest, opts: &RequestOptions) -> Result<EmbeddingResponse, Error>`:
  `POST /v1/embeddings`, `Idempotency::Safe`; returns entries in wire order,
  no count/index checks.
- `Embeddings::embed_all(&self, model: &str, inputs: &[&str], opts: &RequestOptions) -> Result<Vec<Vec<f32>>, Error>`:
  hm-llm 835c778 `embed`/`embed_chunk` behaviour:
  - empty `inputs` -> `Ok(vec![])`, no request;
  - chunks of 64, sent serially; body `{"model": model, "input": [chunk]}`;
    the first failing chunk returns its error, later chunks are not sent;
  - per chunk, entries decode strictly (`index: u64`, `embedding: Vec<f32>`
    required, `data` required): otherwise `Error::Decode`;
  - count first: `data.len() != chunk.len()` -> `CountMismatch{expected: chunk.len(), got}`;
  - then scan in response order: `index >= n` or already seen ->
    `BadIndex{index}`; after the scan the smallest missing index -> `BadIndex`;
  - `index` is chunk-relative; output is in input order.
  - `opts` is passed to every chunk's `send` unchanged (`admit`, `timeout`,
    `max_retries`); it does not force `admit: true`.

## Types

- `EmbeddingRequest::new(model: impl Into<String>, input: EmbeddingInput)`;
  pub fields `model: String`, `input: EmbeddingInput`,
  `output_dimension: Option<u32>`, `output_dtype: Option<OutputDtype>`,
  `extra: Map<String, Value>` (flattened). Key order `model`, `input`, then
  optionals; `None` omitted.
- `EmbeddingInput::{One(String), Many(Vec<String>)}` (untagged).
- `OutputDtype` open string enum: `Float`, `Int8`, `Uint8`, `Binary`,
  `Ubinary` (lowercase), `Unknown(String)`; `PartialEq + Debug + Clone + Serialize + Deserialize`.
- Lenient `EmbeddingResponse{id: Option<String>, object: Option<String>,
  model: Option<String>, usage: Option<Usage>, data: Vec<EmbeddingData>, extra}`.
- Lenient `EmbeddingData{object: Option<String>, embedding: Option<Vec<f32>>,
  index: Option<u64>, extra}`.
- All response types `Clone + Debug + Deserialize + Serialize`, unknown keys
  in `#[serde(flatten)] extra`.
