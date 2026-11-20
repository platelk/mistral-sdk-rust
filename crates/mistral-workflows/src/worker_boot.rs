//! The shared worker boot: config read through an injected env lookup or a
//! builder, the `POST /v1/workflows/register` body with a parameterized
//! input schema, the pure dial plan of the connect, and the worker start on
//! its own thread.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use temporalio_client::errors::ClientConnectError;
use temporalio_client::{Client, ClientOptions, ConnectionOptions, TlsOptions};
use temporalio_sdk::error::{RuntimeError, WorkerCreateError};
use temporalio_sdk::{Runtime, Worker, WorkerOptions};
use url::Url;

use crate::whoami::WorkerInfo;

/// The env var holding the Mistral API key.
const ENV_API_KEY: &str = "MISTRAL_API_KEY";
/// The env var holding the workflows REST base URL.
const ENV_API_BASE: &str = "MISTRAL_WORKFLOWS_API_BASE";
/// The env var holding the worker deployment name.
const ENV_DEPLOYMENT_NAME: &str = "MISTRAL_WORKFLOWS_DEPLOYMENT_NAME";
/// The env var opting into worker deployment versioning.
const ENV_VERSIONED: &str = "MISTRAL_WORKFLOWS_VERSIONED";
/// The default workflows REST base URL.
const DEFAULT_API_BASE: &str = "https://api.mistral.ai";

/// Whether the worker runs with worker deployment versioning.
///
/// The scheduler has no worker deployment for an unversioned worker, so the
/// default is unversioned and `MISTRAL_WORKFLOWS_VERSIONED=1` opts into the
/// versioned path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Versioning {
    /// No versioning: `use_worker_versioning` false, no set-current call.
    Unversioned,
    /// Versioned: `use_worker_versioning` true and the set-current loop.
    Versioned,
}

impl Versioning {
    /// Parse an environment value: only exactly `"1"` means versioned.
    #[must_use]
    pub fn from_env_value(value: Option<&str>) -> Self {
        match value {
            Some("1") => Self::Versioned,
            _ => Self::Unversioned,
        }
    }
}

/// The address to dial out of a resolved address list: the first IPv4
/// address, else the first address, else `None`.
#[must_use]
pub fn pick_dial_addr(addrs: &[SocketAddr]) -> Option<SocketAddr> {
    addrs
        .iter()
        .copied()
        .find(SocketAddr::is_ipv4)
        .or_else(|| addrs.first().copied())
}

/// Everything the boot needs, validated before any network call.
#[derive(Clone, PartialEq, Eq)]
pub struct BootConfig {
    /// The Mistral API key (`MISTRAL_API_KEY`).
    pub api_key: String,
    /// The workflows REST base URL, one trailing slash trimmed.
    pub api_base: String,
    /// The worker deployment name (the task queue the worker polls).
    pub deployment_name: String,
    /// Whether the worker runs with worker deployment versioning.
    pub versioning: Versioning,
    /// The worker name; the hostname, or the prefix when it is empty.
    pub worker_name: String,
    /// Whether the dial plan prefers IPv4 addresses over the first address.
    pub ipv4_first: bool,
}

impl fmt::Debug for BootConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BootConfig")
            .field("api_key", &"***")
            .field("api_base", &self.api_base)
            .field("deployment_name", &self.deployment_name)
            .field("versioning", &self.versioning)
            .field("worker_name", &self.worker_name)
            .field("ipv4_first", &self.ipv4_first)
            .finish()
    }
}

/// Whether a deployment name matches `[A-Za-z0-9._-]{1,128}`.
fn valid_deployment_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Validate a workflows REST base URL and trim one trailing slash.
///
/// `Ok` carries the trimmed base; `Err` carries the reason (without the
/// value itself).
fn check_api_base(base: &str) -> Result<String, String> {
    match Url::parse(base) {
        Ok(url) => {
            let ok = url.scheme() == "https"
                || (url.scheme() == "http"
                    && url.host_str() == Some("127.0.0.1")
                    && url.username().is_empty()
                    && url.password().is_none());
            if ok {
                Ok(base.strip_suffix('/').unwrap_or(base).to_owned())
            } else {
                Err("must be https:// or http://127.0.0.1 without credentials".to_owned())
            }
        }
        Err(e) => Err(format!("is not a URL: {e}")),
    }
}

impl BootConfig {
    /// Read and validate the boot config through the injected env lookup
    /// `get`; tests never touch `std::env` this way.
    ///
    /// An unset `MISTRAL_WORKFLOWS_DEPLOYMENT_NAME` defaults to
    /// `{default_deployment_prefix}-{uuid v4 simple}`; an empty `hostname`
    /// makes the worker name fall back to the prefix.
    ///
    /// # Errors
    ///
    /// Returns every broken rule at once (one reason per field, each reason
    /// naming its env var), never empty: a missing/empty `MISTRAL_API_KEY`,
    /// a `MISTRAL_WORKFLOWS_DEPLOYMENT_NAME` outside `[A-Za-z0-9._-]{1,128}`,
    /// or a `MISTRAL_WORKFLOWS_API_BASE` that is not `https://` (or
    /// `http://127.0.0.1` without credentials) or not a URL at all.
    pub fn from_lookup(
        get: impl Fn(&str) -> Option<String>,
        hostname: &str,
        default_deployment_prefix: &str,
    ) -> Result<BootConfig, Vec<String>> {
        let mut reasons: Vec<String> = Vec::new();

        let api_key = get(ENV_API_KEY).unwrap_or_default();
        if api_key.is_empty() {
            reasons.push(format!("{ENV_API_KEY} is empty or unset"));
        }

        let versioning = Versioning::from_env_value(get(ENV_VERSIONED).as_deref());

        let deployment_name = match get(ENV_DEPLOYMENT_NAME) {
            Some(name) => {
                if valid_deployment_name(&name) {
                    Some(name)
                } else {
                    reasons.push(format!(
                        "{ENV_DEPLOYMENT_NAME}={name} must match [A-Za-z0-9._-]{{1,128}}"
                    ));
                    None
                }
            }
            None => Some(format!(
                "{default_deployment_prefix}-{}",
                uuid::Uuid::new_v4().simple()
            )),
        };

        let api_base = match get(ENV_API_BASE) {
            Some(base) => match check_api_base(&base) {
                Ok(trimmed) => Some(trimmed),
                Err(why) => {
                    reasons.push(format!("{ENV_API_BASE}={base} {why}"));
                    None
                }
            },
            None => Some(DEFAULT_API_BASE.to_owned()),
        };

        let worker_name = if hostname.is_empty() {
            default_deployment_prefix.to_owned()
        } else {
            hostname.to_owned()
        };

        match (deployment_name, api_base) {
            (Some(deployment_name), Some(api_base)) if !api_key.is_empty() => Ok(BootConfig {
                api_key,
                api_base,
                deployment_name,
                versioning,
                worker_name,
                ipv4_first: false,
            }),
            _ => Err(reasons),
        }
    }

    /// Start a builder with the given API key, deployment name and worker
    /// name; the other fields take their defaults.
    #[must_use]
    pub fn builder(
        api_key: impl Into<String>,
        deployment_name: impl Into<String>,
        worker_name: impl Into<String>,
    ) -> BootConfigBuilder {
        BootConfigBuilder {
            api_key: api_key.into(),
            api_base: DEFAULT_API_BASE.to_owned(),
            deployment_name: deployment_name.into(),
            worker_name: worker_name.into(),
            versioning: Versioning::Unversioned,
            ipv4_first: false,
        }
    }
}

/// The builder returned by [`BootConfig::builder`].
#[derive(Clone)]
pub struct BootConfigBuilder {
    api_key: String,
    api_base: String,
    deployment_name: String,
    worker_name: String,
    versioning: Versioning,
    ipv4_first: bool,
}

impl fmt::Debug for BootConfigBuilder {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("BootConfigBuilder")
            .field("api_key", &"***")
            .field("api_base", &self.api_base)
            .field("deployment_name", &self.deployment_name)
            .field("worker_name", &self.worker_name)
            .field("versioning", &self.versioning)
            .field("ipv4_first", &self.ipv4_first)
            .finish()
    }
}

impl BootConfigBuilder {
    /// Set the workflows REST base URL (default `https://api.mistral.ai`).
    #[must_use]
    pub fn api_base(mut self, base: impl Into<String>) -> Self {
        self.api_base = base.into();
        self
    }

    /// Set the versioning mode (default [`Versioning::Unversioned`]).
    #[must_use]
    pub fn versioning(mut self, v: Versioning) -> Self {
        self.versioning = v;
        self
    }

    /// Set IPv4-first dialing (default `false`).
    #[must_use]
    pub fn ipv4_first(mut self, yes: bool) -> Self {
        self.ipv4_first = yes;
        self
    }

    /// Validate and build the config: the same rules as
    /// [`BootConfig::from_lookup`], with one reason per broken rule naming
    /// the field (`api_key`, `api_base`, `deployment_name`).
    ///
    /// # Errors
    ///
    /// Returns every broken rule at once, never empty: an empty `api_key`,
    /// a `deployment_name` outside `[A-Za-z0-9._-]{1,128}`, or an `api_base`
    /// that is not `https://` (or `http://127.0.0.1` without credentials) or
    /// not a URL at all.
    pub fn build(self) -> Result<BootConfig, Vec<String>> {
        let Self {
            api_key,
            api_base,
            deployment_name,
            worker_name,
            versioning,
            ipv4_first,
        } = self;
        let mut reasons: Vec<String> = Vec::new();

        if api_key.is_empty() {
            reasons.push("api_key is empty or unset".to_owned());
        }

        let deployment_name = if valid_deployment_name(&deployment_name) {
            Some(deployment_name)
        } else {
            reasons.push(format!(
                "deployment_name={deployment_name} must match [A-Za-z0-9._-]{{1,128}}"
            ));
            None
        };

        let api_base = match check_api_base(&api_base) {
            Ok(trimmed) => Some(trimmed),
            Err(why) => {
                reasons.push(format!("api_base={api_base} {why}"));
                None
            }
        };

        match (deployment_name, api_base) {
            (Some(deployment_name), Some(api_base)) if !api_key.is_empty() => Ok(BootConfig {
                api_key,
                api_base,
                deployment_name,
                versioning,
                worker_name,
                ipv4_first,
            }),
            _ => Err(reasons),
        }
    }
}

/// The `POST /v1/workflows/register` body.
///
/// One workflow definition with the given input schema on the given task
/// queue, under the given deployment and worker name: nothing but
/// `definitions`, `deployment_name` and `worker_name` at the top level.
#[must_use]
pub fn register_body(
    workflow: &str,
    task_queue: &str,
    deployment_name: &str,
    worker_name: &str,
    input_schema: &Value,
) -> Value {
    json!({
        "definitions": [{
            "name": workflow,
            "task_queue": task_queue,
            "input_schema": input_schema,
        }],
        "deployment_name": deployment_name,
        "worker_name": worker_name,
    })
}

/// The host part of a `host:port` scheduler URL, for the TLS SNI domain.
///
/// A bracketed host `[addr]:port` splits at `]:`; an unbracketed host with
/// more than one `:` is a bare IPv6 address without a port; otherwise the
/// split is at the last `:`.
fn sni_host_of(scheduler_url: &str) -> &str {
    if scheduler_url.starts_with('[') {
        return match scheduler_url.find("]:") {
            Some(pos) => &scheduler_url[..=pos],
            None => scheduler_url,
        };
    }
    if scheduler_url.matches(':').count() > 1 {
        return scheduler_url;
    }
    scheduler_url
        .rsplit_once(':')
        .map_or(scheduler_url, |(host, _)| host)
}

/// The pure dial plan of the connect: where to dial and which host to present
/// as the TLS SNI domain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DialPlan {
    /// The URL to dial: `https`/`http` scheme from `tls`, host and port from
    /// the chosen dial address.
    pub url: Url,
    /// The hostname part of the scheduler URL (everything before its last
    /// `:port`), kept as the SNI domain so the certificate matches.
    pub sni_host: String,
}

/// Why no dial plan could be built.
#[derive(Debug, thiserror::Error)]
pub enum DialPlanError {
    /// The resolved address list was empty.
    #[error("no addresses resolved for the scheduler host")]
    NoAddresses,
    /// The dial URL could not be parsed.
    #[error("scheduler_url {scheduler_url}: {source}")]
    BadUrl {
        /// The scheduler URL that failed to parse into a dial URL.
        scheduler_url: String,
        /// The underlying parse error.
        source: url::ParseError,
    },
}

/// Build the dial plan for the scheduler.
///
/// The scheme comes from `tls` (plaintext only when whoami reported
/// `tls: false`), the dial address is `pick_dial_addr(addrs)` when
/// `ipv4_first`, else the first address, and the SNI host is the scheduler
/// URL minus its port.
///
/// # Errors
///
/// [`DialPlanError::NoAddresses`] when `addrs` is empty,
/// [`DialPlanError::BadUrl`] when the dial URL does not parse.
pub fn dial_plan(
    scheduler_url: &str,
    tls: bool,
    addrs: &[SocketAddr],
    ipv4_first: bool,
) -> Result<DialPlan, DialPlanError> {
    let sni_host = sni_host_of(scheduler_url).to_owned();
    let dial = if ipv4_first {
        pick_dial_addr(addrs)
    } else {
        addrs.first().copied()
    }
    .ok_or(DialPlanError::NoAddresses)?;
    let scheme = if tls { "https" } else { "http" };
    let url =
        Url::parse(&format!("{scheme}://{dial}")).map_err(|source| DialPlanError::BadUrl {
            scheduler_url: scheduler_url.to_owned(),
            source,
        })?;
    Ok(DialPlan { url, sni_host })
}

/// Why the connect step failed.
#[derive(Debug, thiserror::Error)]
pub enum ConnectError {
    /// The connect deadline passed.
    #[error("connect deadline passed")]
    Timeout,
    /// The scheduler host did not resolve.
    #[error("resolve {host}: {source}")]
    Resolve {
        /// The host that failed to resolve.
        host: String,
        /// The underlying IO error.
        source: std::io::Error,
    },
    /// The scheduler host resolved to no address.
    #[error("resolve {host}: no addresses")]
    NoAddress {
        /// The host that resolved to nothing.
        host: String,
    },
    /// No dial plan could be built.
    #[error(transparent)]
    DialPlan(#[from] DialPlanError),
    /// The Temporal client could not connect.
    #[error(transparent)]
    Client(#[from] ClientConnectError),
}

/// Connect the Temporal client to the scheduler described by `info`.
///
/// Resolve the scheduler host inside `deadline`, build the dial plan with
/// `config.ipv4_first`, dial with the API key from `config.api_key` and the
/// same deadline as the connect timeout, and set the TLS SNI domain to the
/// scheduler's hostname when `info.tls` is set. A plaintext connection (whoami
/// reported `tls: false`) logs a warning.
///
/// # Errors
///
/// [`ConnectError::Timeout`] when the deadline passes during resolve or
/// connect, [`ConnectError::Resolve`]/[`ConnectError::NoAddress`] when the
/// host does not resolve, [`ConnectError::DialPlan`] when no dial URL can be
/// built, [`ConnectError::Client`] when the client connect fails.
pub async fn connect(
    info: &WorkerInfo,
    config: &BootConfig,
    deadline: Duration,
) -> Result<Client, ConnectError> {
    if !info.tls {
        tracing::warn!(
            "scheduler {} reported no TLS: connecting in plaintext",
            info.scheduler_url
        );
    }
    let deadline_at = tokio::time::Instant::now() + deadline;
    let host = info
        .scheduler_url
        .rsplit_once(':')
        .map_or(info.scheduler_url.as_str(), |(h, _)| h)
        .to_owned();
    let resolve = tokio::net::lookup_host(info.scheduler_url.as_str());
    let addrs = match tokio::time::timeout_at(deadline_at, resolve).await {
        Err(_) => return Err(ConnectError::Timeout),
        Ok(Err(e)) => {
            return Err(ConnectError::Resolve { host, source: e });
        }
        Ok(Ok(it)) => it.collect::<Vec<_>>(),
    };
    let plan = match dial_plan(&info.scheduler_url, info.tls, &addrs, config.ipv4_first) {
        Ok(plan) => plan,
        Err(DialPlanError::NoAddresses) => return Err(ConnectError::NoAddress { host }),
        Err(e @ DialPlanError::BadUrl { .. }) => return Err(ConnectError::DialPlan(e)),
    };
    let conn_opts = {
        let b = ConnectionOptions::new(plan.url.clone())
            .api_key(config.api_key.clone())
            .connect_timeout(deadline);
        if info.tls {
            // TlsOptions is non_exhaustive: default, then set the SNI
            // domain to the host part of the scheduler_url.
            let mut tls = TlsOptions::default();
            tls.domain = Some(plan.sni_host.clone());
            b.tls_options(tls).build()
        } else {
            b.build()
        }
    };
    let client_opts = ClientOptions::new(info.namespace.clone()).build();
    match tokio::time::timeout_at(deadline_at, Client::connect(conn_opts, client_opts)).await {
        Err(_) => Err(ConnectError::Timeout),
        Ok(Err(e)) => Err(ConnectError::Client(e)),
        Ok(Ok(client)) => Ok(client),
    }
}

/// Why the worker could not be started.
#[derive(Debug, thiserror::Error)]
pub enum StartError {
    /// The Tokio runtime for the worker thread could not be built.
    #[error("worker runtime: {0}")]
    Runtime(#[source] RuntimeError),
    /// The worker could not be created from the client and options.
    #[error("worker: {0}")]
    Worker(#[source] WorkerCreateError),
    /// The worker thread could not be spawned.
    #[error("spawn worker thread: {0}")]
    Spawn(#[source] std::io::Error),
}

/// A running worker on its own thread: its `JoinHandle` plus the shared
/// completion state. `shutdown` drops the handle and detaches the thread.
#[derive(Debug)]
pub struct WorkerHandle {
    ended: Arc<std::sync::atomic::AtomicBool>,
    error: Arc<Mutex<Option<String>>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl WorkerHandle {
    /// Whether the worker thread's run future has ended.
    #[must_use]
    pub fn is_alive(&self) -> bool {
        !self.ended.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// The worker run's error text, when it ended with one.
    #[must_use]
    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Wait until the worker has survived the startup window: sleep until
    /// `min(now + poll, deadline)`, then fail with the worker's error if it
    /// ended in the meantime.
    ///
    /// # Errors
    ///
    /// Returns the worker's error text when the worker ended before the poll
    /// point (or had already ended).
    pub async fn wait_started(
        &self,
        poll: Duration,
        deadline: tokio::time::Instant,
    ) -> Result<(), String> {
        tokio::time::sleep_until((tokio::time::Instant::now() + poll).min(deadline)).await;
        if let Some(err) = self.error_if_ended() {
            Err(err)
        } else {
            Ok(())
        }
    }

    /// Detach the worker thread: drop the `JoinHandle` without joining and
    /// send no signal (no join guarantee).
    pub fn shutdown(self) {
        drop(self.thread);
    }

    fn error_if_ended(&self) -> Option<String> {
        if self.ended.load(std::sync::atomic::Ordering::SeqCst) {
            Some(self.error().unwrap_or_else(|| "unknown error".to_owned()))
        } else {
            None
        }
    }
}

/// Start the worker on its own thread and return its handle.
///
/// Builds the current-thread Tokio runtime for the worker thread, creates the
/// worker from the caller-built `options` and spawns the thread running it
/// (the run future is not `Send`, so it needs its own thread with a
/// `LocalSet`). The caller prebuilds `WorkerOptions` because workflow
/// registration is private to the calling binary.
///
/// # Errors
///
/// [`StartError::Runtime`] when the runtime cannot be built, [`StartError::Worker`]
/// when `Worker::new` fails, [`StartError::Spawn`] when the thread cannot be
/// spawned.
pub fn start_worker(
    client: Client,
    options: WorkerOptions,
    thread_name: &str,
) -> Result<WorkerHandle, StartError> {
    let runtime = Runtime::from_current_tokio(temporalio_sdk::runtime::RuntimeOptions::default())
        .map_err(StartError::Runtime)?;
    let mut worker = Worker::new(&runtime, client, options).map_err(StartError::Worker)?;
    let ended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let error_slot = Arc::new(Mutex::new(None));
    // Worker::run's future is a LocalBoxFuture (not Send), so the worker
    // runs on its own thread with its own current-thread runtime and a
    // LocalSet; completion is reported through the shared atomics.
    let thread_ended = ended.clone();
    let thread_error = error_slot.clone();
    let name = thread_name.to_owned();
    let thread = std::thread::Builder::new()
        .name(name)
        .spawn(move || {
            let rt = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(e) => {
                    thread_ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    *thread_error
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner) =
                        Some(format!("worker runtime: {e}"));
                    return;
                }
            };
            rt.block_on(async move {
                let local = tokio::task::LocalSet::new();
                local
                    .run_until(async move {
                        let result = worker.run().await;
                        if let Err(e) = result {
                            *thread_error
                                .lock()
                                .unwrap_or_else(std::sync::PoisonError::into_inner) =
                                Some(e.to_string());
                        }
                        thread_ended.store(true, std::sync::atomic::Ordering::SeqCst);
                    })
                    .await;
            });
        })
        .map_err(StartError::Spawn)?;
    Ok(WorkerHandle {
        ended,
        error: error_slot,
        thread: Some(thread),
    })
}
