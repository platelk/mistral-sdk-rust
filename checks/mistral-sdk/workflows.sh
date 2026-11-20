#!/usr/bin/env bash
# Check for unit `workflows` (plan mistral-sdk). Crate-scoped cargo only.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

test -f crates/mistral-workflows/Cargo.toml
for f in src/lib.rs src/whoami.rs src/wf_v1.rs src/worker_boot.rs; do
  test -f "crates/mistral-workflows/$f" || { echo "missing crates/mistral-workflows/$f"; exit 1; }
done

# Temporal crates pinned exactly, default features off, vendored protox.
meta=$(cargo metadata --format-version 1 --no-deps)
for c in temporalio-sdk temporalio-client temporalio-common temporalio-workflow; do
  echo "$meta" | python3 -c '
import json, sys
name = sys.argv[1]
pkg = next(p for p in json.load(sys.stdin)["packages"] if p["name"] == "mistral-workflows")
dep = next((d for d in pkg["dependencies"] if d["name"] == name and d["kind"] is None), None)
if dep is None: sys.exit(f"{name}: not a dependency")
req = dep["req"]
if req != "=1.2.0": sys.exit(f"{name}: req {req} != =1.2.0")
if dep["uses_default_features"]: sys.exit(f"{name}: default features on")
if name == "temporalio-common" and "vendored-protox" not in dep["features"]:
    sys.exit(f"{name}: vendored-protox missing")
' "$c"
done

mkdir -p crates/mistral-workflows/tests
for t in config boot whoami; do
  cp "checks/mistral-sdk/workflows/$t.rs" "crates/mistral-workflows/tests/$t.rs"
done
trap 'rm -f crates/mistral-workflows/tests/{config,boot,whoami}.rs' EXIT

cargo fmt -p mistral-workflows -- --check
cargo test -p mistral-workflows
cargo clippy -p mistral-workflows --all-targets -- -D warnings
RUSTDOCFLAGS="-D missing_docs" cargo doc -p mistral-workflows --no-deps

if grep -rnE '\bhm_|\bHM_[A-Z]|[Hh]ivemind' crates/mistral-workflows; then
  echo 'Hivemind name found'
  exit 1
fi
if grep -rnE 'reqwest' crates/mistral-workflows/src crates/mistral-workflows/Cargo.toml; then
  echo 'whoami must go through mistral_api::Client, not reqwest'
  exit 1
fi
if grep -rnE 'std::thread::sleep' crates/mistral-workflows/tests; then
  echo 'real sleep found'
  exit 1
fi
echo 'workflows check passed'
