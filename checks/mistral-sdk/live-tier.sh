#!/usr/bin/env bash
# Check for unit `live-tier` (plan mistral-sdk). Crate-scoped cargo only.
# Every crate has tests/live.rs: #[ignore]d tests that read MISTRAL_API_KEY,
# so a default `cargo test` never calls Mistral.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
for c in mistral-api mistral-agents mistral-workflows; do
  f="crates/$c/tests/live.rs"
  test -f "$f" || { echo "missing $f"; exit 1; }
  grep -q 'MISTRAL_API_KEY' "$f" || { echo "$f does not read MISTRAL_API_KEY"; exit 1; }
  n_test=$(grep -cE '#\[(tokio::)?test' "$f" || true)
  n_ign=$(grep -cE '#\[ignore' "$f" || true)
  [ "$n_test" -ge 1 ] || { echo "$f has no tests"; exit 1; }
  [ "$n_test" -eq "$n_ign" ] || { echo "$f: $n_test tests but $n_ign #[ignore]"; exit 1; }
  grep -qE 'std::thread::sleep' "$f" && { echo "$f uses a real sleep"; exit 1; }
  # Without --ignored nothing runs: the summary must report 0 passed.
  out=$(MISTRAL_API_KEY= cargo test -p "$c" --test live 2>&1)
  echo "$out" | grep -qE 'test result: ok\. 0 passed; 0 failed; [1-9][0-9]* ignored' || { echo "$out" | tail -5; echo "$c live tier runs by default"; exit 1; }
  cargo clippy -p "$c" --tests -- -D warnings
done
grep -q 'cargo test .*--ignored' README.md || { echo 'README.md does not document how to run the live tier'; exit 1; }
echo 'live-tier check passed'
