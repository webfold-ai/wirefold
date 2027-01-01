#!/usr/bin/env bash
# Check only the bounded-word model. Full extraction stays a separate gate.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
# Fail closed if the Rust or generated source changes between extractions.
sha256sum -c - <<'PIN'
12108a94ac191704b06b4d20895854e049f0637585877460adf39201b06f22ec  ../../src/transfer/extent.rs
95c37be779489f1d0bad4e574fd0c29ada7b1d4d643eb2685ce9bbe020f33d2a  TransferKernel.lean
PIN
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export LEAN_PATH="$out:${LEAN_PATH:-}"
lean -j1 -M512 -o "$out/Extent.olean" Extent.lean
lean -j1 -M512 -o "$out/Word.olean" Word.lean
# Translate only the checked arithmetic primitives in the generated definition.
# Preserve the body and branch order. The kernel checks equality by reduction.
# Any unknown shape, new operation or changed order must block this certificate.
test "$(grep -c '^def ' TransferKernel.lean)" = 1
grep -q '^def extent.checked_extent$' TransferKernel.lean
{
    echo 'import Word'
    echo 'namespace Transfer.Word'
    sed -n '/^def extent.checked_extent$/,/^end transfer_kernel$/p' TransferKernel.lean |
        sed -e 's/^def extent.checked_extent$/def extracted {cap : Nat}/' \
            -e 's/Std.Usize/W cap/g' -e 's/Result (Option W cap)/Option (Option (W cap))/' \
            -e 's/length = 0#usize/length.val = 0/' -e 's/offset > limit/offset.val > limit.val/' \
            -e 's/length > i/length.val > i.val/' -e 's/limit - offset/sub limit offset/' \
            -e 's/offset + length/add offset length/' -e 's/ok /some /g' -e '/^end transfer_kernel$/d'
    cat <<'LEAN'
theorem translated_total {cap : Nat} (a b n : W cap) :
    (extracted a b n).map (Option.map Fin.val) =
      some (Transfer.checkedExtent a.val b.val n.val) := by
  have h : extracted a b n = run a b n := by rfl
  rw [h]
  exact total a b n
#print axioms translated_total
end Transfer.Word
LEAN
} > "$out/Translated.lean"
lean -j1 -M512 "$out/Translated.lean"
