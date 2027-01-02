#!/usr/bin/env bash
# Minimal production feature set. Optional cargo arguments (e.g. --offline
# or --config /absolute/path/to/vendor.toml) precede the subcommand.
set -euo pipefail
source "$(dirname "$0")/../../tools/ci-memory.sh"
cd "$(dirname "$0")/../.."
export CARGO_INCREMENTAL=0 CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_BUILD_JOBS=1
run() {
    cargo --config profile.release.package.wirefold.codegen-units=256 \
          --config profile.release.package.regex-syntax.opt-level=0 \
          --config profile.release.package.proptest.opt-level=0 "$@"
}
flags=(--locked --release --no-default-features --features fastcdc-transfer)
run "$@" test "${flags[@]}" --lib
run "$@" build "${flags[@]}" --bin wirefold-inventory
# Also type-check and exercise the transfer paths alongside the default
# codec. Keep the optimised inventory binary from the narrower build.
cargo --config profile.release.package.wirefold.codegen-units=512 \
      --config profile.release.package.wirefold.opt-level=0 \
      --config profile.release.package.regex-syntax.opt-level=0 \
      --config profile.release.package.proptest.opt-level=0 "$@" \
      test --locked --release --features fastcdc-transfer --lib transfer
