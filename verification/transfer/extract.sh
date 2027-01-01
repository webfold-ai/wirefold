#!/usr/bin/env bash
# Independent transfer extraction. Leave the existing number proof receipt untouched.
set -euo pipefail
cd "$(dirname "$0")"
root=$(cd ../.. && pwd)
home=${WIREFOLD_AENEAS_HOME:-"$root/.box/aeneas"}
home=$(realpath -m "$home")
export WIREFOLD_AENEAS_HOME="$home"
cargo run --locked --manifest-path "$root/proofs/runner/Cargo.toml" --release -- setup
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
# The guard contains only integer operations and Option constructors.
# No std function bodies are needed. Avoid an implicit full Miri build.
mkdir -p "$out/lean"
(cd kernel && "$home/charon" cargo --preset aeneas --sysroot default --dest-file "$out/transfer_kernel.llbc" \
    --start-from 'crate::extent::checked_extent' -- --locked --lib --target-dir "$out/target")
"$home/aeneas" -backend lean -dest "$out/lean" -no-progress-bar "$out/transfer_kernel.llbc"
generated="$out/lean/TransferKernel.lean"
test -s "$generated"
grep -q 'checked_extent' "$generated"
if grep -Eq '(^|[[:space:]])(axiom|sorry|admit)([[:space:]]|$)' "$generated"; then exit 1; fi
cmp "$generated" TransferKernel.lean
sha256sum ../../src/transfer/extent.rs kernel/lib.rs "$out/transfer_kernel.llbc" "$generated" Extent.lean
if [[ ${1:-} == --extract-only ]]; then
    echo "Extraction only. Lean checks skipped."
    exit 0
fi
if [[ ${1:-} == --scalars ]]; then
    bash scalars.sh --negative
    echo "Checked the generated guard with the pinned Aeneas arithmetic and ITree modules."
    exit 0
fi
bash word.sh
if [[ ${1:-} == --word ]]; then
    echo "Extraction and translated finite-word check only. Full Aeneas import skipped."
    exit 0
fi
# Keep the full integration gate. Reuse the import in a single Lean process
# and check the exact same refinement declarations against the full library.
{
    cat "$generated"
    sed '/^import /d' Extent.lean Guard.lean Refinement.lean Replay.lean
} > "$out/Full.lean"
(
  cd "$root/proofs/lean"
  lake env lean -j1 "$out/Full.lean" | tee "$out/full.log"
)
bash audit.sh "$out/full.log"
