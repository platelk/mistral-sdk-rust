#!/usr/bin/env bash
# Check for unit `contract` (plan mistral-sdk). Crate-scoped cargo only.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
test -f crates/mistral-test-support/Cargo.toml
cp checks/mistral-sdk/contract/contract.rs crates/mistral-api/tests/contract.rs
cargo test -p mistral-api --test contract
cargo test -p mistral-api -p mistral-test-support
cargo clippy -p mistral-api -p mistral-test-support --all-targets -- -D warnings
cargo doc -p mistral-api --no-deps
