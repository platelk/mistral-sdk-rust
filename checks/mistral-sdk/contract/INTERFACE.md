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
