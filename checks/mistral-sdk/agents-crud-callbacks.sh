#!/usr/bin/env bash
# Check for unit `agents-crud-callbacks` (plan mistral-sdk). Crate-scoped cargo
# only. Re-runs the agents-sessions acceptance tests so that unit stays green.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

test -f crates/mistral-agents/Cargo.toml
for f in src/lib.rs src/sse.rs src/agents/mod.rs src/callbacks/mod.rs examples/sessions.rs examples/agents.rs tests/agents-crud-callbacks_extra.rs; do
  test -f "crates/mistral-agents/$f" || { echo "missing crates/mistral-agents/$f"; exit 1; }
done
test -d crates/mistral-agents/src/sessions
test ! -e crates/mistral-agents/src/agents.rs
test ! -e crates/mistral-agents/src/callbacks.rs

copied=(sessions.rs sse.rs agents.rs callbacks.rs)
mkdir -p crates/mistral-agents/tests
for t in "${copied[@]}"; do
  if [ -e "crates/mistral-agents/tests/$t" ]; then
    echo "crates/mistral-agents/tests/$t already exists; refusing to overwrite"
    exit 1
  fi
done
cleanup() {
  for t in "${copied[@]}"; do rm -f "crates/mistral-agents/tests/$t"; done
}
trap cleanup EXIT
cp checks/mistral-sdk/agents-sessions/sessions.rs crates/mistral-agents/tests/sessions.rs
cp checks/mistral-sdk/agents-sessions/sse.rs crates/mistral-agents/tests/sse.rs
cp checks/mistral-sdk/agents-crud-callbacks/agents.rs crates/mistral-agents/tests/agents.rs
cp checks/mistral-sdk/agents-crud-callbacks/callbacks.rs crates/mistral-agents/tests/callbacks.rs

cargo fmt -p mistral-agents -- --check
cargo test -p mistral-agents
cargo clippy -p mistral-agents --all-targets -- -D warnings
RUSTDOCFLAGS="-D missing_docs" cargo doc -p mistral-agents --no-deps
cargo build -p mistral-agents --example sessions
cargo build -p mistral-agents --example agents

if grep -rnE '\bhm_|\bHM_[A-Z]|[Hh]ivemind' crates/mistral-agents; then
  echo 'Hivemind name found'
  exit 1
fi
if grep -rnE 'std::thread::sleep|eventsource|sse-stream' crates/mistral-agents/src crates/mistral-agents/Cargo.toml; then
  echo 'real sleep or SSE dependency found'
  exit 1
fi
if grep -nE 'placeholder' crates/mistral-agents/src/agents/mod.rs crates/mistral-agents/src/callbacks/mod.rs crates/mistral-agents/src/lib.rs; then
  echo 'placeholder docs left in agents/callbacks modules'
  exit 1
fi
if git diff --name-only HEAD -- crates/mistral-agents/Cargo.toml | grep -q .; then echo "Cargo.toml changed"; exit 1; fi
if ! git diff --quiet "$(git merge-base HEAD team/mistral-sdk 2>/dev/null || echo HEAD)" -- crates/mistral-agents/Cargo.toml 2>/dev/null; then echo "mistral-agents Cargo.toml changed (decision 12)"; exit 1; fi
echo 'agents-crud-callbacks check passed'
