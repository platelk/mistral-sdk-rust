//! The streaming response: a [`futures_core::Stream`] of body chunks with the
//! status line and headers captured up front.

use std::future::Future;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use futures_core::Stream;

use crate::common::response_headers;
use crate::error::Error;

/// A streaming response body. The status line and headers are available
/// immediately; the body is polled as chunks.
///
/// An idle gap over the configured `idle_timeout` yields one
/// `Err(Error::Timeout)` item and then ends the stream; a transport failure
/// after the status line yields one `Err(Error::Transport)` item and then
/// ends it — neither is ever retried. Dropping the stream closes the
/// connection.
pub struct RawStream {
    status: u16,
    headers: Vec<(String, String)>,
    idle: Option<Duration>,
    state: State,
}

enum State {
    Active(reqwest::Response),
    Pending(Pin<Box<dyn Future<Output = PendingOut> + Send>>),
    Done,
}

struct PendingOut {
    resp: reqwest::Response,
    result: Result<Option<Bytes>, StreamFail>,
}

enum StreamFail {
    Timeout,
    Req(reqwest::Error),
}

impl RawStream {
    pub(crate) fn new(resp: reqwest::Response, idle: Option<Duration>) -> Self {
        Self {
            status: resp.status().as_u16(),
            headers: response_headers(&resp),
            idle,
            state: State::Active(resp),
        }
    }

    /// The HTTP status code of the response.
    #[must_use]
    pub fn status(&self) -> u16 {
        self.status
    }

    /// The response headers: names lowercased, values lossy UTF-8,
    /// duplicates kept in arrival order.
    #[must_use]
    pub fn headers(&self) -> &[(String, String)] {
        &self.headers
    }
}

impl std::fmt::Debug for RawStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RawStream")
            .field("status", &self.status)
            .field("headers", &self.headers)
            .field("idle", &self.idle)
            .finish_non_exhaustive()
    }
}

impl Stream for RawStream {
    type Item = Result<Bytes, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            match std::mem::replace(&mut self.state, State::Done) {
                State::Done => return Poll::Ready(None),
                State::Active(mut resp) => {
                    let idle = self.idle;
                    self.state = State::Pending(Box::pin(async move {
                        let result = match idle {
                            Some(limit) => match tokio::time::timeout(limit, resp.chunk()).await {
                                Ok(result) => result.map_err(StreamFail::Req),
                                Err(_elapsed) => Err(StreamFail::Timeout),
                            },
                            None => resp.chunk().await.map_err(StreamFail::Req),
                        };
                        PendingOut { resp, result }
                    }));
                }
                State::Pending(mut fut) => match fut.as_mut().poll(cx) {
                    Poll::Ready(out) => {
                        let item = match out.result {
                            Ok(Some(chunk)) => {
                                self.state = State::Active(out.resp);
                                return Poll::Ready(Some(Ok(chunk)));
                            }
                            Ok(None) => None,
                            Err(StreamFail::Timeout) => Some(Err(Error::Timeout)),
                            Err(StreamFail::Req(source)) => Some(Err(Error::Transport { source })),
                        };
                        // A transport failure or an idle gap after the status
                        // line yields exactly one item, then the stream ends.
                        self.state = State::Done;
                        return Poll::Ready(item);
                    }
                    Poll::Pending => {
                        self.state = State::Pending(fut);
                        return Poll::Pending;
                    }
                },
            }
        }
    }
}

// `reqwest::Response` is `Unpin`, so the manual `mem::replace` above never
// moves a pinned value.
const _: () = {
    const fn assert_unpin<T: Unpin>() {}
    assert_unpin::<reqwest::Response>();
};
