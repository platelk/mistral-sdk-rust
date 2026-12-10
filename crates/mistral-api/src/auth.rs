//! Authentication for [`Client`](crate::Client): the static [`ApiKey`]
//! plus service-account auth matching `client-python`
//! `_hooks/service_account_auth.py` and the `OAuth2` `client_credentials`
//! security scheme — a token file re-read on every request (kubelet
//! rotation) or a token endpoint exchange with automatic refresh before
//! expiry. Additive: `Client::builder(ApiKey)` is unchanged.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::{ApiKey, Error};

/// The default refresh margin of an `OAuth2` token: the cached token is
/// exchanged again when less than this remains of its lifetime.
pub const DEFAULT_REFRESH_MARGIN: Duration = Duration::from_secs(30);

/// The client secret of an `OAuth2` `client_credentials` exchange. `Debug`
/// is redacted; there is no `Display`, so the secret cannot leak through
/// formatting.
#[derive(Clone)]
pub struct ClientSecret(String);

impl ClientSecret {
    /// Wraps a secret read from a secret store.
    #[must_use]
    pub fn new(secret: String) -> Self {
        Self(secret)
    }

    /// The secret itself, for the token request.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for ClientSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ClientSecret(***)")
    }
}

/// The `OAuth2` `client_credentials` exchange of a service account
/// (`OAuth2ClientCredentialsInput` in client-python): the token endpoint
/// is posted `grant_type=client_credentials` with the client id and
/// secret, and the returned access token is cached until shortly before
/// it expires.
#[derive(Clone, Debug)]
pub struct OAuth2ClientCredentials {
    /// The `OAuth2` client id.
    pub client_id: String,
    /// The `OAuth2` client secret (redacted in `Debug`).
    pub client_secret: ClientSecret,
    /// The token endpoint URL (`https`, or plaintext HTTP to a loopback
    /// host unless the client allows insecure HTTP).
    pub token_url: String,
    /// How long before expiry the cached token is exchanged again
    /// (default [`DEFAULT_REFRESH_MARGIN`]).
    pub refresh_margin: Duration,
}

/// Service-account authentication, matching
/// `client-python` `_hooks/service_account_auth.py`.
#[derive(Clone, Debug)]
pub enum ServiceAccountAuth {
    /// A token file re-read on every request, so rotation (kubelet) is
    /// picked up without a restart — `MISTRAL_SA_TOKEN_PATH` in
    /// client-python.
    TokenFile {
        /// The path of the token file.
        path: PathBuf,
    },
    /// An `OAuth2` `client_credentials` token exchange with a cached token
    /// refreshed before expiry.
    OAuth2ClientCredentials(Box<OAuth2ClientCredentials>),
}

/// The authentication of a [`Client`](crate::Client).
#[derive(Clone, Debug)]
pub enum Auth {
    /// A static API key sent as `Authorization: Bearer <key>`.
    ApiKey(ApiKey),
    /// Service-account auth (token file or `OAuth2` `client_credentials`).
    ServiceAccount(ServiceAccountAuth),
}

/// A cached `OAuth2` access token with its expiry (unix seconds).
#[derive(Clone)]
pub(crate) struct CachedToken {
    /// The access token (redacted in `Debug`).
    pub(crate) token: ClientSecret,
    /// The unix-second timestamp at which the token expires.
    pub(crate) expires_at_unix: i64,
}

impl std::fmt::Debug for CachedToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CachedToken")
            .field("token", &"***")
            .field("expires_at_unix", &self.expires_at_unix)
            .finish()
    }
}

/// The shared token cache of one client.
pub(crate) type TokenCache = Arc<tokio::sync::Mutex<Option<CachedToken>>>;

/// `Bearer <token>`, unless the token already carries the scheme (as in
/// client-python `bearer_header`).
pub(crate) fn bearer_header(token: &str) -> String {
    if token.len() >= 7 && token[..7].eq_ignore_ascii_case("bearer ") {
        token.to_owned()
    } else {
        format!("Bearer {token}")
    }
}

/// Reads the service-account token file, uncached so rotation is picked
/// up; an unreadable or empty file is [`Error::Auth`].
pub(crate) fn read_token_file(path: &std::path::Path) -> Result<String, Error> {
    let raw = std::fs::read_to_string(path).map_err(|source| Error::Auth {
        message: format!(
            "cannot read service-account token file {}: {source}",
            path.display()
        ),
    })?;
    let token = raw.trim();
    if token.is_empty() {
        return Err(Error::Auth {
            message: format!("service-account token file is empty: {}", path.display()),
        });
    }
    Ok(token.to_owned())
}
