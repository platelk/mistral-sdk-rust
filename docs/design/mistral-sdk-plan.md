# mistral-sdk-rust: design note and plan

Status: draft (plan `mistral-sdk`, b18e716e). Owner: Kevin. Lead: team mistral-sdk.

## Why

hivemind-v2's `hm-llm` holds a working Mistral HTTP client (retry with
Retry-After and jitter, admission limit, strict-JSON chat, image input,
embeddings) mixed with Hivemind prompts, roles and ports. Other projects
(axiomrift, future tools) need the same client. This repository holds the
generic part, with no Hivemind type, so each consumer depends on one tested
client instead of copying it.

## Scope

In: `mistral-api` (chat, embeddings, OCR, files, models), `mistral-workflows`
(Workflows worker boot and whoami on the Temporal Rust SDK), `mistral-agents`
(Agents API sessions, agents CRUD, tool callbacks), `mistral-test-support`
(unpublished stub HTTP server). Then hivemind-v2 `hm-llm` depends on
`mistral-api` by git tag, behaviour unchanged.

Out: Hivemind types, prompts, roles, `HM_*` env names; Koyeb/MistralSandbox
provisioning (a worker-side concern, not a client API; decision
`sandbox-scope`); streaming chat (no consumer yet); `mistral-apps` and the
blokhus client until a consumer asks; real Mistral calls in tests.

## Constraints

- Every public item documented (`missing_docs` is `warn`, CI runs clippy
  `-D warnings`, so it is an error); `unwrap_used`/`expect_used` denied
  outside tests.
- Tests are deterministic: no real sleeps. Retry and admission timing use
  `tokio::time::pause()` / `#[tokio::test(start_paused = true)]`; the stub
  server answers from a script.
- No real Mistral call in tests. Each crate may carry `tests/live.rs` with
  every test `#[ignore]`, reading `MISTRAL_API_KEY`, run by hand only.
- Laptop: crate-scoped cargo (`cargo test -p <crate>`), never
  `cargo test --workspace`. CI (Woodpecker `gates`) runs the workspace.
- `main` changes only by PR, green CI and auto-merge.

## Workspace layout

```
crates/
  mistral-api/            the HTTP client (published name pending Q crate-names-publish)
    src/lib.rs            re-exports; declares every module below
    src/client.rs         Client, ClientBuilder, RequestOptions
    src/error.rs          Error, ValidationDetail
    src/retry.rs          RetryPolicy, delay(), send loop (pub(crate))
    src/admission.rs      Admission (concurrency + start spacing)
    src/common.rs         Usage, ApiKey, Reasoning
    src/{chat,embeddings,ocr,files,models}/mod.rs   one module per endpoint
    examples/<endpoint>.rs
  mistral-test-support/   publish = false; StubServer, Reply, Recorded
  mistral-workflows/
  mistral-agents/
```

## mistral-api public API sketch

```rust
pub struct ApiKey(/* private */);           // Debug prints "ApiKey(***)"
impl ApiKey { pub fn new(String) -> Self; pub fn expose(&self) -> &str; }

pub struct Client { /* Arc inner: reqwest::Client, key, base_url, policy, admission */ }
impl Client {
    pub fn builder(api_key: ApiKey) -> ClientBuilder;
    /// Reads MISTRAL_API_KEY only (decision env-loading).
    pub fn from_env() -> Result<Client, Error>;
    pub fn chat(&self) -> chat::Chat<'_>;          // per-endpoint handles
    pub fn embeddings(&self) -> embeddings::Embeddings<'_>;
    pub fn ocr(&self) -> ocr::Ocr<'_>;
    pub fn files(&self) -> files::Files<'_>;
    pub fn models(&self) -> models::Models<'_>;
    /// Low-level hook for sibling crates (decision agents-transport):
    /// sends `body` to `{base_url}{path}` with bearer auth through the
    /// retry loop and admission, returns the 2xx body bytes.
    pub async fn send_raw(&self, req: RawRequest, opts: &RequestOptions) -> Result<RawResponse, Error>;
    pub fn base_url(&self) -> &str;
}
pub struct ClientBuilder { /* base_url, timeout, retry, admission */ }
impl ClientBuilder {
    pub fn base_url(self, url: impl Into<String>) -> Self; // https, or http to loopback
    pub fn timeout(self, Duration) -> Self;                 // default 30 s
    pub fn retry(self, RetryPolicy) -> Self;
    pub fn admission(self, Admission) -> Self;              // default: unlimited
    pub fn build(self) -> Result<Client, Error>;            // InvalidConfig { field }
}
#[derive(Clone, Debug, Default)]
pub struct RequestOptions { pub timeout: Option<Duration>, pub max_retries: Option<u32> }

pub struct RetryPolicy { pub max_retries: u32, pub backoff_base: Duration,
                         pub max_backoff: Duration, pub max_retry_after: Duration }
// default: 3 retries, 500 ms base, 8 s cap, 30 s Retry-After cap (hm-llm values)

pub struct Admission { /* max_in_flight, min start spacing */ }
impl Admission { pub fn new(max_in_flight: usize, rate_per_s: u32) -> Result<Self, Error>; }

#[non_exhaustive] #[derive(thiserror::Error, Debug)]
pub enum Error {
    MissingApiKey,
    InvalidConfig { field: &'static str },
    Transport { #[source] source: reqwest::Error },
    Timeout,
    RateLimited { attempts: u32, retry_after: Option<Duration> },
    Api { status: u16, body: String },             // lossy, <= 512 bytes
    Validation { detail: Vec<ValidationDetail>, body: String }, // HTTP 422
    Decode { #[source] source: serde_json::Error },
    EmptyResponse,
    CountMismatch { expected: usize, got: usize },
    BadIndex { index: usize },
}
impl Error { pub fn is_transient(&self) -> bool; }

pub struct Usage { pub prompt_tokens: Option<u64>, pub completion_tokens: Option<u64>,
                   pub total_tokens: Option<u64>, pub extra: Map<String, Value> }
pub enum Reasoning { None, Low, Medium, High, Unknown(String) } // wire: reasoning_effort
```

Retry semantics are hm-llm's, unchanged: 429, 5xx, timeout and connect
errors retry; Retry-After (delta-seconds or HTTP-date, and `retry-after-ms`)
wins and is never jittered, capped at `max_retry_after`; otherwise full
jitter on `base * 2^(n-1)` capped at `max_backoff`; every 429 logs one WARN
naming its `x-ratelimit*`/`ratelimit*` headers; the admission permit is held
until the body is read and released before the backoff sleep; redirects are
not followed. The last 429's Retry-After is carried by `RateLimited`.

### Endpoints

| module | calls | key types |
|---|---|---|
| `chat` | `create(ChatRequest, &RequestOptions) -> ChatResponse`; `create_json::<T>(…)` parses the first choice's text content as T | `ChatRequest{model, messages, temperature?, max_tokens?, response_format?, tools?, tool_choice?, reasoning_effort?, …}`, `Message` (system/user/assistant/tool), `ContentPart::{Text, ImageUrl{url, detail?}, Unknown}`, `ImageUrl::from_png_bytes` (base64 data URI, from hm-llm judge), `ResponseFormat::JsonSchema{name, schema, strict}` (wire key `schema`), `Tool`, `ToolCall{id, function{name, arguments: String or object}}`, `FinishReason` open enum, `ChatResponse::text()` (hm-llm `content_text` rule) |
| `embeddings` | `create(EmbeddingRequest) -> EmbeddingResponse`; `embed_all(model, inputs, chunk)` sends serial chunks of at most 64 and checks index/count | wire key `input`; `output_dimension?`, `output_dtype?` |
| `ocr` | `process(OcrRequest) -> OcrResponse` | `Document::{DocumentUrl, ImageUrl, FileId}`; pages with `markdown`, `images`, `dimensions`; open `blocks` |
| `files` | `upload` (multipart), `list`, `get`, `delete`, `download` (bytes) | `FileObject` (wire key `bytes` for size), `Purpose` open enum |
| `models` | `list`, `get(id)` | `ModelCard` union by `type` with `Unknown` |

Serde rule for every wire type: required fields stay strict, every other
field is `Option` with `skip_serializing_if = "Option::is_none"`, response
structs keep unknown fields in `#[serde(flatten)] extra: Map<String, Value>`,
open enums carry `Unknown(String)`.

### Fakes

`mistral-test-support::StubServer` (port of hm-llm `tests/common/mod.rs`): a
`tokio::net::TcpListener` on 127.0.0.1:0 that records each request (method,
path, lowercased headers, raw body, parsed JSON) and answers from a script of
`Reply` values. Every crate's tests point `ClientBuilder::base_url` at it.
An in-memory fake of the endpoint handles is not shipped: consumers fake at
their own port (hm-llm already does), and the stub covers the wire.

## mistral-workflows

Port of hm-workflows `whoami.rs`, `wf_v1.rs`, the generic part of
`worker_boot.rs` and `probe.rs` (`pick_dial_addr`, `Versioning`):
`WorkerInfo`, `whoami(&Client)`, `BootConfig` built by builder or an injected
lookup (no `HM_*` names; `MISTRAL_API_KEY` only), `register_body`, `connect`,
`start_worker`, `wf_v1::{encode, decode}`. IPv4-first dial is an option,
default off (decision `workflows-ipv4`). `temporalio-{sdk,client,common,
workflow} = "=1.2.0"`, `default-features = false`, `vendored-protox`
(decision `temporal-pin`); no protoc.

## mistral-agents

Wire protocol from `mistralai/vibe_agents` (installed next to mistralai
3.7.0): plain HTTPS + JSON under `{base}/v2/agents`, bearer auth, SSE over
GET for events, no websockets. Depends on `mistral-api` for transport
(`Client::send_raw`). Modules: `sessions` (create with idempotency key, list
by cursor, get, rename, archive, commands, `message/send`, `events/history`,
SSE `events`), `agents` (CRUD and by-name), `callbacks` (list, SSE stream,
post result), `sse` (line parser: `data:` framing, heartbeats). The unit that
builds `callbacks` reads `api_models_v1.py` for the payload shapes first.

## Alternatives weighed

- wiremock instead of a hand-rolled stub: rejected; hm-llm's stub already
  covers its tests, and one fewer dependency tree for consumers' dev builds.
- A public `Transport` trait for faking: rejected; it leaks reqwest types or
  forces boxing, and consumers already fake at their own port.
- hm-llm re-exporting `mistral_api::Error` as `LlmError`: rejected; its
  pinned Display strings (`tests/error_display.rs`) and `InvalidEmbedding`
  stay Hivemind's; hm-llm wraps (decision `error-strings`).

## Units and waves

| unit | size | depends_on | wave |
|---|---|---|---|
| `contract` | M: <= 1,000,000 | none | 1 |
| `api-chat` | M | contract | 2 |
| `api-embeddings` | S: <= 300,000 | contract | 2 |
| `api-files-models` | S | contract | 2 |
| `api-ocr` | S | contract | 2 |
| `workflows` | M | contract | 2 |
| `agents-sessions` | M | contract | 2 |
| `agents-crud-callbacks` | S | agents-sessions | 3 |
| `hm-llm-swap` (hivemind-v2 PR) | M | api-chat, api-embeddings, questions licence/versioning/crate-names | 3 |

Each unit's check is `checks/mistral-sdk/<unit>.sh`, committed on the team
branch before the unit is spawned; it copies its test file into the crate and
runs `cargo test -p <crate> --test <name>` plus crate-scoped clippy.

## Open questions (on the plan, for Kevin)

`crate-names-publish`, `licence`, `versioning`. Recommendations: keep
`mistral-*` with `publish = false`; MIT OR Apache-2.0; per-crate tags
`mistral-api-vX.Y.Z` under 0.x. Only the first tag and `hm-llm-swap` wait on
them.
