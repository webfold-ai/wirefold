#!/usr/bin/env bash
# Run after generation and byte comparison in extract.sh. CI can use a
# preinstalled, revision-matched LEAN_PATH to avoid retaining Lake in memory.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
here=$PWD
out=$(mktemp -d)
trap 'rm -rf "$out"' EXIT
export LEAN_NUM_THREADS=1 MALLOC_ARENA_MAX=1
if [[ -n ${WIREFOLD_FULL_LEAN_PATH:-} ]]; then
    export LEAN_PATH=$WIREFOLD_FULL_LEAN_PATH
else
    cd ../../proofs/lean
    LEAN_PATH=$(lake env printenv LEAN_PATH)
    export LEAN_PATH
fi
# A partial cache can contain the umbrella .olean yet fail several minutes
# into the import. The pinned backend's Grind attribute uses module mode.
IFS=: read -r -a dirs <<< "$LEAN_PATH"
for dir in "${dirs[@]}"; do
    stem="$dir/Aeneas/Tactic/Solver/Grind/Attribute"
    [[ -f $stem.olean ]] || continue
    for suffix in ir olean.private olean.server; do
        if [[ ! -s $stem.$suffix ]]; then
            echo "Incomplete Aeneas module $stem.$suffix. Restore the pinned release archive." >&2
            exit 1
        fi
    done
    break
done
{
    cat "$here/TransferKernel.lean"
    (cd "$here" && sed '/^import /d' Extent.lean Guard.lean Refinement.lean Replay.lean)
} > "$out/Full.lean"
# No scalar substitution. The generated import Aeneas remains intact.
grep -Fxq 'import Aeneas' "$out/Full.lean"
python3 - "$out/Full.lean" <<'PY' | tee "$out/log"
import resource, subprocess, sys
p = subprocess.run(["lean","-j1","-M6144","-DElab.async=false",sys.argv[1]])
print("Lean exit", p.returncode, "peak RSS (Linux KiB)", resource.getrusage(resource.RUSAGE_CHILDREN).ru_maxrss)
sys.exit(p.returncode if p.returncode >= 0 else 128-p.returncode)
PY
bash "$here/audit.sh" "$out/log"
