# Wave-2 decisions (binding for api-chat, api-embeddings, api-ocr, api-files-models, agents-sessions, workflows)

Answers spec-review-<unit>-r1. Where a unit's INTERFACE.md disagrees, this file wins.

## All units

1. **Done.** Run the unit's check on your branch after `git rebase team/mistral-sdk`, then commit. The lead's `team_land` merges onto `team/mistral-sdk` and runs the check again on the merged tree. You are done when the branch check passes and the work is committed.
2. **Errors come from the transport unchanged.** Typed methods add no status mapping of their own. "422 -> Validation" in any INTERFACE.md means "as `Client::send`/`Client::stream` map it":
   - a 422 with a parseable body of at most 64 KiB -> `Validation`, otherwise `Api`;
   - exhausted 429 -> `RateLimited`;
   - Unsafe timeout or 5xx -> `Ambiguous`.
3. **Successful bodies.**
   - A 2xx body that is not JSON, or JSON of the wrong top-level shape (not an object), -> `Error::Decode`.
   - `EmptyResponse` only where the unit's INTERFACE.md names it (chat `create_json`).
   - A lenient type decodes `{}` successfully.
4. **IDs in paths.**
   - Percent-encode every byte except RFC 3986 unreserved (`A-Z a-z 0-9 - . _ ~`); `:` and `@` are encoded.
   - An id that is empty, `.` or `..` -> `Error::InvalidConfig { field: "id" }` before any request.
5. **Request `extra` maps.**
   - A key that names a typed field of the same request -> `Error::InvalidConfig { field: "extra" }` before sending.
   - For chat, also the key `stream`.
6. **Key order.** `mistral-api` now enables serde_json `preserve_order` (lead commit on base), so a typed request serialised to `Value` keeps struct field order.
7. **Files in, Files out.**
   - The stub server source is `crates/mistral-test-support/src/lib.rs`; there is no `stub.rs`.
   - You may read `crates/mistral-api/src/{error,stream}.rs`, both `Cargo.toml` files and `crates/mistral-test-support/Cargo.toml`.
   - `Cargo.lock` is in every unit's Files out: regenerate it with cargo, never by hand.
8. **Examples.**
   - Each example builds a `Client` with `Client::from_env()`, makes the unit's main call once, prints the result with `{:?}` or `{:#?}`, and returns `Result<(), Box<dyn std::error::Error>>`.
   - Examples are never run by tests.
9. **Time in tests.**
   - "tokio paused time only" binds the tests you add: no real waits.
   - The lead's acceptance tests may run unpaused with zero backoff or 1 ms admission spacing. That is accepted as is; do not escalate it.

## api-chat

- `ChatRequest` field (wire) order:
  1. `model`
  2. `temperature`
  3. `messages`
  4. `response_format`
  5. `reasoning_effort`
  6. `top_p`
  7. `max_tokens`
  8. `random_seed`
  9. `stop`
  10. `tools`
  11. `tool_choice`
  12. `extra` (flattened, last)
- A non-finite `temperature`/`top_p` -> `InvalidConfig { field: "temperature" | "top_p" }`. A finite integral value within i64 serialises as an integer; any other value serialises as a float.
- `Message` is an enum with struct variants whose fields are `pub`. `Tool` and `FunctionDef` are structs with `pub` fields. All derive `Clone, Debug, Serialize, Deserialize, PartialEq`.

## api-embeddings

- `create`: an empty `data` -> `Ok` with an empty vector. `embed_all` validates strictly in this order: decode every entry, then the count, then the indexes.

## api-ocr

- `PageDimensions` carries `extra` like every response struct.
- `OcrDocument` deserialisation never fails; it decodes as `Unknown(Value)` when any of these holds:
  - the value is not an object;
  - `type` is missing or not a string;
  - `type` is unknown;
  - a known type is missing a required field.
- Known `OcrTextBlock` re-serialises equal to the input when the input has no explicit `null`s; explicit nulls are dropped.

## api-files-models

- The multipart file part always carries `content-type: application/octet-stream` (`MultipartSpec::mime = Some(..)`).
- A `file_name` containing `"`, CR or LF -> `InvalidConfig { field: "file_name" }` before sending.

## agents-sessions

- **Wire source.** It lives at `.../site-packages/mistralai/vibe_agents/sessions_client/` (not `mistralai_agents/`).
- **When `events` resolves.** `events` resolves when `Client::stream` returns: at the status line for a 2xx, after the bounded error body for a non-2xx. 429 -> `RateLimited` as the transport maps it.
- **Errors after the stream opens.**
  - Transport errors pass through unchanged as the stream's `Err` item.
  - SSE framing errors are `Error::Stream`.
- **Response structs.**
  - `agent_session`, `items`, `events` and `event` are `#[serde(default)]` (types implement `Default`).
  - Every other field is `Option`, so a missing field never fails decode.
- **`CreateSession` nulls.** A `Some(Value::Null)` in `CreateSession` is omitted from the body.
- **Dependencies.** Exactly these: `futures-core`, `uuid` (feature `v4`), `percent-encoding`, `serde`, `serde_json`, `bytes`, `mistral-api` (path). `tokio` only if needed.
- **Module layout.** It is `src/sessions/mod.rs` (+ files under `src/sessions/`), never `src/sessions.rs`.
- **`Cargo.toml`.** `publish.workspace = true` (the workspace sets `publish = false`).

## workflows

- `WorkerHandle::shutdown` keeps 835c778 semantics exactly: it drops the thread handle and sends no signal. The phrase "signals and detaches" in INTERFACE.md is superseded.
- The example is `crates/mistral-workflows/examples/whoami.rs`: `Client::from_env()`, then `fetch_worker_info`, then print.
- Re-export the temporalio crates only if INTERFACE.md names them. `connect`/`start_worker` have no acceptance test (they need a Temporal server); port them line for line from 835c778.
