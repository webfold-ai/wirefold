#!/usr/bin/env bash
# Check the exact SHA-256 source used by the compact small-object branch.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cp "${1:?supply the pinned Apeiron checkout}/src/crypto/sha256.rs" "$out/sha256.rs"
cp ../../src/transfer/{extent,edges}.rs check_sha.rs "$out"
cd "$out"
echo 'b53cae684af81eb85b97d13d7a05ae18a72608d0fbd772ed403bc3bf7c58548a  sha256.rs' | sha256sum -c -
"${KANI:-kani}" --no-assertion-reach-checks check_sha.rs | tee hash.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' hash.log
