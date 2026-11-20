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

## Round-2 answers (spec-review-*-r2)

### All units

10. **Scope of items 2 and 3.**
    - Items 2 and 3 bind methods that return `mistral_api::Error`.
    - A unit whose INTERFACE.md declares its own error type maps onto it as INTERFACE.md says. Example: workflows `WhoamiError`, with `Status`, `Parse` and `Transport`.
11. **Identifiers and required fields.**
    - Identifiers stay as INTERFACE.md types them. Examples: `Session.agent_session_id: String`, `TurnRef.id: String`, `SessionEvent.sequence: String`.
    - A missing identifier or required field decodes to its `Default` (an empty string) via `#[serde(default)]`; it never fails decode.
    - Item "every other field is Option" applies to fields INTERFACE.md does not type.
12. **Validation order.** Request validation errors are reported in struct field order; the first failing field wins.
13. **Rebase.** Commit first, then `git rebase team/mistral-sdk`, then re-run the check.
14. **Coverage gaps.** Gaps in the lead's acceptance tests are not license to skip behaviour.
    - Implement every rule in INTERFACE.md and this file.
    - Add your own tests under `crates/<crate>/tests/<unit>_extra.rs` or as unit tests in `src/`, and commit them.
15. **Files out (all units).**
    - Your own extra tests are added to Files out.
    - `tests/fixtures/**` and `tests/fixtures/SOURCES.md` of your crate are also added, for recorded wire samples with source hashes (design §4).
16. **Field visibility.** All struct fields named in INTERFACE.md are `pub`.

### api-chat

- **`Message` variants.**
  ```rust
  System { content: String }
  User { content: MessageContent }      // MessageContent = Text(String) | Parts(Vec<ContentPart>), untagged
  Assistant { content: Option<String>, tool_calls: Option<Vec<ToolCall>>, extra: Map }
  Tool { tool_call_id: String, content: String }
  ```
  The enum is tagged by `role`.
- **`Tool` and `FunctionDef`.** `Tool { r#type: String /* "function" */, function: FunctionDef }`. `FunctionDef { name: String, description: Option<String>, parameters: Value }`.
- **`ContentPart` decoding.** Never fails. Anything that is not an object with a known string `type` and its required fields decodes as `Unknown(Value)`.

### api-ocr

- **Wire order.** `model`, `document`, `pages`, `include_image_base64`, `table_format`, `extra`.
- **Lenient `OcrDocument`.** A known type with a wrong-typed field decodes as `Unknown`. Extra fields on a known document are kept in that variant's `extra` map.

### api-embeddings

- The example calls `embed_all` on two short strings and prints the vector lengths.

### api-files-models

- **`BaseModelCard` fields.** `name: Option<String>`, `deprecation: Option<String>` (nullable string).
- **Examples.**
  - `files`: `list` with default query, print.
  - `models`: `list`, print ids.

### agents-sessions

- **Request options.** `RequestOptions::default()` / `StreamOptions::default()` unless the caller passes options.
  - Methods take an optional `&RequestOptions` only if INTERFACE.md shows it.
  - No admission gate beyond the client's own.
- **`events` and retries.** `events` uses `Client::stream` as is.
  - "One HTTP request" means no reconnect after the stream opened.
  - Retries before the status line are the transport's.
- **SSE line limit.** CR then LF ends a line. The CR does not count toward `MAX_LINE_BYTES`, and a buffered trailing CR is not counted until the next byte shows whether it is part of a CRLF.
- **Example.** Creates a session, sends one message, reads events until 5 have arrived, prints each.

### workflows

- **Error types.** `fetch_worker_info` returns `WhoamiError` as INTERFACE.md and the tests define. Items 2 and 3 do not apply (item 10).

## Round-3 answers (spec-review-*-r3; final, review cap reached)

### All units

17. **Hivemind names.** The rule covers every file the unit writes under `crates/` (src, tests, examples). Inputs outside the unit, such as the design doc, are exempt.
18. **Loopback is allowed.** "No real network" means no host other than loopback. The `StubServer` on 127.0.0.1 is allowed and expected.
19. **Validation precedence.** Endpoint validation runs before any transport call. It covers ids, `extra`, non-finite numbers and file names. A request that is invalid at both levels reports the endpoint error.
20. **`extra` collisions.** The collision rule (item 5) applies to the top-level request `extra` only. Nested `extra` maps are serialised as given.
21. **Malformed response values.**
    - A missing or `null` field decodes to its default.
    - A present field of the wrong JSON type -> `Error::Decode`.
    - Exceptions: `Usage`, which keeps the transport's rules, and the never-fail enums (`ContentPart`, `OcrDocument`, `OcrBlock`, `ModelCard`), which fall back to `Unknown`.
22. **Fixtures are optional.** You may add `tests/fixtures/**` with a `SOURCES.md` line per file (source path + sha256 prefix); none is required. The lead's acceptance tests carry their samples inline.
23. **Commits.** Commit after the check passes only if the tree changed. Never amend, never make an empty commit.
24. **Request type traits.** Request types and their enums derive `Clone, Debug, PartialEq, Serialize`, plus `Deserialize` where INTERFACE.md shows it.
25. **Who checks the gaps.** The script cannot prove coverage, so the lead's land reads your extra tests. Cover each rule the acceptance test leaves out.

### api-ocr (supersedes the round-2 sentence)

- Known `OcrDocument` variants have **no** `extra` field; they are exactly as INTERFACE.md and the acceptance test construct them.
- A known type with fields beyond those decodes as the known variant, and the extra fields are dropped.

### api-files-models

- Item 3 (2xx body must be JSON) applies only to methods that decode JSON.
- `download` returns the raw bytes as a `RawStream` whatever the content type.
- `BaseModelCard.id: Option<String>`.

### api-embeddings

- `EmbeddingRequest` and `EmbeddingInput` derive `Clone, Debug, PartialEq, Serialize, Deserialize`.

### agents-sessions

- **Example stream ends early.** If the stream ends before 5 events, the example prints what arrived and returns `Ok`.
- **Example error item.** An `Err` item is returned as the example's error.

### workflows

- **"Line for line" has exactly three exceptions.** Each is named in INTERFACE.md:
  - `connect(&WorkerInfo, &BootConfig, Duration)` takes `&BootConfig`;
  - `dial_plan` takes `ipv4_first: bool`;
  - `connect` logs a plaintext warning when whoami reports no TLS.

  Everything else in `connect` and `start_worker` follows 835c778.
- **`BootConfig` `Debug`.** Prints `api_key` as `***` and every other field verbatim. No other field is redacted.
- **SNI host.**
  - A bracketed host `[addr]:port` splits at `]:`.
  - An unbracketed host with more than one `:` is a bare IPv6 address without a port.
  - Otherwise split at the last `:`.
