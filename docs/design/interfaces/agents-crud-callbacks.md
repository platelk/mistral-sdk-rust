# Unit `agents-crud-callbacks`: interface decisions (binding)

The lead's interface for the agent CRUD and session callback endpoints of
`crates/mistral-agents`. Where this file and the design doc differ, this
file wins; `checks/mistral-sdk/WAVE2-DECISIONS.md` (items 1-25) binds this
unit as it binds `agents-sessions`, and `agents-sessions/INTERFACE.md` stays
binding (its tests are re-run by this unit's check). The tests in this
directory are copied verbatim into `crates/mistral-agents/tests/` by
`checks/mistral-sdk/agents-crud-callbacks.sh`; they are never edited to fit
the implementation.

## Wire source

Python `mistralai_agents` 1.1.3, under
`.venv/lib/python3.13/site-packages/mistralai/` (Kevin's ruling: follow the
official Python SDK for API shapes):

| file | sha256 prefix | used for |
|---|---|---|
| `vibe_agents/agents_client/client.py` | `ab66b2c115a8` | agent paths, methods, `limit`/`cursor`, by-name quoting |
| `vibe_agents/agents_client/api_models.py` | `b964854c7d39` | `CreateManagedAgentRequest`, `ManagedAgentResponse`, `AgentDetailResponse`, `AgentResponse`, `ListAgentsResponse` |
| `vibe_agents/sessions_client/client.py` | `853675a56166` | callback paths, `submit_callback_result`, `/callbacks/stream` |
| `vibe_agents/sessions_client/api_models.py` | `15f52ba61674` | `SubmitCallbackResultRequest/Response` |
| `vibe_agents/sessions_client/api_models_v1.py` | `f94746ade1de` | `_SessionCallbacksResponse` (body and stream frame) |
| `vibe_agents/session_workflow/commands.py` | `5df4d2118d6f` | `CallbackResultPayload` (`task_result`) |
| `vibe/harness/app_server/session/models/callbacks.py` | `17ce215275d0` | `TreeCallback`, callback kinds |
| `vibe/harness/app_server/session/procedures/session.py` | `4188cb914523` | `CallbacksTreeResponse` |
| `vibe_agents/sdk/transport/remote.py` | (not hashed; read only for the completed/failed payload construction at ~l.1233-1260) | |

## Entry point (additions to `crate::Agents`)

```rust
impl Agents {
    pub fn agents(&self) -> agents::AgentsApi;       // Clone + Debug, owns a Client clone
    pub fn callbacks(&self) -> callbacks::Callbacks; // Clone + Debug, owns a Client clone
}
```

Paths are `{client.base_url()}/v2/agents/...`. Path parameters follow
WAVE2 item 4 (percent-encode all but RFC 3986 unreserved; empty, `.`, `..`
rejected before any request) with these field names in
`Error::InvalidConfig { field }`: agent id and session id -> `"id"`,
callback id -> `"callback_id"`, agent name -> `"name"`. Errors are
`mistral_api::Error` from the transport unchanged (WAVE2 items 2, 3, 21).

## `mistral_agents::agents`

| method | wire | class |
|---|---|---|
| `create(&CreateAgent) -> ManagedAgent` | POST /agents | Unsafe |
| `list(&ListAgents) -> AgentPage` | GET /agents?limit&cursor | Safe |
| `get(id: &str) -> AgentDetail` | GET /agents/{id} | Safe |
| `get_by_name(name: &str) -> AgentDetail` | GET /agents/by-name/{name} | Safe |
| `delete(id: &str) -> ()` | DELETE /agents/{id} | Unsafe |

All `async fn(&self, ..) -> Result<_, mistral_api::Error>`. Unsafe: a 5xx
or timeout is `Error::Ambiguous`, one request, never retried. Safe GETs are
retried by the transport on 5xx/429.

### Request types

```rust
#[derive(Clone, Debug, PartialEq, Serialize)]   // no Default: is_hardened defaults to true
pub struct CreateAgent {
    pub agent_name: String,
    pub workflow_name: String,
    pub github_url: String,
    pub revision: Option<String>,
    pub working_dir: Option<String>,
    pub dockerfile_path: Option<String>,
    pub is_hardened: bool,                       // always sent
    pub description: Option<String>,
    pub harness_config: Option<Value>,
    pub sandbox_config: Option<Value>,
    pub skills: Vec<Value>,                      // omitted when empty
    pub connectors: Vec<Value>,                  // omitted when empty
    pub connector_selection: Option<Value>,
    pub mcp_servers: Vec<Value>,                 // omitted when empty
    pub secret_bindings: Vec<Value>,             // omitted when empty
    pub session_input_schemas: Option<Value>,
    pub default_subagent_policy: Option<Value>,
    pub sdk_version: Option<String>,
    pub extra: Map<String, Value>,               // flattened last
}
impl CreateAgent {
    pub fn new(agent_name: impl Into<String>, workflow_name: impl Into<String>,
               github_url: impl Into<String>) -> Self;   // is_hardened: true, rest empty
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ListAgents { pub limit: Option<u32>, pub cursor: Option<String> }
```

`create` body: the set fields only; `None`, an empty `Vec` and a
`Some(Value::Null)` are omitted (never a `null` value). An `extra` key that
names a typed field of `CreateAgent` -> `InvalidConfig { field: "extra" }`
before sending. `list`: only set query params, `limit` decimal.

### Response types

Lenient (WAVE2 items 3, 11, 21): ids are `String` with `#[serde(default)]`
(missing or `null` -> `""`), every other field `Option`, containers
`#[serde(default)]`, unknown fields in `#[serde(flatten)] pub extra:
Map<String, Value>`. All derive `Clone, Debug, Default, PartialEq,
Deserialize`.

```rust
pub struct ManagedAgent {
    pub agent_id: String,
    pub agent_name: Option<String>,
    pub service_id: Option<String>,
    pub chat_url: Option<String>,
    pub console_url: Option<String>,
    pub extra: Map<String, Value>,
}
pub struct AgentDetail {
    pub agent_id: String,
    pub agent_name: Option<String>,
    pub deployment_name: Option<String>,
    pub source: Option<AgentSource>,
    pub is_active: Option<bool>,
    pub managed: Option<bool>,
    pub rollout_status: Option<String>,
    pub message: Option<String>,
    pub build_phase: Option<String>,
    pub build_message: Option<String>,
    pub build_commit_sha: Option<String>,
    pub build_started_at: Option<String>,
    pub chat_url: Option<String>,
    pub console_url: Option<String>,
    pub session_input_schemas: Option<Value>,
    pub required_session_input_ids: Option<Vec<String>>,
    pub service_id: Option<String>,
    pub extra: Map<String, Value>,
}
pub struct AgentSummary {                 // one item of the list page
    pub agent_id: String,
    pub agent_name: Option<String>,
    pub workflow_name: Option<String>,
    pub deployment_name: Option<String>,
    pub source: Option<AgentSource>,
    pub is_active: Option<bool>,
    pub managed: Option<bool>,
    pub chat_url: Option<String>,
    pub console_url: Option<String>,
    pub extra: Map<String, Value>,
}
pub struct AgentPage {
    pub items: Vec<AgentSummary>,
    // wire "nextCursor"; "next_cursor" accepted too (Python populate_by_name)
    pub next_cursor: Option<String>,
    pub extra: Map<String, Value>,
}
// open enum, snake_case; also Serialize (round-trips)
pub enum AgentSource { Workspace, Builtin, Unknown(String) }
```

## `mistral_agents::callbacks`

| method | wire | class |
|---|---|---|
| `list(session_id: &str) -> CallbacksTree` | GET /sessions/{id}/callbacks | Safe |
| `stream(session_id: &str) -> CallbackStream` | GET /sessions/{id}/callbacks/stream (SSE) | stream |
| `submit(session_id: &str, callback_id: &str, &CallbackResult) -> CallbackAck` | POST /sessions/{id}/callbacks/{callback_id} | Unsafe |

`stream` resolves when `Client::stream` returns (like `Sessions::events`):
a non-2xx is the `Err` of `stream` itself. `CallbackStream: Stream<Item =
Result<CallbacksTree, mistral_api::Error>> + Unpin + Send + Debug`; each
item is the full set of open callbacks (one frame per change); one HTTP
request, no reconnect; frames decoded by `crate::sse::SseDecoder`, so a
malformed frame is one `Err(Error::Stream)` item and the stream continues;
transport errors pass through unchanged.

### Types

```rust
// Clone, Debug, Default, PartialEq, Deserialize
pub struct CallbacksTree {
    pub session_id: String,
    pub callbacks: Vec<TreeCallback>,
    pub extra: Map<String, Value>,
}
// Clone, Debug, Default, PartialEq, Deserialize, Serialize (round-trips)
pub struct TreeCallback {
    pub session_id: String,
    pub parent_session_id: Option<String>,
    pub agent_path: Option<String>,
    pub callback: SessionCallback,
    pub extra: Map<String, Value>,
}
// Clone, Debug, Default, PartialEq, Deserialize, Serialize (round-trips)
pub struct SessionCallback {
    pub id: String,
    pub kind: Option<CallbackKind>,
    pub turn_id: Option<String>,
    pub extra: Map<String, Value>,     // every kind-specific field
}
// open enum, snake_case, Serialize + Deserialize
pub enum CallbackKind {
    Approval, UserInput, Auth, ClientTool, ClientHook, ExecuteCode, StartSubagent,
    Unknown(String),
}
// Clone, Debug, Default, PartialEq, Deserialize; wire fields snake_case
pub struct CallbackAck {
    pub agent_session_id: Option<String>,
    pub callback_id: Option<String>,
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CallbackResult;   // opaque
impl CallbackResult {
    pub fn completed(value: Value) -> Self;    // Value::Null sent as {}
    pub fn failed(error: impl Into<String>) -> Self;
    pub fn input(self, input: Value) -> Self;  // ignored by raw()
    pub fn raw(result: Value) -> Self;         // sent as {"result": result}, verbatim
}
```

`TreeCallback` and `SessionCallback` serialise with `None` fields omitted
and `extra` flattened, so a decoded object without explicit `null`s
re-serialises equal to the input (field order irrelevant).

`submit` body, with `C` the callback id as given (not encoded):

- completed: `{"result":{"type":"task_result","payload":{"task_id":C,
  "result":{"id":C,"input":I,"output":{"status":"completed","value":V},
  "history":[]}}}}`, `I` = `.input(..)` or `{}`.
- failed: same with `"output":{"status":"failed","value":{},"error":E}`.
- raw: `{"result": R}`.

## Example

`examples/agents.rs`: `Client::from_env()`, `agents().list(&ListAgents::default())`,
print with `{:#?}`, returns `Result<(), Box<dyn std::error::Error>>`. Built,
never run.

## Decisions

1. Accessor names: `Agents::agents() -> agents::AgentsApi` (avoids a second
   type named `Agents`), `Agents::callbacks() -> callbacks::Callbacks`.
2. `POST /agents/register` (self-hosted registration) and the deprecated
   `delete_managed_agent` alias are out of scope.
3. Agent and callback ids are `&str`, not `Uuid`: the server owns the format;
   only the WAVE2 item 4 checks apply.
4. `delete` (Python `shutdown_agent`) ignores the 2xx body, whatever it is
   (empty, JSON, or not JSON), and returns `Ok(())`.
5. `create` omits `None`/empty fields although Python sends some as `null`
   or `[]` (§6 rule wins; the Python request models all have defaults).
   Nested configs (`harness_config`, `skills`, ...) are `Value`, sent as given.
6. `CallbackResult` omits `output.error` when `None` (Python sends `null`).
7. `submit` is Unsafe as design §9 says, although the Python remote
   transport retries it with the callback id as idempotency key. A 5xx is
   `Ambiguous`; the caller may resubmit.
8. `SessionCallback` is a flat lenient struct with an open `kind`, not a
   tagged enum: every kind's fields stay in `extra` and the whole object
   re-serialises unchanged. Python drops callbacks it cannot read; this
   crate keeps all of them.
9. `list` agents sends no `limit` unless set (Python always sends 200).
10. Tests run unpaused with zero backoff (WAVE2 item 9); nothing waits on a
    timer, so no paused time is needed.
11. Module layout: `src/agents/mod.rs` and `src/callbacks/mod.rs` (+ files
    under them); the sessions id validation/encoding helper may be shared
    (moved to a crate-private module) but its behaviour must not change.
12. No new dependencies beyond those `agents-sessions` allowed
    (`futures-util` stays a dev-dependency; the example may use it).

## Answers to spec-review-agents-crud-callbacks-r1 (binding)

- r1-1 (round-trip): the round-trip guarantee covers objects whose id fields
  (`TreeCallback.session_id`, `SessionCallback.id`) are present as strings
  and that carry no explicit `null`. `id`/`session_id` are always serialised
  (a missing id comes back as `""`); `{}` and `{"id":""}` both re-serialise as
  `{"id":""}`. Only the protected round-trip tests pin this.
- r1-2 (submit error order): validate `session_id` first, then
  `callback_id`; the first invalid one is the error (`field: "id"`, then
  `field: "callback_id"`).
- r1-3 (create nulls): the omit rule applies to typed fields only. `extra`
  values and nested `Value` configs are sent verbatim, `null` included.
- r1-4 (stream requests): same as `Sessions::events`: `Client::stream`'s own
  retries before the status line are allowed (Safe stream); "one HTTP
  request" means no reconnect once the stream has opened.
- r1-5 (files): read-only inputs also include checks/mistral-sdk/agents-sessions/
  {INTERFACE.md, sessions.rs, sse.rs}, crates/mistral-agents/examples/sessions.rs,
  crates/mistral-agents/tests/agents-sessions_extra.rs and the Python files in
  the table above (all under `.venv/lib/python3.13/site-packages/mistralai/`,
  `vibe_agents/` and `vibe/harness/`).
- r1-6 (shared helper): if the id helper is shared, it moves to
  `crates/mistral-agents/src/ids.rs` (crate-private) and
  `src/sessions/mod.rs` changes only to import it; both files are in scope
  for that move and nothing else.
- r1-7 (done): WAVE2 item 1 governs: the worker is done when the check
  exits 0 on its branch and the work is committed; `team_land` re-runs it on
  the merged tree.
- r1-8 (gaps the check cannot see): the worker's own tests
  (`tests/agents-crud-callbacks_extra.rs`) MUST cover: every response field
  and container decoding from `null`/missing; `CallbackResult::raw` with
  a non-object value; `CallbackResult::completed(Value::Null)` sending `{}`;
  `stream` yielding its first item while the stub stalls after the first
  frame (proves no whole-body buffering; use the stub's stall/chunk support
  from the contract tests, paused time); examples/agents.rs uses
  `Client::from_env()`, calls `agents().list(..)` and prints the page. The
  lead reads these at land (WAVE2 item 25). No dependency beyond decision 12.

## Answers to spec-review-agents-crud-callbacks-r2 (binding)

- r2-1 (delete body vs WAVE2 item 3): decision 4 is a named exception to
  WAVE2 item 3. Item 3 applies to every call that returns a typed value;
  `delete` returns `()`, never decodes, and accepts any 2xx body (empty,
  JSON or not JSON). No other call is exempt.
- r2-2 (inputs): also read crates/mistral-api/src/client.rs (`Client`,
  `RawRequest` constructors incl. DELETE, `send`, `stream`) and
  crates/mistral-api/src/common.rs.
- r2-3 (outputs vs WAVE2 7/15): no dependency is added, so Cargo.lock does
  not change; fixtures are optional (WAVE2 item 22) and this unit adds none.
  The check fails if crates/mistral-agents/Cargo.toml differs from base.
- r2-4 (id helper): decided: do NOT move it. Agents and callbacks call the
  existing crate-visible helper in `src/sessions/` (make it `pub(crate)` there
  if it is not; that one visibility edit in `src/sessions/mod.rs` is in scope).
  No `src/ids.rs`. This replaces r1-6.
- r2-5 (extra tests): the check now requires
  `tests/agents-crud-callbacks_extra.rs` to exist; its coverage list (r1-8)
  is judged by the lead at land, plus: `create` sends every set typed field
  (incl. `sdk_version`) and each typed response field decodes from a valid
  value (incl. `rollout_status`).
- r2-6 (file boundary / deps): `team_land` refuses edits to protected paths;
  the lead reviews the diff's file list at land against Files out; the
  Cargo.toml gate above blocks new dependencies.

## Answers to spec-review-agents-crud-callbacks-r3 (binding)

- r3-1 (delete vs body cap): "accepts any 2xx body" means any body the
  transport delivers. `delete` uses `Client::send` unchanged; a 2xx body over
  the client's body cap is `Error::BodyTooLarge`, passed through unchanged
  like every other transport error. No bypass of the cap.
- r3-2: crates/mistral-api/src/common.rs is a read-only input.
- r3-3 (extra tests also cover): `stream` with the stub stalling after the
  first frame (first item arrives before the body ends; paused time),
  a post-open transport error passed through as an `Err` item, submit
  validation precedence (r1-2), `create` with `extra` holding `null` and a
  nested config holding `null` (both sent verbatim, r1-3), and a non-object
  2xx JSON body on every typed endpoint -> `Decode`.
- r3-4: commit state and the file boundary are judged at land (team_land
  refuses protected edits; the lead reads the diff's file list and the
  extra tests and the example source against r1-8/r2-5/r3-3).

## Answers to spec-review-agents-crud-callbacks-r4 (binding once Kevin accepts acc-r4-blocker)

- r4-1 (stream vs the JSON-object rule): WAVE2 items 3/10 and r2-1 apply to
  calls that decode ONE JSON body. `callbacks().stream` (like the landed
  `Sessions::events`) is a streaming call and is the second named exception:
  its 2xx body is never decoded as one object; each SSE frame's `data` is
  decoded as one `CallbacksTree`, a frame that is not a JSON object or fails
  to decode is one `Err(Error::Stream)` item and the stream continues.
- r4-2 (`CallbackResult::input` chained): the last call wins (builder
  semantics); `raw(..)` ignores it.
- r4-3 / r4-4: coverage of the extra tests, the commit state and the file
  boundary are judged by the lead at land (WAVE2 item 25, r3-4).
