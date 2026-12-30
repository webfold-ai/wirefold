# Wirefold Zstandard

`wirefold_zstd::decode(frame, max_bytes)` returns a byte vector or a static error. It accepts one dictionary-free RFC 8878 frame and verifies the optional content checksum. It rejects extra frames, skippable frames and trailing bytes. Supply the expected output budget for the application and check the returned length for fixed-size records.

This standalone crate keeps the existing Wirefold encoding and its API unchanged. It has no native, runtime or development dependencies.

Run `cargo test --locked`, `cargo clippy --locked --all-targets -- -D warnings` and `cargo check --locked --target wasm32-unknown-unknown` from this directory.

The ramp fixture uses libzstd level 3 over 1,000 bytes with value i modulo 73. The checksummed fixture uses numcodecs Zstd level 5 over 9,000 bytes with value floor(i² / 17) modulo 11. Tests check exact output, all truncated prefixes, single-byte mutations, checksum errors and output limits.
