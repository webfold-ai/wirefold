#!/usr/bin/env bash
# Check the exact SHA-256 source used by the compact small-object branch.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
guard=(bash "$(realpath "$(dirname "$0")/../../tools/ci-memory.sh")" --require)
cd "$(dirname "$0")"
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
cp "${1:?supply the pinned Apeiron checkout}/src/crypto/sha256.rs" "$out/sha256.rs"
cp ../../src/transfer/{extent,edges}.rs check_sha.rs padding.rs all_padding.rs compression.rs "$out"
cd "$out"
echo 'b53cae684af81eb85b97d13d7a05ae18a72608d0fbd772ed403bc3bf7c58548a  sha256.rs' | sha256sum -c -
"${guard[@]}" "${KANI:-kani}" --no-assertion-reach-checks check_sha.rs | tee hash.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' hash.log
test "$(grep -c '^fn compress(' sha256.rs)" = 1
sed 's/^fn compress(/fn original_compress(/' sha256.rs > observe.rs
cat padding.rs >> observe.rs
"${guard[@]}" "${KANI:-kani}" observe.rs | tee padding.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' padding.log

# Keep the block-level equality in bit-vector form so the solver can
# share subexpressions between the two representations of the schedule.
if ! command -v z3 >/dev/null; then
    apt-get download z3 libz3-4
    for pkg in ./*.deb; do dpkg-deb -x "$pkg" solver; done
    export PATH="$out/solver/usr/bin:$PATH"
    export LD_LIBRARY_PATH="$out/solver/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
fi
z3 --version
cat sha256.rs compression.rs > compression_check.rs
"${guard[@]}" timeout 420 "${KANI:-kani}" -Z unstable-options --no-assertion-reach-checks \
    compression_check.rs --cbmc-args --z3 | tee compression.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' compression.log

# Check the whole small-input domain separately from the short observer.
sed 's/^fn compress(/fn original_compress(/' sha256.rs > small.rs
cat all_padding.rs >> small.rs
"${guard[@]}" timeout 360 "${KANI:-kani}" --no-assertion-reach-checks \
    small.rs --solver z3 | tee small.log
grep -Fq 'VERIFICATION:- SUCCESSFUL' small.log
