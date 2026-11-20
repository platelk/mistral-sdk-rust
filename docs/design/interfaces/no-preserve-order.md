# no-preserve-order: answers to spec-review r3 (binding)

- r3-a (src/** vs inline tests): the inline `#[cfg(test)]` tests in
  `crates/mistral-agents/src/sessions/request.rs` (and any other inline test
  module that asserts JSON key order) ARE in Files out; change only their
  order assertions. Non-test code under `src/**` stays unchanged unless a
  failure that is not about order appears (escalate first).
- r3-b (inputs): also read `crates/mistral-api/tests/{chat,embeddings,ocr}.rs`,
  `Cargo.lock`, and `crates/mistral-test-support/src/lib.rs` (stub API).
- r3-c (string assertions): where a test checks a raw body STRING (e.g. the
  chat temperature `"temperature":0,` with trailing comma, or role before
  content), replace the order-dependent substring check with an equivalent
  check on the raw bytes that does not depend on position: e.g. assert the
  body contains `"temperature":0` followed by `,` or `}`, and parse the
  message to compare keys/values. The encoding being checked (integer `0`,
  not `0.0`) must still be checked.
- r3-d (which assertions): convert every key-ORDER assertion, failing or not,
  to parsed-Value equality (direct struct serialisation included).
- r3-e (typed-body test fixtures): `typed_bodies_are_application_json` sends
  chat `ChatRequest::new("m", vec![Message::user("hi")])`, embeddings
  `EmbeddingRequest` with model "m" and input ["a"], ocr `OcrRequest::new("m",
  OcrDocument` of a document_url "https://x/y.pdf")`; for each it asserts
  content-type `application/json` and that the parsed body equals the
  expected `json!` value exactly (no missing, no extra keys).
- r3-f (raw bytes): the raw test asserts bytes equal `serde_json::to_vec(&value)`
  of the very Value passed; the SDK must never re-sort or rebuild a caller's
  Value (pass it to reqwest as is). A consumer enabling preserve_order is not
  tested here.
- r3-g (scope): "all SDK tests" = the offline suite `cargo test -p <crate>`
  per crate; `#[ignore]` live tests are out of scope. Base = `team/mistral-sdk`.
  The lead checks the diff file list and the changed assertions at land.
