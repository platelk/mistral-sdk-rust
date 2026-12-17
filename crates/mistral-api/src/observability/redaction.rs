//! Configurable redaction of telemetry attributes before they are exported,
//! matching `client-python`'s `extra/observability/redaction.py` and
//! `redaction_policies.py`.
//!
//! The default policy ([`default_redaction_policy`]) is the regex policy:
//! whole values are redacted for sensitive keys (an explicit set, a
//! case-insensitive fragment match, or a non-primitive value), and token
//! patterns (bearer tokens, provider API keys, private keys, webhook URLs)
//! are scrubbed from the values that are kept. A caller-supplied callback
//! ([`CallbackRedactionPolicy`]) replaces the policy entirely. The opt-in
//! key-oriented hybrid policy ([`AttributeRedactionPolicy`]) additionally
//! supports redaction metadata (`{key}.redacted_length` / `.redacted_count`
//! / `.redacted_type` / `.redacted_matches`) and operates on
//! [`serde_json::Value`] attribute maps, like the Python original.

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

/// Email addresses, scrubbed by the PII pattern set.
pub const EMAIL_PATTERN: &str = r"\b[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}\b";

/// Credit-card-like sequences (13-16 digits, optional spaces/dashes), not
/// adjacent to a letter, digit, underscore or dash so the digit groups of a
/// UUID are kept. The Python original uses look-around assertions, which the
/// Rust `regex` crate does not support; [`RedactionPattern::card_like`]
/// enforces the boundaries manually.
pub const CREDIT_CARD_PATTERN: &str = r"(?<![\w-])(?:\d[ -]?){12,15}\d(?![\w-])";

/// IPv4 addresses, scrubbed by the PII pattern set.
pub const IPV4_PATTERN: &str =
    r"\b(?:(?:25[0-5]|2[0-4]\d|1?\d?\d)\.){3}(?:25[0-5]|2[0-4]\d|1?\d?\d)\b";

/// The PII/secret pattern set used by the Python `RegexRedactionPolicy`
/// default: [`DEFAULT_TOKEN_PATTERNS`] plus email, credit-card and IPv4
/// patterns.
pub const DEFAULT_PII_SECRET_PATTERNS: &[&str] = &[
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
    EMAIL_PATTERN,
    CREDIT_CARD_PATTERN,
    IPV4_PATTERN,
];

/// A compiled redaction pattern.
///
/// Plain patterns compile with the [`regex`] crate. The credit-card pattern
/// of [`CREDIT_CARD_PATTERN`] uses look-around assertions in Python; since the
/// Rust `regex` crate has no look-around, [`RedactionPattern::card_like`]
/// matches the digit run and enforces the `(?<![\w-])` / `(?![\w-])`
/// boundaries manually.
pub enum RedactionPattern {
    /// A plain regex.
    Re(Regex),
    /// The credit-card digit run `(?:\d[ -]?){12,15}\d` with manual
    /// `\w`/`-` boundary checks on both ends.
    CardLike(Regex),
}

fn compile_regex(pattern: &str) -> Regex {
    Regex::new(pattern).unwrap_or_else(|_| {
        // The built-in patterns are compile-time constants that are valid; a
        // failure here is a bug in the table.
        panic!("invalid built-in redaction pattern: {pattern}")
    })
}

/// `true` for chars matched by Python's `[\w-]` (word chars plus dash).
fn is_word_or_dash(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

impl RedactionPattern {
    /// Compiles a plain regex pattern.
    ///
    /// # Panics
    ///
    /// Panics when `pattern` is not a valid regex (or uses look-around, which
    /// the `regex` crate does not support — use [`RedactionPattern::card_like`]
    /// for the credit-card pattern).
    #[must_use]
    pub fn new(pattern: &str) -> Self {
        Self::Re(compile_regex(pattern))
    }

    /// The credit-card pattern: a 13-16 digit run (optional spaces/dashes)
    /// not adjacent to a word char or dash.
    #[must_use]
    pub fn card_like() -> Self {
        Self::CardLike(compile_regex(r"(?:\d[ -]?){12,15}\d"))
    }

    /// Replaces every match with `replacement` (literal, no `$` expansion),
    /// returning the new text and the number of substitutions.
    #[must_use]
    pub fn replace_all_counting(&self, text: &str, replacement: &str) -> (String, usize) {
        match self {
            Self::Re(re) => {
                let count = re.find_iter(text).count();
                let out = re.replace_all(text, regex::NoExpand(replacement));
                (out.into_owned(), count)
            }
            Self::CardLike(re) => {
                let mut accepted: Vec<(usize, usize)> = Vec::new();
                for m in re.find_iter(text) {
                    let (start, end) = (m.start(), m.end());
                    let prev_ok = text[..start]
                        .chars()
                        .next_back()
                        .is_none_or(|c| !is_word_or_dash(c));
                    let next_ok = text[end..]
                        .chars()
                        .next()
                        .is_none_or(|c| !is_word_or_dash(c));
                    if prev_ok && next_ok {
                        accepted.push((start, end));
                    }
                }
                let mut out = String::with_capacity(text.len());
                let mut last = 0;
                for (start, end) in &accepted {
                    out.push_str(&text[last..*start]);
                    out.push_str(replacement);
                    last = *end;
                }
                out.push_str(&text[last..]);
                (out, accepted.len())
            }
        }
    }
}

/// Compiles one entry of the pattern tables: the built-in
/// [`CREDIT_CARD_PATTERN`] string (which uses look-around) is compiled as
/// [`RedactionPattern::card_like`]; anything else must be a plain regex.
fn compile_table_pattern(pattern: &str) -> RedactionPattern {
    if pattern == CREDIT_CARD_PATTERN {
        RedactionPattern::card_like()
    } else {
        RedactionPattern::new(pattern)
    }
}

/// The compiled default PII/secret pattern set: [`DEFAULT_TOKEN_PATTERNS`]
/// plus email, credit-card and IPv4 patterns.
#[must_use]
pub fn default_pii_secret_patterns() -> Vec<RedactionPattern> {
    DEFAULT_PII_SECRET_PATTERNS
        .iter()
        .map(|pattern| compile_table_pattern(pattern))
        .collect()
}

/// Scrubs every pattern from `text`, returning the new text and the total
/// number of substitutions (port of Python `_redact_text_counting`).
#[must_use]
pub fn redact_text_counting(
    text: &str,
    patterns: &[RedactionPattern],
    redacted_value: &str,
) -> (String, usize) {
    let mut redacted = text.to_owned();
    let mut total = 0;
    for pattern in patterns {
        let (next, count) = pattern.replace_all_counting(&redacted, redacted_value);
        redacted = next;
        total += count;
    }
    (redacted, total)
}

/// Scrubs every pattern from `text` (port of Python `_redact_text`).
#[must_use]
pub fn redact_text(text: &str, patterns: &[RedactionPattern], redacted_value: &str) -> String {
    redact_text_counting(text, patterns, redacted_value).0
}

/// Scrubs string values element-wise, preserving the container shape (port
/// of Python `_redact_value_counting`): strings are scrubbed, string
/// elements of arrays are scrubbed, everything else is kept.
#[must_use]
pub fn redact_value_counting(
    value: &serde_json::Value,
    patterns: &[RedactionPattern],
    redacted_value: &str,
) -> (serde_json::Value, usize) {
    use serde_json::Value;
    match value {
        Value::String(s) => {
            let (redacted, count) = redact_text_counting(s, patterns, redacted_value);
            (Value::String(redacted), count)
        }
        Value::Array(items) => {
            let mut total = 0;
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                if let Value::String(s) = item {
                    let (redacted, count) = redact_text_counting(s, patterns, redacted_value);
                    total += count;
                    out.push(Value::String(redacted));
                } else {
                    out.push(item.clone());
                }
            }
            (Value::Array(out), total)
        }
        other => (other.clone(), 0),
    }
}

/// Scrubs string values element-wise (port of Python `_redact_value`).
#[must_use]
pub fn redact_value(
    value: &serde_json::Value,
    patterns: &[RedactionPattern],
    redacted_value: &str,
) -> serde_json::Value {
    redact_value_counting(value, patterns, redacted_value).0
}

/// Suffixes marking a companion redaction-metadata attribute.
pub const REDACTION_METADATA_SUFFIXES: &[&str] = &[
    ".redacted_count",
    ".redacted_length",
    ".redacted_matches",
    ".redacted_type",
];

/// `true` when `key` is a redaction-metadata companion attribute (port of
/// Python `_is_redaction_metadata`).
#[must_use]
pub fn is_redaction_metadata(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    REDACTION_METADATA_SUFFIXES
        .iter()
        .any(|suffix| lower.ends_with(suffix))
}

/// The companion metadata attribute for a wholesale-redacted `value` (port
/// of Python `_redaction_metadata`): `{key}.redacted_length` for strings,
/// `{key}.redacted_count` for arrays/objects, `{key}.redacted_type` otherwise.
#[must_use]
pub fn redaction_metadata(key: &str, value: &serde_json::Value) -> (String, serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::String(s) => (
            format!("{key}.redacted_length"),
            Value::from(s.chars().count()),
        ),
        Value::Array(items) => (format!("{key}.redacted_count"), Value::from(items.len())),
        Value::Object(map) => (format!("{key}.redacted_count"), Value::from(map.len())),
        other => (
            format!("{key}.redacted_type"),
            Value::String(python_type_name(other).to_owned()),
        ),
    }
}

/// The Python `type(value).__name__` for a JSON value.
fn python_type_name(value: &serde_json::Value) -> &'static str {
    use serde_json::Value;
    match value {
        Value::Number(n) => {
            if n.is_i64() || n.is_u64() {
                "int"
            } else {
                "float"
            }
        }
        Value::Bool(_) => "bool",
        Value::Null => "NoneType",
        Value::String(_) => "str",
        Value::Array(_) => "list",
        Value::Object(_) => "dict",
    }
}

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
/// PII/secret patterns are scrubbed from the values that are kept; the span
/// name and status description are scanned as well.
///
/// Unlike the Python `RegexRedactionPolicy` (content-only), this Rust default
/// also redacts whole values for sensitive keys — a deliberate hardening
/// kept since W2-5. The faithful key-oriented opt-in is
/// [`AttributeRedactionPolicy`].
pub struct RegexRedactionPolicy {
    sensitive_keys: Vec<String>,
    safe_keys: Vec<String>,
    safe_prefixes: Vec<String>,
    fragments: Vec<String>,
    patterns: Vec<RedactionPattern>,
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
            patterns: default_pii_secret_patterns(),
            redacted_value: DEFAULT_REDACTED_VALUE.to_owned(),
        }
    }
}

impl RegexRedactionPolicy {
    /// A policy with custom sets and patterns; empty slices mean none. The
    /// built-in [`CREDIT_CARD_PATTERN`] string is recognized and compiled with
    /// manual boundary checks.
    ///
    /// # Panics
    ///
    /// Panics when a pattern is not a valid regex.
    #[must_use]
    pub fn new(
        sensitive_keys: &[&str],
        safe_keys: &[&str],
        safe_prefixes: &[&str],
        fragments: &[&str],
        patterns: &[&str],
        redacted_value: &str,
    ) -> Self {
        Self {
            sensitive_keys: sensitive_keys.iter().map(|s| (*s).to_owned()).collect(),
            safe_keys: safe_keys.iter().map(|s| (*s).to_owned()).collect(),
            safe_prefixes: safe_prefixes.iter().map(|s| (*s).to_owned()).collect(),
            fragments: fragments.iter().map(|s| (*s).to_owned()).collect(),
            patterns: patterns
                .iter()
                .map(|pattern| compile_table_pattern(pattern))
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
        Some(redact_text(value, &self.patterns, &self.redacted_value))
    }

    fn redact_span_name(&self, name: &str) -> String {
        redact_text(name, &self.patterns, &self.redacted_value)
    }

    fn redact_status_description(&self, description: Option<&str>) -> Option<String> {
        description.map(|d| redact_text(d, &self.patterns, &self.redacted_value))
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

/// `true` for the Python primitive attribute values (str, bool, int, float).
fn is_primitive(value: &serde_json::Value) -> bool {
    matches!(
        value,
        serde_json::Value::String(_) | serde_json::Value::Bool(_) | serde_json::Value::Number(_)
    )
}

/// The key-oriented hybrid policy (port of Python `AttributeRedactionPolicy`):
/// "safe by default" — whole values are redacted for keys judged sensitive
/// (explicit set, fragment match, or a non-primitive value), then the token
/// patterns are scrubbed from the values that are kept. With
/// [`AttributeRedactionPolicy::with_emit_redaction_metadata`] each redaction
/// also emits a companion metadata attribute (see [`redaction_metadata`]).
///
/// The rich API operates on [`serde_json::Value`] attribute maps
/// ([`AttributeRedactionPolicy::redact_attributes_value`]); the
/// [`RedactionPolicy`] trait impl covers the string view.
pub struct AttributeRedactionPolicy {
    sensitive_keys: Vec<String>,
    safe_keys: Vec<String>,
    safe_prefixes: Vec<String>,
    fragments: Vec<String>,
    patterns: Vec<RedactionPattern>,
    redact_non_primitive: bool,
    redacted_value: String,
    emit_redaction_metadata: bool,
}

impl Default for AttributeRedactionPolicy {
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
            patterns: default_pii_secret_patterns(),
            redact_non_primitive: true,
            redacted_value: DEFAULT_REDACTED_VALUE.to_owned(),
            emit_redaction_metadata: false,
        }
    }
}

impl AttributeRedactionPolicy {
    /// Enables companion redaction-metadata attributes.
    #[must_use]
    pub fn with_emit_redaction_metadata(mut self, emit: bool) -> Self {
        self.emit_redaction_metadata = emit;
        self
    }

    /// Whether non-primitive values (arrays, objects) are redacted wholesale.
    #[must_use]
    pub fn with_redact_non_primitive(mut self, redact: bool) -> Self {
        self.redact_non_primitive = redact;
        self
    }

    /// Sets the replacement text for redacted values.
    #[must_use]
    pub fn with_redacted_value(mut self, redacted_value: &str) -> Self {
        redacted_value.clone_into(&mut self.redacted_value);
        self
    }

    /// Replaces the PII/secret pattern set with custom plain regexes. The
    /// built-in [`CREDIT_CARD_PATTERN`] string is recognized and compiled with
    /// manual boundary checks.
    ///
    /// # Panics
    ///
    /// Panics when a pattern is not a valid regex.
    #[must_use]
    pub fn with_patterns(mut self, patterns: &[&str]) -> Self {
        self.patterns = patterns
            .iter()
            .map(|pattern| compile_table_pattern(pattern))
            .collect();
        self
    }

    /// Whether the whole value for `key` is redacted (port of Python
    /// `_should_redact`).
    #[must_use]
    pub fn should_redact(&self, key: &str, value: &serde_json::Value) -> bool {
        let lower = key.to_ascii_lowercase();
        if self.safe_keys.iter().any(|safe| safe == &lower) {
            return false;
        }
        if self
            .safe_prefixes
            .iter()
            .any(|prefix| lower.starts_with(prefix.as_str()))
        {
            return false;
        }
        if self
            .sensitive_keys
            .iter()
            .any(|sensitive| sensitive == &lower)
        {
            return true;
        }
        if self.has_sensitive_fragment(&lower) {
            return true;
        }
        self.redact_non_primitive && !is_primitive(value)
    }

    /// Fragment match on the dash/dot-normalized lowercase key (port of
    /// Python `_has_sensitive_fragment`).
    fn has_sensitive_fragment(&self, lower: &str) -> bool {
        let normalized = lower.replace(['-', '.'], "_");
        let words: std::collections::HashSet<&str> =
            normalized.split('_').filter(|w| !w.is_empty()).collect();
        self.fragments.iter().any(|fragment| {
            words.contains(fragment.as_str()) || normalized.contains(fragment.as_str())
        })
    }

    /// Scrubs the patterns from a kept value, returning the new value and the
    /// substitution count (port of Python `_redact_value_counting` on the
    /// policy's patterns).
    #[must_use]
    pub fn redact_value_counting(&self, value: &serde_json::Value) -> (serde_json::Value, usize) {
        redact_value_counting(value, &self.patterns, &self.redacted_value)
    }

    /// Scrubs the patterns from a text, returning the new text and the
    /// substitution count.
    #[must_use]
    pub fn redact_text_counting(&self, text: &str) -> (String, usize) {
        redact_text_counting(text, &self.patterns, &self.redacted_value)
    }

    /// Redacts a whole attribute map of JSON values (port of Python
    /// `AttributeRedactionPolicy.redact_attributes`), including the optional
    /// redaction-metadata companions.
    #[must_use]
    pub fn redact_attributes_value(
        &self,
        attributes: Option<&BTreeMap<String, serde_json::Value>>,
    ) -> BTreeMap<String, serde_json::Value> {
        let mut out = BTreeMap::new();
        let Some(attributes) = attributes else {
            return out;
        };
        for (key, value) in attributes {
            if self.emit_redaction_metadata && is_redaction_metadata(key) {
                out.insert(key.clone(), value.clone());
                continue;
            }
            if self.should_redact(key, value) {
                out.insert(
                    key.clone(),
                    serde_json::Value::String(self.redacted_value.clone()),
                );
                if self.emit_redaction_metadata {
                    let (meta_key, meta_value) = redaction_metadata(key, value);
                    out.insert(meta_key, meta_value);
                }
                continue;
            }
            let (kept, matches) = self.redact_value_counting(value);
            out.insert(key.clone(), kept);
            if self.emit_redaction_metadata && matches > 0 {
                out.insert(
                    format!("{key}.redacted_matches"),
                    serde_json::Value::from(matches),
                );
            }
        }
        out
    }
}

impl RedactionPolicy for AttributeRedactionPolicy {
    fn redact_attribute(&self, key: &str, value: &str) -> Option<String> {
        if self.should_redact(key, &serde_json::Value::String(value.to_owned())) {
            return Some(self.redacted_value.clone());
        }
        Some(redact_text(value, &self.patterns, &self.redacted_value))
    }

    fn redact_status_description(&self, description: Option<&str>) -> Option<String> {
        description.map(|_| self.redacted_value.clone())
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

    fn value_attrs(pairs: Vec<(&str, serde_json::Value)>) -> BTreeMap<String, serde_json::Value> {
        pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
    }

    /// A content-only regex policy (empty key sets), matching the Python
    /// `RegexRedactionPolicy` exactly.
    fn content_only_regex_policy() -> RegexRedactionPolicy {
        RegexRedactionPolicy::new(
            &[],
            &[],
            &[],
            &[],
            DEFAULT_PII_SECRET_PATTERNS,
            DEFAULT_REDACTED_VALUE,
        )
    }

    #[test]
    fn pii_pattern_table_extends_token_patterns() {
        assert_eq!(
            DEFAULT_PII_SECRET_PATTERNS.len(),
            DEFAULT_TOKEN_PATTERNS.len() + 3
        );
        assert_eq!(
            DEFAULT_PII_SECRET_PATTERNS[DEFAULT_TOKEN_PATTERNS.len()],
            EMAIL_PATTERN
        );
        assert_eq!(
            DEFAULT_PII_SECRET_PATTERNS[DEFAULT_TOKEN_PATTERNS.len() + 1],
            CREDIT_CARD_PATTERN
        );
        assert_eq!(
            DEFAULT_PII_SECRET_PATTERNS[DEFAULT_TOKEN_PATTERNS.len() + 2],
            IPV4_PATTERN
        );
    }

    // --- AttributeRedactionPolicy (port of TestAttributeRedactionPolicy) ---

    #[test]
    fn attribute_policy_sensitive_key_redacted_wholesale() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.input.messages",
            serde_json::json!("hello"),
        )])));
        assert_eq!(
            out.get("gen_ai.input.messages"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
    }

    #[test]
    fn attribute_policy_safe_key_kept() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.request.model",
            serde_json::json!("mistral-large"),
        )])));
        assert_eq!(
            out.get("gen_ai.request.model"),
            Some(&serde_json::json!("mistral-large"))
        );
    }

    #[test]
    fn attribute_policy_usage_prefix_kept() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.usage.input_tokens",
            serde_json::json!(42),
        )])));
        assert_eq!(
            out.get("gen_ai.usage.input_tokens"),
            Some(&serde_json::json!(42))
        );
    }

    #[test]
    fn attribute_policy_fragment_match_redacted() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "custom.prompt.text",
            serde_json::json!("secret prompt"),
        )])));
        assert_eq!(
            out.get("custom.prompt.text"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
        // Dash/dot normalization: "api-key" matches the "api_key" fragment.
        assert!(policy.should_redact("api-key", &serde_json::json!("x")));
    }

    #[test]
    fn attribute_policy_token_pattern_on_kept_string() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "note",
            serde_json::json!("call token ghp_abcdefghijklmnopqrstuvwxyz0123 now"),
        )])));
        assert_eq!(
            out.get("note"),
            Some(&serde_json::json!("call token [REDACTED] now"))
        );
    }

    #[test]
    fn attribute_policy_non_primitive_redacted() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "data",
            serde_json::json!(["a", "b"]),
        )])));
        assert_eq!(
            out.get("data"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
    }

    #[test]
    fn attribute_policy_non_primitive_kept_when_disabled() {
        let policy = AttributeRedactionPolicy::default().with_redact_non_primitive(false);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "safeish.list",
            serde_json::json!(["a", "b"]),
        )])));
        assert_eq!(
            out.get("safeish.list"),
            Some(&serde_json::json!(["a", "b"]))
        );
    }

    #[test]
    fn attribute_policy_string_sequence_scanned_element_wise_when_kept() {
        let policy = AttributeRedactionPolicy::default().with_redact_non_primitive(false);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "tags",
            serde_json::json!(["plain", "ghp_abcdefghijklmnopqrstuvwxyz0123"]),
        )])));
        assert_eq!(
            out.get("tags"),
            Some(&serde_json::json!(["plain", DEFAULT_REDACTED_VALUE]))
        );
    }

    #[test]
    fn attribute_policy_safe_key_string_sequence_scanned() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.response.finish_reasons",
            serde_json::json!(["stop", "Bearer abc.def"]),
        )])));
        assert_eq!(
            out.get("gen_ai.response.finish_reasons"),
            Some(&serde_json::json!(["stop", DEFAULT_REDACTED_VALUE]))
        );
    }

    #[test]
    fn attribute_policy_none_attributes_returns_empty() {
        let policy = AttributeRedactionPolicy::default();
        assert!(policy.redact_attributes_value(None).is_empty());
    }

    #[test]
    fn attribute_policy_status_description_redacted_span_name_unchanged() {
        let policy = AttributeRedactionPolicy::default();
        assert_eq!(
            policy.redact_status_description(Some("boom: user@x.com")),
            Some(DEFAULT_REDACTED_VALUE.to_owned())
        );
        assert_eq!(policy.redact_status_description(None), None);
        assert_eq!(
            policy.redact_span_name("chat mistral-large"),
            "chat mistral-large"
        );
    }

    #[test]
    fn attribute_policy_custom_redacted_value() {
        let policy = AttributeRedactionPolicy::default().with_redacted_value("XXX");
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "http.url",
            serde_json::json!("https://x"),
        )])));
        assert_eq!(out.get("http.url"), Some(&serde_json::json!("XXX")));
    }

    // --- AttributeRedactionPolicy metadata (port of TestAttributeRedactionMetadata) ---

    #[test]
    fn attribute_metadata_no_metadata_by_default() {
        let policy = AttributeRedactionPolicy::default();
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.input.messages",
            serde_json::json!("hello"),
        )])));
        let expected = value_attrs(vec![(
            "gen_ai.input.messages",
            serde_json::json!(DEFAULT_REDACTED_VALUE),
        )]);
        assert_eq!(out, expected);
    }

    #[test]
    fn attribute_metadata_string_redaction_emits_length() {
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.input.messages",
            serde_json::json!("hello"),
        )])));
        assert_eq!(
            out.get("gen_ai.input.messages"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
        assert_eq!(
            out.get("gen_ai.input.messages.redacted_length"),
            Some(&serde_json::json!(5))
        );
    }

    #[test]
    fn attribute_metadata_mapping_redaction_emits_count() {
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "data",
            serde_json::json!({"a": 1, "b": 2}),
        )])));
        assert_eq!(
            out.get("data"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
        assert_eq!(out.get("data.redacted_count"), Some(&serde_json::json!(2)));
    }

    #[test]
    fn attribute_metadata_sequence_redaction_emits_count() {
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "data",
            serde_json::json!(["a", "b", "c"]),
        )])));
        assert_eq!(
            out.get("data"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
        assert_eq!(out.get("data.redacted_count"), Some(&serde_json::json!(3)));
    }

    #[test]
    fn attribute_metadata_other_type_emits_type_name() {
        // A sensitive key redacts even a primitive non-string value wholesale;
        // the metadata then records the Python type name.
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.input.messages",
            serde_json::json!(5),
        )])));
        assert_eq!(
            out.get("gen_ai.input.messages"),
            Some(&serde_json::json!(DEFAULT_REDACTED_VALUE))
        );
        assert_eq!(
            out.get("gen_ai.input.messages.redacted_type"),
            Some(&serde_json::json!("int"))
        );
    }

    #[test]
    fn attribute_metadata_kept_string_emits_match_count() {
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "note",
            serde_json::json!("token ghp_abcdefghijklmnopqrstuvwxyz0123 now"),
        )])));
        assert_eq!(
            out.get("note"),
            Some(&serde_json::json!("token [REDACTED] now"))
        );
        assert_eq!(
            out.get("note.redacted_matches"),
            Some(&serde_json::json!(1))
        );
    }

    #[test]
    fn attribute_metadata_kept_sequence_sums_match_count() {
        let policy = AttributeRedactionPolicy::default()
            .with_emit_redaction_metadata(true)
            .with_redact_non_primitive(false);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "tags",
            serde_json::json!([
                "plain",
                "ghp_abcdefghijklmnopqrstuvwxyz0123",
                "Bearer abc.def"
            ]),
        )])));
        assert_eq!(
            out.get("tags"),
            Some(&serde_json::json!([
                "plain",
                DEFAULT_REDACTED_VALUE,
                DEFAULT_REDACTED_VALUE
            ]))
        );
        assert_eq!(
            out.get("tags.redacted_matches"),
            Some(&serde_json::json!(2))
        );
    }

    #[test]
    fn attribute_metadata_kept_string_without_match_has_no_metadata() {
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let out = policy.redact_attributes_value(Some(&value_attrs(vec![(
            "gen_ai.request.model",
            serde_json::json!("mistral-large"),
        )])));
        let expected = value_attrs(vec![(
            "gen_ai.request.model",
            serde_json::json!("mistral-large"),
        )]);
        assert_eq!(out, expected);
    }

    #[test]
    fn attribute_metadata_idempotent() {
        let policy = AttributeRedactionPolicy::default().with_emit_redaction_metadata(true);
        let first = policy.redact_attributes_value(Some(&value_attrs(vec![
            ("gen_ai.input.messages", serde_json::json!("hello")),
            (
                "note",
                serde_json::json!("token ghp_abcdefghijklmnopqrstuvwxyz0123 now"),
            ),
        ])));
        let second = policy.redact_attributes_value(Some(&first));
        assert_eq!(second, first);
    }

    // --- RegexRedactionPolicy PII/secret patterns (port of TestRegexRedactionPolicy) ---

    #[test]
    fn regex_policy_email_redacted_inline_preserving_structure() {
        let policy = content_only_regex_policy();
        let out = policy.redact_attribute(
            "gen_ai.input.messages",
            r#"{"content":"reach me at a@b.com"}"#,
        );
        assert_eq!(
            out,
            Some(r#"{"content":"reach me at [REDACTED]"}"#.to_owned())
        );
    }

    #[test]
    fn regex_policy_token_redacted_and_non_matching_kept() {
        let policy = content_only_regex_policy();
        assert_eq!(
            policy.redact_attribute("h", "Bearer abc.def-ghi"),
            Some(DEFAULT_REDACTED_VALUE.to_owned())
        );
        assert_eq!(
            policy.redact_attribute("server.address", "prod-host-1"),
            Some("prod-host-1".to_owned())
        );
    }

    #[test]
    fn regex_policy_span_name_and_status_description_scanned() {
        let policy = content_only_regex_policy();
        assert_eq!(policy.redact_span_name("op a@b.com"), "op [REDACTED]");
        assert_eq!(
            policy.redact_status_description(Some("failed for a@b.com")),
            Some("failed for [REDACTED]".to_owned())
        );
        // The default (hybrid) policy scans them too.
        let default = default_redaction_policy();
        assert_eq!(default.redact_span_name("op a@b.com"), "op [REDACTED]");
        assert_eq!(
            default.redact_status_description(Some("failed for a@b.com")),
            Some("failed for [REDACTED]".to_owned())
        );
    }

    #[test]
    fn regex_policy_secret_patterns_redacted() {
        let policy = content_only_regex_policy();
        let a = "a".repeat(64);
        let secrets = [
            "AKIAIOSFODNN7EXAMPLE".to_owned(),
            format!("AIza{}", &a[..35]),
            "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.abc123".to_owned(),
            "-----BEGIN RSA PRIVATE KEY-----".to_owned(),
            format!("sk-ant-api03-{}", &a[..30]),
            format!("hf_{}", &a[..36]),
            format!("mstrl_{}_{}", &a[..32], &a[..6]),
            format!("github_pat_{}", &a[..26]),
            format!("PMAK-{}", &a[..24]),
            format!("phc_{}", &a[..43]),
            format!("sk-proj-{}", &a[..30]),
            format!("secret_{}", &a[..43]),
            format!("xoxb-{}-{}", &a[..10], &a[..10]),
            format!("SG.{}.{}", &a[..22], &a[..43]),
            format!("pk_live_{}", &a[..24]),
            format!("sk_live_{}", &a[..12]),
            format!("rk_test_{}", &a[..12]),
            format!("rubygems_{}", &a[..48]),
            format!("pypi-AgEIcHlwaS5vcmc{}", &a[..50]),
            format!("https://hooks.slack.com/services/{}", &a[..40]),
            format!(
                "https://discord.com/api/webhooks/{}/{}",
                "1".repeat(17),
                &a[..60]
            ),
            format!("{}.atlasv1.{}", &a[..14], &a[..60]),
            format!("glpat-{}", &a[..20]),
            format!("shpca_{}", &a[..32]),
            format!("sq0atp-{}", &a[..22]),
            format!("lin_api_{}", &a[..40]),
            format!("ghp_{}", &a[..20]),
            format!("Bearer {}", &a[..12]),
        ];
        for secret in secrets {
            let out = policy
                .redact_attribute("v", &format!("leak {secret} here"))
                .unwrap_or_default();
            assert!(!out.contains(&secret), "secret leaked: {secret}");
            assert!(
                out.contains(DEFAULT_REDACTED_VALUE),
                "no redaction for: {secret}"
            );
        }
    }

    #[test]
    fn regex_policy_card_numbers_redacted() {
        let policy = content_only_regex_policy();
        let cards = [
            "4111111111111111",
            "4111 1111 1111 1111",
            "4111-1111-1111-1111",
            "378282246310005",
            "3782 822463 10005",
            "4222222222222",
        ];
        for card in cards {
            let out = policy
                .redact_attribute("v", &format!("card {card} here"))
                .unwrap_or_default();
            assert_eq!(out, "card [REDACTED] here", "card not redacted: {card}");
        }
    }

    #[test]
    fn regex_policy_uuid_digit_groups_kept() {
        let policy = content_only_regex_policy();
        let uuids = [
            "12345678-9012-4567-8c9d-0123456789ab",
            "12345678-9012-4567-1234-0123456789ab",
            "abcdef01-2345-4678-9012-345678901234",
            "12345678-1234-1234-1234-123456789012",
        ];
        for uuid in uuids {
            let out = policy
                .redact_attribute("v", &format!("execution {uuid} failed"))
                .unwrap_or_default();
            assert_eq!(
                out,
                format!("execution {uuid} failed"),
                "uuid redacted: {uuid}"
            );
        }
    }

    #[test]
    fn regex_policy_ipv4_redacted() {
        let policy = content_only_regex_policy();
        let out = policy
            .redact_attribute("v", "from 192.168.0.1 to 10.0.0.1")
            .unwrap_or_default();
        assert_eq!(out, "from [REDACTED] to [REDACTED]");
    }

    #[test]
    fn redact_value_helpers_scan_sequences_and_keep_non_strings() {
        let patterns = default_pii_secret_patterns();
        let (out, count) = redact_value_counting(
            &serde_json::json!(["hello", "reach me at a@b.com"]),
            &patterns,
            DEFAULT_REDACTED_VALUE,
        );
        assert_eq!(out, serde_json::json!(["hello", "reach me at [REDACTED]"]));
        assert_eq!(count, 1);
        let (out, count) = redact_value_counting(
            &serde_json::json!([1, 2, 3]),
            &patterns,
            DEFAULT_REDACTED_VALUE,
        );
        assert_eq!(out, serde_json::json!([1, 2, 3]));
        assert_eq!(count, 0);
        let (out, count) =
            redact_value_counting(&serde_json::json!(5), &patterns, DEFAULT_REDACTED_VALUE);
        assert_eq!(out, serde_json::json!(5));
        assert_eq!(count, 0);
        let (text, count) =
            redact_text_counting("a@b.com and c@d.io", &patterns, DEFAULT_REDACTED_VALUE);
        assert_eq!(text, "[REDACTED] and [REDACTED]");
        assert_eq!(count, 2);
        assert_eq!(
            redact_text("a@b.com", &patterns, DEFAULT_REDACTED_VALUE),
            DEFAULT_REDACTED_VALUE
        );
    }

    #[test]
    fn redaction_metadata_helpers() {
        assert!(is_redaction_metadata("x.Redacted_Length"));
        assert!(!is_redaction_metadata("x.redacted"));
        let (k, v) = redaction_metadata("data", &serde_json::json!("hello"));
        assert_eq!(k, "data.redacted_length");
        assert_eq!(v, serde_json::json!(5));
        let (k, v) = redaction_metadata("data", &serde_json::json!([1, 2]));
        assert_eq!(k, "data.redacted_count");
        assert_eq!(v, serde_json::json!(2));
        let (k, v) = redaction_metadata("obj", &serde_json::json!(true));
        assert_eq!(k, "obj.redacted_type");
        assert_eq!(v, serde_json::json!("bool"));
    }
}
