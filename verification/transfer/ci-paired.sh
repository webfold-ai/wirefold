#!/usr/bin/env bash
# Run after locked.sh. All builds and measured children share one budget.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")/../.."
root=$PWD
here=$root/verification/transfer
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
fetch() {
    git init -q "$work/$1"
    git -C "$work/$1" fetch --depth=1 "https://github.com/$2.git" "$3"
    git -C "$work/$1" checkout -q --detach FETCH_HEAD
    test "$(git -C "$work/$1" rev-parse HEAD)" = "$3"
}
fetch df webfold-ai/difffold de527ec34d59aabfc279d60abfa15561dfb6e100
fetch xd jmacd/xdelta 3422850e9f60639e9bc4c70d081430967550ad1d
test "$(git -C "$work/xd" rev-parse HEAD:xdelta3/xdelta3.c)" = 94290732ee029d949ddd00a0fd1ac448ce749577
(cd "$work/df" && bash tools/locked-transfer.sh)
cmake -S "$work/xd/xdelta3" -B "$work/build" -DCMAKE_BUILD_TYPE=Release \
    -DXD3_BUILD_TESTS=OFF -DXD3_BUILD_LIB=OFF -DXD3_LZMA_MODE=off -DXD3_ARMOR=OFF
cmake --build "$work/build" --target xdelta3 --parallel 1
cdc=(target/release/deps/libfastcdc-*.rlib)
test "${#cdc[@]}" = 1
rustc --edition=2021 -O "$here/upstream.rs" --extern fastcdc="${cdc[0]}" -o "$work/upstream"
df=$work/df/target/release/dfdiff
wf=$root/target/release/wirefold-inventory
xd=$work/build/xdelta3
sha256sum "$df" "$wf" "$xd" "$work/upstream"
lscpu | grep -E 'Model name|CPU\(s\):'
"$xd" -V
# Match the earlier local tmpfs comparison for all competitors.
test -w /dev/shm
export TMPDIR=/dev/shm
python3 "$here/real.py" "$work/files" "$df" "$wf" "$work/upstream" "$xd" 15 > "$work/raw.csv"
python3 "$here/real_stats.py" "$work/raw.csv"
echo BEGIN_PAIRED_CSV
cat "$work/raw.csv"
echo END_PAIRED_CSV
