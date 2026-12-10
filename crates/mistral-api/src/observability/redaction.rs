//! Configurable redaction of telemetry attributes before they are exported,
//! matching `client-python`'s `extra/observability/redaction.py` and
//! `redaction_policies.py`.
//!
//! The default policy ([`default_redaction_policy`]) is the regex policy:
//! whole values are redacted for sensitive keys (an explicit set, a
//! case-insensitive fragment match, or a non-primitive value), and token
//! patterns (bearer tokens, provider API keys, private keys, webhook URLs)
//! are scrubbed from the values that are kept. A caller-supplied callback
//! ([`CallbackRedactionPolicy`]) replaces the policy entirely.

use std::collections::BTreeMap;
use std::sync::Arc;

use regex::Regex;

/// The replacement text for a redacted value.
pub const DEFAULT_REDACTED_VALUE: &str = "[REDACTED]";

/// Attribute keys whose whole value is always redacted.
pub const DEFAULT_SENSITIVE_ATTRIBUTE_KEYS: &[&str] = &[
    "client.address",
    "db.query.text",
    "db.statement",
    "exception.message",
    "exception.stacktrace",
    "gen_ai.input.messages",
    "gen_ai.output.messages",
    "gen_ai.tool.definitions",
    "gen_ai.tool.call.arguments",
    "gen_ai.tool.call.result",
    "http.request.body",
    "http.request.header.authorization",
    "http.request.header.cookie",
    "http.response.body",
    "http.response.header.set-cookie",
    "http.target",
    "http.url",
    "server.address",
    "url.full",
    "url.path",
    "url.query",
];

/// Lowercase fragments: a key containing any of these (case-insensitive)
/// is sensitive.
pub const DEFAULT_SENSITIVE_ATTRIBUTE_FRAGMENTS: &[&str] = &[
    "api_key",
    "argument",
    "arguments",
    "authorization",
    "body",
    "completion",
    "content",
    "cookie",
    "input",
    "message",
    "messages",
    "output",
    "password",
    "payload",
    "prompt",
    "secret",
    "set_cookie",
    "token",
];

/// Attribute keys that are always safe (never redacted).
pub const DEFAULT_SAFE_ATTRIBUTE_KEYS: &[&str] = &[
    "agent.trace.public",
    "client.port",
    "error.type",
    "exception.type",
    "gen_ai.agent.name",
    "gen_ai.conversation.id",
    "gen_ai.operation.name",
    "gen_ai.provider.name",
    "gen_ai.request.model",
    "gen_ai.response.finish_reasons",
    "gen_ai.response.id",
    "gen_ai.response.model",
    "gen_ai.tool.call.id",
    "gen_ai.tool.name",
    "gen_ai.tool.type",
    "http.request.method",
    "http.response.status_code",
    "network.protocol.name",
    "network.protocol.version",
    "server.port",
    "url.scheme",
];

/// Key prefixes that are always safe.
pub const SAFE_KEY_PREFIXES: &[&str] = &["gen_ai.usage."];

/// Token patterns scrubbed from kept values: bearer tokens, well-known
/// provider API keys, JWTs, private keys and webhook URLs.
pub const DEFAULT_TOKEN_PATTERNS: &[&str] = &[
    r"(?i)bearer\s+[a-z0-9._\-]+",
    r"\bgh[pousr]_[A-Za-z0-9_]{20,}\b",
    r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b",
    r"\bsk-[A-Za-z0-9]{20,}\b",
    r"\bAKIA[0-9A-Z]{16}\b",
    r"\bAIza[0-9A-Za-z_\-]{35}\b",
    r"\beyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\b",
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    r"\b[sr]k_(?:live|test)_[0-9A-Za-z]{10,}\b",
    r"\bsk-ant-[A-Za-z0-9\-_]{20,}\b",
    r"\bsk-proj-[A-Za-z0-9\-_]{20,}\b",
    r"\bhf_[A-Za-z0-9]{30,}\b",
    r"\bmstrl_[0-9A-Za-z]{32}_[0-9A-Za-z]{6}\b",
    r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
    r"\bglpat-[A-Za-z0-9\-=_]{20,22}\b",
    r"\bshp(?:at|ca|pa|ss)_[a-fA-F0-9]{32}\b",
    r"\bsq0(?:atp|csp|idp)-[0-9A-Za-z\-_]{22,43}\b",
    r"\bPMAK-[a-zA-Z0-9]{24,59}\b",
    r"\bphc_[a-zA-Z0-9_]{43}\b",
    r"\brubygems_[a-f0-9]{48}\b",
    r"\blin_api_[0-9A-Za-z]{40}\b",
    r"pypi-AgEIcHlwaS5vcmc[A-Za-z0-9\-_]{50,}",
    r"\bsecret_[A-Za-z0-9]{43}\b",
    r"[A-Za-z0-9]{14}\.atlasv1\.[A-Za-z0-9]{60,}",
    r"\bSG\.[A-Za-z0-9_\-]{22}\.[A-Za-z0-9_\-]{43}\b",
    r"\bpk_(?:live|test)_[0-9a-zA-Z]{24}\b",
    r"https://hooks\.slack\.com/services/[A-Za-z0-9/+]{40,}",
    r"https://discord(?:app)?\.com/api/webhooks/[0-9]{17,}/[A-Za-z0-9\-_]{60,}",
    r"https://hooks\.zapier\.com/hooks/catch/[A-Za-z0-9/]{16,}",
];

/// A redaction policy applied to telemetry attributes (span name, status
/// description and each key/value attribute) before export.
pub trait RedactionPolicy: Send + Sync {
    /// Returns the value to keep for `key`, `None` to drop the attribute,
    /// or a redacted replacement.
    fn redact_attribute(&self, key: &str, value: &str) -> Option<String>;

    /// The span name to export; unchanged by default.
    fn redact_span_name(&self, name: &str) -> String {
        name.to_owned()
    }

    /// The status description to export; unchanged by default.
    fn redact_status_description(&self, description: Option<&str>) -> Option<String> {
        description.map(str::to_owned)
    }

    /// Redacts a whole attribute map, dropping `None` values.
    fn redact_attributes(&self, attributes: &BTreeMap<String, String>) -> BTreeMap<String, String> {
        attributes
            .iter()
            .filter_map(|(key, value)| {
                self.redact_attribute(key, value)
                    .map(|redacted| (key.clone(), redacted))
            })
            .collect()
    }
}

/// The default policy: [`RegexRedactionPolicy`] with the default sets and
/// token patterns.
#[must_use]
pub fn default_redaction_policy() -> Arc<dyn RedactionPolicy> {
    Arc::new(RegexRedactionPolicy::default())
}

/// The regex redaction policy: sensitive keys are redacted wholesale and
/// token patterns are scrubbed from the values that are kept.
pub struct RegexRedactionPolicy {
    sensitive_keys: Vec<String>,
    safe_keys: Vec<String>,
    safe_prefixes: Vec<String>,
    fragments: Vec<String>,
    token_patterns: Vec<Regex>,
    redacted_value: String,
}

impl Default for RegexRedactionPolicy {
    fn default() -> Self {
        Self {
            sensitive_keys: DEFAULT_SENSITIVE_ATTRIBUTE_KEYS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            safe_keys: DEFAULT_SAFE_ATTRIBUTE_KEYS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            safe_prefixes: SAFE_KEY_PREFIXES.iter().map(|s| (*s).to_owned()).collect(),
            fragments: DEFAULT_SENSITIVE_ATTRIBUTE_FRAGMENTS
                .iter()
                .map(|s| (*s).to_owned())
                .collect(),
            token_patterns: DEFAULT_TOKEN_PATTERNS
                .iter()
                .map(|pattern| {
                    Regex::new(pattern).unwrap_or_else(|_| {
                        // The patterns above are compile-time constants that
                        // are valid; a failure here is a bug in this table.
                        panic!("invalid built-in redaction pattern: {pattern}")
                    })
                })
                .collect(),
            redacted_value: DEFAULT_REDACTED_VALUE.to_owned(),
        }
    }
}

impl RegexRedactionPolicy {
    /// A policy with custom sets and patterns; empty slices mean none.
    ///
    /// # Panics
    ///
    /// Panics when a token pattern is not a valid regex.
    #[must_use]
    pub fn new(
        sensitive_keys: &[&str],
        safe_keys: &[&str],
        safe_prefixes: &[&str],
        fragments: &[&str],
        token_patterns: &[&str],
        redacted_value: &str,
    ) -> Self {
        Self {
            sensitive_keys: sensitive_keys.iter().map(|s| (*s).to_owned()).collect(),
            safe_keys: safe_keys.iter().map(|s| (*s).to_owned()).collect(),
            safe_prefixes: safe_prefixes.iter().map(|s| (*s).to_owned()).collect(),
            fragments: fragments.iter().map(|s| (*s).to_owned()).collect(),
            token_patterns: token_patterns
                .iter()
                .map(|pattern| {
                    Regex::new(pattern)
                        .unwrap_or_else(|err| panic!("invalid redaction pattern {pattern}: {err}"))
                })
                .collect(),
            redacted_value: redacted_value.to_owned(),
        }
    }

    fn key_is_safe(&self, key: &str) -> bool {
        self.safe_keys.iter().any(|safe| safe == key)
            || self
                .safe_prefixes
                .iter()
                .any(|prefix| key.starts_with(prefix.as_str()))
    }

    fn key_is_sensitive(&self, key: &str) -> bool {
        if self.key_is_safe(key) {
            return false;
        }
        if self.sensitive_keys.iter().any(|sensitive| sensitive == key) {
            return true;
        }
        let lower = key.to_ascii_lowercase();
        self.fragments
            .iter()
            .any(|fragment| lower.contains(fragment))
    }
}

impl RedactionPolicy for RegexRedactionPolicy {
    fn redact_attribute(&self, key: &str, value: &str) -> Option<String> {
        if self.key_is_sensitive(key) {
            return Some(self.redacted_value.clone());
        }
        let mut out = value.to_owned();
        for pattern in &self.token_patterns {
            out = pattern
                .replace_all(&out, self.redacted_value.as_str())
                .into_owned();
        }
        Some(out)
    }
}

/// A caller-supplied per-attribute masker: given `(key, value)`, return the
/// value to keep, a redacted replacement, or `None` to drop the attribute.
pub type AttributeMaskCallback = Arc<dyn Fn(&str, &str) -> Option<String> + Send + Sync>;

/// A policy backed by a caller-supplied `(key, value) -> Option<value>`
/// callback, matching `CallbackRedactionPolicy`.
pub struct CallbackRedactionPolicy {
    mask: AttributeMaskCallback,
}

impl CallbackRedactionPolicy {
    /// Wraps a mask callback; `None` drops the attribute.
    #[must_use]
    pub fn new(mask: impl Fn(&str, &str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self {
            mask: Arc::new(mask),
        }
    }
}

impl RedactionPolicy for CallbackRedactionPolicy {
    fn redact_attribute(&self, key: &str, value: &str) -> Option<String> {
        (self.mask)(key, value)
    }
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests pin the redaction rules deterministically"
)]
mod tests {
    use super::*;

    #[test]
    fn default_policy_redacts_sensitive_keys() {
        let policy = default_redaction_policy();
        assert_eq!(
            policy.redact_attribute("http.request.header.authorization", "Bearer abc"),
            Some(DEFAULT_REDACTED_VALUE.to_owned())
        );
        assert_eq!(
            policy.redact_attribute("gen_ai.input.messages", "hello"),
            Some(DEFAULT_REDACTED_VALUE.to_owned())
        );
        // Fragment match, case-insensitive.
        assert_eq!(
            policy.redact_attribute("my.api_key.field", "x"),
            Some(DEFAULT_REDACTED_VALUE.to_owned())
        );
        assert_eq!(
            policy.redact_attribute("x-token", "x"),
            Some(DEFAULT_REDACTED_VALUE.to_owned())
        );
    }

    #[test]
    fn default_policy_keeps_safe_keys() {
        let policy = default_redaction_policy();
        assert_eq!(
            policy.redact_attribute("http.request.method", "POST"),
            Some("POST".to_owned())
        );
        assert_eq!(
            policy.redact_attribute("gen_ai.usage.total_tokens", "42"),
            Some("42".to_owned())
        );
        assert_eq!(
            policy.redact_attribute("gen_ai.request.model", "mistral-large-latest"),
            Some("mistral-large-latest".to_owned())
        );
    }

    #[test]
    fn default_policy_scrubs_tokens_from_kept_values() {
        let policy = default_redaction_policy();
        let redacted = policy
            .redact_attribute("custom.note", "key is sk-abcdefghijklmnopqrstuvwxyz1234 and a JWT eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U")
            .unwrap_or_default();
        assert!(!redacted.contains("sk-abcdefghijklmnopqrstuvwxyz1234"));
        assert!(!redacted.contains("eyJhbGciOiJIUzI1NiJ9"));
        assert!(redacted.contains(DEFAULT_REDACTED_VALUE));
        let bearer = policy
            .redact_attribute("custom.note", "Authorization: Bearer abcdef123")
            .unwrap_or_default();
        assert!(!bearer.contains("abcdef123"));
    }

    #[test]
    fn callback_policy() {
        let policy = CallbackRedactionPolicy::new(|key, value| {
            if key == "drop-me" {
                None
            } else if key == "mask-me" {
                Some("***".to_owned())
            } else {
                Some(value.to_owned())
            }
        });
        assert_eq!(policy.redact_attribute("drop-me", "x"), None);
        assert_eq!(
            policy.redact_attribute("mask-me", "x"),
            Some("***".to_owned())
        );
        assert_eq!(policy.redact_attribute("keep", "x"), Some("x".to_owned()));
    }

    #[test]
    fn redact_attributes_drops_none() {
        let policy = CallbackRedactionPolicy::new(|key, _| {
            if key == "drop" {
                None
            } else {
                Some("v".to_owned())
            }
        });
        let mut attrs = BTreeMap::new();
        attrs.insert("drop".to_owned(), "x".to_owned());
        attrs.insert("keep".to_owned(), "y".to_owned());
        let out = policy.redact_attributes(&attrs);
        assert_eq!(out.len(), 1);
        assert_eq!(out.get("keep").map(String::as_str), Some("v"));
    }
}
