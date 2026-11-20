#!/usr/bin/env bash
# Check for unit `no-preserve-order` (plan mistral-sdk). Crate-scoped cargo only; never -j, never --workspace.
# Why: serde_json's preserve_order is a workspace-wide feature; enabling it in the SDK reorders JSON keys in
# every crate of a consumer (hivemind-v2 prompt fingerprints moved). The SDK must keep its wire key order
# without it.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

for c in mistral-api mistral-agents mistral-workflows mistral-test-support; do
  if cargo tree -p "$c" -e features -i serde_json --target all 2>/dev/null | grep -q 'preserve_order'; then
    echo "$c enables serde_json/preserve_order (directly or through a dependency)"
    exit 1
  fi
done
if grep -rn 'preserve_order' --include=Cargo.toml crates; then
  echo 'preserve_order still named in a crate manifest'
  exit 1
fi
grep -q '^version = "0.1.1"' Cargo.toml || { echo 'workspace version must be 0.1.1'; exit 1; }

cargo fmt --all -- --check
for c in mistral-api mistral-test-support mistral-agents mistral-workflows; do
  cargo test -p "$c"
  cargo clippy -p "$c" --all-targets -- -D warnings
done
echo 'no-preserve-order check passed'
