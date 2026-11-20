#!/usr/bin/env bash
# Check for unit `workflows-doc-example` (plan mistral-sdk-v2). Crate-scoped
# cargo only, -j 2 on every compiling command (cargo fmt compiles nothing and
# takes no -j). mistral-workflows reaches mistral-api's doc bar: a crate-level
# `no_run` example in src/lib.rs, showing the whoami handshake and a
# BootConfig, that compiles as a doctest; rustdoc clean; nothing else changed.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

base=team/mistral-sdk
lib=crates/mistral-workflows/src/lib.rs

# 1. Only lib.rs changed relative to the fork point with base (checks/ excluded).
fork=$(git merge-base HEAD "$base")
changed=$(git diff --name-only "$fork" -- . ':(exclude)checks' | sort -u)
[ "$changed" = "$lib" ] || { echo "files changed vs $base must be exactly $lib, got:"; echo "$changed"; exit 1; }

# 2. Every non-doc line of lib.rs (mods, re-exports) is unchanged, and the
#    original crate prose is kept.
diff <(git show "$fork:$lib" | grep -v '^//!') <(grep -v '^//!' "$lib") \
  || { echo "non-doc lines of $lib changed"; exit 1; }
git show "$fork:$lib" | grep '^//!' | while IFS= read -r line; do
  grep -qxF -- "$line" "$lib" || { echo "original doc line missing: $line"; exit 1; }
done

# 3. The crate-level no_run block contains the handshake, the print and the builder.
block=$(awk '/^\/\/! ```no_run$/{f=1;next} f&&/^\/\/! ```$/{exit} f' "$lib")
[ -n "$block" ] || { echo "no crate-level //! \`\`\`no_run block in $lib"; exit 1; }
for want in 'fetch_worker_info(&client)' 'println!' 'BootConfig::builder(' '.build()'; do
  grep -qF -- "$want" <<<"$block" || { echo "no_run block lacks: $want"; exit 1; }
done

# 4. That block compiles as a doctest.
out=$(cargo test -p mistral-workflows --doc -j 2 2>&1) || { echo "$out"; exit 1; }
grep -E "src/lib\.rs - \(line [0-9]+\) - compile \.\.\. ok" <<<"$out" \
  || { echo "$out"; echo "no compiled no_run doctest from src/lib.rs"; exit 1; }

# 5. rustdoc, clippy, fmt clean.
RUSTDOCFLAGS="-D warnings" cargo doc -p mistral-workflows --no-deps -j 2
cargo clippy -p mistral-workflows --all-targets -j 2 -- -D warnings
cargo fmt -p mistral-workflows -- --check
