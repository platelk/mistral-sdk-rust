#!/usr/bin/env bash
# Check for unit `agents-sessions` (plan mistral-sdk). Crate-scoped cargo only.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

test -f crates/mistral-agents/Cargo.toml
for f in src/lib.rs src/sse.rs src/agents/mod.rs src/callbacks/mod.rs examples/sessions.rs; do
  test -f "crates/mistral-agents/$f" || { echo "missing crates/mistral-agents/$f"; exit 1; }
done
test -d crates/mistral-agents/src/sessions || test -f crates/mistral-agents/src/sessions.rs

mkdir -p crates/mistral-agents/tests
cp checks/mistral-sdk/agents-sessions/sessions.rs crates/mistral-agents/tests/sessions.rs
cp checks/mistral-sdk/agents-sessions/sse.rs crates/mistral-agents/tests/sse.rs
trap 'rm -f crates/mistral-agents/tests/sessions.rs crates/mistral-agents/tests/sse.rs' EXIT

cargo fmt -p mistral-agents -- --check
cargo test -p mistral-agents
cargo clippy -p mistral-agents --all-targets -- -D warnings
RUSTDOCFLAGS="-D missing_docs" cargo doc -p mistral-agents --no-deps
cargo build -p mistral-agents --example sessions

if grep -rnE '\bhm_|\bHM_[A-Z]|[Hh]ivemind' crates/mistral-agents; then
  echo 'Hivemind name found'
  exit 1
fi
if grep -rnE 'std::thread::sleep|eventsource|sse-stream' crates/mistral-agents/src crates/mistral-agents/Cargo.toml; then
  echo 'real sleep or SSE dependency found'
  exit 1
fi
echo 'agents-sessions check passed'
