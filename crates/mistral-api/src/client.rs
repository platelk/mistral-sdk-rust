//! The client: configuration, URL construction, and the send/stream retry
//! loops.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, CONTENT_TYPE, HeaderValue, RETRY_AFTER, USER_AGENT};
use url::Url;

use crate::admission::Admission;
use crate::auth::{
    Auth, CachedToken, ClientSecret, OAuth2ClientCredentials, ServiceAccountAuth, TokenCache,
    bearer_header, read_token_file,
};
use crate::common::{
    ApiKey, BodyRead, Idempotency, RawBody, RawRequest, RawResponse, RequestOptions, RespChunks,
    RetryPolicy, StreamOptions, ValidationBody, gen_boundary, multipart_body, rate_limit_headers,
    read_capped, read_up_to, response_headers, validate_headers,
};
use crate::error::{Error, lossy_body};
#[cfg(feature = "otel")]
use crate::observability::otel::Tracing;
use crate::observability::redaction::{RedactionPolicy, default_redaction_policy};
use crate::retry::{self, RetryKind, Retryable};
use crate::stream::RawStream;
use crate::traceparent::{self, Traceparent, TraceparentMode};

/// The default API base URL.
pub(crate) const DEFAULT_BASE_URL: &str = "https://api.mistral.ai";
/// The default per-attempt timeout.
pub(crate) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);
/// The default 2xx body cap: 64 MiB.
pub(crate) const DEFAULT_MAX_BODY_BYTES: usize = 64 * 1024 * 1024;
/// The default bound on reaching a stream's status line.
pub(crate) const DEFAULT_CONNECT_TIMEOUT: Duration = Duration::from_secs(30);
/// The default bound on the gap between stream chunks.
pub(crate) const DEFAULT_IDLE_TIMEOUT: Duration = Duration::from_mins(1);
/// The retry-count limit, at build time and per call.
pub(crate) const MAX_RETRIES_LIMIT: u32 = 10;
/// Error bodies are read up to 64 KiB.
pub(crate) const ERROR_BODY_LIMIT: usize = 64 * 1024;
/// A 422 body is parsed when it is at most 64 KiB: the client reads at most
/// 65,537 bytes, and a 65,537th byte means "longer" (no parsing).
pub(crate) const VALIDATION_WINDOW: usize = ERROR_BODY_LIMIT + 1;

/// A configured client. Clones share the HTTP client, the configuration and
/// the [`Admission`] gate.
#[derive(Clone)]
pub struct Client(Arc<Inner>);

impl std::fmt::Debug for Client {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The API key is never part of the output.
        f.debug_struct("Client")
            .field("base_url", &self.0.base_url)
            .field("timeout", &self.0.timeout)
            .field("retry", &self.0.retry)
            .field("max_body_bytes", &self.0.max_body_bytes)
            .field("admission", &self.0.admission.is_some())
            .field("user_agent", &self.0.user_agent)
            .field("traceparent_mode", &self.0.traceparent_mode)
            .finish_non_exhaustive()
    }
}

struct Inner {
    http: reqwest::Client,
    auth: Auth,
    token_cache: TokenCache,
    base_url: String,
    base: Url,
    timeout: Duration,
    retry: RetryPolicy,
    admission: Option<Admission>,
    max_body_bytes: usize,
    user_agent: String,
    wall_clock: WallClock,
    traceparent_mode: TraceparentMode,
    redaction: Arc<dyn RedactionPolicy>,
    #[cfg(feature = "otel")]
    tracing: Option<Tracing>,
}

impl Inner {
    /// Resolves the `Authorization` header value for one request: the
    /// static API key, the service-account token file (re-read every
    /// request, so rotation is picked up), or a cached `OAuth2` access
    /// token, exchanged again when close to expiry.
    async fn resolve_authorization(&self) -> Result<String, Error> {
        match &self.auth {
            Auth::ApiKey(key) => Ok(format!("Bearer {}", key.expose())),
            Auth::ServiceAccount(ServiceAccountAuth::TokenFile { path }) => {
                Ok(bearer_header(&read_token_file(path)?))
            }
            Auth::ServiceAccount(ServiceAccountAuth::OAuth2ClientCredentials(cfg)) => {
                self.oauth2_authorization(cfg).await
            }
        }
    }

    /// The `OAuth2` `client_credentials` authorization: a cached token while
    /// it is fresh, otherwise a token-endpoint exchange.
    async fn oauth2_authorization(&self, cfg: &OAuth2ClientCredentials) -> Result<String, Error> {
        let now = (self.wall_clock)();
        {
            let cache = self.token_cache.lock().await;
            if let Some(cached) = cache.as_ref()
                && now.as_second() + i64::try_from(cfg.refresh_margin.as_secs()).unwrap_or(i64::MAX)
                    < cached.expires_at_unix
            {
                return Ok(bearer_header(cached.token.expose()));
            }
        }
        let form = url::form_urlencoded::Serializer::new(String::new())
            .append_pair("grant_type", "client_credentials")
            .append_pair("client_id", &cfg.client_id)
            .append_pair("client_secret", cfg.client_secret.expose())
            .finish();
        let response = self
            .http
            .post(&cfg.token_url)
            .header(CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(form)
            .timeout(self.timeout)
            .send()
            .await
            .map_err(|source| Error::Auth {
                message: format!("token endpoint request failed: {source}"),
            })?;
        let status = response.status().as_u16();
        let body = response.bytes().await.map_err(|source| Error::Auth {
            message: format!("token endpoint body read failed: {source}"),
        })?;
        if !(200..300).contains(&status) {
            return Err(Error::Auth {
                message: format!("token endpoint answered http {status}"),
            });
        }
        #[derive(serde::Deserialize)]
        struct TokenResponse {
            access_token: String,
            #[serde(default)]
            expires_in: Option<i64>,
        }
        let parsed: TokenResponse =
            serde_json::from_slice(&body).map_err(|source| Error::Auth {
                message: format!("token endpoint body is not a token response: {source}"),
            })?;
        if parsed.access_token.is_empty() {
            return Err(Error::Auth {
                message: "token endpoint returned an empty access_token".to_owned(),
            });
        }
        let expires_in = parsed.expires_in.unwrap_or(3600).max(0);
        let cached = CachedToken {
            token: ClientSecret::new(parsed.access_token.clone()),
            expires_at_unix: now.as_second() + expires_in,
        };
        let mut cache = self.token_cache.lock().await;
        *cache = Some(cached);
        Ok(bearer_header(&parsed.access_token))
    }
}

/// The wall clock the client reads to turn an HTTP-date `Retry-After` into a
/// wait (`date - now`). Defaults to [`jiff::Timestamp::now`]; tests inject a
/// fixed instant so the wait does not depend on real time.
pub type WallClock = fn() -> jiff::Timestamp;

impl Client {
    /// Starts building a client with the given API key.
    #[must_use]
    pub fn builder(api_key: ApiKey) -> ClientBuilder {
        ClientBuilder::new(Auth::ApiKey(api_key))
    }

    /// Starts building a client with the given authentication: a static
    /// [`ApiKey`] or service-account auth (token file / `OAuth2`
    /// `client_credentials`).
    #[must_use]
    pub fn builder_auth(auth: Auth) -> ClientBuilder {
        ClientBuilder::new(auth)
    }

    /// Builds a client from `MISTRAL_API_KEY` in the environment.
    ///
    /// # Errors
    ///
    /// [`Error::MissingApiKey`] when the variable is missing, empty,
    /// whitespace-only or not Unicode.
    pub fn from_env() -> Result<Self, Error> {
        Self::from_lookup(|name| std::env::var(name).ok())
    }

    /// Builds a client from a key lookup; only `MISTRAL_API_KEY` is read.
    ///
    /// # Errors
    ///
    /// [`Error::MissingApiKey`] when the lookup yields nothing for
    /// `MISTRAL_API_KEY`, or an empty or whitespace-only value.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, Error> {
        let key = lookup("MISTRAL_API_KEY")
            .filter(|key| !key.trim().is_empty())
            .ok_or(Error::MissingApiKey)?;
        Client::builder(ApiKey::new(key)).build()
    }

    /// The configured base URL.
    #[must_use]
    pub fn base_url(&self) -> &str {
        &self.0.base_url
    }

    /// Redacts a telemetry attribute map with the configured
    /// [`RedactionPolicy`](crate::observability::redaction::RedactionPolicy);
    /// the same policy is applied to OpenTelemetry span attributes when the
    /// `otel` feature tracing is enabled.
    #[must_use]
    pub fn redact_attributes(
        &self,
        attributes: &BTreeMap<String, String>,
    ) -> BTreeMap<String, String> {
        self.0.redaction.redact_attributes(attributes)
    }

    /// The validated base URL, for the realtime WebSocket clients.
    pub(crate) fn base(&self) -> &Url {
        &self.0.base
    }

    /// The `Authorization` header value for the WebSocket handshake,
    /// resolving service-account auth (token file / `OAuth2`) as needed.
    pub(crate) async fn authorization(&self) -> Result<String, Error> {
        self.0.resolve_authorization().await
    }

    /// The configured user agent, for the WebSocket handshake.
    pub(crate) fn user_agent(&self) -> &str {
        &self.0.user_agent
    }

    /// The configured per-call timeout, also bounding WebSocket reads.
    pub(crate) fn timeout(&self) -> Duration {
        self.0.timeout
    }

    /// Sends one request through the retry loop and reads the whole response
    /// body.
    ///
    /// # Errors
    ///
    /// Any [`Error`]: configuration and per-call option validation happen
    /// before any I/O, then the transport, retry and status rules apply.
    pub async fn send(&self, req: RawRequest, opts: &RequestOptions) -> Result<RawResponse, Error> {
        let timeout = match opts.timeout {
            Some(timeout) if timeout.is_zero() => {
                return Err(Error::InvalidConfig { field: "timeout" });
            }
            Some(timeout) => timeout,
            None => self.0.timeout,
        };
        let max_retries = self.max_retries(opts.max_retries)?;
        let authorization = self.authorization_header().await?;
        let prepared = self.prepare(&req, authorization)?;
        #[cfg(feature = "otel")]
        let mut span = self.0.tracing.as_ref().map(|tracing| {
            tracing.start_span_with(req.method.as_str(), &req.path, &self.0.redaction)
        });
        let mut attempts: u32 = 0;
        loop {
            attempts += 1;
            let permit = self.admit(opts.admit).await;
            let attempt = self.attempt_send(&prepared, timeout).await;
            // The permit is held until the body is read (inside the attempt)
            // and dropped before any backoff sleep.
            drop(permit);
            match attempt {
                Attempt::Responded(resp) => {
                    #[cfg(feature = "otel")]
                    if let Some(span) = span.as_mut() {
                        span.set_status_code(resp.status);
                    }
                    return Ok(resp);
                }
                Attempt::Final(err) | Attempt::Ambiguous(err) => {
                    #[cfg(feature = "otel")]
                    if let Some(span) = span.as_mut() {
                        span.record_error(&err.to_string());
                    }
                    return Err(err);
                }
                Attempt::Retry(retryable) => {
                    if let Some(err) = self.retry_or_sleep(retryable, attempts, max_retries).await {
                        #[cfg(feature = "otel")]
                        if let Some(span) = span.as_mut() {
                            span.record_error(&err.to_string());
                        }
                        return Err(err);
                    }
                }
            }
        }
    }

    /// Sends one request once and returns the response whatever its status,
    /// for callers that classify error responses themselves — the
    /// connectors-gateway helper reads `Proxy-Status` before mapping to
    /// [`Error::Api`]. Unlike [`Client::send`] there is no status-based
    /// retry and no error classification: any status (2xx included) comes
    /// back as a [`RawResponse`], and only transport, timeout and body-cap
    /// failures are [`Error`]s (classified by the request's idempotency
    /// class, but never retried — matching client-python's gateway
    /// transport, which sends through httpx without the SDK retry wrapper).
    ///
    /// # Errors
    ///
    /// Configuration and per-call option validation happen before any I/O;
    /// then transport, timeout and body-cap failures.
    pub async fn send_raw(
        &self,
        req: RawRequest,
        opts: &RequestOptions,
    ) -> Result<RawResponse, Error> {
        let timeout = match opts.timeout {
            Some(timeout) if timeout.is_zero() => {
                return Err(Error::InvalidConfig { field: "timeout" });
            }
            Some(timeout) => timeout,
            None => self.0.timeout,
        };
        let authorization = self.authorization_header().await?;
        let prepared = self.prepare(&req, authorization)?;
        #[cfg(feature = "otel")]
        let mut span = self.0.tracing.as_ref().map(|tracing| {
            tracing.start_span_with(req.method.as_str(), &req.path, &self.0.redaction)
        });
        let permit = self.admit(opts.admit).await;
        let result = self.attempt_send_raw(&prepared, timeout).await;
        // The permit is held until the body is read (inside the attempt).
        drop(permit);
        match result {
            Ok(resp) => {
                #[cfg(feature = "otel")]
                if let Some(span) = span.as_mut() {
                    span.set_status_code(resp.status);
                }
                Ok(resp)
            }
            Err(err) => {
                #[cfg(feature = "otel")]
                if let Some(span) = span.as_mut() {
                    span.record_error(&err.to_string());
                }
                Err(err)
            }
        }
    }

    /// Sends one request through the retry loop and returns the response as
    /// a stream. Retries stop at the first 2xx status line; after that the
    /// stream is never retried.
    ///
    /// # Errors
    ///
    /// Any [`Error`] before the status line arrives.
    pub async fn stream(&self, req: RawRequest, opts: &StreamOptions) -> Result<RawStream, Error> {
        let max_retries = self.max_retries(opts.max_retries)?;
        let connect_timeout = match opts.connect_timeout {
            Some(limit) if limit.is_zero() => None,
            Some(limit) => Some(limit),
            None => Some(DEFAULT_CONNECT_TIMEOUT),
        };
        let idle = match opts.idle_timeout {
            Some(limit) if limit.is_zero() => None,
            Some(limit) => Some(limit),
            None => Some(DEFAULT_IDLE_TIMEOUT),
        };
        let authorization = self.authorization_header().await?;
        let prepared = self.prepare(&req, authorization)?;
        #[cfg(feature = "otel")]
        let mut span = self.0.tracing.as_ref().map(|tracing| {
            tracing.start_span_with(req.method.as_str(), &req.path, &self.0.redaction)
        });
        let mut attempts: u32 = 0;
        loop {
            attempts += 1;
            let permit = self.admit(opts.admit).await;
            let classified = self.attempt_stream(&prepared, connect_timeout).await;
            match classified {
                // The permit is released when the status line arrives.
                Classified::Success(resp) => {
                    #[cfg(feature = "otel")]
                    if let Some(span) = span.as_mut() {
                        span.set_status_code(resp.status().as_u16());
                    }
                    drop(permit);
                    return Ok(RawStream::new(resp, idle));
                }
                Classified::Final(err) | Classified::Ambiguous(err) => {
                    #[cfg(feature = "otel")]
                    if let Some(span) = span.as_mut() {
                        span.record_error(&err.to_string());
                    }
                    drop(permit);
                    return Err(err);
                }
                Classified::Retry(retryable) => {
                    drop(permit);
                    if let Some(err) = self.retry_or_sleep(retryable, attempts, max_retries).await {
                        #[cfg(feature = "otel")]
                        if let Some(span) = span.as_mut() {
                            span.record_error(&err.to_string());
                        }
                        return Err(err);
                    }
                }
            }
        }
    }

    fn max_retries(&self, override_: Option<u32>) -> Result<u32, Error> {
        match override_ {
            Some(n) if n > MAX_RETRIES_LIMIT => Err(Error::InvalidConfig {
                field: "max_retries",
            }),
            Some(n) => Ok(n),
            None => Ok(self.0.retry.max_retries),
        }
    }

    async fn admit(&self, admit: bool) -> Option<tokio::sync::OwnedSemaphorePermit> {
        match (admit, &self.0.admission) {
            (true, Some(admission)) => admission.admit().await,
            _ => None,
        }
    }

    /// Validates the request and builds the URL and headers, before any I/O.
    /// Resolves the `Authorization` header value and validates it as header
    /// bytes.
    async fn authorization_header(&self) -> Result<HeaderValue, Error> {
        let value = self.0.resolve_authorization().await?;
        HeaderValue::from_str(&value).map_err(|_| Error::InvalidConfig { field: "auth" })
    }

    fn prepare(&self, req: &RawRequest, authorization: HeaderValue) -> Result<Prepared, Error> {
        let path = req.path.as_str();
        if !path.starts_with('/') || path.starts_with("//") || path.contains("://") {
            return Err(Error::InvalidConfig { field: "path" });
        }
        let mut url = self
            .0
            .base
            .join(path)
            .map_err(|_| Error::InvalidConfig { field: "path" })?;
        // The joined URL must stay on the configured origin.
        if url.scheme() != self.0.base.scheme()
            || url.host_str() != self.0.base.host_str()
            || url.port_or_known_default() != self.0.base.port_or_known_default()
        {
            return Err(Error::InvalidConfig { field: "path" });
        }
        if !req.query.is_empty() {
            let mut pairs = url.query_pairs_mut();
            for (key, value) in &req.query {
                pairs.append_pair(key, value);
            }
        }
        let mut headers = validate_headers(&req.headers)?;
        // W3C traceparent injection (W2-5, matching client-python's
        // TraceparentInjectionHook): a caller-set `traceparent` header
        // always wins; otherwise a sampled one is injected per the mode,
        // on execute paths also into the JSON body field.
        let execute = traceparent::is_execute_path(path);
        let applies = match self.0.traceparent_mode {
            TraceparentMode::Off => false,
            TraceparentMode::ExecuteOnly => execute,
            TraceparentMode::All => true,
        };
        let header_traceparent = req
            .headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("traceparent"))
            .map(|(_, value)| value.clone());
        let body_traceparent = match &req.body {
            RawBody::Json(value) => value
                .get("traceparent")
                .and_then(|value| value.as_str())
                .map(str::to_owned),
            _ => None,
        };
        // The body param is authoritative, then the header (client-python).
        let caller_traceparent = body_traceparent.or_else(|| header_traceparent.clone());
        let injected = applies.then(|| {
            caller_traceparent
                .clone()
                .unwrap_or_else(|| Traceparent::new_sampled().to_string())
        });
        if let (Some(traceparent), None) = (&injected, &header_traceparent) {
            headers.push((
                reqwest::header::HeaderName::from_static("traceparent"),
                HeaderValue::from_str(traceparent).map_err(|_| Error::InvalidConfig {
                    field: "traceparent",
                })?,
            ));
        }
        let body = match (&req.body, injected.as_deref(), execute) {
            (RawBody::Json(value), Some(traceparent), true) => {
                let mut value = value.clone();
                if let Some(obj) = value.as_object_mut()
                    && !obj.contains_key("traceparent")
                {
                    obj.insert("traceparent".to_owned(), traceparent.into());
                }
                RawBody::Json(value)
            }
            _ => req.body.clone(),
        };
        // A multipart body is encoded once per call (stable boundary), so a
        // retried attempt resends identical bytes.
        let multipart = match &body {
            RawBody::Multipart(spec) => {
                let (bytes, content_type) = multipart_body(spec, &gen_boundary())?;
                Some((bytes, content_type))
            }
            _ => None,
        };
        Ok(Prepared {
            url,
            headers,
            authorization,
            method: req.method.clone(),
            body,
            multipart,
            idempotency: req.idempotency,
        })
    }

    async fn attempt_send(&self, prepared: &Prepared, timeout: Duration) -> Attempt {
        let builder = match prepared.builder(&self.0, Some(timeout)) {
            Ok(builder) => builder,
            Err(err) => return Attempt::Final(err),
        };
        let resp = match builder.send().await {
            Err(err) => return classify_error(err, prepared.idempotency).into_attempt(),
            Ok(resp) => resp,
        };
        if (200..300).contains(&resp.status().as_u16()) {
            let mut resp = resp;
            let read = {
                let mut source = RespChunks(&mut resp);
                read_capped(self.0.max_body_bytes, &mut source).await
            };
            return match read {
                Ok(BodyRead::Body(body)) => Attempt::Responded(RawResponse {
                    status: resp.status().as_u16(),
                    headers: response_headers(&resp),
                    body,
                }),
                Ok(BodyRead::TooLarge) => Attempt::Final(Error::BodyTooLarge {
                    limit: self.0.max_body_bytes,
                }),
                // A body read failure after a 2xx is a transport failure:
                // safe requests retry it, unsafe ones are ambiguous.
                Err(err) => classify_error(err, prepared.idempotency).into_attempt(),
            };
        }
        classify_non2xx(resp, prepared.idempotency)
            .await
            .into_attempt()
    }

    /// One `send_raw` attempt: the response is returned whatever its
    /// status, with the body read under the client's cap.
    async fn attempt_send_raw(
        &self,
        prepared: &Prepared,
        timeout: Duration,
    ) -> Result<RawResponse, Error> {
        let builder = prepared.builder(&self.0, Some(timeout))?;
        let mut resp = match builder.send().await {
            Err(err) => {
                return Err(final_error(
                    classify_error(err, prepared.idempotency),
                    (self.0.wall_clock)(),
                ));
            }
            Ok(resp) => resp,
        };
        let status = resp.status().as_u16();
        let headers = response_headers(&resp);
        let read = {
            let mut source = RespChunks(&mut resp);
            read_capped(self.0.max_body_bytes, &mut source).await
        };
        match read {
            Ok(BodyRead::Body(body)) => Ok(RawResponse {
                status,
                headers,
                body,
            }),
            Ok(BodyRead::TooLarge) => Err(Error::BodyTooLarge {
                limit: self.0.max_body_bytes,
            }),
            // A body read failure is a transport failure.
            Err(err) => Err(final_error(
                classify_error(err, prepared.idempotency),
                (self.0.wall_clock)(),
            )),
        }
    }

    async fn attempt_stream(
        &self,
        prepared: &Prepared,
        connect_timeout: Option<Duration>,
    ) -> Classified {
        let builder = match prepared.builder(&self.0, None) {
            Ok(builder) => builder,
            Err(err) => return Classified::Final(err),
        };
        let send = builder.send();
        let result = match connect_timeout {
            Some(limit) => match tokio::time::timeout(limit, send).await {
                Ok(result) => result,
                Err(_elapsed) => {
                    return match prepared.idempotency {
                        Idempotency::Safe => Classified::Retry(Retryable {
                            kind: RetryKind::Timeout,
                            retry_after: None,
                            rate_limit_headers: Vec::new(),
                        }),
                        Idempotency::Unsafe => Classified::Ambiguous(Error::Ambiguous {
                            source: Box::new(Error::Timeout),
                        }),
                    };
                }
            },
            None => send.await,
        };
        match result {
            Err(err) => classify_error(err, prepared.idempotency),
            Ok(resp) => {
                if (200..300).contains(&resp.status().as_u16()) {
                    Classified::Success(resp)
                } else {
                    classify_non2xx(resp, prepared.idempotency).await
                }
            }
        }
    }

    /// When the retries are exhausted, the error; otherwise `None` after
    /// sleeping the computed delay (the caller holds no permit then).
    async fn retry_or_sleep(
        &self,
        retryable: Retryable,
        attempts: u32,
        max_retries: u32,
    ) -> Option<Error> {
        let now = (self.0.wall_clock)();
        let parsed = retryable
            .retry_after
            .as_deref()
            .and_then(retry::parse_retry_after);
        if attempts > max_retries {
            // The final attempt is the last one, so for a 429 its own
            // `Retry-After` is the last one seen: the error carries it,
            // uncapped.
            return Some(retryable.into_error(attempts, parsed, now));
        }
        if matches!(retryable.kind, RetryKind::RateLimited) {
            retry::log_rate_limited(&retryable);
        }
        let wait = retry::delay(
            attempts,
            parsed,
            now,
            self.0.retry.backoff_base,
            fastrand::f64(),
        );
        tokio::time::sleep(wait).await;
        None
    }
}

/// What one finished send attempt came back as.
enum Attempt {
    /// A 2xx whose body was read.
    Responded(RawResponse),
    /// A non-retryable outcome: final immediately.
    Final(Error),
    /// A retryable outcome (429, 5xx on safe requests, timeout, connect
    /// error).
    Retry(Retryable),
    /// An unsafe request whose outcome is unknown.
    Ambiguous(Error),
}

/// What one finished stream attempt came back as.
enum Classified {
    /// A 2xx status line arrived.
    Success(reqwest::Response),
    /// A non-retryable outcome: final immediately.
    Final(Error),
    /// A retryable outcome (429, 5xx on safe requests, timeout, connect
    /// error).
    Retry(Retryable),
    /// An unsafe request whose outcome is unknown.
    Ambiguous(Error),
}

impl Classified {
    fn into_attempt(self) -> Attempt {
        match self {
            Self::Success(_) => Attempt::Final(Error::Stream {
                reason: "2xx status without a body read".to_owned(),
            }),
            Self::Final(err) => Attempt::Final(err),
            Self::Retry(retryable) => Attempt::Retry(retryable),
            Self::Ambiguous(err) => Attempt::Ambiguous(err),
        }
    }
}

/// Collapses a classified transport failure into its final [`Error`]: a
/// retryable outcome becomes its error at attempt 1, because `send_raw`
/// never retries.
fn final_error(classified: Classified, now: jiff::Timestamp) -> Error {
    match classified {
        Classified::Retry(retryable) => retryable.into_error(1, None, now),
        Classified::Final(err) | Classified::Ambiguous(err) => err,
        Classified::Success(_) => Error::Stream {
            reason: "2xx status without a body read".to_owned(),
        },
    }
}

/// Classifies one finished attempt's transport error. `is_timeout()` is
/// consulted before `is_connect()`: a timed-out request can surface through
/// either path.
fn classify_error(err: reqwest::Error, idempotency: Idempotency) -> Classified {
    let retryable = |kind| {
        Classified::Retry(Retryable {
            kind,
            retry_after: None,
            rate_limit_headers: Vec::new(),
        })
    };
    if err.is_timeout() {
        return match idempotency {
            Idempotency::Safe => retryable(RetryKind::Timeout),
            Idempotency::Unsafe => Classified::Ambiguous(Error::Ambiguous {
                source: Box::new(Error::Timeout),
            }),
        };
    }
    if err.is_connect() || idempotency == Idempotency::Safe {
        // Connect errors (the request was never sent) retry for both
        // classes; any other transport failure retries only safe requests.
        retryable(RetryKind::Connect(err))
    } else {
        Classified::Ambiguous(Error::Ambiguous {
            source: Box::new(Error::Transport { source: err }),
        })
    }
}

/// Classifies one non-2xx response by status, reading the error body (up to
/// 64 KiB; a 422 is read up to the 65,537-byte parse window).
async fn classify_non2xx(mut resp: reqwest::Response, idempotency: Idempotency) -> Classified {
    let status = resp.status().as_u16();
    let retry_after = resp
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let rate_limit_headers = rate_limit_headers(resp.headers());
    let retryable = |kind| {
        Classified::Retry(Retryable {
            kind,
            retry_after,
            rate_limit_headers,
        })
    };
    if status == 429 {
        // Drain the error body (the permit is held until it is read).
        let _ = {
            let mut source = RespChunks(&mut resp);
            read_up_to(ERROR_BODY_LIMIT, &mut source).await
        };
        return retryable(RetryKind::RateLimited);
    }
    if (500..600).contains(&status) {
        let body = {
            let mut source = RespChunks(&mut resp);
            read_up_to(ERROR_BODY_LIMIT, &mut source)
                .await
                .unwrap_or_default()
        };
        let body = lossy_body(&body);
        return match idempotency {
            Idempotency::Safe => retryable(RetryKind::Status { code: status, body }),
            // The mutation may have committed: ambiguous, never retried.
            Idempotency::Unsafe => Classified::Ambiguous(Error::Ambiguous {
                source: Box::new(Error::Api { status, body }),
            }),
        };
    }
    // Any other non-2xx status (3xx included; redirects are not followed) is
    // final immediately.
    let (bytes, longer) = if status == 422 {
        let bytes = {
            let mut source = RespChunks(&mut resp);
            read_up_to(VALIDATION_WINDOW, &mut source)
                .await
                .unwrap_or_default()
        };
        let longer = bytes.len() > ERROR_BODY_LIMIT;
        (bytes, longer)
    } else {
        let bytes = {
            let mut source = RespChunks(&mut resp);
            read_up_to(ERROR_BODY_LIMIT, &mut source)
                .await
                .unwrap_or_default()
        };
        (bytes, false)
    };
    let body = lossy_body(&bytes);
    if status == 422
        && !longer
        && let Ok(parsed) = serde_json::from_slice::<ValidationBody>(&bytes)
    {
        return Classified::Final(Error::Validation {
            detail: parsed.detail,
            body,
        });
    }
    Classified::Final(Error::Api { status, body })
}

/// A validated request ready for its attempts.
struct Prepared {
    url: Url,
    headers: Vec<(reqwest::header::HeaderName, reqwest::header::HeaderValue)>,
    authorization: HeaderValue,
    method: reqwest::Method,
    body: RawBody,
    /// The pre-encoded multipart body and its content-type, when the body is
    /// a multipart upload.
    multipart: Option<(bytes::Bytes, String)>,
    idempotency: Idempotency,
}

impl Prepared {
    /// Builds the reqwest request builder for one attempt; a multipart body
    /// is rebuilt from its spec here, so every attempt resends it.
    fn builder(
        &self,
        inner: &Inner,
        timeout: Option<Duration>,
    ) -> Result<reqwest::RequestBuilder, Error> {
        let mut builder = inner
            .http
            .request(self.method.clone(), self.url.clone())
            .header(AUTHORIZATION, self.authorization.clone())
            .header(USER_AGENT, inner.user_agent.clone());
        if let Some(timeout) = timeout {
            builder = builder.timeout(timeout);
        }
        for (name, value) in &self.headers {
            builder = builder.header(name, value);
        }
        builder = match &self.body {
            RawBody::Empty => builder,
            RawBody::Json(value) => builder.json(value),
            RawBody::Multipart(_) => {
                let (bytes, content_type) = self
                    .multipart
                    .as_ref()
                    .ok_or_else(|| Error::InvalidConfig { field: "mime" })?;
                builder
                    .header(CONTENT_TYPE, content_type.clone())
                    .body(bytes.clone())
            }
            RawBody::Bytes {
                bytes,
                content_type,
            } => builder
                .header(CONTENT_TYPE, content_type.clone())
                .body(bytes.clone()),
        };
        Ok(builder)
    }
}

/// The builder of a [`Client`].
pub struct ClientBuilder {
    auth: Auth,
    base_url: String,
    timeout: Duration,
    retry: RetryPolicy,
    admission: Option<Admission>,
    max_body_bytes: usize,
    allow_insecure_http: bool,
    user_agent: String,
    wall_clock: WallClock,
    traceparent_mode: TraceparentMode,
    redaction: Arc<dyn RedactionPolicy>,
    #[cfg(feature = "otel")]
    tracing: Option<Tracing>,
}

impl std::fmt::Debug for ClientBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The API key is never part of the output.
        f.debug_struct("ClientBuilder")
            .field("base_url", &self.base_url)
            .field("timeout", &self.timeout)
            .field("retry", &self.retry)
            .field("max_body_bytes", &self.max_body_bytes)
            .field("allow_insecure_http", &self.allow_insecure_http)
            .field("user_agent", &self.user_agent)
            .field("traceparent_mode", &self.traceparent_mode)
            .finish_non_exhaustive()
    }
}

impl ClientBuilder {
    fn new(auth: Auth) -> Self {
        Self {
            auth,
            base_url: DEFAULT_BASE_URL.to_owned(),
            timeout: DEFAULT_TIMEOUT,
            retry: RetryPolicy::default(),
            admission: None,
            max_body_bytes: DEFAULT_MAX_BODY_BYTES,
            allow_insecure_http: false,
            user_agent: format!("mistral-sdk-rust/{}", env!("CARGO_PKG_VERSION")),
            wall_clock: jiff::Timestamp::now,
            traceparent_mode: TraceparentMode::default(),
            redaction: default_redaction_policy(),
            #[cfg(feature = "otel")]
            tracing: None,
        }
    }

    /// Sets the wall clock used to resolve an HTTP-date `Retry-After`
    /// (default [`jiff::Timestamp::now`]). Meant for deterministic tests.
    #[must_use]
    pub fn wall_clock(mut self, wall_clock: WallClock) -> Self {
        self.wall_clock = wall_clock;
        self
    }

    /// Sets the base URL; one trailing `/` is trimmed. `http://` is accepted
    /// only for loopback hosts unless [`ClientBuilder::allow_insecure_http`]
    /// is set.
    #[must_use]
    pub fn base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    /// Sets the per-attempt timeout (default 30 s); zero is rejected at
    /// `build`.
    #[must_use]
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Sets the retry policy (default: 3 retries, 500 ms backoff base).
    #[must_use]
    pub fn retry(mut self, retry: RetryPolicy) -> Self {
        self.retry = retry;
        self
    }

    /// Sets the admission gate shared by all clones of the built client.
    #[must_use]
    pub fn admission(mut self, admission: Admission) -> Self {
        self.admission = Some(admission);
        self
    }

    /// Sets the 2xx body cap (default 64 MiB), enforced while reading.
    #[must_use]
    pub fn max_body_bytes(mut self, max_body_bytes: usize) -> Self {
        self.max_body_bytes = max_body_bytes;
        self
    }

    /// Allows `http://` base URLs to non-loopback hosts (default false).
    #[must_use]
    pub fn allow_insecure_http(mut self, allow: bool) -> Self {
        self.allow_insecure_http = allow;
        self
    }

    /// Sets the `user-agent` header (default `mistral-sdk-rust/<version>`).
    #[must_use]
    pub fn user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    /// Sets the W3C `traceparent` injection mode (default
    /// [`TraceparentMode::ExecuteOnly`], matching `client-python`: a sampled
    /// `traceparent` header — and JSON body field on workflow execute
    /// requests — is sent so worker traces are recorded; a caller-set
    /// `traceparent` header on the request always wins).
    #[must_use]
    pub fn traceparent_mode(mut self, mode: TraceparentMode) -> Self {
        self.traceparent_mode = mode;
        self
    }

    /// Sets the redaction policy applied to telemetry attributes (default:
    /// [`default_redaction_policy`]). Only attributes that survive the
    /// policy are set on OpenTelemetry spans (feature `otel`).
    #[must_use]
    pub fn redaction(mut self, policy: Arc<dyn RedactionPolicy>) -> Self {
        self.redaction = policy;
        self
    }

    /// Enables OpenTelemetry tracing: one span per request, named
    /// `"{METHOD} {path}"`, with attributes passed through the redaction
    /// policy. Requires the `otel` feature.
    #[cfg(feature = "otel")]
    #[must_use]
    pub fn tracing(mut self, tracing: Tracing) -> Self {
        self.tracing = Some(tracing);
        self
    }

    /// Validates the configuration and builds the client.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidConfig`] naming the first bad field: `base_url`
    /// (scheme, or plaintext HTTP to a non-loopback host without opt-in),
    /// `timeout` (zero), `max_retries` (above 10), the auth fields (`api_key`,
    /// `client_id`, `client_secret`, `token_url`, `auth`) or `user_agent`
    /// (not valid header bytes / URL).
    pub fn build(self) -> Result<Client, Error> {
        let mut base_url = self.base_url;
        if base_url.ends_with('/') {
            base_url.pop();
        }
        let base = Url::parse(&base_url).map_err(|_| Error::InvalidConfig { field: "base_url" })?;
        if !matches!(base.scheme(), "http" | "https") {
            return Err(Error::InvalidConfig { field: "base_url" });
        }
        if base.scheme() == "http"
            && !self.allow_insecure_http
            && !is_loopback_host(base.host_str())
        {
            return Err(Error::InvalidConfig { field: "base_url" });
        }
        if self.timeout.is_zero() {
            return Err(Error::InvalidConfig { field: "timeout" });
        }
        if self.retry.max_retries > MAX_RETRIES_LIMIT {
            return Err(Error::InvalidConfig {
                field: "max_retries",
            });
        }
        match &self.auth {
            Auth::ApiKey(key) => {
                if HeaderValue::from_str(&format!("Bearer {}", key.expose())).is_err() {
                    return Err(Error::InvalidConfig { field: "api_key" });
                }
            }
            Auth::ServiceAccount(ServiceAccountAuth::TokenFile { path }) => {
                if path.as_os_str().is_empty() {
                    return Err(Error::InvalidConfig { field: "auth" });
                }
            }
            Auth::ServiceAccount(ServiceAccountAuth::OAuth2ClientCredentials(cfg)) => {
                if cfg.client_id.trim().is_empty() {
                    return Err(Error::InvalidConfig { field: "client_id" });
                }
                if HeaderValue::from_str(cfg.client_secret.expose()).is_err() {
                    return Err(Error::InvalidConfig {
                        field: "client_secret",
                    });
                }
                let token_url = Url::parse(&cfg.token_url)
                    .map_err(|_| Error::InvalidConfig { field: "token_url" })?;
                if !matches!(token_url.scheme(), "http" | "https") {
                    return Err(Error::InvalidConfig { field: "token_url" });
                }
                if token_url.scheme() == "http"
                    && !self.allow_insecure_http
                    && !is_loopback_host(token_url.host_str())
                {
                    return Err(Error::InvalidConfig { field: "token_url" });
                }
            }
        }
        if HeaderValue::from_str(&self.user_agent).is_err() {
            return Err(Error::InvalidConfig {
                field: "user_agent",
            });
        }
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .pool_idle_timeout(None)
            .build()
            .map_err(|source| Error::Transport { source })?;
        Ok(Client(Arc::new(Inner {
            http,
            auth: self.auth,
            token_cache: Arc::new(tokio::sync::Mutex::new(None)),
            base_url,
            base,
            timeout: self.timeout,
            retry: self.retry,
            admission: self.admission,
            max_body_bytes: self.max_body_bytes,
            user_agent: self.user_agent,
            wall_clock: self.wall_clock,
            traceparent_mode: self.traceparent_mode,
            redaction: self.redaction,
            #[cfg(feature = "otel")]
            tracing: self.tracing,
        })))
    }
}

/// Whether `host` is a loopback host (`localhost`, 127.0.0.0/8, `::1`).
fn is_loopback_host(host: Option<&str>) -> bool {
    let Some(host) = host else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
}
