# Unit `agents-sessions`: interface decisions (binding)

The lead's interface for `crates/mistral-agents`. Where this file and the
design doc differ, this file wins. The tests in this directory are copied
verbatim into `crates/mistral-agents/tests/` by
`checks/mistral-sdk/agents-sessions.sh`; they are never edited to fit the
implementation.

Wire source: Python `mistralai_agents` 1.1.3
(`mistralai/vibe_agents/sessions_client/{client.py, api_models.py,
api_models_v1.py}`).

## Crate

- `crates/mistral-agents`, package `mistral-agents`, lib `mistral_agents`,
  `edition.workspace`, `publish = false`, `lints.workspace = true`.
- Dependencies: `mistral-api` (path), `serde`, `serde_json`, `bytes`,
  `futures-core` (or `futures-util`), `uuid` (v4), `percent-encoding` or
  `url` for path segments, `tracing` as needed. No SSE crate.
- Dev-dependencies at least: `mistral-test-support` (path), `tokio`
  (`macros`, `rt-multi-thread`, `test-util`), `futures-util`, `serde_json`.
- `examples/sessions.rs`: creates a session, sends a message and prints
  events, built from `Client::from_env()`; it must build, it is not run.
- Modules `src/agents/mod.rs` and `src/callbacks/mod.rs` exist as documented
  placeholders (unit `agents-crud-callbacks` fills them).
- No `hm_`, `HM_` or `hivemind` names anywhere in the crate.

## Entry point

```rust
pub struct Agents;                       // Clone + Debug
impl Agents {
    pub fn new(client: mistral_api::Client) -> Self;
    pub fn sessions(&self) -> sessions::Sessions;   // Clone + Debug, owns a Client clone
}
```

Every path is `{client.base_url()}/v2/agents/...`; ids are inserted as one
path segment, percent-encoded (`"a b/c"` becomes `a%20b%2Fc`). Errors are
`mistral_api::Error`. Requests go through `Client::send` / `Client::stream`
(bearer auth, retries and `Ambiguous` come from there).

## `mistral_agents::sessions`

All methods are `async fn(&self, ...) -> Result<_, mistral_api::Error>`
except `events`, which resolves once the status line arrives.

| method | wire | class |
|---|---|---|
| `create(&CreateSession) -> CreateSessionResponse` | POST /sessions | Safe, keyed |
| `list(&ListSessions) -> SessionPage` | GET /sessions?limit&cursor&include_archived | Safe |
| `get(id: &str) -> Session` | GET /sessions/{id} | Safe |
| `rename(id: &str, title: Nullable<String>) -> Session` | POST /sessions/{id}/rename | Unsafe |
| `archive(id: &str, archived: bool) -> Session` | POST /sessions/{id}/archive `{"archived": bool}` | Unsafe |
| `send_command(id: &str, &SessionCommand) -> CommandAck` | POST /sessions/{id}/commands | Safe, keyed |
| `send_message(id: &str, &SendMessage) -> MessageSendResponse` | POST /sessions/{id}/message/send | Safe, keyed |
| `history(id: &str, limit: u32, cursor: Option<&str>) -> EventPage` | GET /sessions/{id}/events/history?limit=..&cursor=.. | Safe |
| `events(id: &str, cursor: Option<&str>) -> EventStream` | GET /sessions/{id}/events?cursor=.. (SSE) | stream |

Keys: when the caller gives no key, one UUID v4 (hyphenated, 36 chars) is
generated per call and sent identically on every retry attempt; two calls
get two different keys. A caller key is sent as given.

Query parameters: only set ones are sent (`cursor` absent when `None`,
`include_archived` absent when `None`), values as decimal / `true`/`false`.

### Request types

```rust
#[derive(Clone, Debug, Default)]
pub struct CreateSession {
    pub agent_name: String,
    pub idempotency_key: Option<String>,
    pub app_context: Option<serde_json::Value>,
    pub session_inputs: Option<serde_json::Value>,
}
#[derive(Clone, Debug, Default)]
pub struct ListSessions {
    pub limit: Option<u32>,
    pub cursor: Option<String>,
    pub include_archived: Option<bool>,
}
```

`create` body: `agent_name`, `idempotency_key`, `session_protocol:
"session_v1"`, plus set optional fields; never a `null` value (§6).

`rename` body: `Nullable::Value(t)` is `{"title": t}`, `Nullable::Null` is
`{"title": null}`, `Nullable::Absent` is `{}`.

```rust
#[derive(Clone, Debug)]
pub struct SessionCommand;   // opaque
impl SessionCommand {
    pub fn message(text: impl Into<String>) -> Self;
    pub fn interrupt() -> Self;
    pub fn cancel() -> Self;
    pub fn command_id(self, id: impl Into<String>) -> Self;
    pub fn expected_turn_id(self, id: impl Into<String>) -> Self;
}
```

Command bodies (key order irrelevant, no `null` values):

- message: `{"type":"message","command_id":K,"source":"agents_sdk",
  "message":{"role":"user","parts":[{"type":"text","text":T}]}}`
- interrupt: `{"type":"interrupt_session","command_id":K,"source":"agents_sdk",
  "reason":"interrupt requested"}`
- cancel: `{"type":"cancel_session","command_id":K,"source":"agents_sdk",
  "reason":"cancel requested"}`
- `expected_turn_id` adds `"expected_turn_id": id` to any of them.

```rust
#[derive(Clone, Debug)]
pub struct SendMessage;      // opaque
impl SendMessage {
    pub fn text(text: impl Into<String>) -> Self;
    pub fn idempotency_key(self, key: impl Into<String>) -> Self;
}
```

`send_message` body is camelCase:
`{"message":[{"type":"text","text":T}],"idempotencyKey":K,"source":"agents_sdk"}`.

### Response types

Lenient (§6, §15.3): every field but the id is `Option`, unknown fields kept
in `#[serde(flatten)] pub extra: serde_json::Map<String, Value>`. All derive
`Clone, Debug, PartialEq, Deserialize`.

```rust
pub struct Session {
    pub agent_session_id: String,
    pub agent_name: Option<String>,
    pub title: Option<String>,
    pub generated_title: Option<String>,
    pub status: Option<SessionStatus>,
    pub archived_at: Option<String>,
    pub last_event_insert_seq: Option<i64>,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
    pub extra: Map<String, Value>,
}
// open enum, snake_case on the wire
pub enum SessionStatus { Starting, Running, Waiting, Completed, Failed, Terminated, Unknown(String) }
pub struct CreateSessionResponse { pub agent_session: Session, pub initial_turn: Option<TurnRef>, pub extra }
pub struct TurnRef { pub id: String, pub extra }
pub struct SessionPage { pub items: Vec<Session>, #[serde(rename = "next")] pub next: Option<String>, pub extra }
pub struct CommandAck { pub agent_session_id: Option<String>, pub command_id: Option<String>, pub extra }
// camelCase on the wire
pub struct MessageSendResponse { pub message_entry_id: Option<String>, pub turn_id: Option<String>, pub steered: Option<bool>, pub extra }
pub struct SessionEvent { pub sequence: String, pub event: Value, pub extra }
// wire "nextCursor"
pub struct EventPage { pub events: Vec<SessionEvent>, pub next_cursor: Option<String>, pub extra }
```

`SessionStatus` round-trips: `"running"` is `Running`, `"weird"` is
`Unknown("weird")`.

### Events stream

`EventStream: Stream<Item = Result<SessionEvent, mistral_api::Error>> +
Unpin + Send` (plus `Debug`). One HTTP request; the stream ends when the
response ends. No automatic reconnect, no dedup: the caller resumes with
`events(id, Some(last.sequence))`. A non-2xx status is the `Err` of
`events` itself (`Error::Api` / `Error::Validation` as `send` maps them).

## `mistral_agents::sse`

```rust
pub const MAX_LINE_BYTES: usize = 1 << 20;   // 1 MiB

#[derive(Debug)]
pub struct SseDecoder<T>;
impl<T: serde::de::DeserializeOwned> SseDecoder<T> {
    pub fn new() -> Self;                                   // limit MAX_LINE_BYTES
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Result<T, mistral_api::Error>>;
    pub fn finish(&mut self) -> Vec<Result<T, mistral_api::Error>>;
}
impl<T: DeserializeOwned> Default for SseDecoder<T>;
```

Rules (§9 with the §15.10 override):

- Lines split on `\n` across chunk boundaries; one trailing `\r` stripped.
- A frame is the lines up to a blank line. `data:` lines are payload; one
  leading space after the colon is stripped; several `data:` lines join with
  `\n`; the joined text is JSON-decoded into `T` and yielded as `Ok`.
- `:` comment lines, `id:`, `event:`, `retry:` and unknown fields are
  ignored. A frame with no `data:` line yields nothing.
- A frame whose data is not valid UTF-8 or does not decode into `T` yields
  one `Err(Error::Stream { .. })` item; decoding continues with the next
  frame.
- A line longer than `MAX_LINE_BYTES` (terminator excluded) yields one
  `Err(Error::Stream { .. })` as soon as the buffered partial line exceeds
  the limit; after that the decoder yields nothing more (pushes and `finish`
  return empty).
- `finish` (EOF) discards an incomplete frame (no terminating blank line)
  and returns no error for it.
- The output depends only on the byte sequence, never on how it is split
  into chunks.
