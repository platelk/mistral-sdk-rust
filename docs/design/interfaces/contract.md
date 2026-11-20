# Unit `contract`: interface decisions (binding)

The lead's answers to spec-review-contract-r1. Where this file and the design
doc differ, this file wins.

## mistral-api

- Default base URL `https://api.mistral.ai`. `Client::from_env()` =
  `Client::from_lookup(|k| std::env::var(k).ok())`; `from_lookup(f: impl Fn(&str) -> Option<String>)`
  reads `MISTRAL_API_KEY` only; missing, empty or whitespace-only is
  `Error::MissingApiKey` (a non-Unicode env value reads as missing).
- `ClientBuilder` methods, all `fn(self, ..) -> Self` except `build`:
  `base_url(impl Into<String>)`, `timeout(Duration)` (default 30 s; zero is
  `InvalidConfig{field:"timeout"}` at build), `retry(RetryPolicy)`
  (`max_retries > 10` is `InvalidConfig{field:"max_retries"}`),
  `admission(Admission)`, `max_body_bytes(usize)` (default 64 MiB),
  `allow_insecure_http(bool)` (default false), `user_agent(impl Into<String>)`
  (default `mistral-sdk-rust/<crate version>`), `build(self) -> Result<Client, Error>`.
- `RawRequest` constructors set idempotency: `get(path)` Safe,
  `post_json(path, Value)` Safe (inference POSTs), `delete(path)` Unsafe,
  `post_multipart(path, MultipartSpec)` Unsafe. Builder methods:
  `.idempotency(Idempotency) -> Self`, `.query(k: impl Into<String>, v: impl Into<String>) -> Self`
  (appended, order kept), `.header(k, v) -> Self` (same types). Fields are pub.
- `RequestOptions { timeout: Option<Duration>, max_retries: Option<u32>, admit: bool }`;
  `Default` = all `None`, `admit: false`. `None` means the client's value.
- `StreamOptions { connect_timeout: Option<Duration>, idle_timeout: Option<Duration>, max_retries: Option<u32>, admit: bool }`;
  `Default` = all `None`, `admit: false`; `None` means 30 s / 60 s / client's.
  `Some(Duration::ZERO)` disables that timeout. When `admit`, the permit is
  held until the status line arrives.
- `RawStream`: `status(&self) -> u16`, `headers(&self) -> &[(String, String)]`,
  `impl futures_core::Stream<Item = Result<bytes::Bytes, Error>> + Unpin`.
  An idle gap over `idle_timeout` yields `Err(Error::Timeout)` then ends.
  Dropping it closes the connection.
- `RawResponse { status: u16, headers: Vec<(String, String)>, body: bytes::Bytes }`,
  header names lowercased.
- `ValidationDetail { loc: Vec<LocPart>, msg: String, kind: String /* wire "type" */, extra: Map<String, Value> }`,
  `enum LocPart { Key(String), Index(u64) }` (untagged).
- 422 bodies are read up to 64 KiB for parsing (not 512 bytes); parse
  success gives `Validation{detail, body}` with `body` lossy-truncated to
  512 bytes; failure or a longer body gives `Api{status:422, body}`.
- `Usage { prompt_tokens: Option<u64>, completion_tokens: Option<u64>, total_tokens: Option<u64>, extra: Map<String, Value> }`,
  `Deserialize` lenient: a field of the wrong type, negative, fractional or
  null becomes `None`; `Serialize` omits `None`.
- `Nullable<T> { Absent, Null, Value(T) }`, `Default` = `Absent`;
  `Deserialize`: JSON null -> `Null`, value -> `Value`, missing field (with
  `#[serde(default)]`) -> `Absent`. `Nullable::is_absent(&self) -> bool` for
  `skip_serializing_if`. `Null` serialises as `null`.
- `Error::Ambiguous { source: Box<Error> }` for an Unsafe request that met a
  timeout or 5xx; `is_transient()` false.
- Redirects are not followed: a 3xx is `Api{status, body}`.

## mistral-test-support

- Deps: tokio 1.53.1 [net, io-util, rt, macros, time, sync], serde_json
  1.0.151, bytes 1. `publish = false`. No other deps.
- `Recorded { method: String, path: String /* includes ?query */, headers: Vec<(String, String)>, body_raw: Vec<u8>, body: Option<Value> }`,
  `header(&self, name) -> Option<&str>`, `body_text(&self) -> String` (lossy).
- `Reply::json(status, Value)`, `Reply::bytes(status, Vec<u8>)`,
  `Reply::chunks(status, Vec<Vec<u8>>)` (chunked transfer encoding, then
  end), `Reply::stall(status, Vec<Vec<u8>>)` (writes the status line,
  headers and these chunks, then keeps the connection open without writing
  until the client disconnects), `Reply::hang()` (accepts, reads the
  request, never answers), `.with_header(name, value) -> Self`.
- `Reply::close()` accepts, reads the request, closes without answering
  (a transport error after send).
- An unscripted request gets 500 with body `unscripted`.
- `StubServer::max_concurrent(&self) -> usize`: the highest number of
  requests that were in flight at once (accepted, not yet answered).
- mistral-api dev-dependencies include `futures-util 0.3` (the check uses
  `StreamExt`) and `serde` derive.

## Answers to spec-review-contract-r2

- Public items also required (design §5.1): `RawBody { Empty, Json(Value), Multipart(MultipartSpec) }`,
  `MultipartSpec { fields: Vec<(String,String)>, file_field: String, file_name: String, bytes: bytes::Bytes, mime: Option<String> }`
  (all pub; the reqwest Form is rebuilt from it on every attempt),
  `RawRequest::post_multipart(path, MultipartSpec)` (Unsafe). mistral-api
  dev-dependency `bytes 1` is used by the check.
- `ApiKey::expose(&self) -> &str`.
- `Nullable::Absent` serialised on its own (not skipped) is `null`.
- Invalid header bytes: API key or user agent -> `InvalidConfig{field:"api_key"}` /
  `{field:"user_agent"}` at `build()`; caller header name or value ->
  `InvalidConfig{field:"headers"}` at `send`/`stream`, before any I/O.
- `StreamOptions::max_retries` and `RequestOptions::max_retries` above 10 ->
  `InvalidConfig{field:"max_retries"}` at call time; a zero
  `RequestOptions::timeout` -> `InvalidConfig{field:"timeout"}`.
- After a 2xx status, a stream transport failure yields one
  `Err(Error::Transport{..})` item (an idle gap: `Err(Error::Timeout)`), then
  the stream ends. Never retried.
- `max_body_bytes` applies to 2xx bodies only. Error bodies are read up to
  64 KiB (422 parse window) and stored lossy-truncated to 512 bytes; reading
  stops at 64 KiB in every case.
- `Reply::with_delay(Duration) -> Self`: the stub waits that long
  (tokio::time::sleep, so paused time applies) before answering.
- Paused-time tests: in a `start_paused` test every timer that must NOT fire
  is set far beyond the ones that must (client timeout 1 h in the admission
  test). Tokio auto-advance jumps to the earliest pending timer only when
  the runtime is idle, so it cannot skip past a stub delay to a later client
  timeout. Socket readiness on loopback is polled before each advance.
- Endpoint accessors (`Client::chat()` etc.) must not exist yet; the check
  greps for them.

## Answers to spec-review-contract-r3

- g-interfaces-1 (422 window): a 422 body of at most 65,536 bytes is parsed;
  the client reads at most 65,537 bytes, and a 65,537th byte means "longer",
  giving `Api{status:422, body}` without parsing. Exactly 65,536 bytes parses.
- g-steps-1: `Reply::close()` and `Reply::stall` need no disconnect
  observation API; tests assert only on what the client returns. There is no
  fail-after-2xx reply beyond `stall` (idle timeout) and `chunks`.
- g-steps-2: HTTP-date `Retry-After` is unit-tested on the pure `delay()`
  function with an injected `now`; no integration test uses an HTTP date.
- g-interfaces-2: an Unsafe request whose 2xx body read fails (transport or
  timeout) is `Ambiguous{source}`; a Safe one is retried like a transport error.
- g-interfaces-3: caller headers are appended in order (duplicates kept);
  `authorization`, `user-agent`, `content-type`, `content-length`, `host`
  (any case) are reserved: `InvalidConfig{field:"headers"}` before any I/O.
- g-interfaces-4: response header values that are not visible ASCII are
  stored lossy UTF-8; duplicates kept in arrival order; names lowercased in
  both `RawResponse` and `RawStream`.
- g-interfaces-5: an invalid `MultipartSpec::mime` is
  `InvalidConfig{field:"mime"}` at `send`, before any I/O.
- g-interfaces-6: `Admission::new(n)` with `n` above `tokio::sync::Semaphore::MAX_PERMITS`
  is `InvalidConfig{field:"admission"}` at `build()`; zero likewise.
- g-interfaces-7: `Error` Display strings are the worker's choice, lowercase,
  no trailing period, and must never contain the API key; only
  `MissingApiKey` is pinned: `MISTRAL_API_KEY is not set`.
- g-check-1..6: accepted as residual check gaps; the validator-free land
  relies on the listed tests plus code review at land. Workers write
  `src/transport.rs` and `crates/mistral-test-support/src/stub.rs`, add a
  unit test for the backoff lower bound (`delay >= 0`, `<= cap`), the
  incremental read (a 2xx body over `max_body_bytes` errors without buffering
  past cap+1 bytes), a stalled-after-status test, and log every collected
  rate-limit header, not one. Unused `Error` variants are allowed.
