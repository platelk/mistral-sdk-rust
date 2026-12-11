#!/usr/bin/env bash
# run-live-tests.sh — execute the full live E2E suite against the real
# Mistral API (default https://api.mistral.ai, override with MISTRAL_BASE_URL)
# and print a pass/skip/fail scorecard by module.
#
# Usage:
#   MISTRAL_API_KEY=... scripts/run-live-tests.sh            # all 4 crates
#   MISTRAL_API_KEY=... scripts/run-live-tests.sh mistral-api
#
# Every live test is #[ignore]d, so a default `cargo test` stays 100% offline;
# this script runs them explicitly with `-- --ignored`. Tests hitting
# enterprise/unentitled endpoints (HTTP 403/404) print `SKIP ...` and count as
# skipped, not failed. Exit code is 0 when nothing failed (skips allowed).

set -u

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

if [[ -z "${MISTRAL_API_KEY:-}" ]]; then
    echo "error: MISTRAL_API_KEY is not set — the live suite needs a real key" >&2
    echo "usage: MISTRAL_API_KEY=... scripts/run-live-tests.sh [crate ...]" >&2
    exit 2
fi

# Never let Blokhus git-signing config leak into cargo test's git commits.
unset GIT_CONFIG_COUNT
for i in $(seq 0 9); do unset "GIT_CONFIG_KEY_$i" "GIT_CONFIG_VALUE_$i" 2>/dev/null || true; done

CRATES=("$@")
if [[ ${#CRATES[@]} -eq 0 ]]; then
    CRATES=(mistral-api mistral-conversations mistral-agents mistral-workflows)
fi

total_pass=0
total_fail=0
total_skip=0
overall_rc=0

for crate in "${CRATES[@]}"; do
    echo "=================================================================="
    echo "== live suite: $crate"
    echo "=================================================================="
    log="$(mktemp)"
    if cargo test -p "$crate" --test live -- --ignored --test-threads=1 >"$log" 2>&1; then
        rc=0
    else
        rc=$?
    fi
    pass=$(grep -c '^test .* \.\.\. ok$' "$log" || true)
    fail=$(grep -c '^test .* \.\.\. FAILED$' "$log" || true)
    skip=$(grep -c '^SKIP ' "$log" || true)
    total_pass=$((total_pass + pass))
    total_fail=$((total_fail + fail))
    total_skip=$((total_skip + skip))
    if [[ $rc -ne 0 ]]; then
        overall_rc=1
        echo "-- $crate: FAIL (rc=$rc)"
        grep -E '^test .* \.\.\. (FAILED|ok)$|panicked|error' "$log" | tail -20
    else
        echo "-- $crate: ok"
    fi
    echo "   pass=$pass fail=$fail skip=$skip"
    rm -f "$log"
done

echo "=================================================================="
echo "SCORECARD: pass=$total_pass fail=$total_fail skip=$total_skip"
echo "=================================================================="
if [[ $total_fail -gt 0 || $overall_rc -ne 0 ]]; then
    exit 1
fi
exit 0
