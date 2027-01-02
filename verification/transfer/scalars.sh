#!/usr/bin/env bash
# Source-level check of the reachable unsigned arithmetic. No Mathlib imports.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
sha256sum -c - <<'PINS'
12108a94ac191704b06b4d20895854e049f0637585877460adf39201b06f22ec  ../../src/transfer/extent.rs
95c37be779489f1d0bad4e574fd0c29ada7b1d4d643eb2685ce9bbe020f33d2a  TransferKernel.lean
PINS
lib="${WIREFOLD_AENEAS_HOME:-../../.box/aeneas}/backends/lean/Aeneas/Std"
(
  cd "$lib"
  sha256sum -c - <<'PINS'
702946866c83fa0bb8b9d2a248c14164d38aa15e1eebd67caf4f39b0076d0ff8  Primitives.lean
155963a14d6d554aeb5c4b515e42f27a50390337f0fb4a189cda1fb8f3881e99  Scalar/Core.lean
51a4086ecb796b3e9be9ac6fbcb8b30552ee6bfdfbde5fd12cdc52cc130492b4  Scalar/Ops/Add.lean
c7d5bbaa66d518a25a5fcafad6cbf4a6eb1d6c1ebfdf4a6f0020b168a442a4a1  Scalar/Ops/Sub.lean
PINS
)
modules=$(realpath "$lib/../../.lake/build/lib/lean")
(
  cd "$modules/Aeneas/Data/Coinductive"
  sha256sum -c - <<'PINS'
2462305df66a644a09ea905c9235196cb78182121e0c0d80a25b192c9eafee82  CoInd.olean
d6e878f14c160f55373b865fe27d75190ff3c22b783a17c9ca9a4a85fd2051d3  Effect.olean
4a36befca9feea4806d83e203006b0467193527468dc33eb0c68aac6658c2cf3  ITree.olean
PINS
)
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export LEAN_PATH="$out:$modules"
{
cat <<'LEAN'
import Aeneas.Data.Coinductive.ITree
LEAN
sed '/^import /d' Extent.lean Guard.lean
cat <<'LEAN'
open Aeneas.Data.Coinductive
namespace Aeneas.Std
local notation "ℕ" => Nat
LEAN
sed -n '54,139p;153,155p;229p;244,248p;410,413p' "$lib/Primitives.lean"
sed -n '29,35p;48,56p;69,74p;382,384p;508,509p;556,557p;562,563p;568,577p;590,596p;656p;887,888p;950p;955,956p' "$lib/Scalar/Core.lean"
sed -n '14,15p;26,27p' "$lib/Scalar/Ops/Add.lean"
sed -n '15,17p;28,29p' "$lib/Scalar/Ops/Sub.lean"
cat <<'LEAN'
macro:max x:term:max noWs "#usize" : term => `(UScalar.ofNatCore (ty := .Usize) $x (by exact Nat.pow_pos (by decide)))
end Aeneas.Std
LEAN
# Retain the generated declaration verbatim, including its order of tests.
sed -n '/^namespace transfer_kernel$/,/^end transfer_kernel$/p' TransferKernel.lean |
    sed '1i open Aeneas Aeneas.Std Result ControlFlow Error'
sed '/^import /d' Refinement.lean Replay.lean
} > "$out/Check.lean"
lean -j1 -M512 "$out/Check.lean" | tee "$out/report"
bash audit.sh "$out/report"
if [[ ${1:-} == --negative ]]; then
    sed 's/if length > i$/if i > length/' "$out/Check.lean" > "$out/Mutant.lean"
    if lean -j1 -M512 "$out/Mutant.lean" > "$out/mutant" 2>&1; then
        echo "Mutant unexpectedly proved" >&2
        exit 1
    fi
    grep -Eq 'rfl.*failed|not definitionally equal' "$out/mutant" || { cat "$out/mutant"; exit 1; }
    echo "Reversed comparison rejected by definitional equality."
fi
