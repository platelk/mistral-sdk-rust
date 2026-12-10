//! Local cryptographic verification of webhook deliveries, matching the
//! `WebhookSigningSecret` / `SignatureHashAlgorithm` /
//! `SignatureEncoding` model of `mistralai/client/webhooks.py`:
//! HMAC over the rendered `signature_payload_pattern` (default
//! `{body}`), the signature extracted from the signature header with
//! `signature_extractor_regex` (e.g. `sha256=(.*)`), hex or base64
//! encoded, compared in constant time, with an optional replay window
//! (`validity_period_second` against the extracted timestamp).
//!
//! ```no_run
//! # fn demo() -> Result<(), mistral_workflows::webhooks::verify::VerifyError> {
//! use mistral_workflows::webhooks::verify::{sign, verify_signature, SignatureHashAlgorithm, SignatureEncoding};
//!
//! let secret = b"whsec_...";
//! let body = br#"{"event":"ping"}"#;
//! let signature = sign(secret, &SignatureHashAlgorithm::Sha256, body, &SignatureEncoding::Hex)?;
//! verify_signature(secret, &SignatureHashAlgorithm::Sha256, &SignatureEncoding::Hex, body, &signature)?;
//! # Ok(())
//! # }
//! ```

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use hmac::{Hmac, Mac};
use regex::Regex;
use sha1::Sha1;
use sha2::Sha256;

use super::types::Webhook;
use mistral_api::Nullable;

pub use super::types::{SignatureEncoding, SignatureHashAlgorithm};

/// Why a webhook delivery failed verification.
#[derive(Debug, thiserror::Error)]
pub enum VerifyError {
    /// The signature header is absent.
    #[error("missing signature header: {name}")]
    MissingHeader {
        /// The header name that was looked up.
        name: String,
    },
    /// The extractor regex did not match the header value.
    #[error("signature extractor regex did not match the header value")]
    SignatureNotExtracted,
    /// The signature is not valid hex/base64 for the configured encoding.
    #[error("signature is not valid {encoding}: {reason}")]
    InvalidSignatureEncoding {
        /// The configured encoding.
        encoding: String,
        /// The decode failure.
        reason: String,
    },
    /// The HMAC does not match.
    #[error("signature mismatch")]
    SignatureMismatch,
    /// The timestamp could not be parsed as unix seconds.
    #[error("invalid timestamp: {0}")]
    InvalidTimestamp(String),
    /// The timestamp is outside the validity window (replay).
    #[error("timestamp outside the validity window: age {age_seconds}s > {validity}s")]
    TimestampExpired {
        /// The age of the delivery in seconds.
        age_seconds: i64,
        /// The configured validity window in seconds.
        validity: i64,
    },
    /// A replay window is configured but no timestamp could be extracted.
    #[error("validity period is set but no timestamp was extracted")]
    MissingTimestamp,
    /// The algorithm/encoding is not supported.
    #[error("unsupported value: {0}")]
    Unsupported(String),
    /// A configured regex is invalid.
    #[error("invalid regex: {0}")]
    InvalidRegex(String),
}

/// Computes the raw HMAC of `payload` with `secret`.
///
/// # Errors
///
/// [`VerifyError::Unsupported`] for an unknown algorithm.
pub fn hmac_raw(
    secret: &[u8],
    algorithm: &SignatureHashAlgorithm,
    payload: &[u8],
) -> Result<Vec<u8>, VerifyError> {
    match algorithm {
        SignatureHashAlgorithm::Sha256 => {
            let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret)
                .map_err(|e| VerifyError::Unsupported(e.to_string()))?;
            mac.update(payload);
            Ok(mac.finalize().into_bytes().to_vec())
        }
        SignatureHashAlgorithm::Sha1 => {
            let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(secret)
                .map_err(|e| VerifyError::Unsupported(e.to_string()))?;
            mac.update(payload);
            Ok(mac.finalize().into_bytes().to_vec())
        }
        SignatureHashAlgorithm::Unknown(other) => Err(VerifyError::Unsupported(format!(
            "signature hash algorithm '{other}'"
        ))),
    }
}

/// Lowercase hex of bytes.
fn hex_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(char::from(b"0123456789abcdef"[usize::from(byte >> 4)]));
        out.push(char::from(b"0123456789abcdef"[usize::from(byte & 0x0F)]));
    }
    out
}

/// Encodes raw signature bytes per the configured encoding.
///
/// # Errors
///
/// [`VerifyError::Unsupported`] for an unknown encoding.
pub fn encode_signature(raw: &[u8], encoding: &SignatureEncoding) -> Result<String, VerifyError> {
    match encoding {
        SignatureEncoding::Hex => Ok(hex_encode(raw)),
        SignatureEncoding::Base64 => Ok(B64.encode(raw)),
        SignatureEncoding::Unknown(other) => Err(VerifyError::Unsupported(format!(
            "signature encoding '{other}'"
        ))),
    }
}

/// Decodes a signature string per the configured encoding.
///
/// # Errors
///
/// [`VerifyError::InvalidSignatureEncoding`] when the string does not
/// decode, [`VerifyError::Unsupported`] for an unknown encoding.
pub fn decode_signature(
    signature: &str,
    encoding: &SignatureEncoding,
) -> Result<Vec<u8>, VerifyError> {
    match encoding {
        SignatureEncoding::Hex => {
            let cleaned: String = signature
                .chars()
                .filter(|c| !c.is_whitespace())
                .collect::<String>()
                .to_lowercase();
            if !cleaned.len().is_multiple_of(2) || !cleaned.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(VerifyError::InvalidSignatureEncoding {
                    encoding: "hex".to_owned(),
                    reason: "not a hex string".to_owned(),
                });
            }
            let mut out = Vec::with_capacity(cleaned.len() / 2);
            let bytes = cleaned.as_bytes();
            for pair in bytes.chunks_exact(2) {
                let hi = (pair[0] as char).to_digit(16);
                let lo = (pair[1] as char).to_digit(16);
                match (hi, lo) {
                    (Some(hi), Some(lo)) => {
                        let byte = u8::try_from((hi << 4) | lo).map_err(|_| {
                            VerifyError::InvalidSignatureEncoding {
                                encoding: "hex".to_owned(),
                                reason: "not a hex string".to_owned(),
                            }
                        })?;
                        out.push(byte);
                    }
                    _ => {
                        return Err(VerifyError::InvalidSignatureEncoding {
                            encoding: "hex".to_owned(),
                            reason: "not a hex string".to_owned(),
                        });
                    }
                }
            }
            Ok(out)
        }
        SignatureEncoding::Base64 => {
            B64.decode(signature.trim())
                .map_err(|e| VerifyError::InvalidSignatureEncoding {
                    encoding: "base64".to_owned(),
                    reason: e.to_string(),
                })
        }
        SignatureEncoding::Unknown(other) => Err(VerifyError::Unsupported(format!(
            "signature encoding '{other}'"
        ))),
    }
}

/// Signs `payload` and returns the encoded signature.
///
/// # Errors
///
/// [`VerifyError::Unsupported`] for an unknown algorithm/encoding.
pub fn sign(
    secret: &[u8],
    algorithm: &SignatureHashAlgorithm,
    payload: &[u8],
    encoding: &SignatureEncoding,
) -> Result<String, VerifyError> {
    let raw = hmac_raw(secret, algorithm, payload)?;
    encode_signature(&raw, encoding)
}

/// Verifies an encoded `signature` over `payload` in constant time
/// (`Mac::verify_slice`).
///
/// # Errors
///
/// [`VerifyError::InvalidSignatureEncoding`] when the signature does
/// not decode, [`VerifyError::SignatureMismatch`] when the HMAC does
/// not match, [`VerifyError::Unsupported`] for unknown values.
pub fn verify_signature(
    secret: &[u8],
    algorithm: &SignatureHashAlgorithm,
    encoding: &SignatureEncoding,
    payload: &[u8],
    signature: &str,
) -> Result<(), VerifyError> {
    let expected = decode_signature(signature, encoding)?;
    match algorithm {
        SignatureHashAlgorithm::Sha256 => {
            let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(secret)
                .map_err(|e| VerifyError::Unsupported(e.to_string()))?;
            mac.update(payload);
            mac.verify_slice(&expected)
                .map_err(|_| VerifyError::SignatureMismatch)
        }
        SignatureHashAlgorithm::Sha1 => {
            let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(secret)
                .map_err(|e| VerifyError::Unsupported(e.to_string()))?;
            mac.update(payload);
            mac.verify_slice(&expected)
                .map_err(|_| VerifyError::SignatureMismatch)
        }
        SignatureHashAlgorithm::Unknown(other) => Err(VerifyError::Unsupported(format!(
            "signature hash algorithm '{other}'"
        ))),
    }
}

/// Renders a pattern with `{body}`, `{timestamp}` and
/// `{headers.<Header-Name>}` placeholders; unknown placeholders are
/// left as-is.
fn render_pattern(
    pattern: &str,
    body: &str,
    timestamp: Option<&str>,
    header: &dyn Fn(&str) -> Option<String>,
) -> String {
    let mut out = pattern.replace("{body}", body);
    if let Some(ts) = timestamp {
        out = out.replace("{timestamp}", ts);
    }
    // Replace {headers.<Name>} placeholders.
    let mut result = String::with_capacity(out.len());
    let mut rest = out.as_str();
    while let Some(start) = rest.find("{headers.") {
        result.push_str(&rest[..start]);
        let after = &rest[start + "{headers.".len()..];
        if let Some(end) = after.find('}') {
            let name = &after[..end];
            match header(name) {
                Some(value) => result.push_str(&value),
                None => result.push_str(&rest[start..=start + "{headers.".len() + end]),
            }
            rest = &after[end + 1..];
        } else {
            result.push_str(&rest[start..]);
            rest = "";
        }
    }
    result.push_str(rest);
    result
}

/// A verifier built from a [`Webhook`] configuration plus the signing
/// secret (as returned by `GET /v1/webhooks/{id}/signing-secret`).
#[derive(Clone, Debug)]
pub struct WebhookVerifier {
    secret: Vec<u8>,
    algorithm: SignatureHashAlgorithm,
    encoding: SignatureEncoding,
    signature_header_name: String,
    signature_extractor_regex: Option<Regex>,
    timestamp_extractor_regex: Option<Regex>,
    signature_payload_pattern: String,
    validity_period_second: Option<i64>,
}

impl WebhookVerifier {
    /// Builds a verifier from a webhook's signature settings and the
    /// signing secret. Defaults: `sha256`, `hex`, header
    /// `x-signature`, payload pattern `{body}`, no extractor regexes,
    /// no replay window.
    ///
    /// # Errors
    ///
    /// [`VerifyError::InvalidRegex`] for an invalid extractor regex,
    /// [`VerifyError::Unsupported`] for unknown algorithm/encoding.
    pub fn from_webhook(webhook: &Webhook, secret: &[u8]) -> Result<Self, VerifyError> {
        let algorithm = match &webhook.signature_hash_algorithm {
            Nullable::Value(value) => value.clone(),
            _ => SignatureHashAlgorithm::Sha256,
        };
        if matches!(algorithm, SignatureHashAlgorithm::Unknown(_)) {
            return Err(VerifyError::Unsupported(algorithm.as_str().to_owned()));
        }
        let encoding = match &webhook.signature_encoding {
            Nullable::Value(value) => value.clone(),
            _ => SignatureEncoding::Hex,
        };
        if matches!(encoding, SignatureEncoding::Unknown(_)) {
            return Err(VerifyError::Unsupported(encoding.as_str().to_owned()));
        }
        let signature_header_name = match &webhook.signature_header_name {
            Nullable::Value(value) => value.clone(),
            _ => "x-signature".to_owned(),
        };
        let signature_extractor_regex = match &webhook.signature_extractor_regex {
            Nullable::Value(value) => {
                Some(Regex::new(value).map_err(|e| VerifyError::InvalidRegex(e.to_string()))?)
            }
            _ => None,
        };
        let timestamp_extractor_regex = match &webhook.timestamp_extractor_regex {
            Nullable::Value(value) => {
                Some(Regex::new(value).map_err(|e| VerifyError::InvalidRegex(e.to_string()))?)
            }
            _ => None,
        };
        let signature_payload_pattern = match &webhook.signature_payload_pattern {
            Nullable::Value(value) => value.clone(),
            _ => "{body}".to_owned(),
        };
        let validity_period_second = match &webhook.validity_period_second {
            Nullable::Value(value) => Some(*value),
            _ => None,
        };
        Ok(Self {
            secret: secret.to_vec(),
            algorithm,
            encoding,
            signature_header_name,
            signature_extractor_regex,
            timestamp_extractor_regex,
            signature_payload_pattern,
            validity_period_second,
        })
    }

    /// Verifies one delivery. `header` looks a header up
    /// case-insensitively; `now_unix` is the reception time in unix
    /// seconds for the replay window.
    ///
    /// # Errors
    ///
    /// Any [`VerifyError`].
    pub fn verify(
        &self,
        header: &dyn Fn(&str) -> Option<String>,
        body: &[u8],
        now_unix: i64,
    ) -> Result<(), VerifyError> {
        let header_value =
            header(&self.signature_header_name).ok_or_else(|| VerifyError::MissingHeader {
                name: self.signature_header_name.clone(),
            })?;
        let signature = match &self.signature_extractor_regex {
            Some(regex) => regex
                .captures(&header_value)
                .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
                .ok_or(VerifyError::SignatureNotExtracted)?,
            None => header_value.clone(),
        };
        let timestamp = self.timestamp_extractor_regex.as_ref().and_then(|regex| {
            regex
                .captures(&header_value)
                .and_then(|caps| caps.get(1).map(|m| m.as_str().to_owned()))
        });
        if let Some(validity) = self.validity_period_second {
            let Some(ts) = &timestamp else {
                return Err(VerifyError::MissingTimestamp);
            };
            let ts_unix: i64 = ts
                .trim()
                .parse()
                .map_err(|_| VerifyError::InvalidTimestamp(ts.clone()))?;
            let age = now_unix - ts_unix;
            if age.unsigned_abs() > u64::try_from(validity).unwrap_or(u64::MAX) {
                return Err(VerifyError::TimestampExpired {
                    age_seconds: age,
                    validity,
                });
            }
        }
        let body_str = String::from_utf8_lossy(body);
        let payload = render_pattern(
            &self.signature_payload_pattern,
            &body_str,
            timestamp.as_deref(),
            header,
        );
        verify_signature(
            &self.secret,
            &self.algorithm,
            &self.encoding,
            payload.as_bytes(),
            &signature,
        )
    }
}
