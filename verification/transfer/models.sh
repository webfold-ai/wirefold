#!/usr/bin/env bash
# Verify all four transfer models and require a safety counterexample
# for each deliberate mutation. A broken checker must never count as one.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")"
guard=(bash "$PWD/../../tools/ci-memory.sh" --require)
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
pin=426aa30d74f29523f2765c29602131bef0c07269
git init -q "$scratch/checker"
git -C "$scratch/checker" fetch --depth=1 https://github.com/webfold-ai/everystate.git "$pin"
git -C "$scratch/checker" checkout -q --detach FETCH_HEAD
test "$(git -C "$scratch/checker" rev-parse HEAD)" = "$pin"
(
    cd "$scratch/checker"
    "${guard[@]}" cargo build --locked --bin everystate -j 1 --target-dir "$scratch/build"
)
cp {Delta,Compact,Publication,Recovery}{.tla,.cfg,-mutant.cfg} "$scratch/"
(
    cd "$scratch"
    for spec in Delta Compact Publication Recovery; do
        echo "Checking $spec with Everystate $pin"
        checker=("${guard[@]}" timeout 90 "$scratch/build/debug/everystate" -workers 1)
        "${checker[@]}" -config "$spec.cfg" "$spec.tla" 2>&1 | tee "$spec.out"
        grep -Fq 'No error has been found' "$spec.out"
        if "${checker[@]}" -config "$spec-mutant.cfg" "$spec.tla" > "$spec.mutant" 2>&1; then
            echo "Mutation survived: $spec" >&2
            exit 1
        fi
        cat "$spec.mutant"
        grep -Fq 'Invariant Safety is violated' "$spec.mutant"
    done
)

# Keep the distro solver and Python module private to this run.
(
    cd "$scratch"
    apt-get download libz3-4 libz3-dev python3-z3
    for package in ./*.deb; do dpkg-deb -x "$package" solver; done
)
export PYTHONPATH="$scratch/solver/usr/lib/python3/dist-packages"
export LD_LIBRARY_PATH="$scratch/solver/usr/lib/x86_64-linux-gnu${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
"${guard[@]}" /usr/bin/python3 extent_smt.py
"${guard[@]}" /usr/bin/python3 compact_smt.py
