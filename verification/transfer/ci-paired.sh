#!/usr/bin/env bash
# Run after locked.sh. All builds and measured children share one budget.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")/../.."
root=$PWD
here=$root/verification/transfer
# Recheck placement immediately before every compiler and test launcher.
guard=(bash "$root/tools/ci-memory.sh" --require)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fetch() {
    git init -q "$work/$1"
    git -C "$work/$1" fetch --depth=1 "https://github.com/$2.git" "$3"
    git -C "$work/$1" checkout -q --detach FETCH_HEAD
    test "$(git -C "$work/$1" rev-parse HEAD)" = "$3"
}
fetch df webfold-ai/difffold 743c37b92cf704e1b8bb78abca9a538136ac1bb4
fetch xd jmacd/xdelta 3422850e9f60639e9bc4c70d081430967550ad1d
test "$(git -C "$work/xd" rev-parse HEAD:xdelta3/xdelta3.c)" = 94290732ee029d949ddd00a0fd1ac448ce749577
(cd "$work/df" && "${guard[@]}" bash tools/locked-transfer.sh)
"${guard[@]}" cmake -S "$work/xd/xdelta3" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
    -DXD3_BUILD_TESTS=OFF -DXD3_BUILD_LIB=OFF -DXD3_LZMA_MODE=off -DXD3_ARMOR=OFF
"${guard[@]}" cmake --build "$work/build" --target xdelta3 --parallel 1
# Ask Cargo which artifacts it emitted. A particular target/deps layout
# is not part of the locked dependency contract.
CARGO_PROFILE_RELEASE_DEBUG=0 "${guard[@]}" cargo --config profile.release.package.wirefold.codegen-units=256 \
    --config profile.release.package.regex-syntax.opt-level=0 \
    --config profile.release.package.proptest.opt-level=0 \
    build --release --locked --no-default-features --features fastcdc-transfer \
    --bin wirefold-inventory --message-format=json > "$work/artifacts"
cdc=$(jq -r 'select(.reason=="compiler-artifact" and .target.name=="fastcdc") | .filenames[] | select(endswith(".rlib"))' "$work/artifacts" | sed -n '1p')
test -f "$cdc"
"${guard[@]}" rustc --edition=2021 -O "$here/upstream.rs" --extern fastcdc="$cdc" -o "$work/upstream"
df=$work/df/target/release/dfdiff
wf=$root/target/release/wirefold-inventory
xd=$work/build/xdelta3
sha256sum "$df" "$wf" "$xd" "$work/upstream"
lscpu | grep -E 'Model name|CPU\(s\):'
"${guard[@]}" "$xd" -V
# Match the earlier local tmpfs comparison for all competitors.
test -w /dev/shm
export TMPDIR=/dev/shm
"${guard[@]}" python3 "$here/real.py" "$work/files" "$df" "$wf" "$work/upstream" "$xd" 31 > "$work/raw.csv"
"${guard[@]}" python3 "$here/real_stats.py" "$work/raw.csv"
echo BEGIN_PAIRED_CSV
cat "$work/raw.csv"
echo END_PAIRED_CSV

"${guard[@]}" python3 "$here/contract.py" "$df" "$wf"
"${guard[@]}" python3 "$here/dense.py" "$df" "$wf"
if ! command -v strace >/dev/null; then
    (cd "$work" && apt-get download strace && dpkg-deb -x strace_*.deb trace)
    export PATH="$work/trace/usr/bin:$PATH"
fi
"${guard[@]}" python3 "$here/publication.py" "$wf"

# Measure CLI process RSS separately from the combined cgroup peak.
for format in v2 v3; do
    echo "RSS $format"
    "${guard[@]}" python3 "$here/memory.py" "$df" "$wf" "$format"
done

"${guard[@]}" python3 "$here/explore.py"
unset TMPDIR
"${guard[@]}" cargo test --locked --manifest-path "$here/kernel/Cargo.toml"
