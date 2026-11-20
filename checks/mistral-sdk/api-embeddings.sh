#!/usr/bin/env bash
# Check for unit `api-embeddings` (plan mistral-sdk). Crate-scoped cargo only.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
mkdir -p crates/mistral-api/tests
cp checks/mistral-sdk/api-embeddings/embeddings.rs crates/mistral-api/tests/embeddings.rs
trap 'rm -f crates/mistral-api/tests/embeddings.rs' EXIT
cargo fmt -p mistral-api -- --check
cargo test -p mistral-api --test embeddings
cargo test -p mistral-api
cargo clippy -p mistral-api --all-targets -- -D warnings
RUSTDOCFLAGS="-D missing_docs" cargo doc -p mistral-api --no-deps
test -f crates/mistral-api/examples/embeddings.rs
cargo build -p mistral-api --example embeddings
# no Hivemind types or names, no real sleeps
if grep -rnE 'hm_|HM_[A-Z]|[Hh]ivemind' crates/mistral-api/src; then echo 'Hivemind name found'; exit 1; fi
if grep -rnE 'std::thread::sleep' crates/mistral-api; then echo 'real sleep found'; exit 1; fi
