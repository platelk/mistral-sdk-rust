//! W3C `traceparent` header support (<https://www.w3.org/TR/trace-context/>),
//! matching `client-python`'s `_hooks/traceparent.py`.
//!
//! The client injects a sampled `traceparent` on workflow execute requests
//! (header and JSON body field) by default, so worker traces are always
//! recorded; [`TraceparentMode::All`] injects it on every request and
//! [`TraceparentMode::Off`] disables injection. A `traceparent` header set
//! by the caller on the [`RawRequest`](crate::RawRequest) always wins: the
//! caller's trace context is propagated unchanged.

use std::fmt;

/// The sampled flag (`0x01`) of the trace flags byte.
pub const SAMPLED_FLAG: u8 = 0x01;

/// How the client injects a `traceparent` header.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TraceparentMode {
    /// Inject a sampled `traceparent` on workflow execute requests only
    /// (header and JSON body field), matching `client-python`'s
    /// `TraceparentInjectionHook`. This is the default.
    #[default]
    ExecuteOnly,
    /// Inject a sampled `traceparent` on every request.
    All,
    /// Never inject; a caller-set `traceparent` header is still sent.
    Off,
}

/// A parsed W3C `traceparent` value: `00-{trace-id}-{span-id}-{flags}`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Traceparent {
    trace_id: [u8; 16],
    span_id: [u8; 8],
    flags: u8,
}

impl Traceparent {
    /// Parses a `traceparent` header value. Strict per the W3C spec: version
    /// `00`, lowercase hex, four `-`-separated parts, non-zero trace and
    /// span ids, and version `ff` is invalid.
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        let mut parts = value.split('-');
        let version = parts.next()?;
        let trace_id = parts.next()?;
        let span_id = parts.next()?;
        let flags = parts.next()?;
        if parts.next().is_some() {
            return None;
        }
        // Only version 00 is understood; ff is explicitly invalid.
        if version != "00" {
            return None;
        }
        let trace_id = parse_hex16(trace_id)?;
        let span_id = parse_hex8(span_id)?;
        if trace_id.iter().all(|b| *b == 0) || span_id.iter().all(|b| *b == 0) {
            return None;
        }
        let flags = parse_hex2(flags)?;
        Some(Self {
            trace_id,
            span_id,
            flags,
        })
    }

    /// A fresh random traceparent with the sampled flag set, so downstream
    /// traces are recorded.
    #[must_use]
    pub fn new_sampled() -> Self {
        let mut trace_id = [0u8; 16];
        let mut span_id = [0u8; 8];
        fastrand::fill(&mut trace_id);
        fastrand::fill(&mut span_id);
        if trace_id.iter().all(|b| *b == 0) {
            trace_id[0] = 1;
        }
        if span_id.iter().all(|b| *b == 0) {
            span_id[0] = 1;
        }
        Self {
            trace_id,
            span_id,
            flags: SAMPLED_FLAG,
        }
    }

    /// Whether the sampled flag is set.
    #[must_use]
    pub fn is_sampled(&self) -> bool {
        self.flags & SAMPLED_FLAG != 0
    }

    /// The trace id as 32 lowercase hex chars.
    #[must_use]
    pub fn trace_id_hex(&self) -> String {
        hex(&self.trace_id)
    }

    /// The span id as 16 lowercase hex chars.
    #[must_use]
    pub fn span_id_hex(&self) -> String {
        hex(&self.span_id)
    }

    /// The flags byte.
    #[must_use]
    pub fn flags(&self) -> u8 {
        self.flags
    }
}

impl fmt::Display for Traceparent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "00-{}-{}-{:02x}",
            hex(&self.trace_id),
            hex(&self.span_id),
            self.flags
        )
    }
}

impl fmt::Debug for Traceparent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

/// Whether `path` is a workflow execute endpoint, the only paths
/// `client-python`'s `TraceparentInjectionHook` touches
/// (`execute_workflow_v1_workflows__workflow_identifier__execute_post` and
/// `execute_workflow_registration_v1_workflows_registrations__workflow_registration_id__execute_post`).
#[must_use]
pub fn is_execute_path(path: &str) -> bool {
    let path = path.split('?').next().unwrap_or(path);
    path.starts_with("/v1/workflows/") && path.ends_with("/execute") && !path.contains("//")
}

/// Lowercase hex digit only, per the W3C spec.
fn is_lower_hex(b: u8) -> bool {
    b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
}

fn parse_hex2(s: &str) -> Option<u8> {
    if s.len() != 2 || !s.bytes().all(is_lower_hex) {
        return None;
    }
    u8::from_str_radix(s, 16).ok()
}

fn parse_hex8(s: &str) -> Option<[u8; 8]> {
    if s.len() != 16 || !s.bytes().all(is_lower_hex) {
        return None;
    }
    let mut out = [0u8; 8];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

fn parse_hex16(s: &str) -> Option<[u8; 16]> {
    if s.len() != 32 || !s.bytes().all(is_lower_hex) {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, chunk) in s.as_bytes().chunks(2).enumerate() {
        out[i] = u8::from_str_radix(std::str::from_utf8(chunk).ok()?, 16).ok()?;
    }
    Some(out)
}

fn hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[usize::from(b >> 4)] as char);
        out.push(HEX[usize::from(b & 0x0f)] as char);
    }
    out
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "tests pin the parse rules deterministically"
)]
mod tests {
    use super::*;

    #[test]
    fn parse_round_trips() {
        let tp = Traceparent::new_sampled();
        let text = tp.to_string();
        let parsed = Traceparent::parse(&text).expect("parses");
        assert_eq!(parsed, tp);
        assert!(parsed.is_sampled());
        assert_eq!(text.len(), 55);
    }

    #[test]
    fn parse_rejects_bad_values() {
        assert!(Traceparent::parse("").is_none());
        assert!(Traceparent::parse("00-0-0-01").is_none());
        assert!(
            Traceparent::parse("00-00000000000000000000000000000000-0000000000000000-01").is_none()
        );
        assert!(
            Traceparent::parse("00-00000000000000000000000000000001-0000000000000000-01").is_none()
        );
        assert!(
            Traceparent::parse("ff-00000000000000000000000000000001-0000000000000001-01").is_none()
        );
        assert!(
            Traceparent::parse("00-00000000000000000000000000000001-0000000000000001-0g").is_none()
        );
        assert!(
            Traceparent::parse("00-00000000000000000000000000000001-0000000000000001-01-extra")
                .is_none()
        );
        assert!(
            Traceparent::parse("00-00000000000000000000000000000001-0000000000000001").is_none()
        );
        // Uppercase hex is invalid per the spec.
        assert!(
            Traceparent::parse("00-0000000000000000000000000000000A-0000000000000001-01").is_none()
        );
    }

    #[test]
    fn unsampled_flag() {
        let parsed = Traceparent::parse("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-00")
            .expect("parses");
        assert!(!parsed.is_sampled());
        assert_eq!(parsed.trace_id_hex(), "4bf92f3577b34da6a3ce929d0e0e4736");
        assert_eq!(parsed.span_id_hex(), "00f067aa0ba902b7");
        assert_eq!(parsed.flags(), 0);
    }

    #[test]
    fn execute_paths() {
        assert!(is_execute_path("/v1/workflows/my-wf/execute"));
        assert!(is_execute_path("/v1/workflows/registrations/abc/execute"));
        assert!(is_execute_path("/v1/workflows/my-wf/execute?x=1"));
        assert!(!is_execute_path("/v1/workflows/my-wf"));
        assert!(!is_execute_path("/v1/chat/completions"));
        assert!(!is_execute_path("/v2/workflows/my-wf/execute"));
    }
}
