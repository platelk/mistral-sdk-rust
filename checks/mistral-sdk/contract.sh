#!/usr/bin/env bash
# Check for unit `contract` (plan mistral-sdk). Crate-scoped cargo only.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
test -f crates/mistral-test-support/Cargo.toml
mkdir -p crates/mistral-api/tests
cp checks/mistral-sdk/contract/contract.rs crates/mistral-api/tests/contract.rs
trap 'rm -f crates/mistral-api/tests/contract.rs' EXIT
cargo fmt -p mistral-api -p mistral-test-support -- --check
cargo test -p mistral-api --test contract
cargo test -p mistral-api -p mistral-test-support
cargo clippy -p mistral-api -p mistral-test-support --all-targets -- -D warnings
RUSTDOCFLAGS="-D missing_docs" cargo doc -p mistral-api -p mistral-test-support --no-deps
# no Hivemind types or names, no real sleeps
if grep -rnE 'hm_|HM_[A-Z]|[Hh]ivemind' crates/mistral-api/src crates/mistral-test-support/src; then echo 'Hivemind name found'; exit 1; fi
if grep -rnE 'std::thread::sleep' crates/mistral-api crates/mistral-test-support; then echo 'real sleep found'; exit 1; fi
if grep -rnE 'fn (chat|embeddings|ocr|files|models)\(' crates/mistral-api/src; then echo 'endpoint accessor added too early'; exit 1; fi
