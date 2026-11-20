//! A dependency-free server-sent events (SSE) decoder.
//!
//! [`SseDecoder`] folds arbitrary byte chunks of one SSE stream into decoded
//! events: lines split on `\n` (one trailing `\r` stripped) across chunk
//! boundaries, a frame is the lines up to a blank line, and the `data:` lines
//! of a frame join with `\n` into the JSON payload decoded into `T`. Comment
//! lines (`: ...`) and the `id:`, `event:`, `retry:` and unknown fields are
//! ignored; a frame without a `data:` line yields nothing. A frame whose
//! payload is not valid UTF-8 or does not decode into `T` yields one
//! [`Error::Stream`] item and decoding continues with the next frame. A line
//! longer than [`MAX_LINE_BYTES`] yields one [`Error::Stream`] item as soon as
//! the buffered partial line exceeds the limit, and the decoder then yields
//! nothing more. The output depends only on the byte sequence, never on how
//! it is split into chunks.

use std::marker::PhantomData;

use mistral_api::Error;

/// The maximum length of one SSE line in bytes, the line terminator excluded.
pub const MAX_LINE_BYTES: usize = 1 << 20;

/// An incremental SSE decoder: feed chunks with [`SseDecoder::push`], then
/// [`SseDecoder::finish`] at end of stream. The line limit is
/// [`MAX_LINE_BYTES`]; `T` is the decoded event type.
#[allow(clippy::module_name_repetitions)]
#[derive(Debug)]
pub struct SseDecoder<T> {
    /// The bytes of the current, not yet terminated line.
    line: Vec<u8>,
    /// The `data:` payloads of the current frame.
    data: Vec<Vec<u8>>,
    /// Set once a line exceeded the limit: the decoder yields nothing more.
    dead: bool,
    _marker: PhantomData<T>,
}

impl<T: serde::de::DeserializeOwned> SseDecoder<T> {
    /// Creates a decoder with the [`MAX_LINE_BYTES`] line limit.
    #[must_use]
    pub fn new() -> Self {
        Self {
            line: Vec::new(),
            data: Vec::new(),
            dead: false,
            _marker: PhantomData,
        }
    }

    /// Feeds one chunk of the stream, returning the items it produces.
    ///
    /// A line over [`MAX_LINE_BYTES`] yields one [`Error::Stream`] item and
    /// ends the decoder: later `push` and [`SseDecoder::finish`] calls return
    /// empty vectors.
    pub fn push(&mut self, chunk: &[u8]) -> Vec<Result<T, Error>> {
        if self.dead {
            return Vec::new();
        }
        let mut out = Vec::new();
        for &byte in chunk {
            if byte == b'\n' {
                let mut line = std::mem::take(&mut self.line);
                if line.last() == Some(&b'\r') {
                    line.pop();
                }
                self.frame_line(&line, &mut out);
            } else {
                self.line.push(byte);
                // A trailing CR may be half of a CRLF terminator, so it is
                // not counted until the next byte shows which it is.
                let counted = self.line.len() - usize::from(self.line.last() == Some(&b'\r'));
                if counted > MAX_LINE_BYTES {
                    self.dead = true;
                    self.line.clear();
                    self.data.clear();
                    out.push(Err(Error::Stream {
                        reason: format!("sse line exceeds {MAX_LINE_BYTES} bytes"),
                    }));
                    return out;
                }
            }
        }
        out
    }

    /// End of stream: an incomplete frame (no terminating blank line) is
    /// discarded without an error, so this returns an empty vector.
    pub fn finish(&mut self) -> Vec<Result<T, Error>> {
        self.line.clear();
        self.data.clear();
        Vec::new()
    }

    /// Handles one terminated line: a blank line dispatches the frame, a
    /// `data:` line accumulates payload, everything else is ignored.
    fn frame_line(&mut self, line: &[u8], out: &mut Vec<Result<T, Error>>) {
        if line.is_empty() {
            if self.data.is_empty() {
                return;
            }
            let joined = join(&self.data);
            self.data.clear();
            match serde_json::from_slice::<T>(&joined) {
                Ok(value) => out.push(Ok(value)),
                Err(source) => out.push(Err(Error::Stream {
                    reason: format!("sse data does not decode: {source}"),
                })),
            }
            return;
        }
        if let Some(rest) = line.strip_prefix(b"data:") {
            let payload = if rest.first() == Some(&b' ') {
                &rest[1..]
            } else {
                rest
            };
            self.data.push(payload.to_vec());
        }
    }
}

impl<T: serde::de::DeserializeOwned> Default for SseDecoder<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Joins the `data:` payloads of one frame with `\n`.
fn join(parts: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            out.push(b'\n');
        }
        out.extend_from_slice(part);
    }
    out
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "decoder tests pin the framing rules"
)]
mod tests {
    use mistral_api::Error;
    use serde_json::{Value, json};

    use super::{MAX_LINE_BYTES, SseDecoder};

    /// `Ok(value)` or `Err(())` per item, comparable across runs.
    fn summarize(items: Vec<Result<Value, Error>>) -> Vec<Result<Value, ()>> {
        items
            .into_iter()
            .map(|r| match r {
                Ok(v) => Ok(v),
                Err(Error::Stream { .. }) => Err(()),
                Err(other) => panic!("unexpected error kind {other:?}"),
            })
            .collect()
    }

    fn decode_one(bytes: &[u8]) -> Vec<Result<Value, ()>> {
        let mut decoder = SseDecoder::<Value>::new();
        let mut out = decoder.push(bytes);
        out.extend(decoder.finish());
        summarize(out)
    }

    #[test]
    fn data_without_a_space_after_the_colon() {
        assert_eq!(decode_one(b"data:{\"a\":1}\n\n"), vec![Ok(json!({"a": 1}))]);
    }

    #[test]
    fn spaces_after_the_colon_do_not_change_the_payload() {
        // One leading space after the colon is stripped; JSON ignores any
        // further leading whitespace, so all of these decode to 1.
        for line in [&b"data:1\n\n"[..], b"data: 1\n\n", b"data:  1\n\n"] {
            assert_eq!(decode_one(line), vec![Ok(json!(1))], "{line:?}");
        }
    }

    #[test]
    fn unknown_field_lines_are_ignored() {
        assert_eq!(decode_one(b"foo: bar\ndata: 1\n\n"), vec![Ok(json!(1))]);
    }

    #[test]
    fn an_empty_data_payload_is_a_stream_error() {
        assert_eq!(decode_one(b"data:\n\n"), vec![Err(())]);
    }

    #[test]
    fn a_trailing_cr_is_not_counted_toward_the_limit() {
        // A line of exactly MAX_LINE_BYTES bytes followed by CRLF: the CR is
        // buffered (MAX + 1 bytes) but not counted, so the line is accepted.
        let mut line = b"data: \"".to_vec();
        line.resize(MAX_LINE_BYTES - 1, b'y');
        line.push(b'"');
        assert_eq!(line.len(), MAX_LINE_BYTES);
        line.extend_from_slice(b"\r\n\n");
        let mut decoder = SseDecoder::<String>::new();
        let out = decoder.push(&line);
        assert_eq!(out.len(), 1);
        let text = out.into_iter().next().unwrap().unwrap();
        assert_eq!(text.len(), MAX_LINE_BYTES - 8);
    }

    #[test]
    fn after_the_limit_finish_yields_nothing() {
        let mut decoder = SseDecoder::<Value>::new();
        let overlong = vec![b'x'; MAX_LINE_BYTES + 1];
        let mut out = decoder.push(&overlong);
        out.extend(decoder.push(b"\n\ndata: 1\n\n"));
        out.extend(decoder.finish());
        assert_eq!(out.len(), 1);
        assert!(matches!(out[0], Err(Error::Stream { .. })), "{:?}", out[0]);
    }

    #[test]
    fn crlf_frames_split_across_chunks_decode_identically() {
        let frame = b"id: 1\r\ndata: {\"k\": 1}\r\n\r\n";
        let one = decode_one(frame);
        assert_eq!(one, vec![Ok(json!({"k": 1}))]);
        for i in 0..=frame.len() {
            let mut decoder = SseDecoder::<Value>::new();
            let (a, b) = frame.split_at(i);
            let mut items = decoder.push(a);
            items.extend(decoder.push(b));
            items.extend(decoder.finish());
            assert_eq!(summarize(items), one, "split at {i}");
        }
    }
}
