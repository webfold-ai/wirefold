#!/usr/bin/env bash
# Clean Linux x86-64 checkout. Keep toolchains, cache and the proof in one
# bounded job. Leave the generated import and all audit obligations intact.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")/../.."
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
nightly=$(sed -n 's/^RUST_TOOLCHAIN=//p' proofs/PINS)
rustup toolchain install "$nightly" --profile minimal --component rustc-dev
bash verification/transfer/extract.sh --extract-only

# Use the exact Lean release named by both PINS and the Lake workspace.
version=$(sed -n 's|^LEAN_TOOLCHAIN=leanprover/lean4:v||p' proofs/PINS)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
grep -Fxq "leanprover/lean4:v$version" proofs/lean/lean-toolchain
asset=lean-$version-linux.tar.zst
metadata=${1:-"$scratch/release.json"}
if [[ $# == 0 ]]; then
    curl -fsSL --retry 3 "https://api.github.com/repos/leanprover/lean4/releases/tags/v$version" > "$metadata"
fi
digest=$(jq -er --arg file "$asset" '.assets[] | select(.name == $file) | .digest' "$metadata")
[[ $digest =~ ^sha256:[0-9a-f]{64}$ ]]
curl -fsSL --retry 3 "https://github.com/leanprover/lean4/releases/download/v$version/$asset" > "$scratch/$asset"
echo "${digest#sha256:}  $scratch/$asset" | sha256sum -c -
tar --zstd -xf "$scratch/$asset" -C "$scratch"
rm "$scratch/$asset"
export PATH="$scratch/lean-$version-linux/bin:$PATH"
lean --version

# Fetch the transitive closure of the released backend's Mathlib imports.
# Avoid downloading every Mathlib module or rebuilding Aeneas from source.
backend=.box/aeneas/backends/lean
mapfile -t modules < <(grep -rhE '^import Mathlib' "$backend"/{Aeneas,AeneasMeta} --include='*.lean' | awk '{print $2}' | sort -u)
(( ${#modules[@]} > 0 ))
(
    cd proofs/lean
    MATHLIB_NO_CACHE_ON_UPDATE=1 lake exe cache get "${modules[@]}"
    # Aeneas also imports this module directly. It lies outside the
    # transitive closure of the Mathlib imports above.
    lake build Batteries.Data.BitVec.Lemmas
    test -s .lake/packages/batteries/.lake/build/lib/lean/Batteries/Data/BitVec/Lemmas.olean
    [[ $(git -C .lake/packages/mathlib rev-parse HEAD) == "$(sed -n 's/^MATHLIB_REV=//p' ../PINS)" ]]
)
# Sequential processes keep the standalone induction out of the Mathlib peak.
composition="$scratch/composition.log"
bash tools/ci-memory.sh --require lean -j1 -M1024 -DElab.async=false \
    verification/transfer/Composition.lean | tee "$composition"
if grep -Eq 'sorryAx|declaration uses .sorry.' "$composition"; then exit 1; fi
for name in exact_stream exact_length chain; do
    grep -Fq "'Transfer.Composition.$name'" "$composition"
done
bash verification/transfer/full.sh
