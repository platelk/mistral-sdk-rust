#!/usr/bin/env bash
# Check for unit `workflows-doc-example` (plan mistral-sdk-v2). Crate-scoped
# cargo only, -j 2. mistral-workflows reaches mistral-api's doc bar: a
# crate-level example in src/lib.rs that compiles as a doctest, rustdoc clean.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

lib=crates/mistral-workflows/src/lib.rs
grep -q '^//! ```' "$lib" || { echo "no crate-level code block in $lib"; exit 1; }
grep -q 'fetch_worker_info' "$lib" || { echo "crate example must call whoami::fetch_worker_info"; exit 1; }
grep -q 'BootConfig' "$lib" || { echo "crate example must build a worker_boot::BootConfig"; exit 1; }

out=$(cargo test -p mistral-workflows --doc -j 2 2>&1) || { echo "$out"; exit 1; }
echo "$out" | grep -E 'test result'
passed=$(echo "$out" | sed -n 's/.*test result: ok\. \([0-9]*\) passed.*/\1/p' | head -1)
[ "${passed:-0}" -ge 1 ] || { echo "expected >= 1 doctest compiled, got ${passed:-0}"; exit 1; }

RUSTDOCFLAGS="-D warnings" cargo doc -p mistral-workflows --no-deps -j 2
cargo clippy -p mistral-workflows --all-targets -j 2 -- -D warnings
cargo fmt -p mistral-workflows -- --check
