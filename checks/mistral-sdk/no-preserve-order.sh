#!/usr/bin/env bash
# Check for unit `no-preserve-order` (plan mistral-sdk). Crate-scoped cargo only; never -j, never --workspace.
# `cargo fmt --all` is a formatter run (no build) and is allowed; it is also base verify.
# Why: serde_json's preserve_order is a workspace-unified feature; enabling it in the SDK reorders JSON keys
# in every crate of a consumer (hivemind-v2 prompt fingerprints moved). The SDK must keep its typed wire
# key order without it.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

for c in mistral-api mistral-agents mistral-workflows mistral-test-support; do
  tree="$(cargo tree -p "$c" --all-features -e features -i serde_json --target all)" || { echo "cargo tree failed for $c"; exit 1; }
  if printf '%s\n' "$tree" | grep -q 'preserve_order'; then
    echo "$c enables serde_json/preserve_order (directly or through a dependency)"
    exit 1
  fi
done
if grep -rn 'preserve_order' --include=Cargo.toml crates; then
  echo 'preserve_order still named in a crate manifest'
  exit 1
fi
grep -q '^version = "0.2.0"' Cargo.toml || { echo 'workspace version must be 0.2.0'; exit 1; }
test -f crates/mistral-api/tests/json_order.rs || { echo 'missing crates/mistral-api/tests/json_order.rs'; exit 1; }
awk '/^## 16/{f=1} f' docs/design/mistral-sdk-plan.md | grep -q 'preserve_order' || { echo 'design doc section 16 note missing'; exit 1; }
grep -q 'fn raw_value_body_is_sent_as_serde_json_bytes' crates/mistral-api/tests/json_order.rs || { echo 'json_order.rs must define raw_value_body_is_sent_as_serde_json_bytes'; exit 1; }
grep -q 'fn typed_bodies_are_application_json' crates/mistral-api/tests/json_order.rs || { echo 'json_order.rs must define typed_bodies_are_application_json'; exit 1; }

cargo fmt --all -- --check
for c in mistral-api mistral-test-support mistral-agents mistral-workflows; do
  cargo test -p "$c"
  cargo clippy -p "$c" --all-targets -- -D warnings
done
cargo test -p mistral-api --test json_order
echo 'no-preserve-order check passed'
