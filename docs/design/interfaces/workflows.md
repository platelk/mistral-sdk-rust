# Unit `workflows`: interface decisions (binding)

The lead's interface for `crates/mistral-workflows`. Where this file and the
design doc differ, this file wins. The tests in this directory are copied
verbatim into `crates/mistral-workflows/tests/` by
`checks/mistral-sdk/workflows.sh`; they are never edited to fit the
implementation.

Source: hivemind-v2 commit 835c778, `crates/hm-workflows/src/{whoami.rs,
wf_v1.rs, worker_boot.rs}` and from `probe.rs` only `pick_dial_addr` and
`Versioning`. Port the code and its docs; change only what this file lists.
No other hm-workflows module (probe binary, ui_review, capture_chromium) is
ported.

## Crate

- `crates/mistral-workflows`, package `mistral-workflows`, lib
  `mistral_workflows`, `edition.workspace`, `publish = false`,
  `lints.workspace = true`.
- Temporal crates pinned exactly, no default features, no protoc:
  ```toml
  temporalio-sdk      = { version = "=1.2.0", default-features = false }
  temporalio-client   = { version = "=1.2.0", default-features = false }
  temporalio-workflow = { version = "=1.2.0", default-features = false }
  temporalio-common   = { version = "=1.2.0", default-features = false, features = ["vendored-protox"] }
  ```
  (in the crate's `Cargo.toml` or as workspace dependencies). The crate
  re-exports them: `pub use temporalio_client; pub use temporalio_common;
  pub use temporalio_sdk; pub use temporalio_workflow;`.
- Other deps: `mistral-api` (path), `serde`, `serde_json`, `thiserror`,
  `tokio`, `tracing`, `url`, `uuid` (v4). No `reqwest` use for whoami (it goes
  through `mistral_api::Client::send`). `gethostname` only if needed, with
  default features off.
- Dev-dependencies at least: `mistral-test-support` (path), `tokio`
  (`macros`, `rt-multi-thread`, `test-util`), `serde_json`.
- No `hm_`, `HM_` or `hivemind` names anywhere in the crate (code, docs,
  Cargo.toml). Env names are `MISTRAL_*` only.
- Temporal connectivity is not tested offline; no test needs a Temporal
  server or any network beyond the loopback stub.

## Modules

`mistral_workflows::{whoami, wf_v1, worker_boot}`. `Versioning` and
`pick_dial_addr` live in `worker_boot` (no `probe` module).

### `whoami`

```rust
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct WorkerInfo { pub scheduler_url: String, pub namespace: String, pub tls: bool }

#[derive(Debug, thiserror::Error)]
pub enum WhoamiError {
    #[error("whoami HTTP status {status}: {body}")] Status { status: u16, body: String },
    #[error("whoami transport error: {0}")]          Transport(String),
    #[error("whoami parse error: {0}")]              Parse(String),
}

pub fn parse_worker_info(body: &[u8]) -> Result<WorkerInfo, WhoamiError>;
pub async fn fetch_worker_info(client: &mistral_api::Client) -> Result<WorkerInfo, WhoamiError>;
```

`fetch_worker_info` sends `RawRequest::get("/v1/workflows/workers/whoami")`
with default `RequestOptions` (bearer auth and retries from the client).
Mapping: `Error::Api { status, body }` and `Error::Validation { body, .. }`
(status 422) are `Status`; a 2xx body that is not a `WorkerInfo` is `Parse`;
every other `mistral_api::Error` is `Transport(err.to_string())`. Unknown
response fields are ignored.

### `wf_v1`

Unchanged from 835c778: `pub const WF_V1_ENCODING: &str = "json/wf_v1"`,
`WfV1Error { Encoding(String), Json(String) }` with the same messages,
`decode(&Payload) -> Result<Value, WfV1Error>` (accepts `json/wf_v1` and
`json/plain`; absent encoding is `Encoding("")`), `encode(&Value) -> Payload`
(metadata `encoding = json/wf_v1`, data plain JSON). Also
`pub use temporalio_common::protos::temporal::api::common::v1::Payload;` in
`wf_v1`.

### `worker_boot`

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Versioning { Unversioned, Versioned }
impl Versioning { pub fn from_env_value(v: Option<&str>) -> Self; } // only exactly "1" is Versioned

pub fn pick_dial_addr(addrs: &[SocketAddr]) -> Option<SocketAddr>;  // first IPv4, else first, else None

#[derive(Clone, PartialEq, Eq)]   // Debug is manual
pub struct BootConfig {
    pub api_key: String,
    pub api_base: String,
    pub deployment_name: String,
    pub versioning: Versioning,
    pub worker_name: String,
    pub ipv4_first: bool,
}
```

- `impl Debug for BootConfig` prints every field but shows `api_key` as
  `"<redacted>"`; the key text never appears in `{:?}`.
- `BootConfig::from_lookup(get: impl Fn(&str) -> Option<String>, hostname:
  &str, default_deployment_prefix: &str) -> Result<BootConfig, Vec<String>>`:
  the 835c778 `boot_config_from` rules with these names:
  `MISTRAL_API_KEY`, `MISTRAL_WORKFLOWS_API_BASE`,
  `MISTRAL_WORKFLOWS_DEPLOYMENT_NAME`, `MISTRAL_WORKFLOWS_VERSIONED`. Every
  broken rule is collected (one reason per field, each reason contains the
  env name). Defaults: api_base `https://api.mistral.ai`; deployment name
  `{prefix}-{uuid v4 simple}`; worker name `hostname`, or the prefix when
  `hostname` is empty; `ipv4_first` false. api_base must be `https://`, or
  `http://127.0.0.1` without credentials; one trailing `/` trimmed.
- Builder:
  ```rust
  impl BootConfig {
      pub fn builder(api_key: impl Into<String>, deployment_name: impl Into<String>,
                     worker_name: impl Into<String>) -> BootConfigBuilder;
  }
  impl BootConfigBuilder {   // Debug redacts the key too
      pub fn api_base(self, base: impl Into<String>) -> Self;   // default https://api.mistral.ai
      pub fn versioning(self, v: Versioning) -> Self;           // default Unversioned
      pub fn ipv4_first(self, yes: bool) -> Self;               // default false
      pub fn build(self) -> Result<BootConfig, Vec<String>>;    // same validation as from_lookup
  }
  ```
  Builder reasons name the field (`api_key`, `api_base`, `deployment_name`).
- `register_body(workflow, task_queue, deployment_name, worker_name,
  input_schema: &Value) -> Value`: unchanged (`{definitions: [{name,
  task_queue, input_schema}], deployment_name, worker_name}`, nothing else).
- `DialPlan { pub url: Url, pub sni_host: String }`;
  `DialPlanError { NoAddresses, BadUrl { scheduler_url, source } }`.
- Changed signature: `dial_plan(scheduler_url: &str, tls: bool, addrs:
  &[SocketAddr], ipv4_first: bool) -> Result<DialPlan, DialPlanError>`. The
  dial address is `pick_dial_addr(addrs)` when `ipv4_first`, else the first
  address. Scheme `https` when `tls`, `http` otherwise (plaintext only when
  whoami says `tls: false`). `sni_host` is the scheduler_url without its last
  `:port`. Empty `addrs` is `NoAddresses`.
- `connect(info: &WorkerInfo, config: &BootConfig, deadline: Duration) ->
  Result<temporalio_client::Client, ConnectError>`: as 835c778 (resolve inside
  the deadline, dial plan with `config.ipv4_first`, API key from
  `config.api_key`, TLS with SNI domain `sni_host` when `info.tls`), and a
  `tracing::warn!` when `info.tls` is false. `ConnectError` variants as
  835c778.
- `StartError`, `WorkerHandle { is_alive, error, wait_started, shutdown }` and
  `start_worker(client, options, thread_name)` keep 835c778 signatures and
  semantics; their docs say `wait_started` waits for survival over a window and
  `shutdown` signals and detaches (no join guarantee).
