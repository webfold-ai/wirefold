#!/usr/bin/env bash
# Use one solver and one translation unit at a time.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
guard=(bash "$PWD/../../tools/ci-memory.sh" --require)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
for test in canonical_integer header parsed_command program exact_pin publication_order; do
    "${guard[@]}" timeout 540 "${KANI:-kani}" "check_$test.rs" | tee "$out/$test.log"
    grep -Fq 'VERIFICATION:- SUCCESSFUL' "$out/$test.log"
done
