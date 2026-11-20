#!/usr/bin/env bash
# Check for unit `live-tier` (plan mistral-sdk). Crate-scoped cargo only, -j 4.
# Every crate has tests/live.rs: #[ignore]d tests built with Client::from_env()
# that read MISTRAL_API_KEY, so a default `cargo test` never calls Mistral.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"
for c in mistral-api mistral-agents mistral-workflows; do
  f="crates/$c/tests/live.rs"
  test -f "$f" || { echo "missing $f"; exit 1; }
  grep -q 'Client::from_env()' "$f" || { echo "$f does not build its client with Client::from_env()"; exit 1; }
  grep -q 'MISTRAL_API_BASE' "$f" || { echo "$f does not guard against a MISTRAL_API_BASE override"; exit 1; }
  n_test=$(grep -cE '#\[(tokio::)?test' "$f" || true)
  n_ign=$(grep -cE '#\[ignore = "live' "$f" || true)
  [ "$n_test" -ge 1 ] || { echo "$f has no tests"; exit 1; }
  [ "$n_test" -eq "$n_ign" ] || { echo "$f: $n_test tests but $n_ign #[ignore = \"live...\"]"; exit 1; }
  if grep -nE 'sleep|\.ok\(\);|let _ = ' "$f"; then echo "$f sleeps or discards a result"; exit 1; fi
  # Without --ignored nothing runs: the summary must report 0 passed.
  out=$(MISTRAL_API_KEY= cargo test -j 4 -p "$c" --test live 2>&1)
  echo "$out" | grep -qE 'test result: ok\. 0 passed; 0 failed; [1-9][0-9]* ignored' || { echo "$out" | tail -5; echo "$c live tier runs by default"; exit 1; }
  cargo clippy -j 4 -p "$c" --tests -- -D warnings
done
grep -q 'fn live_create_json' crates/mistral-api/tests/live.rs || { echo 'mistral-api live tier lacks live_create_json'; exit 1; }
for t in live_models_list live_chat live_embed_all live_ocr; do
  grep -q "fn $t" crates/mistral-api/tests/live.rs || { echo "mistral-api live tier lacks $t"; exit 1; }
done
for s in '## mistral-api' '## mistral-agents' '## mistral-workflows' '## Testing' '## License' '-- --ignored'; do
  grep -qF -- "$s" README.md || { echo "README.md lacks: $s"; exit 1; }
done
if git diff --name-only "$(git merge-base HEAD team/mistral-sdk 2>/dev/null || echo HEAD)" -- 'crates/*/src' 'crates/*/Cargo.toml' Cargo.toml Cargo.lock | grep -q .; then
  echo 'live-tier must not change src/, manifests or Cargo.lock'; exit 1
fi
echo 'live-tier check passed'
