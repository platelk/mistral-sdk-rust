//! The SSE stream of conversation events returned by `start_stream`,
//! `append_stream` and `restart_stream`.
//!
//! [`ConversationStream`] is one HTTP request: its frames are decoded by
//! [`SseDecoder`](mistral_api::sse::SseDecoder) into [`ConversationEvent`]s.
//! The stream ends when the response ends; transport errors pass through
//! unchanged as `Err` items, SSE framing errors are [`Error::Stream`] items.

use std::collections::VecDeque;
use std::pin::Pin;
use std::task::{Context, Poll};

use futures_core::Stream;
use mistral_api::sse::SseDecoder;
use mistral_api::{Error, RawStream};

use crate::events::ConversationEvent;

/// The SSE stream of conversation events: one [`ConversationEvent`] per
/// `data:` frame, ended by the end of the response.
#[derive(Debug)]
pub struct ConversationStream {
    raw: RawStream,
    decoder: SseDecoder<ConversationEvent>,
    pending: VecDeque<Result<ConversationEvent, Error>>,
}

impl ConversationStream {
    pub(crate) fn new(raw: RawStream) -> Self {
        Self {
            raw,
            decoder: SseDecoder::new(),
            pending: VecDeque::new(),
        }
    }
}

impl Stream for ConversationStream {
    type Item = Result<ConversationEvent, Error>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        loop {
            if let Some(item) = self.pending.pop_front() {
                return Poll::Ready(Some(item));
            }
            match Pin::new(&mut self.raw).poll_next(cx) {
                Poll::Ready(Some(Ok(chunk))) => {
                    let items = self.decoder.push(&chunk);
                    self.pending.extend(items);
                }
                Poll::Ready(Some(Err(error))) => return Poll::Ready(Some(Err(error))),
                Poll::Ready(None) => {
                    let items = self.decoder.finish();
                    self.pending.extend(items);
                    if let Some(item) = self.pending.pop_front() {
                        return Poll::Ready(Some(item));
                    }
                    return Poll::Ready(None);
                }
                Poll::Pending => return Poll::Pending,
            }
        }
    }
}
