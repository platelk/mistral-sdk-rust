//! The retry policy: which outcomes retry, and how long to wait before each
//! retry. The delay rule is the pure function [`delay`]; the send and stream
//! loops call it with a random draw. Every HTTP 429 that will be retried is
//! logged at WARN with each rate-limit header it carried, so the provider's
//! real limits can be read from the logs.

use std::cmp;
use std::time::Duration;

use crate::error::Error;

/// The cap on a `Retry-After`-derived sleep. The wait carried in
/// [`Error::RateLimited`] is *not* capped, only the sleep is.
pub(crate) const MAX_RETRY_AFTER: Duration = Duration::from_secs(30);
/// The cap on the exponential backoff.
pub(crate) const MAX_BACKOFF: Duration = Duration::from_secs(8);
/// The RFC 9110 IMF-fixdate format of an HTTP-date `Retry-After` value.
const HTTP_DATE_FORMAT: &str = "%a, %d %b %Y %H:%M:%S GMT";

/// A parsed `Retry-After` header value: RFC 9110 allows either delta-seconds
/// or an HTTP-date. Jitter is never applied on top of a server-given value.
#[derive(Clone, Debug)]
pub(crate) enum RetryAfter {
    /// Delta-seconds.
    Seconds(u64),
    /// An absolute HTTP-date instant.
    HttpDate(jiff::Timestamp),
}

/// Parses a `Retry-After` header value in either of its RFC 9110 forms.
pub(crate) fn parse_retry_after(value: &str) -> Option<RetryAfter> {
    let value = value.trim();
    if let Ok(secs) = value.parse::<u64>() {
        return Some(RetryAfter::Seconds(secs));
    }
    // The "GMT" suffix is a literal in the format string (jiff parses no
    // `%Z`); the parsed civil datetime is UTC because HTTP-dates are.
    let dt = jiff::civil::DateTime::strptime(HTTP_DATE_FORMAT, value).ok()?;
    let ts = jiff::tz::TimeZone::UTC.to_timestamp(dt).ok()?;
    Some(RetryAfter::HttpDate(ts))
}

/// The wait a parsed `Retry-After` asks for, unclamped: delta-seconds taken
/// as given, an HTTP-date taken as `date - now` (a date in the past gives
/// [`Duration::ZERO`]). This is what [`Error::RateLimited`] carries as its
/// `retry_after`; the retry loop clamps it for its own sleep.
pub(crate) fn retry_after_wait(retry_after: &RetryAfter, now: jiff::Timestamp) -> Duration {
    match retry_after {
        RetryAfter::Seconds(secs) => Duration::from_secs(*secs),
        RetryAfter::HttpDate(date) => {
            // `date - now` is a signed span kept at sub-second precision: the
            // IMF-fixdate wire format already loses up to 1 s, so truncating
            // to whole seconds here would double that loss. A past date
            // fails the conversion and clamps to zero.
            Duration::try_from(date.duration_since(now)).unwrap_or(Duration::ZERO)
        }
    }
}

/// The delay before retry number `retry` (1-based: the first retry is 1).
///
/// A server-given `Retry-After` wins and is never jittered: integer seconds
/// delay that many seconds capped at 30 s; an HTTP-date delays
/// `date - now`, clamped to [0, 30 s]. Otherwise the computed exponential
/// backoff `base * 2^(retry-1)` capped at 8 s is fully jittered: uniform in
/// [0, that cap] via `draw`, a random f64 in [0, 1) the caller supplies, so
/// this function stays pure and its tests deterministic.
#[must_use]
pub(crate) fn delay(
    retry: u32,
    retry_after: Option<RetryAfter>,
    now: jiff::Timestamp,
    base: Duration,
    draw: f64,
) -> Duration {
    if let Some(retry_after) = retry_after {
        return cmp::min(retry_after_wait(&retry_after, now), MAX_RETRY_AFTER);
    }
    let shift = retry.saturating_sub(1);
    let factor = 2_u32.saturating_pow(shift);
    let capped = cmp::min(base.saturating_mul(factor), MAX_BACKOFF);
    // Full jitter: the wait is uniform in [0, capped], never capped on top of
    // the server-given Retry-After.
    capped.mul_f64(draw)
}

/// A retryable failure, with the `Retry-After` header when a status carried
/// one and every rate-limit header the response carried (name, value), in
/// response order.
pub(crate) struct Retryable {
    /// The kind of failure.
    pub kind: RetryKind,
    /// The response's `Retry-After` header value, if any.
    pub retry_after: Option<String>,
    /// Every response header whose lowercased name starts with `x-ratelimit`
    /// or `ratelimit`, in response order (a Vec, not a map, so the order is
    /// the wire's).
    pub rate_limit_headers: Vec<(String, String)>,
}

/// The kind of a retryable failure.
pub(crate) enum RetryKind {
    /// HTTP 429.
    RateLimited,
    /// HTTP 5xx.
    Status {
        /// The HTTP status code.
        code: u16,
        /// The lossy, truncated body.
        body: String,
    },
    /// The request timed out.
    Timeout,
    /// The connection failed (or any other transport failure).
    Connect(reqwest::Error),
}

impl Retryable {
    /// The error this becomes when the retries run out. A 429 carries the
    /// wait its last `Retry-After` asked for (already parsed, measured
    /// against `now`, uncapped), so the caller can tell "wait" from "fail".
    pub(crate) fn into_error(
        self,
        attempts: u32,
        retry_after: Option<RetryAfter>,
        now: jiff::Timestamp,
    ) -> Error {
        match self.kind {
            RetryKind::RateLimited => Error::RateLimited {
                attempts,
                retry_after: retry_after.map(|parsed| retry_after_wait(&parsed, now)),
            },
            RetryKind::Status { code, body } => Error::Api { status: code, body },
            RetryKind::Timeout => Error::Timeout,
            RetryKind::Connect(source) => Error::Transport { source },
        }
    }
}

/// Logs one WARN per HTTP 429 that will be retried, naming each rate-limit
/// header it carried (name and value), so the provider's real limits can be
/// read from the logs. With no such header it still logs one WARN.
pub(crate) fn log_rate_limited(retryable: &Retryable) {
    if retryable.rate_limit_headers.is_empty() {
        tracing::warn!("http 429 rate limited; no rate-limit headers on the response");
        return;
    }
    let headers = retryable
        .rate_limit_headers
        .iter()
        .map(|(name, value)| format!("{name}={value}"))
        .collect::<Vec<_>>()
        .join(" ");
    tracing::warn!("http 429 rate limited; rate-limit headers: {headers}");
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::float_cmp,
    reason = "tests pin the pure delay rule deterministically"
)]
mod tests {
    use super::*;

    /// A fixed "now" for the deterministic delay tests.
    fn now() -> jiff::Timestamp {
        jiff::Timestamp::constant(1_800_000_000, 0)
    }

    #[test]
    fn delay_integer_retry_after_is_honoured_without_jitter() {
        let d = delay(
            1,
            Some(RetryAfter::Seconds(2)),
            now(),
            Duration::from_millis(500),
            0.99,
        );
        assert_eq!(d, Duration::from_secs(2));
    }

    #[test]
    fn delay_integer_retry_after_is_capped_at_thirty_seconds() {
        let d = delay(
            1,
            Some(RetryAfter::Seconds(120)),
            now(),
            Duration::from_millis(500),
            0.0,
        );
        assert_eq!(d, Duration::from_secs(30));
    }

    #[test]
    fn delay_http_date_in_the_past_clamps_to_zero() {
        let past = now() - jiff::SignedDuration::from_secs(60);
        let d = delay(
            1,
            Some(RetryAfter::HttpDate(past)),
            now(),
            Duration::from_millis(500),
            0.5,
        );
        assert_eq!(d, Duration::ZERO);
    }

    #[test]
    fn delay_http_date_in_the_future_is_the_difference() {
        let future = now() + jiff::SignedDuration::from_secs(3);
        let d = delay(
            1,
            Some(RetryAfter::HttpDate(future)),
            now(),
            Duration::from_millis(500),
            0.0,
        );
        assert_eq!(d, Duration::from_secs(3));
    }

    #[test]
    fn delay_http_date_far_ahead_is_capped_at_thirty_seconds() {
        let future = now() + jiff::SignedDuration::from_secs(120);
        let d = delay(
            1,
            Some(RetryAfter::HttpDate(future)),
            now(),
            Duration::from_millis(500),
            0.7,
        );
        assert_eq!(d, Duration::from_secs(30));
    }

    #[test]
    fn delay_http_date_keeps_sub_second_precision() {
        // The IMF-fixdate wire format has whole-second resolution, so a date
        // 3 s ahead on the wire is 2-3 s away once parsed; the delay must
        // keep that sub-second remainder, not truncate to whole seconds.
        let future = now() + jiff::SignedDuration::new(2, 600_000_000);
        let d = delay(
            1,
            Some(RetryAfter::HttpDate(future)),
            now(),
            Duration::from_millis(500),
            0.0,
        );
        assert_eq!(d, Duration::from_millis(2600));
    }

    #[test]
    fn delay_unparsable_retry_after_falls_back_to_jittered_backoff() {
        assert!(parse_retry_after("soon, maybe").is_none());
        assert!(parse_retry_after("2.5").is_none());
        let d = delay(1, None, now(), Duration::from_millis(500), 0.5);
        assert_eq!(d, Duration::from_millis(250));
    }

    #[test]
    fn delay_backoff_doubles_per_retry_before_jitter() {
        let base = Duration::from_millis(500);
        // draw = 1 would be the unjittered value; with full jitter draw < 1,
        // so use draw close to 1 and compare against the exact product.
        assert_eq!(delay(1, None, now(), base, 0.5), base.mul_f64(0.5));
        assert_eq!(
            delay(2, None, now(), base, 0.5),
            Duration::from_secs(1).mul_f64(0.5)
        );
        assert_eq!(
            delay(3, None, now(), base, 0.5),
            Duration::from_secs(2).mul_f64(0.5)
        );
    }

    #[test]
    fn delay_backoff_is_capped_at_eight_seconds() {
        let base = Duration::from_millis(500);
        assert_eq!(
            delay(5, None, now(), base, 1.0 - f64::EPSILON),
            Duration::from_secs(8).mul_f64(1.0 - f64::EPSILON)
        );
        assert_eq!(
            delay(10, None, now(), base, 0.5),
            Duration::from_secs(8).mul_f64(0.5)
        );
    }

    #[test]
    fn delay_full_jitter_bounds_at_draw_zero_and_max() {
        let base = Duration::from_millis(200);
        // draw = 0: the retry can happen immediately.
        assert_eq!(delay(1, None, now(), base, 0.0), Duration::ZERO);
        // draw just under 1: the wait approaches but never exceeds the cap.
        let near_one = 1.0 - f64::EPSILON;
        let d = delay(1, None, now(), base, near_one);
        assert!(d <= base, "jittered delay {d:?} exceeds the cap {base:?}");
        assert!(
            d > base.mul_f64(0.99),
            "draw near 1 should sit near the cap: {d:?}"
        );
    }

    #[test]
    fn delay_backoff_stays_within_zero_and_the_cap_for_every_retry() {
        // The lower bound (>= 0) and the upper bound (<= min(base * 2^(n-1),
        // 8 s)) hold for every retry number and every draw, not just the
        // samples above.
        let base = Duration::from_millis(300);
        for retry in 1..=12_u32 {
            let cap = cmp::min(
                base.saturating_mul(2_u32.saturating_pow(retry - 1)),
                MAX_BACKOFF,
            );
            for draw in [0.0, 0.25, 0.5, 0.75, 0.999, 1.0 - f64::EPSILON] {
                let d = delay(retry, None, now(), base, draw);
                assert!(d <= cap, "retry {retry} draw {draw}: {d:?} > cap {cap:?}");
            }
        }
    }

    #[test]
    fn delay_http_date_parses_with_jiff_strptime() {
        // Pin the exact timestamp the wire format round-trips to.
        let ts = jiff::Timestamp::constant(1_800_000_000, 0);
        let text = ts.strftime(HTTP_DATE_FORMAT).to_string();
        match parse_retry_after(&text) {
            Some(RetryAfter::HttpDate(parsed)) => assert_eq!(parsed, ts),
            other => panic!("expected an HTTP-date, got {other:?}"),
        }
        match parse_retry_after("1") {
            Some(RetryAfter::Seconds(1)) => {}
            other => panic!("expected seconds, got {other:?}"),
        }
    }
}
