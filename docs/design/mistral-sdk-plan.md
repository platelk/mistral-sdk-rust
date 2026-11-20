# mistral-sdk-rust: design note and plan

Status: draft r3 + post-cap fixes (§15) (plan `mistral-sdk`, id b18e716e). Owner: Kevin. Lead: team mistral-sdk.
This document states decisions; where review history matters it is in the
plan notes `design-review-r1`, `design-review-r2`.

## 1. Why

hivemind-v2's `hm-llm` holds a working Mistral HTTP client (retry with
Retry-After and jitter, admission limit, strict-JSON chat, image input,
embeddings) mixed with Hivemind prompts, roles and ports. Other projects need
the same client. This repository holds the generic part, with no Hivemind
type, so each consumer depends on one tested client instead of a copy.

## 2. Scope of this run

In, in order:
1. `mistral-api` transport core and the stub server (`mistral-test-support`).
2. `mistral-api` endpoints: chat, embeddings (consumer: hm-llm today);
   files, OCR, models (named in the brief; consumer: axiomrift document
   intake, intention c99b1c4e).
3. hivemind-v2 `hm-llm` on `mistral-api` (by git tag), behaviour unchanged.
4. `mistral-agents`: sessions, agents, callbacks (brief item 3).
5. `mistral-workflows` together with moving hivemind-v2 `hm-workflows` onto
   it, so no second copy lives on. Its port and its consumer swap are one
   unit pair in one wave; neither lands into a released tag without the other.

Out: Hivemind types, prompts, roles, `HM_*` env names; Koyeb/MistralSandbox
provisioning (worker-side, not a client API); streaming chat; `mistral-apps`,
blokhus; real Mistral calls in tests; crates.io publishing (pending question
`crate-names-publish`).

## 3. Constraints

- Every public item documented; clippy `-D warnings` in CI; `unwrap_used` and
  `expect_used` denied outside tests.
- Deterministic tests: no real sleeps (`#[tokio::test(start_paused = true)]`
  or `tokio::time::pause()`); the stub answers from a script.
- No real Mistral call in tests. `tests/live.rs` per crate, every test
  `#[ignore]`, reads `MISTRAL_API_KEY`, run by hand only.
- Laptop: crate-scoped cargo only (`cargo test -p <crate>`), never
  `cargo test --workspace`. Woodpecker `gates` runs the workspace.
- `main` changes only by PR + green CI + auto-merge.

## 4. Pinned sources

- hivemind-v2 at `835c7786554ec0c11cd6ea81981d9b53110cd0eb`; workers read it
  with `git -C ~/dev/github.com/platelk/hivemind-v2 show 835c778:<path>`.
- Python `mistralai` 3.7.0 and `mistralai-agents` 1.1.3, installed under
  `$TMPDIR/opencode/agents-trial/.venv/lib/python3.13/site-packages`. The
  environment is ephemeral, so each unit that reads a Python model copies the
  fields it implements into `crates/<crate>/tests/fixtures/<endpoint>/*.json`
  and records the file and its sha256 prefix in `tests/fixtures/SOURCES.md`.
  Fixtures are then the contract; the live tier (by hand) detects drift.
  sha256 prefixes at plan time: `chatcompletionrequest.py` 0b28a1f29def0e1f,
  `embeddingrequest.py` bd8171f371b1007e, `ocrrequest.py` 460e9f6eb12c68dd,
  `fileschema.py` 5c6356ffd5fe712b, `modellist.py` 0da98649f215dbce,
  `basemodelcard.py` 694c74eb131e089a, `vibe_agents/sessions_client/client.py`
  853675a56166743a, `api_models.py` 15f52ba61674c896, `api_models_v1.py`
  f94746ade1de3a43, `agents_client/client.py` ab66b2c115a8536e,
  `vibe_agents/_http.py` 548dcc190832885c.

## 5. mistral-api transport (unit `contract`)

### 5.1 Types

```rust
pub struct ApiKey(String);   // new, expose; Debug = "ApiKey(***)"; no Display
pub struct Client(Arc<Inner>);   // Clone; clones share the Admission
pub struct ClientBuilder;        // Client::builder(ApiKey)
pub struct RetryPolicy { pub max_retries: u32, pub backoff_base: Duration }
    // default 3, 500 ms; caps are constants: backoff 8 s, Retry-After 30 s
pub struct Admission;            // Admission::new(max_in_flight: usize, rate_per_s: u32) -> Result<_, Error>
pub enum Idempotency { Safe, Unsafe }
pub struct RequestOptions { pub timeout: Option<Duration>, pub max_retries: Option<u32>, pub admit: bool }
pub struct RawRequest { pub method: reqwest::Method, pub path: String,
    pub query: Vec<(String, String)>, pub headers: Vec<(String, String)>,
    pub body: RawBody, pub idempotency: Idempotency }
pub enum RawBody { Empty, Json(serde_json::Value), Multipart(MultipartSpec) }
pub struct MultipartSpec { pub fields: Vec<(String, String)>,
    pub file_field: String, pub file_name: String, pub bytes: bytes::Bytes, pub mime: Option<String> }
    // rebuilt into a reqwest Form per attempt
pub struct RawResponse { pub status: u16, pub headers: Vec<(String, String)>, pub body: bytes::Bytes }
pub struct RawStream;  // impl futures_core::Stream<Item = Result<Bytes, Error>>; status + headers accessors
impl Client {
    pub fn from_env() -> Result<Client, Error>;           // MISTRAL_API_KEY only
    pub fn base_url(&self) -> &str;
    pub async fn send(&self, req: RawRequest, opts: &RequestOptions) -> Result<RawResponse, Error>;
    pub async fn stream(&self, req: RawRequest, opts: &StreamOptions) -> Result<RawStream, Error>;
    pub fn chat(&self) -> chat::Chat<'_>;  // ... embeddings, ocr, files, models
}
pub struct StreamOptions { pub connect_timeout: Option<Duration>, pub idle_timeout: Option<Duration>, pub max_retries: Option<u32> }
```

### 5.2 Rules (binding; each has a test in the `contract` check)

1. **Base URL**: must start with `http://` or `https://` (hm-llm's rule,
   unchanged; `http://` is allowed because hm-llm's tests and local proxies
   use it); one trailing `/` trimmed; else `InvalidConfig{field:"base_url"}`.
   `RawRequest.path` must start with `/` and must not contain `://` or start
   with `//`, else `InvalidConfig{field:"path"}`: requests never leave the
   configured origin. A caller header named `authorization` (any case) is
   rejected `InvalidConfig{field:"headers"}`; the bearer header is the
   client's.
2. **Timeout** default 30 s per attempt, > 0; `max_retries` <= 10; else
   `InvalidConfig` naming the field. `RequestOptions` overrides per call.
3. **Success** is any 2xx (hm-llm accepts only 200; no Mistral endpoint hm-llm
   calls returns another 2xx, so hm-llm's observable behaviour against the
   real API is unchanged; listed as an intentional difference in §8).
4. **Retry classes** (`send`):
   - `Safe`: retry on 429, 5xx, timeout, connect/transport error. Used by
     every GET, and by POSTs without side effects: chat, embeddings, OCR.
     This is hm-llm's loop exactly.
   - `Unsafe`: retry only on 429 and on connect errors where
     `reqwest::Error::is_connect()` is true (the request was never sent);
     never on 5xx or timeout, which return immediately. Used by files
     upload/delete, agents create/delete/rename/archive, callbacks result.
   - Agents calls that carry a caller-owned idempotency key or `command_id`
     are `Safe`: the key is generated once per call (UUID v4 when the caller
     gives none), placed in the body, and identical on every attempt.
5. **Delay**: Retry-After wins, never jittered: delta-seconds or HTTP-date
   (`date - now`, past = 0), capped at 30 s. `retry-after-ms` is NOT read
   (hm-llm does not). Otherwise full jitter: uniform [0, min(base·2^(n-1), 8 s)].
   The jitter draw and the clock are injected in `pub(crate)` form so tests
   pin them.
6. **429 logging**: one `tracing::warn!` per 429 that will be retried, naming
   every `x-ratelimit*`/`ratelimit*` header in response order; the final 429
   is not logged, it becomes `RateLimited{attempts, retry_after}` carrying
   that final response's Retry-After (hm-llm's behaviour).
7. **Admission**: when `opts.admit` and the client has an `Admission`, every
   attempt awaits a permit (hm-llm `EmbedLimiter` verbatim: semaphore plus
   start spacing of 1 s/rate), holds it until the body is fully read, and
   drops it before the backoff sleep. Default: no `Admission`.
8. **Body**: `send` reads the whole body; a 2xx body larger than
   `ClientBuilder::max_body_bytes` (default 64 MiB; hm-llm has no cap and its
   largest response is an embeddings batch of 64 × 1024 floats, < 2 MiB) is
   `Error::BodyTooLarge{limit}`. Error bodies are kept lossy UTF-8 truncated
   to 512 bytes (hm-llm `lossy_body`, unchanged). Redirects are not followed.
9. **Errors**: 422 with a parseable `{"detail":[{loc,msg,type}]}` is
   `Validation{detail, body}`; any other non-2xx (including 422 that does not
   parse) is `Api{status, body}`; retries exhausted on 5xx gives
   `Api{status, body}` of the last response; on timeout `Timeout`; on
   transport `Transport{source}`; decode failure `Decode{source}`.
10. **Stream**: `stream` retries only until a 2xx status line arrives (same
    class rules as `send`), then never; the admission permit (if any) is
    released when the status line arrives. `connect_timeout` (default 30 s)
    bounds reaching the status line; `idle_timeout` (default 60 s; agents
    heartbeats every 15 s) bounds the gap between chunks and ends the stream
    with `Error::Timeout`. Dropping the `RawStream` cancels the request.

```rust
#[non_exhaustive] #[derive(thiserror::Error, Debug)]
pub enum Error {
    MissingApiKey, InvalidConfig { field: &'static str },
    Transport { #[source] source: reqwest::Error }, Timeout,
    RateLimited { attempts: u32, retry_after: Option<Duration> },
    Api { status: u16, body: String },
    Validation { detail: Vec<ValidationDetail>, body: String },
    Decode { #[source] source: serde_json::Error },
    BodyTooLarge { limit: usize }, EmptyResponse,
    CountMismatch { expected: usize, got: usize }, BadIndex { index: usize },
    Stream { reason: String },   // SSE frame over limit, malformed framing
}
impl Error { pub fn is_transient(&self) -> bool }  // Transport|Timeout|RateLimited|Api{5xx}
```

## 6. Wire-type rules (all crates)

- Required fields strict; optional fields `Option<T>` with
  `skip_serializing_if = "Option::is_none"` (omitted when `None`).
- A field whose wire contract distinguishes null from absent uses
  `Nullable<T>` (`Absent | Null | Value(T)`, defined in `mistral-api`,
  serialises null for `Null`). Known case: agents session rename `title`
  (required, nullable: `RenameSessionRequest.title: str | None`, no default).
- Response structs keep unknown fields in `#[serde(flatten)] extra: Map`.
- Open string enums: `Unknown(String)`. Tagged object unions (content parts,
  model cards, OCR blocks, agent events): `Unknown(serde_json::Value)` holding
  the whole object, re-serialised unchanged; each unit tests that round-trip.

## 7. Endpoints (mistral-api)

| unit | method path | class | request -> response | Python source |
|---|---|---|---|---|
| api-chat | POST /v1/chat/completions | Safe | `ChatRequest` -> `ChatResponse`; `Chat::create`, `Chat::create_json::<T>` (first choice's text via hm-llm `content_text` rule, then serde) | chatcompletionrequest.py, chatcompletionresponse.py |
| api-embeddings | POST /v1/embeddings | Safe, admit | `EmbeddingRequest{model, input, output_dimension?, output_dtype?}` -> `EmbeddingResponse`; `Embeddings::embed_all(model, inputs)`: serial chunks of 64, index/count checks (hm-llm `embed_chunk`) | embeddingrequest.py |
| api-ocr | POST /v1/ocr | Safe | `OcrRequest{model, document, pages?, include_image_base64?}` -> `OcrResponse` | ocrrequest.py, ocrresponse.py |
| api-files-models | POST /v1/files (multipart) | Unsafe | `upload(UploadFile{file_name, bytes, purpose?})` -> `FileObject` | files.py:77, fileschema.py |
| | GET /v1/files, /v1/files/{id} | Safe | `list(ListFiles{page?, page_size?, purpose?})`, `get(id)` | |
| | DELETE /v1/files/{id} | Unsafe | `delete(id)` -> `DeletedFile` | |
| | GET /v1/files/{id}/content | Safe (stream) | `download(id)` -> `RawStream` (unbounded files are streamed, never buffered) | files.py:864 |
| | GET /v1/models, /v1/models/{id} | Safe | `list()` -> `ModelList`, `get(id)` -> `ModelCard` | modellist.py, basemodelcard.py |

Chat request fields: `model, messages, temperature?, top_p?, max_tokens?,
stream` (always false, omitted), `response_format?, tools?, tool_choice?,
reasoning_effort?, random_seed?, stop?` plus `extra: Map` for fields the SDK
does not model. `Message` = system | user | assistant | tool; user content is
a string or `Vec<ContentPart>`, `ContentPart::{Text{text}, ImageUrl{image_url:
ImageUrl::{Url(String), Object{url, detail?}}}, Unknown(Value)}`;
`ImageUrl::png_data_uri(&[u8])` builds hm-llm's `data:image/png;base64,` URI.
`ResponseFormat::JsonSchema{name, schema, strict}` serialises
`{"type":"json_schema","json_schema":{"name","strict","schema"}}`.
`ToolCall.function.arguments` is `Arguments::{String, Object}`.
Field order of `ChatRequest` serialisation is: model, temperature, messages,
response_format, then the rest — hm-llm's body order.

## 8. hm-llm swap (hivemind-v2 PR; unit `hm-llm-swap`)

Behaviour-preserving mapping, file by file on 835c778:
- `retry.rs`: deleted; `chat.rs` and `embed.rs` call `mistral_api::Client`.
  Chat keeps its body (built with typed `ChatRequest`, same JSON), per-role
  timeout and `max_retries` via `RequestOptions`, `admit: false`. Embeddings
  use `Embeddings::embed_all` with `admit: true` and an `Admission` from
  `embed_max_in_flight`/`embed_rate_per_s`.
- `config.rs`: unchanged, including `validated()`; it builds the
  `mistral_api::ClientBuilder` from the validated config.
- `error.rs`: `LlmError` keeps every variant and Display string. Mapping:
  `MissingApiKey`->`MissingApiKey`; `InvalidConfig{field}`->same;
  `Transport{source}`->same; `Timeout`->`Timeout`;
  `RateLimited{attempts, retry_after}`->same;
  `Api{status,body}` and `Validation{body,..}`->`Status{code: status, body}`;
  `Decode`->`Decode`; `EmptyResponse`, `CountMismatch`, `BadIndex`->same;
  `BodyTooLarge`, `Stream`->`Status{code: 0, body: <display>}` (unreachable
  for chat/embeddings at default limits).
- Intentional differences, listed in the PR: 2xx other than 200 accepted
  (Mistral returns 200 for both endpoints); 64 MiB body cap.
- Check: `cargo test -p hm-llm -p hm-server` green with no file under
  `crates/hm-llm/tests` or `crates/hm-server/tests` changed, and
  `cargo tree -p hm-llm -i mistral-api` non-empty.

## 9. mistral-agents (units `agents-sessions`, `agents-crud-callbacks`)

HTTPS + JSON under `{base_url}/v2/agents`, bearer auth through
`mistral_api::Client` (`send`/`stream`); no websockets.

| op | method path | class |
|---|---|---|
| create session | POST /sessions (idempotency_key in body) | Safe (keyed) |
| list / get | GET /sessions?cursor&limit, GET /sessions/{id} | Safe |
| rename | POST /sessions/{id}/rename `{title: Nullable}` | Unsafe |
| archive | POST /sessions/{id}/archive | Unsafe |
| command | POST /sessions/{id}/commands (command_id) | Safe (keyed) |
| send message | POST /sessions/{id}/message/send (idempotency_key) | Safe (keyed) |
| history | GET /sessions/{id}/events/history?limit&cursor | Safe |
| events | GET /sessions/{id}/events?cursor (SSE) | stream |
| callbacks | GET /sessions/{id}/callbacks; GET …/callbacks/stream (SSE) | Safe / stream |
| callback result | POST /sessions/{id}/callbacks/{callback_id} | Unsafe |
| agents | POST /agents (Unsafe), GET /agents?limit&cursor, GET /agents/{id}, GET /agents/by-name/{name}, DELETE /agents/{id} (Unsafe) | |

SSE (`sse` module): input is `RawStream` chunks; split on `\n` (strip a
trailing `\r`) across chunk boundaries; only `data:` lines are payload,
JSON-decoded into the event type; `:` comment lines (heartbeats), `id:`,
`event:` and blank lines are skipped but reported as activity; a malformed
`data:` JSON is skipped and counted (Python skips it too); a line over
1 MiB ends the stream with `Error::Stream`. EOF ends the stream cleanly.
Reconnect is the caller's: events carry `sequence`, and `events(cursor)`
resumes from the caller's last cursor; the crate does no automatic
reconnect or dedup in v0, as the Python client does not.

## 10. mistral-workflows (units `workflows`, `hm-workflows-swap`)

Port from 835c778 `crates/hm-workflows/src/{whoami.rs, wf_v1.rs,
worker_boot.rs}` and `probe.rs` (`pick_dial_addr`, `Versioning`) with these
changes only: `BootConfig` built by builder or `BootConfig::from_lookup(f)`
reading `MISTRAL_API_KEY`, `MISTRAL_WORKFLOWS_API_BASE`,
`MISTRAL_WORKFLOWS_DEPLOYMENT_NAME`, `MISTRAL_WORKFLOWS_VERSIONED` (hm keeps
its `HM_WORKFLOWS_*` names by passing its own lookup); `ApiKey` from
mistral-api, so `Debug` redacts; IPv4-first dial is `BootConfig::ipv4_first`,
default false; whoami uses `mistral_api::Client::send`. TLS: as today (TLS
with SNI when whoami says `tls`; plaintext only when whoami says so, which
the SDK logs at WARN). Lifecycle: `WorkerHandle::{is_alive, error,
wait_started, shutdown}` keep today's semantics and their docs say exactly
that (`wait_started` waits for survival over a window, `shutdown` signals and
detaches); stronger guarantees are a later change. Temporal crates
`temporalio-{sdk,client,common,workflow} = "=1.2.0"`, `default-features =
false`, `vendored-protox`; no protoc. Temporal connectivity is not tested
offline (as today); the ported unit tests cover dial plan, register body,
codec and config. `hm-workflows-swap` makes hm-workflows depend on it with
its tests unchanged and green.

## 11. Test support

`mistral-test-support` (publish = false): port of hm-llm
`tests/common/mod.rs` `StubServer` (TcpListener on 127.0.0.1:0, records
method/path/lowercased headers/raw body/JSON, answers a script), extended
with `Reply::Bytes{status, headers, body: Vec<u8>}` and
`Reply::Chunks{status, headers, chunks: Vec<Vec<u8>>}` (written with
`Transfer-Encoding: chunked`, one write per chunk, so SSE and downloads are
tested across chunk boundaries) and `Reply::Hang` (never answers, for
timeouts under paused time). A standard test server (wiremock) was weighed:
it does not offer chunk-boundary control and adds a dependency tree to every
consumer's dev build.

## 12. Units, files, checks, waves

Each check is `checks/mistral-sdk/<unit>.sh`, committed on the team branch
before the unit spawns; it copies the lead-written test file from
`checks/mistral-sdk/<unit>/` into the crate and runs crate-scoped
`cargo test` and `cargo clippy --all-targets -- -D warnings`.

| unit | size | owns (files out) | depends_on | wave |
|---|---|---|---|---|
| contract | M | `crates/mistral-api/{Cargo.toml, src/lib.rs, src/client.rs, src/error.rs, src/retry.rs, src/admission.rs, src/common.rs, src/nullable.rs, src/{chat,embeddings,ocr,files,models}/mod.rs (placeholders)}`, `crates/mistral-test-support/**`, `Cargo.lock` | - | 1 |
| api-chat | M | `crates/mistral-api/src/chat/**`, `tests/chat.rs`, `tests/fixtures/chat/**`, `examples/chat.rs` | contract | 2 |
| api-embeddings | S | `src/embeddings/**`, `tests/embeddings.rs`, `tests/fixtures/embeddings/**`, `examples/embeddings.rs` | contract | 2 |
| api-ocr | S | `src/ocr/**`, `tests/ocr.rs`, fixtures, `examples/ocr.rs` | contract | 2 |
| api-files-models | S | `src/{files,models}/**`, `tests/{files,models}.rs`, fixtures, examples | contract | 2 |
| agents-sessions | M | `crates/mistral-agents/{Cargo.toml, src/lib.rs, src/sse.rs, src/sessions/**, src/{agents,callbacks}/mod.rs placeholders}`, tests, examples | contract | 2 |
| agents-crud-callbacks | S | `crates/mistral-agents/src/{agents,callbacks}/**`, tests | agents-sessions | 3 |
| hm-llm-swap | M | hivemind-v2 branch: `crates/hm-llm/{Cargo.toml, src/{chat,embed,error,lib}.rs}`, delete `src/retry.rs`, root `Cargo.toml`/`Cargo.lock` | api-chat, api-embeddings, release tag | 3 |
| workflows | M | `crates/mistral-workflows/**` | contract | 2 |
| hm-workflows-swap | M | hivemind-v2 branch: `crates/hm-workflows/{Cargo.toml, src/{whoami,wf_v1,worker_boot,lib}.rs}` | workflows, release tag | 3 |

`tests/fixtures/SOURCES.md` is appended by each api unit (one line each, no
conflicts beyond a trivial merge the lead resolves). Each wave ends with
`cargo test -p <crate>` green on the team branch before the next starts.

## 13. Alternatives weighed

- Generated client from Mistral's OpenAPI spec (as the Python SDK, via
  Speakeasy): rejected for v0; hm-llm's retry semantics must be kept by hand
  anyway, and the spec is far larger than the consumers need.
- A public transport trait for faking: rejected; consumers fake at their own
  port and the stub covers the wire.
- hm-llm re-exporting `mistral_api::Error`: rejected; its Display strings are
  pinned by `tests/error_display.rs`; it wraps instead.

## 14. Open questions (on the plan, for Kevin)

`crate-names-publish`, `licence`, `versioning`. Recommendations: keep
`mistral-*` with `publish = false`; MIT OR Apache-2.0; per-crate tags
`mistral-api-vX.Y.Z` under 0.x. Only the release tag, and so the two
hivemind-v2 swaps, wait on them.

## 15. Post-cap fixes (after design-review-r3; no further review round allowed)

These override the sections they name.

1. **Release cycle (r3 blockers release-cycle, workflow-release-cycle).**
   §2 item 5's pairing rule is withdrawn. Order: `workflows` lands in this
   repo; the lead cuts the tag for it (scheme per question `versioning`);
   `hm-workflows-swap` then pins that tag. Until the swap lands, hivemind-v2
   keeps its copy (temporary duplication, accepted). Waves: workflows wave 2,
   tag, hm-workflows-swap wave 3. The same order holds for mistral-api and
   `hm-llm-swap`.
2. **Endpoint contracts (r3 blocker endpoint-contracts).** Exact Rust
   signatures and field lists are fixed per unit in its spec (8-section
   brief), from the Python model files in §4, and pinned by the fixtures the
   lead commits with the unit's check under `checks/mistral-sdk/<unit>/`
   (the lead writes the fixtures, so they are independent of the worker).
3. **Strict-wire compatibility (r3 blocker strict-wire-compatibility, majors
   chat-compatibility).** Response types are lenient: every response field is
   `Option` except none — a missing field never fails decoding; `Usage`
   fields deserialize leniently (wrong type, negative or null -> `None`).
   `Chat::create_value(request) -> serde_json::Value` returns the raw
   envelope, and `chat::content_text(&Value)` is hm-llm's rule verbatim.
   `hm-llm-swap` uses `create_value` and keeps its own `usage_of` and
   choice/shape handling, so its decoding is byte-for-byte today's.
4. **Embedding compatibility (majors embedding-*).** `embed_all` takes
   `&RequestOptions` (timeout, max_retries, admit). `hm-llm-swap` keeps its
   own dimension check and `InvalidEmbedding` mapping after the SDK's
   index/count checks, which run in hm-llm's order (count, then index).
5. **Retry-After in errors (major retry-after).** `RateLimited.retry_after`
   is the uncapped wait (hm-llm's `retry_after_wait`); only the sleep is
   capped at 30 s.
6. **Body bounds (major response-memory-bounds).** The cap is enforced while
   reading (chunked read stops at the limit), for 2xx and error bodies alike;
   error bodies stop at 512 bytes.
7. **URL construction (majors url-construction, origin-path-safety).** The
   final URL is `Url::parse(base_url)?.join` of the path with each path
   segment percent-encoded by the endpoint code; after joining, scheme, host
   and port must equal the base's, else `InvalidConfig{field:"path"}`.
8. **Plaintext credentials (major plaintext-credentials).** `http://` base
   URLs are accepted only for loopback hosts (127.0.0.1, ::1, localhost)
   unless `ClientBuilder::allow_insecure_http(true)`. hm-llm sets that flag
   to keep its current rule. Workflows plaintext Temporal follows whoami as
   today, logged at WARN.
9. **Workflows compatibility (majors workflow-*).** `mistral-workflows`
   keeps `BootConfig`'s field types as they are at 835c778 (`String` key
   wrapped in a redacting newtype only in `Debug`); `ipv4_first` defaults to
   false and hm-workflows sets it true in the swap; `shutdown` docs state
   exactly what it does at 835c778 (detach), no new guarantee claimed.
10. **SSE (majors sse-reuse, sse-loss-and-chunk-tests, streaming-contract).**
    Frames follow the SSE spec: lines accumulate until a blank line; multiple
    `data:` lines join with `\n`. A malformed frame yields
    `Err(Error::Stream)` as a stream item (not silently skipped) and the
    stream continues; the caller decides. Parser tests feed every partition
    of a fixture byte sequence (all split points), not socket writes. The
    `sse-stream` / `eventsource-stream` crates were weighed: a 60-line parser
    with partition tests is preferred over a dependency for v0.
11. **Unsafe retries and quota (majors ambiguous-mutation-retries,
    retry-quota-economics).** An `Unsafe` request that fails with timeout or
    5xx returns `Error::Ambiguous{source}` (the outcome may have committed);
    `is_transient()` is false for it. Quota: the SDK enforces no account-wide
    quota; one `Admission` per `Client` is the only local limit, documented.

## 16. Answered questions (binding)

- crate-names-publish (answer A): crates keep the `mistral-*` names with
  `publish = false`; consumers use a git dependency pinned to a tag. The repo
  stays at platelk/mistral-sdk-rust (it may move to the mistralai org later);
  nothing is published to crates.io.
- versioning (answer A): per-crate tags `<crate>-vX.Y.Z` (e.g.
  `mistral-api-v0.1.0`) under 0.x semver. The hm-llm-swap and
  hm-workflows-swap units pin `tag = "mistral-api-v0.x.y"` /
  `tag = "mistral-workflows-v0.x.y"` in hivemind-v2's Cargo.toml.
- no-preserve-order (r3, answer A): no SDK crate enables serde_json's
  `preserve_order`, directly, through an SDK feature, or through a
  dependency. Cargo unifies features across the build, so enabling it in
  the SDK reordered every consumer crate's JSON (hivemind-v2 prompt
  fingerprints moved). JSON object key order is not a contract: typed
  bodies go out in serde_json's default map order, and raw
  `RawBody::Json(Value)` bodies as exactly `serde_json::to_vec(&value)`.
