//! The local admission limit of one [`Client`](crate::Client): at most
//! `max_in_flight` requests outstanding and consecutive request starts at
//! least `1 / rate_per_s` seconds apart. Clones of a client share one
//! `Admission`.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};

use crate::error::Error;

/// The admission limiter of one client, shared by every clone of it: at most
/// `max_in_flight` requests outstanding (a permit held until the response
/// body is read — or, for streams, until the status line arrives) and
/// consecutive request starts at least `1 / rate_per_s` seconds apart.
#[derive(Debug, Clone)]
pub struct Admission {
    /// The in-flight permits; one owned permit per outstanding request.
    permits: Arc<Semaphore>,
    /// The next allowed request start; `None` lets the first attempt through
    /// immediately. Guarded by the mutex so the slot reservation and the
    /// sleep happen atomically per attempt.
    next_start: Arc<Mutex<Option<tokio::time::Instant>>>,
    /// The spacing period between two request starts: 1 s / rate, rounded up
    /// to the next nanosecond, so starts are never closer than 1/rate.
    period: Duration,
}

impl Admission {
    /// Builds the limiter: `max_in_flight` permits and the spacing period
    /// derived from `rate_per_s`. Zero limits, or a `max_in_flight` above
    /// [`Semaphore::MAX_PERMITS`], are `InvalidConfig { field: "admission" }`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] with field `admission` when
    /// `max_in_flight` or `rate_per_s` is zero, or `max_in_flight` exceeds
    /// the semaphore's maximum permit count.
    pub fn new(max_in_flight: usize, rate_per_s: u32) -> Result<Self, Error> {
        if max_in_flight == 0 || rate_per_s == 0 || max_in_flight > Semaphore::MAX_PERMITS {
            return Err(Error::InvalidConfig { field: "admission" });
        }
        let period = Duration::from_nanos(1_000_000_000_u64.div_ceil(u64::from(rate_per_s)));
        Ok(Self {
            permits: Arc::new(Semaphore::new(max_in_flight)),
            next_start: Arc::new(Mutex::new(None)),
            period,
        })
    }

    /// Admits one request start: takes an owned permit, then passes the
    /// spacing gate — sleeping until the reserved slot, then advancing the
    /// next allowed start to one period past the *actual* start — and
    /// returns the permit as the guard the caller holds until the response
    /// body has been read. Basing the next slot on the actual start (not the
    /// reserved one) keeps real starts a full period apart even when the
    /// timer fires late.
    pub(crate) async fn admit(&self) -> Option<OwnedSemaphorePermit> {
        // The semaphore is never closed, so acquire_owned cannot fail in
        // practice; the Err is not unwrapped but treated as no permit
        // (admit without limiting), which is unreachable.
        let permit = Arc::clone(&self.permits).acquire_owned().await.ok();
        let mut next_start = self.next_start.lock().await;
        let now = tokio::time::Instant::now();
        let slot = (*next_start).filter(|s| *s > now).unwrap_or(now);
        if slot > now {
            tokio::time::sleep(slot - now).await;
        }
        // The actual start, after the sleep: a late wake pushes the next
        // slot out by the lateness instead of shortening the gap.
        let started = tokio::time::Instant::now();
        *next_start = Some(started + self.period);
        permit
    }
}
