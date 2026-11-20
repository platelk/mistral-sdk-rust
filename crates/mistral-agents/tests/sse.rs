//! Lead-written acceptance test for unit `agents-sessions` (plan mistral-sdk):
//! the SSE decoder (§9 with the §15.10 override). Copied into
//! crates/mistral-agents/tests/sse.rs by checks/mistral-sdk/agents-sessions.sh.
//! Parser tests feed every partition of a fixture byte sequence.
#![allow(
    clippy::similar_names,
    clippy::needless_pass_by_value,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code"
)]

use mistral_agents::sessions::SessionEvent;
use mistral_agents::sse::{MAX_LINE_BYTES, SseDecoder};
use mistral_api::Error;
use serde_json::{Value, json};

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

fn decode_chunks(chunks: &[&[u8]]) -> Vec<Result<Value, ()>> {
    let mut dec = SseDecoder::<Value>::new();
    let mut out = Vec::new();
    for c in chunks {
        out.extend(dec.push(c));
    }
    out.extend(dec.finish());
    summarize(out)
}

fn decode_one(bytes: &[u8]) -> Vec<Result<Value, ()>> {
    decode_chunks(&[bytes])
}

const FIXTURE: &[u8] = b": heartbeat\n\
id: 7\n\
event: update\n\
data: {\"a\":\n\
data: 1}\n\
\n\
data: {broken\n\
\n\
retry: 10\n\
\n\
data:{\"b\":2}\r\n\
\r\n\
data: \"\xc3\xa9t\xc3\xa9\"\n\
\n\
data: {\"tail\": true}\n";

fn fixture_expected() -> Vec<Result<Value, ()>> {
    vec![
        Ok(json!({"a": 1})),
        Err(()),
        Ok(json!({"b": 2})),
        Ok(json!("été")),
    ]
}

#[test]
fn fixture_decodes_in_one_chunk() {
    assert_eq!(decode_chunks(&[FIXTURE]), fixture_expected());
}

#[test]
fn every_single_split_point_gives_the_same_items() {
    for i in 0..=FIXTURE.len() {
        let (a, b) = FIXTURE.split_at(i);
        assert_eq!(decode_chunks(&[a, b]), fixture_expected(), "split at {i}");
    }
}

#[test]
fn every_double_split_point_gives_the_same_items() {
    for i in 0..=FIXTURE.len() {
        for j in i..=FIXTURE.len() {
            let parts = [&FIXTURE[..i], &FIXTURE[i..j], &FIXTURE[j..]];
            assert_eq!(decode_chunks(&parts), fixture_expected(), "split {i},{j}");
        }
    }
}

#[test]
fn byte_at_a_time_gives_the_same_items() {
    let parts: Vec<&[u8]> = FIXTURE.chunks(1).collect();
    assert_eq!(decode_chunks(&parts), fixture_expected());
}

#[test]
fn multiple_data_lines_join_with_newline() {
    let mut dec = SseDecoder::<Value>::new();
    let mut out = dec.push(b"data: [1,\ndata: 2]\n\n");
    out.extend(dec.finish());
    assert_eq!(summarize(out), vec![Ok(json!([1, 2]))]);

    // Joined with "\n" this is "1\n2" (two JSON values: malformed); a
    // decoder that concatenated the lines would see 12.
    assert_eq!(decode_one(b"data: 1\ndata: 2\n\n"), vec![Err(())]);

    // A JSON string cannot hold a raw newline.
    let mut dec = SseDecoder::<String>::new();
    let out = dec.push(b"data: \"x\ndata: y\"\n\n");
    assert_eq!(out.len(), 1);
    assert!(matches!(out[0], Err(Error::Stream { .. })), "{:?}", out[0]);
}

#[test]
fn comments_and_dataless_frames_yield_nothing() {
    assert!(decode_one(b": ping\n\n: ping\n\nid: 3\nevent: x\n\n\n\n").is_empty());
}

#[test]
fn malformed_frame_does_not_stop_the_stream() {
    let got = decode_one(b"data: nope\n\ndata: 1\n\ndata: {\n\ndata: 2\n\n");
    assert_eq!(got, vec![Err(()), Ok(json!(1)), Err(()), Ok(json!(2))]);
}

#[test]
fn invalid_utf8_data_is_a_stream_error_and_decoding_continues() {
    let got = decode_one(b"data: \"\xff\"\n\ndata: 3\n\n");
    assert_eq!(got, vec![Err(()), Ok(json!(3))]);
}

#[test]
fn incomplete_frame_at_eof_is_dropped_without_error() {
    assert!(decode_one(b"data: 1\n").is_empty());
    assert!(decode_one(b"data: 1").is_empty());
}

#[test]
fn overlong_line_ends_the_decoder_with_one_error() {
    let mut dec = SseDecoder::<Value>::new();
    let mut out = dec.push(b"data: 1\n\n");
    let mut line = b"data: \"".to_vec();
    line.resize(MAX_LINE_BYTES + 16, b'x');
    out.extend(dec.push(&line));
    out.extend(dec.push(b"\"\n\ndata: 2\n\n"));
    out.extend(dec.finish());
    assert_eq!(summarize(out), vec![Ok(json!(1)), Err(())]);
}

#[test]
fn line_at_the_limit_is_accepted() {
    // "data: " + quoted string, exactly MAX_LINE_BYTES bytes before "\n".
    let mut line = b"data: \"".to_vec();
    line.resize(MAX_LINE_BYTES - 1, b'y');
    line.push(b'"');
    assert_eq!(line.len(), MAX_LINE_BYTES);
    line.extend_from_slice(b"\n\n");
    let mut dec = SseDecoder::<Value>::new();
    let out = dec.push(&line);
    assert_eq!(out.len(), 1);
    assert!(out[0].is_ok());
}

#[test]
fn decodes_session_events_with_sequence() {
    let mut dec = SseDecoder::<SessionEvent>::default();
    let out = dec.push(b"data: {\"sequence\":\"42\",\"event\":{\"t\":1},\"new\":true}\n\n");
    assert_eq!(out.len(), 1);
    let ev = out.into_iter().next().unwrap().unwrap();
    assert_eq!(ev.sequence, "42");
    assert_eq!(ev.event, json!({"t": 1}));
    assert_eq!(ev.extra.get("new"), Some(&json!(true)));
}

#[test]
fn max_line_bytes_is_one_mebibyte() {
    assert_eq!(MAX_LINE_BYTES, 1 << 20);
}
