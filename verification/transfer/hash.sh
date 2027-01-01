#!/usr/bin/env bash
# Check the exact SHA-256 source used by the compact small-object branch.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cp "${1:?supply the pinned Apeiron checkout}/src/crypto/sha256.rs" "$out/sha256.rs"
cp ../../src/transfer/{extent,edges}.rs check_sha.rs padding.rs compression.rs "$out"
cd "$out"
echo 'b53cae684af81eb85b97d13d7a05ae18a72608d0fbd772ed403bc3bf7c58548a  sha256.rs' | sha256sum -c -
"${KANI:-kani}" --no-assertion-reach-checks check_sha.rs | tee hash.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' hash.log
test "$(grep -c '^fn compress(' sha256.rs)" = 1
sed 's/^fn compress(/fn original_compress(/' sha256.rs > observe.rs
cat padding.rs >> observe.rs
"${KANI:-kani}" observe.rs | tee padding.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' padding.log

cat sha256.rs compression.rs > compression_check.rs
"${KANI:-kani}" --no-assertion-reach-checks compression_check.rs | tee compression.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' compression.log
