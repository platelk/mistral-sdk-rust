//! `Proxy-Status` (RFC 9209) parsing and the typed connectors-gateway
//! error — the port of client-python `extra/connectors_gateway_errors.py`.
//!
//! On an error response the connectors gateway reports its own failures
//! (not the upstream connector's) in a `Proxy-Status` header member named
//! `connectors-gateway` with an `error` parameter, e.g.
//! `connectors-gateway; error=http_request_error; status-code=400; details="connector_protocol_mismatch"`.
//! [`connectors_gateway_error`] finds that member and builds a
//! [`ConnectorsGatewayError`]; every other error response maps to
//! [`Error::Api`] like any other API call.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::LazyLock;

use regex::Regex;

use crate::error::lossy_body;
use crate::{Error, RawResponse};

/// The `Proxy-Status` member name the connectors gateway uses.
pub const GATEWAY_MEMBER: &str = "connectors-gateway";

/// An RFC 8941 token (a member name that is not a string).
const TOKEN: &str = r"[A-Za-z*][!#$%&'*+\-.^_`|~0-9A-Za-z:/]*";
/// An RFC 8941 string, capture group 1 being the unescaped content.
const STRING: &str = r#""((?:[\x20\x21\x23-\x5b\x5d-\x7e]|\\["\\])*)""#;

/// Matches one member (token or string) at the cursor.
static MEMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r"\s*({TOKEN}|{STRING})"))
        .unwrap_or_else(|err| panic!("invalid proxy-status member pattern: {err}"))
});
/// Matches one `; key=value` parameter at the cursor; group 2 is a string
/// value's content, group 3 a bare item.
static PARAMETER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"\s*;\s*([a-z*][a-z0-9_\-.*]*)(?:=(?:{STRING}|([^\s;,"]+)))?"#
    ))
    .unwrap_or_else(|err| panic!("invalid proxy-status parameter pattern: {err}"))
});
/// Matches the `,` between two members.
static SEPARATOR: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*,")
        .unwrap_or_else(|err| panic!("invalid proxy-status separator pattern: {err}"))
});
/// Matches a `\"` or `\\` escape inside a string; group 1 is the escaped
/// character.
static STRING_ESCAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"\\(["\\])"#)
        .unwrap_or_else(|err| panic!("invalid proxy-status escape pattern: {err}"))
});

/// The capture group `n` of `caps`, or `""` when absent.
fn group<'a>(caps: &'a regex::Captures<'_>, n: usize) -> &'a str {
    caps.get(n).map_or("", |m| m.as_str())
}

/// Python's `pattern.match(value, position)`: an anchored match at the
/// cursor. `Regex::captures_at` alone searches forward from the offset, so
/// the match must be required to start exactly at `position`.
fn anchored_at<'a>(re: &Regex, value: &'a str, position: usize) -> Option<regex::Captures<'a>> {
    let caps = re.captures_at(value, position)?;
    match caps.get(0) {
        Some(m) if m.start() == position => Some(caps),
        _ => None,
    }
}

/// One parsed `Proxy-Status` member.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProxyStatusMember {
    /// The member name: the token text, or the quoted string including its
    /// quotes (client-python keeps the quotes on string members).
    pub name: String,
    /// The raw member text from the name's start through its last
    /// parameter, leading whitespace excluded.
    pub raw: String,
    /// The parameters in order; a later duplicate key overwrites an earlier
    /// one. A valueless parameter is `"?1"` (RFC 8941), string values are
    /// unescaped.
    pub parameters: BTreeMap<String, String>,
}

/// Parses the members of one `Proxy-Status` header value up to the first
/// malformed member; later members are dropped (client-python
/// `_parse_proxy_status`).
#[must_use]
pub fn parse_proxy_status(value: &str) -> Vec<ProxyStatusMember> {
    let mut members = Vec::new();
    let mut position = 0;
    while let Some(caps) = anchored_at(&MEMBER, value, position) {
        let start = caps.get(1).map_or(position, |m| m.start());
        position = caps.get(0).map_or(position, |m| m.end());
        let mut parameters = BTreeMap::new();
        while let Some(param) = anchored_at(&PARAMETER, value, position) {
            let key = group(&param, 1);
            let value = match param.get(2) {
                Some(string_item) => STRING_ESCAPE
                    .replace_all(string_item.as_str(), "$1")
                    .into_owned(),
                None => match param.get(3) {
                    Some(bare_item) => bare_item.as_str().to_owned(),
                    None => "?1".to_owned(),
                },
            };
            parameters.insert(key.to_owned(), value);
            position = param.get(0).map_or(position, |m| m.end());
        }
        members.push(ProxyStatusMember {
            name: group(&caps, 1).to_owned(),
            raw: value[start..position].to_owned(),
            parameters,
        });
        match anchored_at(&SEPARATOR, value, position) {
            Some(sep) => position = sep.get(0).map_or(position, |m| m.end()),
            None => break,
        }
    }
    members
}

/// Parses a `status-code` parameter: decimal digits only, fitting a `u16`.
fn parse_status_code(raw: Option<&str>) -> Option<u16> {
    let raw = raw?;
    if raw.is_empty() || !raw.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    raw.parse::<u16>().ok()
}

/// An HTTP error generated by the connectors gateway itself rather than the
/// upstream connector: an error response carrying a `Proxy-Status` member
/// named `connectors-gateway` with an `error` parameter.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectorsGatewayError {
    /// The HTTP status of the response.
    pub status: u16,
    /// The raw `Proxy-Status` member text, parameters included.
    pub proxy_status: String,
    /// The member's `error` parameter.
    pub proxy_error: String,
    /// The member's `status-code` parameter, when it is all decimal digits.
    pub proxy_status_code: Option<u16>,
    /// The member's `details` parameter, when present.
    pub details: Option<String>,
}

impl fmt::Display for ConnectorsGatewayError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = self.details.as_deref().unwrap_or(&self.proxy_error);
        write!(
            f,
            "connectors gateway request failed with status {}: {message}",
            self.status
        )
    }
}

impl std::error::Error for ConnectorsGatewayError {}

/// Whether `status` is an HTTP error status (4xx or 5xx), like httpx's
/// `response.is_error`.
fn is_error_status(status: u16) -> bool {
    (400..600).contains(&status)
}

/// Inspects a response's `Proxy-Status` headers for a connectors-gateway
/// member with an `error` parameter — the port of client-python
/// `raise_connectors_gateway_error`. Returns the typed error when the
/// gateway authored the failure; `None` on success responses and on error
/// responses without such a member (upstream errors stay unchanged).
#[must_use]
pub fn connectors_gateway_error(resp: &RawResponse) -> Option<ConnectorsGatewayError> {
    if !is_error_status(resp.status) {
        return None;
    }
    for (name, value) in &resp.headers {
        if !name.eq_ignore_ascii_case("proxy-status") {
            continue;
        }
        for member in parse_proxy_status(value) {
            let Some(proxy_error) = member.parameters.get("error") else {
                continue;
            };
            if member.name != GATEWAY_MEMBER {
                continue;
            }
            return Some(ConnectorsGatewayError {
                status: resp.status,
                proxy_status: member.raw,
                proxy_error: proxy_error.clone(),
                proxy_status_code: parse_status_code(
                    member.parameters.get("status-code").map(String::as_str),
                ),
                details: member.parameters.get("details").cloned(),
            });
        }
    }
    None
}

/// The error of a connectors-gateway request
/// ([`ConnectorsGateway::send`](crate::connectors_gateway::ConnectorsGateway::send)
/// and its convenience methods).
#[derive(Debug, thiserror::Error)]
pub enum GatewayError {
    /// The gateway itself reported the failure via `Proxy-Status`.
    #[error(transparent)]
    Gateway(#[from] ConnectorsGatewayError),
    /// Any other failure: configuration validation, transport, or a
    /// non-2xx response without a gateway `Proxy-Status` member (mapped to
    /// [`Error::Api`]).
    #[error(transparent)]
    Sdk(#[from] Error),
}

/// Maps one raw gateway response: statuses below 400 pass through
/// unchanged (redirects are not followed, matching client-python's gateway
/// client); an error response with a gateway `Proxy-Status` member becomes
/// [`GatewayError::Gateway`]; any other error status becomes
/// [`Error::Api`].
///
/// # Errors
///
/// [`GatewayError::Gateway`] for a gateway-authored error response;
/// [`GatewayError::Sdk`] with [`Error::Api`] for any other error status.
pub fn map_gateway_response(resp: RawResponse) -> Result<RawResponse, GatewayError> {
    if !is_error_status(resp.status) {
        return Ok(resp);
    }
    if let Some(err) = connectors_gateway_error(&resp) {
        return Err(GatewayError::Gateway(err));
    }
    Err(GatewayError::Sdk(Error::Api {
        status: resp.status,
        body: lossy_body(&resp.body),
    }))
}
